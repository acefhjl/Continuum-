//! The Super NES's sound chip (the S-DSP): eight voices playing compressed samples out of the
//! sound unit's 64 KiB, each with its envelope, then noise, pitch modulation and echo. One call
//! makes one stereo sample, 32,000 of them a second. Written from the published descriptions of
//! the chip; the steps it takes inside a sample are not told apart.

use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

/// Samples between two steps of an envelope or the noise, by its rate; 0 is never.
const RATES: [u16; 32] = [
    0, 2048, 1536, 1280, 1024, 768, 640, 512, 384, 320, 256, 192, 160, 128, 96, 80, 64, 48, 40, 32, 24, 20, 16, 12, 10, 8,
    6, 5, 4, 3, 2, 1,
];
/// Where each rate's steps fall in the common counter: the rates come in threes.
const OFFSETS: [u16; 3] = [536, 0, 1040];
const COUNTER: u16 = 2048 * 5 * 3;

pub const MVOLL: u8 = 0x0C;
pub const MVOLR: u8 = 0x1C;
pub const EVOLL: u8 = 0x2C;
pub const EVOLR: u8 = 0x3C;
pub const KON: u8 = 0x4C;
pub const KOF: u8 = 0x5C;
pub const FLG: u8 = 0x6C;
pub const ENDX: u8 = 0x7C;
pub const EFB: u8 = 0x0D;
pub const PMON: u8 = 0x2D;
pub const NON: u8 = 0x3D;
pub const EON: u8 = 0x4D;
pub const DIR: u8 = 0x5D;
pub const ESA: u8 = 0x6D;
pub const EDL: u8 = 0x7D;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
enum Stage {
    Attack,
    Decay,
    Sustain,
    #[default]
    Release,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Voice {
    /// The block being played, its header, and the sample of it that comes next.
    block: u16,
    header: u8,
    at: u8,
    decoded: [i16; 16],
    /// The four samples the output is worked out from, oldest first, and how far between the
    /// middle two it is, in 4096ths.
    near: [i16; 4],
    part: u16,
    /// The last two samples decoded.
    before: [i16; 2],
    /// Samples until a voice that was keyed on starts.
    wait: u8,
    env: i16,
    /// The envelope before it was cut to its range, which the bent line goes by.
    raw_env: i16,
    stage: Stage,
    out: i16,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Dsp {
    regs: Vec<u8>,
    voices: [Voice; 8],
    /// Voices keyed on since the last look, which is every other sample.
    keyed: u8,
    odd: bool,
    counter: u16,
    noise: u16,
    echo_at: u16,
    echo_len: u16,
    /// The echo's last eight samples a side, for its filter.
    past: [[i16; 8]; 2],
}

impl Default for Dsp {
    fn default() -> Self {
        let mut regs = vec![0; 128];
        regs[usize::from(FLG)] = 0xE0;
        Dsp {
            regs, voices: Default::default(), keyed: 0, odd: false, counter: 0, noise: 0x4000,
            echo_at: 0, echo_len: 4, past: [[0; 8]; 2],
        }
    }
}

fn clamp(v: i32) -> i32 {
    v.clamp(-0x8000, 0x7FFF)
}

/// The chip's interpolation curve: a sine over its argument under a window, scaled so the four
/// weights used together come to 2048.
fn curve() -> &'static [i32; 512] {
    static CURVE: OnceLock<[i32; 512]> = OnceLock::new();
    CURVE.get_or_init(|| {
        use std::f64::consts::PI;
        let mut raw = [0f64; 512];
        for n in 0..512 {
            let k = n as f64 + 0.5;
            let window = 1.0 + ((PI * k * 2.0 / 1023.0).cos() - 1.0) * 0.5 + ((PI * k * 4.0 / 1023.0).cos() - 1.0) * 0.08;
            raw[511 - n] = (PI * k * 1.28 / 1024.0).sin() * window / k;
        }
        let mut out = [0; 512];
        for p in 0..128 {
            let four = [p, 255 - p, 256 + p, 511 - p];
            let sum: f64 = four.iter().map(|i| raw[*i]).sum();
            for i in four {
                out[i] = (raw[i] * 2048.0 / sum + 0.5) as i32;
            }
        }
        out
    })
}

impl Voice {
    /// The next block of nine bytes: sixteen samples.
    fn decode(&mut self, ram: &[u8]) {
        let byte = |n: u16| ram[usize::from(self.block.wrapping_add(n))];
        self.header = byte(0);
        let (shift, filter) = (self.header >> 4, self.header >> 2 & 3);
        for i in 0..16u16 {
            let pair = byte(1 + i / 2);
            let nibble = if i & 1 == 0 { pair >> 4 } else { pair & 0xF };
            let s = i32::from((nibble << 4) as i8 >> 4);
            let mut s = if shift <= 12 { (s << shift) >> 1 } else if s < 0 { -2048 } else { 0 };
            let (p1, p2) = (i32::from(self.before[0]), i32::from(self.before[1] >> 1));
            s += match filter {
                0 => 0,
                1 => (p1 >> 1) + (-p1 >> 5),
                2 => p1 - p2 + (p2 >> 4) + ((p1 * -3) >> 6),
                _ => p1 - p2 + ((p1 * -13) >> 7) + ((p2 * 3) >> 4),
            };
            let v = (clamp(s) * 2) as i16;
            self.before = [v, self.before[0]];
            self.decoded[usize::from(i)] = v;
        }
        self.at = 0;
    }

    fn interpolated(&self) -> i32 {
        let g = curve();
        let o = usize::from(self.part >> 4);
        let s = self.near.map(i32::from);
        let three = (g[255 - o] * s[0] >> 11) + (g[511 - o] * s[1] >> 11) + (g[256 + o] * s[2] >> 11);
        clamp(i32::from(three as i16) + (g[o] * s[3] >> 11)) & !1
    }

    fn envelope(&mut self, adsr1: u8, adsr2: u8, gain: u8, due: impl Fn(u8) -> bool) {
        let mut env = i32::from(self.env);
        if self.stage == Stage::Release {
            self.env = (env - 8).max(0) as i16;
            return;
        }
        let rate;
        let falling = |env: i32| env - 1 - ((env - 1) >> 8);
        if adsr1 & 0x80 != 0 {
            match self.stage {
                Stage::Attack => {
                    rate = (adsr1 & 0xF) * 2 + 1;
                    env += if rate == 31 { 1024 } else { 32 };
                }
                stage => {
                    env = falling(env);
                    rate = if stage == Stage::Decay { (adsr1 >> 3 & 0xE) + 0x10 } else { adsr2 & 0x1F };
                }
            }
        } else if gain & 0x80 == 0 {
            env = i32::from(gain) << 4;
            rate = 31;
        } else {
            rate = gain & 0x1F;
            match gain >> 5 {
                4 => env -= 32,
                5 => env = falling(env),
                6 => env += 32,
                _ => env += if self.raw_env as u16 >= 0x600 { 8 } else { 32 },
            }
        }
        // Where the decay ends is the ADSR's sustain level, or the gain's own bits without one.
        let level = if adsr1 & 0x80 != 0 { adsr2 } else { gain } >> 5;
        if self.stage == Stage::Decay && env >> 8 == i32::from(level) {
            self.stage = Stage::Sustain;
        }
        self.raw_env = env as i16;
        if !(0..=0x7FF).contains(&env) {
            env = env.clamp(0, 0x7FF);
            if self.stage == Stage::Attack {
                self.stage = Stage::Decay;
            }
        }
        if due(rate) {
            self.env = env as i16;
        }
    }
}

impl Dsp {
    pub fn read(&self, reg: u8) -> u8 {
        self.regs[usize::from(reg & 0x7F)]
    }

    pub fn write(&mut self, reg: u8, v: u8) {
        match reg {
            KON => self.keyed = v,
            ENDX => {
                // Any write clears it.
                self.regs[usize::from(ENDX)] = 0;
                return;
            }
            _ => {}
        }
        self.regs[usize::from(reg & 0x7F)] = v;
    }

    /// A chip from a save state has everything in range.
    pub fn whole(&self) -> bool {
        self.regs.len() == 128 && self.counter < COUNTER && self.voices.iter().all(|v| v.at <= 16 && v.part < 0x1000)
    }

    /// Voices keyed on and not started yet.
    pub fn keyed(&self) -> u8 {
        self.keyed
    }

    /// Nothing is sounding and nothing is about to.
    pub fn quiet(&self) -> bool {
        self.keyed == 0
            && self.voices.iter().all(|v| v.env == 0 && v.wait == 0)
            && self.past.iter().flatten().all(|s| *s == 0)
    }

    fn due(counter: u16, rate: u8) -> bool {
        if rate == 0 {
            return false;
        }
        let offset = if rate >= 30 { 0 } else { OFFSETS[usize::from(rate) % 3] };
        (counter + offset) % RATES[usize::from(rate)] == 0
    }

    fn signed(&self, reg: u8) -> i32 {
        i32::from(self.regs[usize::from(reg)] as i8)
    }

    /// One stereo sample.
    pub fn sample(&mut self, ram: &mut [u8]) -> (i16, i16) {
        let flg = self.read(FLG);
        self.counter = if self.counter == 0 { COUNTER - 1 } else { self.counter - 1 };
        let counter = self.counter;
        let due = |rate: u8| Self::due(counter, rate);
        if due(flg & 0x1F) {
            let bit = (self.noise ^ self.noise >> 1) & 1;
            self.noise = self.noise >> 1 | bit << 14;
        }
        self.odd = !self.odd;
        let look = self.odd;
        let keyed = if look { std::mem::take(&mut self.keyed) } else { 0 };
        let (pmon, non, eon) = (self.read(PMON), self.read(NON), self.read(EON));
        let dir = u16::from(self.read(DIR)) << 8;
        let (mut main, mut echo) = ([0i32; 2], [0i32; 2]);
        let mut last_out = 0;
        for i in 0..8usize {
            let base = i << 4;
            let bit = 1u8 << i;
            let entry = dir.wrapping_add(u16::from(self.regs[base + 4]) << 2);
            let word = |at: u16| u16::from_le_bytes([ram[usize::from(at)], ram[usize::from(at.wrapping_add(1))]]);
            let v = &mut self.voices[i];
            if look && self.regs[usize::from(KOF)] & bit != 0 {
                v.stage = Stage::Release;
            }
            if keyed & bit != 0 {
                *v = Voice { wait: 5, stage: Stage::Attack, ..Voice::default() };
                self.regs[usize::from(ENDX)] &= !bit;
            }
            if flg & 0x80 != 0 {
                (v.stage, v.env) = (Stage::Release, 0);
            }
            if v.wait > 0 {
                v.wait -= 1;
                if v.wait == 0 {
                    v.block = word(entry);
                    v.decode(ram);
                    v.near = [0, v.decoded[0], v.decoded[1], v.decoded[2]];
                    v.at = 3;
                }
                (v.out, last_out) = (0, 0);
                (self.regs[base + 8], self.regs[base + 9]) = (0, 0);
                continue;
            }
            let mut pitch = i32::from(u16::from_le_bytes([self.regs[base + 2], self.regs[base + 3]]) & 0x3FFF);
            if pmon & bit != 0 && i > 0 {
                pitch += ((last_out >> 5) * pitch) >> 10;
            }
            let raw = if non & bit != 0 { i32::from((self.noise << 1) as i16) } else { v.interpolated() };
            let out = (raw * i32::from(v.env)) >> 11 & !1;
            v.out = out as i16;
            last_out = out;
            self.regs[base + 8] = (v.env >> 4) as u8;
            self.regs[base + 9] = (out >> 8) as u8;
            for side in 0..2 {
                let s = out * i32::from(self.regs[base + side] as i8) >> 7;
                main[side] = clamp(main[side] + s);
                if eon & bit != 0 {
                    echo[side] = clamp(echo[side] + s);
                }
            }
            v.envelope(self.regs[base + 5], self.regs[base + 6], self.regs[base + 7], due);
            // On along the sample.
            let mut part = i32::from(v.part) + pitch.clamp(0, 0x7FFF);
            while part >= 0x1000 {
                part -= 0x1000;
                if v.at == 16 {
                    if v.header & 1 != 0 {
                        self.regs[usize::from(ENDX)] |= bit;
                        v.block = word(entry.wrapping_add(2));
                        if v.header & 2 == 0 {
                            (v.stage, v.env) = (Stage::Release, 0);
                        }
                    } else {
                        v.block = v.block.wrapping_add(9);
                    }
                    v.decode(ram);
                }
                v.near = [v.near[1], v.near[2], v.near[3], v.decoded[usize::from(v.at)]];
                v.at += 1;
            }
            v.part = part as u16;
        }
        let wet = self.echo(ram, echo, flg);
        if flg & 0x40 != 0 {
            return (0, 0);
        }
        let side = |i: usize, vol: u8, echo_vol: u8| {
            let dry = clamp(main[i] * self.signed(vol) >> 7);
            clamp(dry + (wet[i] * self.signed(echo_vol) >> 7)) as i16
        };
        (side(0, MVOLL, EVOLL), side(1, MVOLR, EVOLR))
    }

    /// The echo: what went into it a while ago comes back through its filter, and what the voices
    /// put in now, with some of that, takes its place. Its two sides before their volume.
    fn echo(&mut self, ram: &mut [u8], voices: [i32; 2], flg: u8) -> [i32; 2] {
        let start = (u16::from(self.read(ESA)) << 8).wrapping_add(self.echo_at);
        let mut wet = [0; 2];
        for side in 0..2 {
            let at = start.wrapping_add(side as u16 * 2);
            let (low, high) = (usize::from(at), usize::from(at.wrapping_add(1)));
            let past = &mut self.past[side];
            past.rotate_left(1);
            past[7] = i16::from_le_bytes([ram[low], ram[high]]) >> 1;
            let tap = |n: usize| i32::from(past[n]) * i32::from(self.regs[n << 4 | 0xF] as i8) >> 6;
            let seven: i32 = (0..7).map(tap).sum();
            wet[side] = clamp(i32::from(seven as i16) + tap(7)) & !1;
            if flg & 0x20 == 0 {
                let back = clamp(voices[side] + (wet[side] * self.signed(EFB) >> 7)) & !1;
                [ram[low], ram[high]] = (back as i16).to_le_bytes();
            }
        }
        if self.echo_at == 0 {
            // A new length is taken up when the old one has gone round.
            self.echo_len = (u16::from(self.read(EDL)) & 0xF) << 11;
        }
        self.echo_at += 4;
        if self.echo_at >= self.echo_len {
            self.echo_at = 0;
        }
        wet
    }
}

/// Samples packed the chip's way, sixteen to nine bytes, without its prediction. The last block
/// ends the sample, going round again if it `loops`.
pub fn pack(samples: &[i16], loops: bool) -> Vec<u8> {
    let blocks = samples.chunks(16).count();
    let mut out = Vec::with_capacity(blocks * 9);
    for (n, block) in samples.chunks(16).enumerate() {
        // The finest step in which the loudest sample still fits four bits.
        let shift = (0..=12u8).find(|s| block.iter().all(|v| (-8..=7).contains(&((i32::from(*v) + (1 << s >> 1)) >> s)))).unwrap_or(12);
        let last = n + 1 == blocks;
        out.push(shift << 4 | if last { 1 | u8::from(loops) << 1 } else { 0 });
        let nibble = |i: usize| {
            let v = i32::from(block.get(i).copied().unwrap_or(0));
            (((v + (1 << shift >> 1)) >> shift).clamp(-8, 7) & 0xF) as u8
        };
        out.extend((0..8).map(|i| nibble(2 * i) << 4 | nibble(2 * i + 1)));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A chip playing one looping sample, a square wave 32 samples long, on voice 0.
    fn square() -> (Dsp, Vec<u8>) {
        let mut ram = vec![0u8; 0x10000];
        let wave: Vec<i16> = (0..32).map(|i| if i < 16 { 12000 } else { -12000 }).collect();
        let packed = pack(&wave, true);
        ram[0x200..0x204].copy_from_slice(&[0x00, 0x10, 0x00, 0x10]);
        ram[0x1000..0x1000 + packed.len()].copy_from_slice(&packed);
        let mut d = Dsp::default();
        for (r, v) in [(FLG, 0x20), (DIR, 2), (MVOLL, 127), (MVOLR, 127), (0x00, 127), (0x01, 64), (0x02, 0), (0x03, 0x10), (0x05, 0), (0x07, 0x7F), (KON, 1)] {
            d.write(r, v);
        }
        (d, ram)
    }

    #[test]
    fn the_curve_is_the_chips() {
        let g = curve();
        assert_eq!((g[0], g[511], g[256]), (0, 1305, 374), "its published ends and middle");
        for o in 0..256 {
            let sum = g[255 - o] + g[511 - o] + g[256 + o] + g[o];
            assert!((2046..=2050).contains(&sum), "{o}: {sum}");
        }
    }

    #[test]
    fn a_looping_sample_plays_at_its_pitch_and_volume() {
        let (mut d, mut ram) = square();
        let out: Vec<(i16, i16)> = (0..3200).map(|_| d.sample(&mut ram)).collect();
        let late = &out[320..];
        let ups = late.windows(2).filter(|w| w[0].0 < 0 && w[1].0 >= 0).count();
        assert!((89..=91).contains(&ups), "32 samples a turn at full pitch: {ups} in 2880");
        let top = late.iter().map(|s| s.0).max().unwrap();
        assert!((10_000..14_500).contains(&top), "{top}");
        let right = late.iter().map(|s| s.1).max().unwrap();
        assert!((i32::from(right) * 2 - i32::from(top)).abs() < 200, "half as loud on the right: {right}");
        assert_eq!(d.read(ENDX), 1, "it has gone round");
        // Keyed off, it dies away within 256 samples.
        d.write(KOF, 1);
        for _ in 0..300 {
            d.sample(&mut ram);
        }
        assert!(d.quiet());
        assert_eq!(d.sample(&mut ram), (0, 0));
    }

    #[test]
    fn an_envelope_rises_falls_and_holds() {
        let (mut d, mut ram) = square();
        d.write(0x05, 0x80 | 0x7 << 4 | 0xE); // attack in 6 ms, the quickest decay
        d.write(0x06, 0x4 << 5); // to 5/8, and there it stays
        let env: Vec<u8> = (0..4000).map(|_| { d.sample(&mut ram); d.read(0x08) }).collect();
        let peak = env.iter().position(|e| *e >= 0x7D).expect("reaches the top");
        assert!((100..260).contains(&peak), "{peak}");
        assert_eq!(env[3999], env[3000]);
        assert!((0x48..=0x50).contains(&env[3999]), "{:02X}", env[3999]);
    }

    #[test]
    fn an_echo_comes_back_later() {
        let (mut d, mut ram) = square();
        for (r, v) in [(FLG, 0), (EON, 1), (EDL, 1), (ESA, 0x80), (EVOLL, 127), (EVOLR, 127), (0x7F, 127), (MVOLL, 0), (MVOLR, 0)] {
            d.write(r, v);
        }
        let out: Vec<i16> = (0..2000).map(|_| d.sample(&mut ram).0).collect();
        let first = out.iter().position(|s| s.unsigned_abs() > 1000).expect("an echo");
        assert!((500..560).contains(&first), "16 ms is 512 samples: {first}");
    }
}
