//! Bosconian's voice: the 52xx, an MB88 with a program of its own that plays four-bit speech out of up to
//! 12 KB of sample ROM, and the filters between it and the speaker.
//!
//! The chip drives the ROM's address itself (R2 and R3 the low byte, O the high one, whose top four lines
//! are the ROMs' enables, active low), reads a byte as two nibbles (R0 the low one, R1 the high one) and puts the
//! level out on P. The command, four bits, comes through an 06xx. A 555 beside it pulses its TC pin about 5,800
//! times a second, for the samples that want that rate.
//!
//! Like the other helper chips', its program is a chip of its own (52xx.bin) which most copies of the game
//! lack. Without it `Talker` plays the phrases. Where each one lies in Bosconian's ROMs, and the pace of 4,000
//! samples a second, are as emulators had them before the chip's program was read. They haven't been checked
//! here against the game's own ROMs.
//!
//! Time is in main Z80 cycles (3.072 MHz), as in `namco_io`.

use serde::{Deserialize, Serialize};

use crate::mb88::{Mb88, Pins};
use crate::namco_54xx::RATE;
use crate::namco_io::Noise;

const CYCLES_PER_MB88: u64 = 12;
/// The 555's period in nanoseconds: 33 and 10 kohm, 4.7 nF.
const PULSE_NS: u64 = 172_626;
/// The 52xx's output among the board's `Noise` outputs, after the 54xx's three.
pub const OUTPUT: usize = 3;
/// Main Z80 cycles to one of the stand-in's samples.
const CYCLES_PER_SAMPLE: u64 = 3_072_000 / 4_000;

fn pulse_at(n: u64) -> u64 {
    (n + 1) * PULSE_NS * 3072 / 1_000_000
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
enum Brain {
    Program {
        cpu: Box<Mb88>,
        next: u64,
        /// The sample ROMs' address lines.
        address: u16,
        /// The 555's pulses so far.
        pulses: u64,
    },
    Talker(Talker),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Speech {
    brain: Brain,
    command: u8,
    level: u8,
    #[serde(skip)]
    program: Vec<u8>,
    #[serde(skip)]
    samples: Vec<u8>,
}

struct Wired<'a> {
    samples: &'a [u8],
    command: u8,
    address: &'a mut u16,
    level: &'a mut u8,
    at: u64,
    out: &'a mut Vec<Noise>,
}

impl Wired<'_> {
    fn sample(&self) -> u8 {
        let a = *self.address;
        // The lowest enable that is down picks the ROM.
        let rom = (0..4).find(|n| a >> (12 + n) & 1 == 0);
        rom.and_then(|n| self.samples.get(n << 12 | usize::from(a & 0xFFF))).copied().unwrap_or(0xFF)
    }
}

impl Pins for Wired<'_> {
    fn read_k(&mut self) -> u8 {
        self.command & 0x0F
    }

    fn write_o(&mut self, value: u8, _mask: u8) {
        *self.address = (*self.address & 0xFF) | u16::from(value) << 8;
    }

    fn write_p(&mut self, value: u8) {
        set_level(self.level, self.at, value & 0x0F, self.out);
    }

    fn read_r(&mut self, port: usize) -> u8 {
        match port {
            0 => self.sample() & 0x0F,
            1 => self.sample() >> 4,
            _ => 0,
        }
    }

    fn write_r(&mut self, port: usize, value: u8) {
        let v = u16::from(value & 0x0F);
        match port {
            2 => *self.address = (*self.address & 0xFFF0) | v,
            3 => *self.address = (*self.address & 0xFF0F) | v << 4,
            _ => {}
        }
    }
}

fn set_level(level: &mut u8, at: u64, value: u8, out: &mut Vec<Noise>) {
    if *level != value {
        *level = value;
        out.push(Noise { at, output: OUTPUT, level: value });
    }
}

impl Speech {
    /// `program`: 52xx.bin, if the game's files have it; `samples`: the sample ROMs.
    pub fn new(program: Option<Vec<u8>>, samples: Vec<u8>) -> Speech {
        let brain = match program {
            Some(_) => Brain::Program { cpu: Box::new(Mb88::new(10, 6)), next: 0, address: 0, pulses: 0 },
            None => Brain::Talker(Talker::default()),
        };
        Speech { brain, command: 0, level: 0, program: program.unwrap_or_default(), samples }
    }

    /// The ROMs aren't in a save state: they come from the board it's loaded into.
    pub fn take_roms(&mut self, from: &Speech) -> Result<(), String> {
        if matches!(self.brain, Brain::Program { .. }) != matches!(from.brain, Brain::Program { .. }) {
            return Err("that state was saved with other helper chips".into());
        }
        self.program.clone_from(&from.program);
        self.samples.clone_from(&from.samples);
        Ok(())
    }

    pub fn reset(&mut self) {
        match &mut self.brain {
            Brain::Program { cpu, .. } => cpu.reset(),
            Brain::Talker(t) => *t = Talker::default(),
        }
    }

    /// The chip's interrupt pin.
    pub fn select(&mut self, on: bool) {
        if let Brain::Program { cpu, .. } = &mut self.brain {
            cpu.set_irq(on);
        }
    }

    pub fn write(&mut self, at: u64, val: u8, held: bool) {
        self.command = val;
        if let (Brain::Talker(t), false) = (&mut self.brain, held) {
            t.say(at, val & 0x0F, &self.samples);
        }
    }

    pub fn run_until(&mut self, t: u64, held: bool, out: &mut Vec<Noise>) {
        match &mut self.brain {
            Brain::Program { cpu, next, address, pulses } => {
                if held {
                    *next = (*next).max(t.next_multiple_of(CYCLES_PER_MB88));
                }
                while *next < t {
                    while pulse_at(*pulses) <= *next {
                        cpu.set_tc(true);
                        cpu.set_tc(false);
                        *pulses += 1;
                    }
                    let mut pins = Wired {
                        samples: &self.samples,
                        command: self.command,
                        address: &mut *address,
                        level: &mut self.level,
                        at: *next,
                        out: &mut *out,
                    };
                    *next += u64::from(cpu.step(&self.program, &mut pins)) * CYCLES_PER_MB88;
                }
            }
            Brain::Talker(talker) => {
                while talker.at < talker.end && talker.next < t && !held {
                    let byte = self.samples[talker.at / 2];
                    let value = if talker.at & 1 == 0 { byte & 0x0F } else { byte >> 4 };
                    set_level(&mut self.level, talker.next, value, out);
                    talker.at += 1;
                    talker.next += CYCLES_PER_SAMPLE;
                }
            }
        }
    }
}

/// The 52xx's stand-in: where it is in the phrase it's saying, in nibbles of the sample ROMs.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Talker {
    at: usize,
    end: usize,
    next: u64,
}

/// Where Bosconian's five phrases start, and where the last one ends.
const PHRASES: [usize; 6] = [0x0020, 0x08F7, 0x11FD, 0x19DA, 0x21B8, 0x2957];

impl Talker {
    /// Command `n` starts phrase `n`, over whatever it was saying. 0 is no command.
    fn say(&mut self, at: u64, n: u8, samples: &[u8]) {
        let n = usize::from(n);
        if n == 0 || n >= PHRASES.len() {
            return;
        }
        let [from, to] = [PHRASES[n - 1], PHRASES[n]].map(|a| a.min(samples.len()) * 2);
        *self = Talker { at: from, end: to, next: at };
    }
}

// ---- The filters ----------------------------------------------------------------------------

/// The ladder on the chip's P port, bit 0 first, and the chip's high level.
const LADDER: [f64; 4] = [100e3, 47e3, 22e3, 10e3];
const HIGH_VOLTS: f64 = 4.0;
/// What's left of the voice after its op-amps.
const SHARE: f64 = 0.25;

/// A second-order filter's recurrence.
#[derive(Clone, Copy, Debug)]
struct Shape {
    b0: f64,
    b1: f64,
    a1: f64,
    a2: f64,
}

/// The filter of corner `hz` and damping `d`, turned digital with its corner kept in place.
fn shape(hz: f64, d: f64, high: bool) -> Shape {
    let rate = f64::from(RATE);
    let w = 2.0 * rate * (std::f64::consts::PI * hz / rate).tan();
    let k = 2.0 * rate;
    let den = k * k + d * w * k + w * w;
    let (b0, b1) = if high { (k * k / den, -2.0) } else { (w * w / den, 2.0) };
    Shape { b0, b1: b1 * b0, a1: 2.0 * (w * w - k * k) / den, a2: (k * k - d * w * k + w * w) / den }
}

/// The voice's two filters, worked out once: what's under 80 Hz goes, then what's over 2.4 kHz.
#[derive(Clone, Copy, Debug)]
pub struct Shapes([Shape; 2]);

impl Default for Shapes {
    fn default() -> Self {
        Shapes([shape(80.0, 1.0 / 0.3, true), shape(2400.0, 1.0 / 0.9, false)])
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Voice {
    pub level: u8,
    /// Each filter's last two inputs and outputs.
    x: [[f64; 2]; 2],
    y: [[f64; 2]; 2],
}

impl Voice {
    /// One 48 kHz sample, in volts at the board's last mixer.
    pub fn sample(&mut self, shapes: &Shapes) -> f64 {
        let all: f64 = LADDER.iter().map(|r| 1.0 / r).sum();
        let on: f64 = LADDER.iter().enumerate().filter(|(b, _)| self.level >> b & 1 != 0).map(|(_, r)| 1.0 / r).sum();
        let mut v = HIGH_VOLTS * on / all;
        for (n, s) in shapes.0.iter().enumerate() {
            let (x, y) = (&mut self.x[n], &mut self.y[n]);
            let out = s.b0 * v + s.b1 * x[0] + s.b0 * x[1] - s.a1 * y[0] - s.a2 * y[1];
            *x = [v, x[0]];
            *y = [out, y[0]];
            v = out;
        }
        v * SHARE
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stand_in_says_the_phrase_it_is_told_to_and_stops() {
        // Each phrase's bytes say which phrase it is.
        let mut samples = vec![0; 0x3000];
        for (n, p) in PHRASES.windows(2).enumerate() {
            samples[p[0]..p[1]].fill(0x80 | (n as u8 + 1));
        }
        for n in 1..=5u8 {
            let mut s = Speech::new(None, samples.clone());
            let mut out = Vec::new();
            s.write(1000, n, false);
            s.run_until(3_072_000 * 3, false, &mut out);
            assert!(out.iter().all(|o| o.output == OUTPUT));
            // The low nibble comes first.
            assert_eq!((out[0].at, out[0].level, out[1].level), (1000, n, 8), "phrase {n}");
            let long = (PHRASES[usize::from(n)] - PHRASES[usize::from(n) - 1]) * 2;
            assert_eq!(out.len(), long, "phrase {n}");
            assert!(out.last().unwrap().at < 3_072_000 * 2, "about a second");
        }
        let mut s = Speech::new(None, samples);
        let mut out = Vec::new();
        s.write(0, 0, false);
        s.write(0, 9, false);
        s.run_until(3_072_000, false, &mut out);
        assert!(out.is_empty(), "no such phrase");
    }

    #[test]
    fn the_voice_keeps_to_its_band() {
        let loud = |hz: f64| {
            let (mut v, shapes) = (Voice::default(), Shapes::default());
            let mut sum = 0.0;
            for i in 0..48_000 {
                v.level = if (f64::from(i) * hz / 48_000.0).fract() < 0.5 { 15 } else { 0 };
                let s = v.sample(&shapes);
                if i >= 24_000 {
                    sum += s * s;
                }
            }
            (sum / 24_000.0).sqrt()
        };
        assert!(loud(700.0) > 2.0 * loud(8_000.0) && loud(700.0) > 2.0 * loud(20.0));
    }
}
