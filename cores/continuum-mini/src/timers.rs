//! The clocks: the seconds counter, the 256 Hz timer and its interrupts (32, 8, 2 and 1 Hz), and
//! the three programmable timers. Each programmable timer has a lower and an upper eight-bit
//! half, each with its own prescaler on one of two oscillators (the 4 MHz system clock divided by
//! 2 to 4096, or the 32768 Hz clock divided by 1 to 128), counting down from a preset and
//! reloading when they pass zero; set to sixteen bits, the halves chain into one counter. Timer 3
//! also has a pivot it compares against, which drives the sound.
//!
//! Counted as PokeMini counts them (the emulator cMini replaces): every counter in 8.24 fixed
//! point, moved on by the cycles of each step of the machine, so a counter's top byte is what a
//! program reads. Their registers: $2008-$200B, $2018-$201D, $2030-$2041, $2048-$204F.
//!
//! That way a counter passes zero a count early (a preset of 299 gives 299 counts, not the
//! console's 300), and starts again only at the end of the step it did so in, which is longer
//! while the picture chip works: notes come out a little off and uneven. With `exact` each period
//! is the preset plus one, wherever the steps fall (pokemon-mini.net's formula; asterick's Minimon
//! and the MiSTer core count so too).

use crate::irq::Irq;
use serde::{Deserialize, Serialize};

/// The steps per cycle of each prescaler setting on the system clock (index = the scale
/// register's four bits; the lower eight are off).
const OSC1: [u32; 16] = [
    0,
    0,
    0,
    0,
    0,
    0,
    0,
    0,
    16_777_216 / 2,
    16_777_216 / 8,
    16_777_216 / 32,
    16_777_216 / 64,
    16_777_216 / 128,
    16_777_216 / 256,
    16_777_216 / 1024,
    16_777_216 / 4096,
];
/// The same on the 32768 Hz clock, as steps of the system clock's cycles.
const OSC2: [u32; 16] = [
    0,
    0,
    0,
    0,
    0,
    0,
    0,
    0,
    16_777_216 / 122,
    16_777_216 / 244,
    16_777_216 / 488,
    16_777_216 / 977,
    16_777_216 / 1953,
    16_777_216 / 3906,
    16_777_216 / 7812,
    16_777_216 / 15625,
];
/// The same to the nearest step rather than from whole cycles: 32768 steps in 4,000,000 cycles.
const OSC2_EXACT: [u32; 16] = [0, 0, 0, 0, 0, 0, 0, 0, 137_439, 68_719, 34_360, 17_180, 8_590, 4_295, 2_147, 1_074];
/// The 256 Hz timer's step per cycle.
const HZ256: u32 = 16_777_216 / 15_625;
const HZ256_EXACT: u32 = 1_074;
/// One count of a top byte.
const ONE: u32 = 0x0100_0000;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Timers {
    /// The seconds counter, 24 bits as read.
    pub seconds: u32,
    /// Cycles toward the next second.
    second_cycles: i32,
    /// Per half, in order timer 1 lower and upper, timer 2, timer 3: the step per cycle, the
    /// count and the preset.
    step: [u32; 6],
    pub count: [u32; 6],
    pub preset: [u32; 6],
    hz256: u32,
    /// Timer 3's count as the pivot compares it (its two top bytes).
    t3_count: u16,
    pub t3_pivot: u16,
    /// The two oscillators running ($2019 bits 4 and 5).
    osc2: bool,
    osc1: bool,
    sixteen: [bool; 3],
    low_on: [bool; 3],
    high_on: [bool; 3],
    /// The console's own periods rather than PokeMini's.
    #[serde(skip)]
    exact: bool,
    /// Timer 3 over the last step, for the sound.
    #[serde(skip)]
    pub wave: Wave,
}

/// Timer 3's count over one step of the machine, in 8.24 fixed point (its low 16 bits' worth of
/// counts above the fraction).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Wave {
    /// Where it stood, how fast it falls, and what it goes up by as it passes zero.
    from: i64,
    per_cycle: i64,
    period: i64,
    /// The pulse is there below this.
    pivot: i64,
}

impl Wave {
    /// The part of the next `cycles` the pulse is there for, in 65536ths of a cycle; the wave
    /// moves on by them.
    pub fn pulse(&mut self, cycles: u32) -> u64 {
        if self.per_cycle == 0 {
            return if self.from < self.pivot { u64::from(cycles) << 16 } else { 0 };
        }
        let (mut left, mut there) = (self.per_cycle * i64::from(cycles), 0);
        while left > 0 {
            if self.from <= 0 {
                self.from += self.period;
            }
            let to = if self.from > self.pivot { self.pivot } else { 0 };
            let step = left.min(self.from - to);
            if self.from <= self.pivot {
                there += step;
            }
            self.from -= step;
            left -= step;
        }
        ((there as u64) << 16) / self.per_cycle as u64
    }
}

/// Moves a counter down by `by`, from its preset's top again (the preset plus one counts) each
/// time it passes zero; whether it did.
fn fall(count: &mut i64, by: i64, preset: i64) -> bool {
    *count -= by;
    let passed = *count < 0;
    if passed {
        *count = count.rem_euclid((preset + 1) << 24);
    }
    passed
}

/// Each timer's registers: scale, oscillator select, control low, control high.
const SCALE: [usize; 3] = [0x18, 0x1A, 0x1C];
const OSC: [usize; 3] = [0x19, 0x1B, 0x1D];
const CTRL: [usize; 3] = [0x30, 0x38, 0x48];

impl Timers {
    /// The reset line: everything cleared on power-on; the presets go to their highest either way.
    pub fn reset(&mut self, power_on: bool) {
        if power_on {
            *self = Self::default();
        }
        self.preset = [0xFFFF_FFFF; 6];
    }

    /// The console's own periods, or PokeMini's.
    pub fn set_exact(&mut self, io: &[u8], exact: bool) {
        self.exact = exact;
        for t in 0..3 {
            self.rescale(io, t);
        }
    }

    /// What a half starts from as its preset is loaded.
    fn loaded(&self, half: usize) -> u32 {
        // The whole of its first count is still to go.
        self.preset[half] | if self.exact { ONE - 1 } else { 0 }
    }

    /// One of a timer's halves, or both together, moved on; whether it passed zero.
    fn fall_half(&mut self, half: usize, cycles: u32) -> bool {
        let mut count = i64::from(self.count[half]);
        let passed = fall(&mut count, i64::from(self.step[half]) * i64::from(cycles), i64::from(self.preset[half] >> 24));
        self.count[half] = count as u32;
        passed
    }

    fn whole(&self, low: usize) -> i64 {
        i64::from(self.count[low + 1] >> 24) << 32 | i64::from(self.count[low])
    }

    fn whole_preset(&self, low: usize) -> i64 {
        i64::from(self.preset[low + 1] >> 24) << 8 | i64::from(self.preset[low] >> 24)
    }

    fn fall_whole(&mut self, low: usize, cycles: u32) -> bool {
        let mut count = self.whole(low);
        let passed = fall(&mut count, i64::from(self.step[low]) * i64::from(cycles), self.whole_preset(low));
        self.count[low] = count as u32;
        self.count[low + 1] = ((count >> 32) as u32) << 24;
        passed
    }

    fn run_exactly(&mut self, io: &mut [u8], irq: &mut Irq, cycles: u32) {
        // Per timer: its lower half's interrupt (timer 3's has none), its upper half's and the
        // whole's.
        for (t, low_irq, high_irq) in [(0, Some(0x08), 0x07), (1, Some(0x06), 0x05), (2, None, 0x09)] {
            let (low, high) = (2 * t, 2 * t + 1);
            let before = self.whole(low);
            let mut passed = false;
            if self.sixteen[t] {
                passed = self.low_on[t] && self.fall_whole(low, cycles);
            } else {
                if self.low_on[t] && self.fall_half(low, cycles) {
                    if let Some(n) = low_irq {
                        irq.raise(io, n);
                    }
                }
                if self.high_on[t] {
                    passed = self.fall_half(high, cycles);
                }
            }
            if passed {
                irq.raise(io, high_irq);
            }
            if t == 2 {
                // Down to the pivot, this time round or the next.
                let limit = (i64::from(self.t3_pivot) + 1) << 24;
                let now = self.whole(low);
                if before >= limit && (passed || now < limit) || passed && self.whole_preset(low) << 24 >= limit && now < limit {
                    irq.raise(io, 0x0A);
                }
                self.t3_count = (now >> 24) as u16;
                self.wave = Wave {
                    from: if self.sixteen[2] { before } else { now },
                    per_cycle: if self.sixteen[2] && self.low_on[2] { i64::from(self.step[low]) } else { 0 },
                    period: (self.whole_preset(low) + 1) << 24,
                    pivot: i64::from(self.t3_pivot) << 24,
                };
            }
        }
    }

    /// Moves every running clock on by `cycles`, raising the interrupts they reach.
    pub fn sync(&mut self, io: &mut [u8], irq: &mut Irq, cycles: u32) {
        if io[0x40] != 0 {
            let before = self.hz256;
            let step = if self.exact { HZ256_EXACT } else { HZ256 };
            self.hz256 = before.wrapping_add(step.wrapping_mul(cycles));
            let flipped = before ^ self.hz256;
            if flipped & 0x0800_0000 != 0 {
                irq.raise(io, 0x0B);
            }
            if flipped & 0x2000_0000 != 0 {
                irq.raise(io, 0x0C);
            }
            if flipped & 0x8000_0000 != 0 {
                irq.raise(io, 0x0D);
            }
            if before > self.hz256 {
                irq.raise(io, 0x0E);
            }
        }
        if io[0x08] != 0 {
            self.second_cycles += cycles as i32;
            if self.second_cycles >= 4_000_000 {
                self.seconds = self.seconds.wrapping_add(1);
                self.second_cycles -= 4_000_000;
            }
        }
        if self.exact {
            self.run_exactly(io, irq, cycles);
            return;
        }
        self.run_pair(io, irq, 0, cycles, 0x08, 0x07);
        self.run_pair(io, irq, 1, cycles, 0x06, 0x05);
        self.run_timer3(io, irq, cycles);
    }

    /// Counts a half down; true when it passed zero.
    fn down(&mut self, half: usize, by: u32) -> bool {
        let before = self.count[half];
        self.count[half] = before.wrapping_sub(by);
        before < self.count[half]
    }

    fn run_pair(&mut self, io: &mut [u8], irq: &mut Irq, t: usize, cycles: u32, low_irq: u8, high_irq: u8) {
        let (a, b) = (2 * t, 2 * t + 1);
        if self.sixteen[t] {
            if self.low_on[t] && self.down(a, self.step[a].wrapping_mul(cycles)) && self.down(b, ONE) {
                self.count[a] = self.preset[a];
                self.count[b] = self.preset[b];
                irq.raise(io, high_irq);
            }
        } else {
            if self.low_on[t] && self.down(a, self.step[a].wrapping_mul(cycles)) {
                self.count[a] = self.preset[a];
                irq.raise(io, low_irq);
            }
            if self.high_on[t] && self.down(b, self.step[b].wrapping_mul(cycles)) {
                self.count[b] = self.preset[b];
                irq.raise(io, high_irq);
            }
        }
    }

    /// Timer 3: as the others, with no interrupt of its lower half, and the pivot interrupt when
    /// the count comes down through the pivot.
    fn run_timer3(&mut self, io: &mut [u8], irq: &mut Irq, cycles: u32) {
        let pivot_passed = |before: u16, now: u16, pivot: u16| before > pivot && now <= pivot;
        if self.sixteen[2] {
            if self.low_on[2] {
                if self.down(4, self.step[4].wrapping_mul(cycles)) {
                    if self.down(5, ONE) {
                        self.count[4] = self.preset[4];
                        self.count[5] = self.preset[5];
                        irq.raise(io, 0x09);
                    }
                    self.t3_count = (self.t3_count & 0x00FF) | (((self.count[5] >> 24) as u16) << 8);
                }
                let before = self.t3_count;
                self.t3_count = (self.t3_count & 0xFF00) | (self.count[4] >> 24) as u16;
                if pivot_passed(before, self.t3_count, self.t3_pivot) {
                    irq.raise(io, 0x0A);
                }
            }
        } else {
            if self.low_on[2] {
                if self.down(4, self.step[4].wrapping_mul(cycles)) {
                    self.count[4] = self.preset[4];
                }
                self.t3_count = (self.t3_count & 0xFF00) | (self.count[4] >> 24) as u16;
            }
            if self.high_on[2] {
                if self.down(5, self.step[5].wrapping_mul(cycles)) {
                    self.count[5] = self.preset[5];
                    irq.raise(io, 0x09);
                }
                let before = self.t3_count;
                self.t3_count = (self.t3_count & 0x00FF) | (((self.count[5] >> 24) as u16) << 8);
                if pivot_passed(before, self.t3_count, self.t3_pivot) {
                    irq.raise(io, 0x0A);
                }
            }
        }
    }

    /// A timer's prescalers, from its scale and oscillator registers and the oscillators on.
    fn rescale(&mut self, io: &[u8], t: usize) {
        let (scale, osc) = (io[SCALE[t]], io[OSC[t]]);
        let exact = self.exact;
        let pick = |second: bool, k: u8, osc2: bool, osc1: bool| {
            if second {
                if osc2 {
                    (if exact { OSC2_EXACT } else { OSC2 })[k as usize]
                } else {
                    0
                }
            } else if osc1 {
                OSC1[k as usize]
            } else {
                0
            }
        };
        self.step[2 * t] = pick(osc & 1 != 0, scale & 0x0F, self.osc2, self.osc1);
        self.step[2 * t + 1] = pick(osc & 2 != 0, scale >> 4, self.osc2, self.osc1);
    }

    pub fn read(&self, io: &[u8], reg: usize) -> u8 {
        let top = |v: u32| (v >> 24) as u8;
        match reg {
            0x08 => io[0x08] & 0x01,
            0x09 => self.seconds as u8,
            0x0A => (self.seconds >> 8) as u8,
            0x0B => (self.seconds >> 16) as u8,
            0x18 | 0x1A | 0x1C => io[reg],
            0x19 => io[reg] & 0x33,
            0x1B | 0x1D => io[reg] & 0x03,
            0x30 | 0x38 | 0x48 => {
                if io[reg] & 0x80 != 0 {
                    io[reg] & 0x85
                } else {
                    io[reg] & 0x0D
                }
            }
            0x31 | 0x39 | 0x49 => {
                if io[reg - 1] & 0x80 != 0 {
                    io[reg] & 0x08
                } else {
                    io[reg] & 0x0D
                }
            }
            0x32 => top(self.preset[0]),
            0x33 => top(self.preset[1]),
            0x3A => top(self.preset[2]),
            0x3B => top(self.preset[3]),
            0x4A => top(self.preset[4]),
            0x4B => top(self.preset[5]),
            0x34 | 0x35 | 0x3C | 0x3D => io[reg],
            0x4C => self.t3_pivot as u8,
            0x4D => (self.t3_pivot >> 8) as u8,
            0x36 => top(self.count[0]),
            0x37 => top(self.count[1]),
            0x3E => top(self.count[2]),
            0x3F => top(self.count[3]),
            0x4E => top(self.count[4]),
            0x4F => top(self.count[5]),
            0x40 => io[0x40],
            0x41 => top(self.hz256),
            // $201E and $201F answer with their own address byte.
            _ => reg as u8,
        }
    }

    pub fn write(&mut self, io: &mut [u8], reg: usize, value: u8) {
        match reg {
            0x08 => {
                if value & 0x02 != 0 {
                    self.seconds = 0;
                }
                io[0x08] = value & 0x01;
            }
            0x18 | 0x1A | 0x1C => {
                io[reg] = value;
                self.rescale(io, (reg - 0x18) / 2);
            }
            0x19 => {
                io[reg] = value & 0x33;
                self.osc2 = value & 0x10 != 0;
                self.osc1 = value & 0x20 != 0;
                for t in 0..3 {
                    self.rescale(io, t);
                }
            }
            0x1B | 0x1D => {
                io[reg] = value & 0x03;
                self.rescale(io, (reg - 0x18) / 2);
            }
            0x30 | 0x38 | 0x48 => {
                let t = CTRL.iter().position(|&r| r == reg).expect("a control register");
                io[reg] = value & 0x8D;
                self.low_on[t] = value & 0x04 != 0;
                self.sixteen[t] = io[reg] & 0x80 != 0;
                if value & 0x02 != 0 {
                    self.count[2 * t] = self.loaded(2 * t);
                    if self.sixteen[t] {
                        self.count[2 * t + 1] = self.loaded(2 * t + 1);
                    }
                }
            }
            0x31 | 0x39 | 0x49 => {
                let t = CTRL.iter().position(|&r| r == reg - 1).expect("a control register");
                io[reg] = value & 0x0D;
                self.high_on[t] = value & 0x04 != 0;
                if io[reg - 1] & 0x80 == 0 && value & 0x02 != 0 {
                    self.count[2 * t + 1] = self.loaded(2 * t + 1);
                }
            }
            0x32 => self.preset[0] = u32::from(value) << 24,
            0x33 => self.preset[1] = u32::from(value) << 24,
            0x3A => self.preset[2] = u32::from(value) << 24,
            0x3B => self.preset[3] = u32::from(value) << 24,
            0x4A => self.preset[4] = u32::from(value) << 24,
            0x4B => self.preset[5] = u32::from(value) << 24,
            0x34 | 0x35 | 0x3C | 0x3D => io[reg] = value,
            0x4C => self.t3_pivot = (self.t3_pivot & 0xFF00) | u16::from(value),
            0x4D => self.t3_pivot = (self.t3_pivot & 0x00FF) | u16::from(value) << 8,
            0x40 => {
                io[0x40] = value & 0x01;
                if value & 0x02 != 0 {
                    self.hz256 = 0;
                }
            }
            // The counts, the seconds and $201E/$201F take no writes.
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_half_counts_down_from_its_preset_and_interrupts_when_it_passes_zero() {
        let mut io = [0u8; 256];
        let mut irq = Irq::default();
        let mut t = Timers::default();
        t.reset(true);
        // Timer 1 lower half: system clock / 2, preset 3, enabled and reloaded.
        t.write(&mut io, 0x19, 0x20);
        t.write(&mut io, 0x18, 0x08);
        t.write(&mut io, 0x32, 3);
        t.write(&mut io, 0x30, 0x06);
        assert_eq!(t.read(&io, 0x36), 3);
        io[0x20] = 0x0C;
        io[0x23] = 0x04;
        // Two cycles a count: 6 cycles reach 0, 8 pass it.
        t.sync(&mut io, &mut irq, 6);
        assert_eq!((t.read(&io, 0x36), irq.accepted), (0, None));
        t.sync(&mut io, &mut irq, 2);
        assert_eq!(t.read(&io, 0x36), 3, "reloaded");
        assert_eq!(irq.accepted, Some(0x10));
    }

    /// When each interrupt comes, run cycle by cycle: the cycle, and the active bits of
    /// $2027-$202A it set.
    fn interrupts(t: &mut Timers, io: &mut [u8], cycles: u32, step: u32) -> Vec<(u32, [u8; 4])> {
        let (mut irq, mut all) = (Irq::default(), Vec::new());
        for now in (step..=cycles).step_by(step as usize) {
            t.sync(io, &mut irq, step);
            if io[0x27..0x2B] != [0; 4] {
                all.push((now, io[0x27..0x2B].try_into().unwrap()));
                io[0x27..0x2B].fill(0);
            }
        }
        all
    }

    /// With the console's periods, timer 3 comes to its pivot after preset less pivot counts and
    /// to its end after preset plus one, the first time too, over and over.
    #[test]
    fn exactly_the_first_period_is_whole_and_the_pivot_comes_where_it_is_set() {
        let mut io = [0u8; 256];
        let mut t = Timers::default();
        t.reset(true);
        t.set_exact(&io, true);
        // Two cycles a count, preset 99, pivot 30, as one 16-bit timer.
        for (reg, v) in [(0x19, 0x20), (0x1C, 0x08), (0x4A, 99), (0x4B, 0), (0x4C, 30), (0x4D, 0), (0x48, 0x86)] {
            t.write(&mut io, reg, v);
        }
        let all: Vec<(u32, [u8; 4])> = interrupts(&mut t, &mut io, 600, 1);
        let at: Vec<u32> = all.iter().map(|a| a.0).collect();
        assert_eq!(at, [138, 200, 338, 400, 538, 600], "{all:?}");
        assert!(all[0].1 != all[1].1 && all[0].1 == all[2].1 && all[1].1 == all[3].1);
    }

    /// The 32768 Hz crystal's counts and the 256 Hz timer, over ten seconds.
    #[test]
    fn exactly_the_second_oscillator_keeps_its_time() {
        let mut io = [0u8; 256];
        let mut t = Timers::default();
        t.reset(true);
        t.set_exact(&io, true);
        // Timer 1's lower half on the 32768 Hz oscillator as it is, preset 255: 128 a second.
        for (reg, v) in [(0x19, 0x11), (0x18, 0x08), (0x32, 255), (0x30, 0x06)] {
            t.write(&mut io, reg, v);
        }
        let n = interrupts(&mut t, &mut io, 40_000_000, 8).len();
        assert_eq!(n, 1280, "in ten seconds");
        let mut io = [0u8; 256];
        let mut t = Timers::default();
        t.reset(true);
        t.set_exact(&io, true);
        t.write(&mut io, 0x40, 0x03);
        let n = interrupts(&mut t, &mut io, 40_000_000, 8).iter().filter(|a| a.1[1] & 0x20 != 0).count();
        assert_eq!(n, 320, "32 a second for ten seconds");
    }
}
