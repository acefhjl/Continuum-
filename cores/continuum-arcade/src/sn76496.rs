//! Texas Instruments' SN76496 sound chip (two of them play Van-Van Car): three square-wave tones, a
//! noise generator and a volume for each, set through one write-only port.
//!
//! The chip divides its clock by 16 before anything counts: `tick` is one period of that, and
//! returns the four channels' sum for it, each 0 to 8191 (a quarter of a 16-bit sample's
//! range). A tone's 10-bit period counts down and flips the square wave, so a tone's frequency is
//! clock / (32 × period); the volume falls 2 dB a step, and step 15 is off.
//!
//! Written from TI's data sheet and from how MAME's SN76496 settles what it leaves open: every
//! register comes up 0 (full volume) with the periods at 1024, a period of 0 counts as 1024, the
//! noise register is 17 bits long, fed back from bits 2 and 3 (white noise) or from bit 2 alone
//! ("periodic"), its bit 0 is what's heard, and writing the noise control starts it again.

use serde::{Deserialize, Serialize};

/// The clocks in one `tick`.
pub const CLOCKS_PER_TICK: u32 = 16;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sn76496 {
    /// The eight registers: tones 0-2 at 0, 2 and 4, the noise control at 6, each one's volume
    /// after it.
    regs: [u16; 8],
    latch: u8,
    count: [i32; 4],
    out: [bool; 4],
    noise: u32,
    /// The noise control has been written: until then the noise shifts at every tick.
    noise_set: bool,
}

impl Default for Sn76496 {
    fn default() -> Self {
        Sn76496::new()
    }
}

const NOISE_START: u32 = 0x10000;

/// A channel's level at a volume register's 16 steps: 2 dB apart, each cut to a whole number.
fn level(step: u16) -> i32 {
    const LEVELS: [i32; 16] =
        [8191, 6506, 5168, 4105, 3261, 2590, 2057, 1634, 1298, 1031, 819, 650, 516, 410, 326, 0];
    LEVELS[usize::from(step & 15)]
}

impl Sn76496 {
    pub fn new() -> Sn76496 {
        Sn76496 { regs: [0; 8], latch: 0, count: [0; 4], out: [false; 4], noise: NOISE_START, noise_set: false }
    }

    fn period(&self, ch: usize) -> i32 {
        let tone = |ch: usize| match self.regs[ch * 2] {
            0 => 0x400,
            p => i32::from(p),
        };
        match (ch, self.regs[6] & 3) {
            (3, _) if !self.noise_set => 0,
            (3, 3) => 2 * tone(2),
            (3, n) => 0x20 << n,
            _ => tone(ch),
        }
    }

    /// A byte written to the chip: with bit 7 set it picks a register (bits 4-6) and gives its low
    /// four bits; without, it gives a tone's upper six bits, or a volume or the noise control anew.
    pub fn write(&mut self, v: u8) {
        if v & 0x80 != 0 {
            self.latch = v >> 4 & 7;
        }
        let r = usize::from(self.latch);
        let low = u16::from(v & 0x0F);
        self.regs[r] = if v & 0x80 != 0 {
            (self.regs[r] & 0x3F0) | low
        } else if matches!(r, 0 | 2 | 4) {
            (self.regs[r] & 0x00F) | u16::from(v & 0x3F) << 4
        } else {
            low
        };
        if r == 6 {
            self.noise = NOISE_START;
            self.noise_set = true;
        }
    }

    /// 16 clocks: the sum of the channels that are high.
    pub fn tick(&mut self) -> i32 {
        for ch in 0..3 {
            self.count[ch] -= 1;
            if self.count[ch] <= 0 {
                self.out[ch] = !self.out[ch];
                self.count[ch] = self.period(ch);
            }
        }
        self.count[3] -= 1;
        if self.count[3] <= 0 {
            let white = self.regs[6] & 4 != 0;
            let fed = (self.noise >> 2 & 1 != 0) != (white && self.noise >> 3 & 1 != 0);
            self.noise = self.noise >> 1 | if fed { NOISE_START } else { 0 };
            self.out[3] = self.noise & 1 != 0;
            self.count[3] = self.period(3);
        }
        (0..4).filter(|&ch| self.out[ch]).map(|ch| level(self.regs[2 * ch + 1])).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quiet() -> Sn76496 {
        let mut s = Sn76496::new();
        for ch in 0..4 {
            s.write(0x9F | ch << 5);
        }
        s
    }

    #[test]
    fn a_tone_has_the_data_sheets_period_and_level() {
        let mut s = quiet();
        // Tone 1, period 0x123 (its low four bits, then the upper six), 6 dB down.
        s.write(0xA3);
        s.write(0x12);
        s.write(0xB3);
        let out: Vec<i32> = (0..0x123 * 8).map(|_| s.tick()).collect();
        let edges: Vec<usize> = (1..out.len()).filter(|&i| out[i] != out[i - 1]).collect();
        assert!(edges.windows(2).all(|e| e[1] - e[0] == 0x123));
        assert_eq!(*out.iter().max().unwrap(), 4105);
        assert_eq!(*out.iter().min().unwrap(), 0);
        let decibels = 20.0 * (4105.0f64 / 8191.0).log10();
        assert!((decibels + 6.0).abs() < 0.01);
    }

    #[test]
    fn periodic_noise_is_one_pulse_and_white_noise_is_long() {
        let run = |mode: u8| {
            let mut s = quiet();
            s.write(0xE0 | mode);
            s.write(0xF0);
            // Each shift lasts 32 ticks at the fastest rate.
            (0..0x8000).map(|_| (0..32).map(|_| s.tick()).max().unwrap() > 0).collect::<Vec<bool>>()
        };
        // Bit 2 fed back to bit 16: a pulse every 15 shifts.
        let pulses: Vec<usize> = run(0).iter().enumerate().filter(|(_, &b)| b).map(|(i, _)| i).collect();
        assert!(pulses.windows(2).all(|p| p[1] - p[0] == 15), "{:?}", &pulses[..4]);
        let white = run(4);
        let high = white.iter().filter(|&&b| b).count();
        assert!((0x3000..0x5000).contains(&high), "{high} of 32768");
    }
}
