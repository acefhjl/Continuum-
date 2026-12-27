//! The sound chip: Sega's SN76489, three square-wave tones and a noise channel, inside the
//! picture chip on a Master System and Game Gear and on its own on an SG-1000.
//!
//! Each channel counts down at the CPU clock divided by 16 and flips its output when it reaches
//! zero; the noise channel shifts a 16-bit register, fed back from bits 0 and 3 for white noise
//! (Sega's taps) or from bit 0 alone for periodic noise, at one of three fixed rates or the third
//! tone's. The SG-1000's own chip has a shorter register, and a lowest note where Sega's has none
//! (`Psg::ti`). Volumes are 4-bit attenuations in 2 dB steps, 15 being silence. A channel is either
//! at its volume or at nothing, and the console's output lets no steady level through, which is
//! how a held channel's volume can play speech. The Game Gear can send each channel left, right or
//! both (port $06). From SMS Power's "SN76489" page by Maxim and the notes in MAME's sn76496.cpp.

use serde::{Deserialize, Serialize};

/// Volume of each attenuation step, 2 dB apart, as a fraction of full scale (worked out once).
fn level(att: u8) -> f32 {
    static LEVELS: std::sync::LazyLock<[f32; 16]> =
        std::sync::LazyLock::new(|| std::array::from_fn(|att| if att == 15 { 0.0 } else { 10f32.powf(-0.1 * att as f32) }));
    LEVELS[usize::from(att & 15)]
}

/// What the console's output takes for a steady level, Hz: below anything the chip can play.
const STEADY_BELOW: f32 = 10.0;

#[derive(Clone, Serialize, Deserialize)]
pub struct Psg {
    /// Tone periods (10 bits) for channels 0-2, and the noise control (3 bits) as entry 3.
    pub tone: [u16; 4],
    pub att: [u8; 4],
    counter: [u16; 4],
    out: [bool; 4],
    lfsr: u16,
    latched: u8,
    /// Game Gear stereo: bit n sends channel n to the right, bit n+4 to the left.
    pub stereo: u8,
    /// The part of a step (the CPU clock / 16) not yet run, and how much of the sample now being
    /// made is done.
    frac: f64,
    #[serde(default)]
    carry: f64,
    /// The sample being made: its two sides and the steps in them so far. Saved after the rest of
    /// the state (sms.rs).
    #[serde(skip)]
    pub part: (f32, f32, u32),
    /// The steady level of each side, which is taken off. Saved like `part`.
    #[serde(skip)]
    pub steady: (f32, f32),
    /// Each channel's volume and the whole chip's, percent (settings; not saved).
    #[serde(skip, default = "full")]
    pub chan_vol: [u8; 4],
    #[serde(skip, default = "hundred")]
    pub volume: u8,
    /// Switched off by a Japanese Master System's audio control port (it still runs).
    #[serde(default)]
    pub muted: bool,
    /// An SG-1000's or SC-3000's chip, Texas Instruments' own SN76489AN: its noise register is 15
    /// bits long and feeds back bits 0 and 1, and a tone's period of 0 is 1,024, the lowest note
    /// there is. Goes with the console, so not saved (sms.rs).
    #[serde(skip)]
    ti: bool,
}

fn full() -> [u8; 4] {
    [100; 4]
}

fn hundred() -> u8 {
    100
}

impl Default for Psg {
    fn default() -> Psg {
        Psg { tone: [0; 4], att: [15; 4], counter: [0; 4], out: [true; 4], lfsr: 0x8000, latched: 0, stereo: 0xFF, frac: 0.0, carry: 0.0, part: (0.0, 0.0, 0), steady: (0.0, 0.0), chan_vol: [100; 4], volume: 100, muted: false, ti: false }
    }
}

impl Psg {
    /// Makes this the SG-1000's chip (see `ti`), as at power-on.
    pub fn set_ti(&mut self) {
        self.ti = true;
        self.lfsr = self.noise_start();
    }

    /// Stays the chip `old` is, for a state just loaded.
    pub fn keep_ti(&mut self, old: &Psg) {
        self.ti = old.ti;
    }

    pub fn is_ti(&self) -> bool {
        self.ti
    }

    /// The shift register as a write to the noise channel leaves it: its top bit alone.
    fn noise_start(&self) -> u16 {
        if self.ti { 0x4000 } else { 0x8000 }
    }

    pub fn write(&mut self, v: u8) {
        if v & 0x80 != 0 {
            self.latched = (v >> 4) & 7;
            let ch = usize::from(self.latched >> 1);
            if self.latched & 1 != 0 {
                self.att[ch] = v & 15;
            } else if ch == 3 {
                self.tone[3] = u16::from(v & 7);
                self.lfsr = self.noise_start();
            } else {
                self.tone[ch] = (self.tone[ch] & 0x3F0) | u16::from(v & 15);
            }
            return;
        }
        let ch = usize::from(self.latched >> 1);
        if self.latched & 1 != 0 {
            self.att[ch] = v & 15;
        } else if ch == 3 {
            self.tone[3] = u16::from(v & 7);
            self.lfsr = self.noise_start();
        } else {
            self.tone[ch] = (self.tone[ch] & 0x00F) | u16::from(v & 0x3F) << 4;
        }
    }

    /// One step of the chip's clock (the CPU clock divided by 16).
    fn clock(&mut self) {
        for ch in 0..3 {
            if self.counter[ch] > 0 {
                self.counter[ch] -= 1;
            }
            if self.counter[ch] == 0 {
                self.counter[ch] = if self.ti && self.tone[ch] == 0 { 0x400 } else { self.tone[ch] };
                // On Sega's a period of 0 or 1 holds the output high: games use it to play samples.
                self.out[ch] = if self.tone[ch] <= 1 && !self.ti { true } else { !self.out[ch] };
                if ch == 2 && self.tone[3] & 3 == 3 {
                    self.noise_edge();
                }
            }
        }
        if self.tone[3] & 3 != 3 {
            if self.counter[3] > 0 {
                self.counter[3] -= 1;
            }
            if self.counter[3] == 0 {
                self.counter[3] = 0x10 << (self.tone[3] & 3);
                self.noise_edge();
            }
        }
    }

    /// The noise channel's input flips; on a rising edge the shift register moves.
    fn noise_edge(&mut self) {
        self.out[3] = !self.out[3];
        if !self.out[3] {
            return;
        }
        // The second bit fed back for white noise, and where the result goes in.
        let (tap, top) = if self.ti { (1, 14) } else { (3, 15) };
        let bit = if self.tone[3] & 4 != 0 { (self.lfsr ^ (self.lfsr >> tap)) & 1 } else { self.lfsr & 1 };
        self.lfsr = (self.lfsr >> 1) | bit << top;
    }

    fn channel(&self, ch: usize) -> f32 {
        let high = if ch == 3 { self.lfsr & 1 != 0 } else { self.out[ch] };
        if high { 2.0 * level(self.att[ch]) * f32::from(self.chan_vol[ch]) / 100.0 } else { 0.0 }
    }

    /// Runs `cpu_cycles` of the chip and appends the stereo samples they make at `rate`, for a
    /// CPU clock of `cpu_hz`.
    pub fn run(&mut self, cpu_cycles: u32, cpu_hz: f64, rate: u32, out: &mut Vec<i16>) {
        // How much of a sample one of the chip's steps covers.
        let step = f64::from(rate) * 16.0 / cpu_hz;
        // How much of a new level counts as steady after one sample.
        let settle = std::f32::consts::TAU * STEADY_BELOW / rate as f32;
        self.frac += f64::from(cpu_cycles) / 16.0;
        while self.frac >= 1.0 {
            self.frac -= 1.0;
            self.clock();
            for ch in 0..4 {
                let v = self.channel(ch);
                if self.stereo & (0x10 << ch) != 0 {
                    self.part.0 += v;
                }
                if self.stereo & (1 << ch) != 0 {
                    self.part.1 += v;
                }
            }
            self.part.2 += 1;
            // Each sample covers four or five of the chip's steps, so that over a second they
            // add up to exactly the chip's clock; averaged, so high tones do not alias into noise.
            self.carry += step;
            if self.carry >= 1.0 {
                self.carry -= 1.0;
                let (l, r, n) = std::mem::take(&mut self.part);
                let k = if self.muted { 0.0 } else { 8191.0 / n as f32 * f32::from(self.volume) / 100.0 };
                for (x, steady) in [(l * k, &mut self.steady.0), (r * k, &mut self.steady.1)] {
                    *steady += (x - *steady) * settle;
                    out.push((x - *steady) as i16);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NTSC: f64 = 3_579_545.0;

    /// Rising edges a second on the left side of channel `ch` alone.
    fn crossings(p: &mut Psg) -> usize {
        let mut out = Vec::new();
        p.run(NTSC as u32, NTSC, 48_000, &mut out);
        out.chunks(2).map(|s| s[0]).collect::<Vec<_>>().windows(2).filter(|w| w[0] <= 0 && w[1] > 0).count()
    }

    #[test]
    fn a_tone_plays_at_the_documented_pitch() {
        let mut p = Psg::default();
        // Channel 0, period 254: 3579545 / (32 * 254) = 440 Hz.
        p.write(0x80 | 0x0E);
        p.write(0x0F);
        p.write(0x90);
        let hz = crossings(&mut p);
        assert!((438..=442).contains(&hz), "{hz}");
    }

    #[test]
    fn a_period_of_nothing_is_an_sg_1000s_lowest_note_and_holds_segas_chip() {
        let lowest = |ti: bool, low: u8| {
            let mut p = Psg::default();
            if ti {
                p.set_ti();
            }
            p.write(0x80 | low);
            p.write(0x00);
            p.write(0x90);
            crossings(&mut p)
        };
        // 3579545 / (32 * 1024) = 109 Hz.
        assert!((108..=110).contains(&lowest(true, 0)), "{}", lowest(true, 0));
        assert_eq!((lowest(false, 0), lowest(false, 1)), (0, 0));
    }

    #[test]
    fn a_held_channel_plays_what_is_done_with_its_volume_as_loud_as_a_tone() {
        let mut p = Psg::default();
        p.write(0x81);
        p.write(0x00); // period 1: held
        let mut out = Vec::new();
        // Full volume and none in turn, about 500 times a second, as speech is played.
        for i in 0..400 {
            p.write(0x90 | if i % 2 == 0 { 0 } else { 15 });
            p.run(3580, NTSC, 48_000, &mut out);
        }
        let span = |s: &[i16]| i32::from(*s.iter().max().unwrap()) - i32::from(*s.iter().min().unwrap());
        let speech = span(&out[out.len() - 9600..]);
        let mut p = Psg::default();
        p.write(0x80);
        p.write(0x0E);
        p.write(0x90);
        let mut out = Vec::new();
        p.run(NTSC as u32, NTSC, 48_000, &mut out);
        let tone = span(&out[out.len() - 9600..]);
        assert!((speech - tone).abs() * 20 < tone, "{speech} {tone}");
        assert!((15_000..18_000).contains(&tone), "a channel is a quarter of the whole range: {tone}");
    }

    #[test]
    fn periodic_noise_repeats_every_sixteen_shifts_and_white_noise_does_not() {
        let mut p = Psg::default();
        p.write(0xE0); // periodic, fastest rate
        let mut seen = Vec::new();
        for _ in 0..64 {
            p.noise_edge();
            p.noise_edge();
            seen.push(p.lfsr & 1);
        }
        assert_eq!(seen[..16], seen[16..32]);
        p.write(0xE4); // white
        let mut w = Vec::new();
        for _ in 0..64 {
            p.noise_edge();
            p.noise_edge();
            w.push(p.lfsr & 1);
        }
        assert_ne!(w[..16], w[16..32]);
    }

    /// `n` bits of the noise written as `v` ($E0 to $E7), from its start.
    fn noise(p: &mut Psg, v: u8, n: usize) -> Vec<u16> {
        p.write(v);
        (0..n).map(|_| {
            let bit = p.lfsr & 1;
            while p.out[3] {
                p.noise_edge();
            }
            p.noise_edge();
            bit
        }).collect()
    }

    #[test]
    fn an_sg_1000s_own_chip_has_fifteen_bit_noise_fed_from_its_lowest_two_bits() {
        let mut p = Psg::default();
        p.set_ti();
        let high = |bits: &[u16]| bits.iter().enumerate().filter(|b| *b.1 == 1).map(|b| b.0).collect::<Vec<_>>();
        // One bit goes round: it comes out every 15 shifts, not Sega's 16.
        assert_eq!(high(&noise(&mut p, 0xE0, 45)), [14, 29, 44]);
        // x^15 + x + 1 visits all 32,767 states before it repeats; Sega's 57,337.
        let w = noise(&mut p, 0xE4, 2 * 32_767);
        assert_eq!(w[..32_767], w[32_767..]);
        assert_eq!(high(&w[..32_767]).len(), 16_384);
        // The recurrence itself: each bit out is the exclusive or of those 15 and 14 before it.
        assert!((15..1000).all(|i| w[i] == w[i - 15] ^ w[i - 14]));
        let s = noise(&mut Psg::default(), 0xE4, 1000);
        assert!((16..1000).all(|i| s[i] == s[i - 16] ^ s[i - 13]), "a Master System's is as it was");
    }

    #[test]
    fn attenuation_is_two_decibels_a_step_and_fifteen_is_silent() {
        assert!((level(1) / level(0) - 0.794).abs() < 0.01);
        assert_eq!(level(15), 0.0);
        let mut p = Psg::default();
        let mut out = Vec::new();
        p.run(10_000, NTSC, 48_000, &mut out);
        assert!(out.iter().all(|s| *s == 0), "everything starts silent");
    }
}
