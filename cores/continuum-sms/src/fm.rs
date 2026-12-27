//! The FM sound chip of the Japanese Master System (and the FM Sound Unit for the Mark III): Yamaha's
//! YM2413 (OPLL). Nine two-operator FM channels, or six and five drums in rhythm mode, fifteen
//! instruments built in and one the game sets.
//!
//! Written from Yamaha's YM2413 application manual (registers, the instrument parameters, the
//! rhythm mode) and the published working of the chip's insides, read off photographs of it: a
//! quarter sine in a logarithmic table and an exponential table to turn it back, an envelope of
//! 127 steps moved by one shared counter, 18 operators taken in turn within each sample, and a
//! nine-bit output that carries one channel at a time. The built-in instruments are the chip's own
//! ROM (data, not code).
//!
//! Checked sample by sample against Nuked-OPLL, a model made from those photographs (compiled on a
//! test machine for the comparison only; none of it is here): the same output for every built-in
//! instrument and drum, and for long runs of random register writes, but for the one or two samples
//! in which the drums are switched on or off. `tests::PINNED` holds a few of those runs as
//! fingerprints.

use serde::{Deserialize, Serialize};

/// The chip's own instruments: 1-15, then the three rhythm ones (bass drum; hi-hat and snare;
/// tom and top cymbal). Eight bytes each, as the user instrument's registers 0-7.
const ROM: [[u8; 8]; 19] = [
    [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00],
    [0x71, 0x61, 0x1E, 0x17, 0xD0, 0x78, 0x00, 0x17],
    [0x13, 0x41, 0x1A, 0x0D, 0xD8, 0xF7, 0x23, 0x13],
    [0x13, 0x01, 0x99, 0x00, 0xF2, 0xC4, 0x11, 0x23],
    [0x31, 0x61, 0x0E, 0x07, 0xA8, 0x64, 0x70, 0x27],
    [0x32, 0x21, 0x1E, 0x06, 0xE0, 0x76, 0x00, 0x28],
    [0x31, 0x22, 0x16, 0x05, 0xE0, 0x71, 0x00, 0x18],
    [0x21, 0x61, 0x1D, 0x07, 0x82, 0x81, 0x10, 0x07],
    [0x23, 0x21, 0x2D, 0x14, 0xA2, 0x72, 0x00, 0x07],
    [0x61, 0x61, 0x1B, 0x06, 0x64, 0x65, 0x10, 0x17],
    [0x41, 0x61, 0x0B, 0x18, 0x85, 0xF7, 0x71, 0x07],
    [0x13, 0x01, 0x83, 0x11, 0xFA, 0xE4, 0x10, 0x04],
    [0x17, 0xC1, 0x24, 0x07, 0xF8, 0xF8, 0x22, 0x12],
    [0x61, 0x50, 0x0C, 0x05, 0xC2, 0xF5, 0x20, 0x42],
    [0x01, 0x01, 0x55, 0x03, 0xC9, 0x95, 0x03, 0x02],
    [0x61, 0x41, 0x89, 0x03, 0xF1, 0xE4, 0x40, 0x13],
    [0x01, 0x01, 0x18, 0x0F, 0xDF, 0xF8, 0x6A, 0x6D],
    [0x01, 0x01, 0x00, 0x00, 0xC8, 0xD8, 0xA7, 0x48],
    [0x05, 0x01, 0x00, 0x00, 0xF8, 0xAA, 0x59, 0x55],
];

/// The chip's own sample rate: its 3.579545 MHz clock divided by 72.
pub const RATE: f64 = 3_579_545.0 / 72.0;

/// The multiplier field's meaning, times two (so "half" is 1).
const MUL2: [u32; 16] = [1, 2, 4, 6, 8, 10, 12, 14, 16, 18, 20, 20, 24, 24, 30, 30];

/// Key scale level: how much quieter a note is for the top four bits of its F-number, in the
/// envelope's steps, at block 7 and at half the strongest setting.
const KSL: [i32; 16] = [-56, -32, -24, -19, -16, -13, -11, -9, -8, -6, -5, -4, -3, -2, -1, 0];

fn log_sin(i: usize) -> u16 {
    // -log2(sin) of a quarter wave in 256 steps, in 1/256 units (the OPL family's table).
    let x = ((i as f64) + 0.5) * std::f64::consts::PI / 512.0;
    (-(x.sin().log2()) * 256.0).round() as u16
}

/// The way back from the logarithm: 2042 down to 1024.
fn exp_table(i: usize) -> u16 {
    ((2f64.powf((255 - i) as f64 / 256.0)) * 1024.0).round() as u16
}

thread_local! {
    static TABLES: ([u16; 256], [u16; 256]) = (std::array::from_fn(log_sin), std::array::from_fn(exp_table));
}

/// One output of an operator: the phase (10 bits) through the wave, at `level` (the envelope and
/// everything added to it, 0 loudest to 127), 12 bits with its sign. A negative one is the
/// positive's bits turned over, so it reaches one further. `half`: the half-sine wave, whose
/// second half is as good as silent.
fn op_out(phase: u32, level: u32, half: bool) -> i32 {
    TABLES.with(|(ls, ex)| {
        let negative = phase & 0x200 != 0;
        let quarter = if phase & 0x100 != 0 { !phase } else { phase } & 0xFF;
        let total = (u32::from(ls[quarter as usize]) + (level << 4)).min(0xFFF);
        let shift = if negative && half { 12 } else { total >> 8 };
        let v = i32::from(ex[(total & 0xFF) as usize] >> shift);
        if negative { !v } else { v }
    })
}

/// Where an operator's envelope is. `Release` is also where it rests, and where a new note finds
/// it: the chip first drives what is left of the old one down, then attacks.
#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
enum Eg {
    Attack,
    Decay,
    Sustain,
    #[default]
    Release,
    /// Only in save states from before 27 December 2026, which had these two apart.
    Off,
    Damp,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
struct Op {
    /// 19 bits, the top ten of which are the place in the wave.
    phase: u32,
    /// The envelope's attenuation, 0 (loudest) to 127 in 3/8 dB steps (always a whole number).
    env: f32,
    eg: Eg,
    /// The last two outputs, the newest last.
    out: [i32; 2],
}

impl Default for Op {
    fn default() -> Op {
        Op { phase: 0, env: 127.0, eg: Eg::Release, out: [0; 2] }
    }
}

#[derive(Clone, Copy, Default, Serialize, Deserialize)]
struct Channel {
    fnum: u16,
    block: u8,
    key: bool,
    sustain: bool,
    inst: u8,
    vol: u8,
    ops: [Op; 2],
}

/// What the chip carries from one sample to the next besides the above, and the samples on their
/// way out (`Fm::mix_into`). Saved after the rest of the state (sms.rs).
#[derive(Clone, Serialize, Deserialize)]
pub struct Run {
    /// Channels 1 to 3 as the last sample had them: their modulators come round before a register
    /// write has reached them.
    before: [Channel; 3],
    /// `before` is filled in (not at power-on, nor after a save state from before it was kept).
    known: bool,
    /// The channels whose carrier began a note in the last sample, a bit each: their modulators'
    /// waves start with it.
    began: u16,
    /// Bits 3 and 5 of where the cymbal was in the last sample.
    cymbal: [bool; 2],
    /// The drums' last outputs, to come round again: hi-hat, tom, bass drum, snare, cymbal.
    drums: [i32; 5],
    /// The chip's last samples, the newest at `at` - 1.
    recent: Vec<f32>,
    at: usize,
}

impl Default for Run {
    fn default() -> Run {
        Run { before: [Channel::default(); 3], known: false, began: 0, cymbal: [false; 2], drums: [0; 5], recent: vec![0.0; TAPS], at: 0 }
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Fm {
    addr: u8,
    user: [u8; 8],
    ch: [Channel; 9],
    rhythm: u8,
    noise: u32,
    /// Samples, round the tremolo's 13,440.
    am_phase: u32,
    /// Samples since the chip was switched on: the vibrato's and the envelopes' clock.
    pm_phase: u32,
    /// How far the next output sample is past the newest of the chip's, in the chip's samples.
    #[serde(default)]
    carry: f64,
    /// The FM unit is switched on (port $F2 bit 0 on a Japanese Master System).
    pub enabled: bool,
    #[serde(skip)]
    pub run: Run,
    /// Its volume, percent (a setting; not saved).
    #[serde(skip, default = "hundred")]
    pub volume: u8,
    /// Each channel's volume, percent (settings; not saved).
    #[serde(skip, default = "full")]
    pub chan_vol: [u8; 9],
    #[serde(skip)]
    filter: Filter,
}

fn full() -> [u8; 9] {
    [100; 9]
}

fn hundred() -> u8 {
    100
}

impl Default for Fm {
    fn default() -> Fm {
        Fm { addr: 0, user: [0; 8], ch: [Channel::default(); 9], rhythm: 0, noise: 1, am_phase: 0, pm_phase: 0, carry: 0.0, enabled: false, run: Run::default(), volume: 100, chan_vol: [100; 9], filter: Filter::default() }
    }
}

/// One operator's settings for a sample, gathered from its instrument and its channel.
struct Slot {
    /// The key is down.
    key: bool,
    sustain: bool,
    /// The second operator of a pair, or a drum that is one operator on its own.
    carrier: bool,
    alone: bool,
    /// The instrument holds its level while the key is down.
    holds: bool,
    /// Attack, decay and release rates, and the level where decay ends.
    rates: [u8; 3],
    decay_to: u8,
    /// How much quicker a high note's envelope goes.
    key_rate: u8,
}

impl Slot {
    /// Moves an envelope on by one sample, the `n`th since power-on, and says whether a note
    /// begins with this one. `turn`: how many samples the shared counter is ahead when this
    /// operator is reached (the last of the 18 is reached in the next sample).
    fn step(&self, op: &mut Op, n: u32, turn: u32) -> bool {
        let env = op.env as u8;
        // The last four levels count as silence.
        let silent = env >= 124;
        let resting = !matches!(op.eg, Eg::Attack | Eg::Decay | Eg::Sustain);
        let begins = resting && self.key && silent;
        let [attack, decay, release] = self.rates;
        let rate = match op.eg {
            // Something of the last note is left: that goes first, quickly.
            _ if self.key && resting && !silent => 12,
            _ if !self.key && !self.carrier && !self.alone => 0,
            _ if !self.key && self.carrier && !self.sustain && !self.holds => 7,
            _ if begins => attack,
            Eg::Attack => attack,
            Eg::Decay => decay,
            Eg::Sustain => if self.holds { 0 } else { release },
            _ => if self.sustain { 5 } else { release },
        };
        let speed = rate * 4 + self.key_rate;
        let (speed, fine) = (u32::from(speed / 4).min(15), usize::from(speed & 3));
        // The shared counter goes up every four samples. Slow rates wait for a place in it: the
        // lower the rate, the higher the lowest bit set has to be.
        let count = n >> 2;
        let lowest = if count & 0x1FFF == 0 { 0 } else { count.trailing_zeros() + 1 };
        let due = speed < 12 && rate != 0 && match (lowest + speed) & 15 {
            12 => true,
            13 => fine & 2 != 0,
            14 => fine & 1 != 0,
            _ => false,
        };
        // Fast ones go every time, and some of the times by twice as much.
        let more = [[0, 0, 0, 0], [1, 0, 0, 0], [1, 0, 1, 0], [1, 1, 1, 0u32]][fine][(count & 3) as usize];
        let quarter = n.wrapping_add(turn) & 3;
        let fall = match (speed, more) {
            (15, _) | (14, 1) => 2,
            (14, _) | (13, 1) => 1,
            (13, _) | (12, 1) => u8::from(quarter & 1 == 1),
            (12, _) => u8::from(quarter == 3),
            _ => u8::from(due && quarter == 3),
        };
        let mut next = env;
        if op.eg != Eg::Attack && silent && !begins {
            next = 127;
        }
        if speed == 15 && begins {
            next = 0;
        }
        match op.eg {
            Eg::Attack => {
                let shift = if speed < 12 { u32::from(due) } else { speed - 11 + more };
                if speed != 15 && self.key && env != 0 && shift > 0 {
                    next -= (env >> (5 - shift)) + 1;
                }
                if env == 0 {
                    op.eg = Eg::Decay;
                }
            }
            Eg::Decay => {
                if env >> 3 == self.decay_to {
                    op.eg = Eg::Sustain;
                } else if !silent {
                    next += fall;
                }
            }
            _ if !silent => next += fall,
            _ => {}
        }
        if !self.key {
            op.eg = Eg::Release;
        }
        if begins {
            op.eg = Eg::Attack;
        }
        op.env = f32::from(next);
        begins
    }
}

impl Fm {
    pub fn write_addr(&mut self, v: u8) {
        self.addr = v;
    }

    pub fn write_data(&mut self, v: u8) {
        let a = self.addr;
        // Nine channels, by a count that goes on past them: $x9 to $xF are $x0 to $x6 again.
        let c = &mut self.ch[usize::from(a & 15) % 9];
        match a {
            0x00..=0x07 => self.user[usize::from(a)] = v,
            0x0E => self.rhythm = v & 0x3F,
            0x10..=0x1F => c.fnum = (c.fnum & 0x100) | u16::from(v),
            0x20..=0x2F => {
                c.fnum = (c.fnum & 0xFF) | u16::from(v & 1) << 8;
                c.block = (v >> 1) & 7;
                c.key = v & 0x10 != 0;
                c.sustain = v & 0x20 != 0;
            }
            0x30..=0x3F => {
                c.inst = v >> 4;
                c.vol = v & 15;
            }
            _ => {}
        }
    }

    fn rhythm_on(&self) -> bool {
        self.rhythm & 0x20 != 0
    }

    /// The noise's 18 steps in a sample, one for each operator (23 bits, x^23 + x^14 + 1), and its
    /// bit as the hi-hat and as the snare meet it.
    fn step_noise(&mut self) -> [bool; 2] {
        let mut nine = || {
            let new = (self.noise ^ self.noise >> 14) & 0x1FF;
            self.noise = self.noise >> 9 | new << 14;
            self.noise
        };
        let half = nine();
        nine();
        [half >> 4 & 1 != 0, half >> 7 & 1 != 0]
    }

    fn patch(&self, n: usize, inst: u8) -> [u8; 8] {
        if self.rhythm_on() && n >= 6 {
            return ROM[16 + n - 6];
        }
        match inst {
            0 => self.user,
            i => ROM[usize::from(i)],
        }
    }

    /// One of the chip's own samples (49.7 kHz): everything its two sound pins put out while the
    /// 18 operators go round once.
    fn sample(&mut self) -> i32 {
        const PM: [[i32; 8]; 8] = [
            [0, 0, 0, 0, 0, 0, 0, 0],
            [0, 0, 1, 0, 0, 0, -1, 0],
            [0, 1, 2, 1, 0, -1, -2, -1],
            [0, 1, 3, 1, 0, -1, -3, -1],
            [0, 2, 4, 2, 0, -2, -4, -2],
            [0, 2, 5, 2, 0, -2, -5, -2],
            [0, 3, 6, 3, 0, -3, -6, -3],
            [0, 3, 7, 3, 0, -3, -7, -3],
        ];
        // The drum each operator of the last three channels plays, by its key's bit.
        const DRUM_KEYS: [[u8; 2]; 3] = [[0x10, 0x10], [0x01, 0x08], [0x04, 0x02]];
        // Which of `Run::drums`.
        const DRUMS: [[usize; 2]; 3] = [[2, 2], [0, 3], [1, 4]];
        let n = self.pm_phase;
        // The tremolo: up 105 steps and down again, one every 64 samples.
        let wave = (self.am_phase + 13_439) % 13_440 / 64;
        let tremolo = if wave <= 105 { wave } else { 210 - wave } >> 3;
        let vibrato = (n >> 10 & 7) as usize;
        let rhythm = self.rhythm_on();
        let noise = self.step_noise();
        let now = [self.ch[0], self.ch[1], self.ch[2]];
        let before = if self.run.known { self.run.before } else { now };
        let mut began = 0;
        let mut mix = 0;
        if rhythm {
            // Each drum comes out twice, the second time a little later: in what is here the next
            // sample.
            for (d, n) in [(0, 7), (1, 8), (2, 6), (3, 7), (4, 8)] {
                let v = self.run.drums[d];
                mix += (loud(v) + leak(v)) * i32::from(self.chan_vol[n]);
            }
        }
        // The hi-hat's place in its wave, which the snare and cymbal need too.
        let hat = self.ch[7].ops[0].phase >> 9;
        let cymbal = self.ch[8].ops[1].phase >> 9;
        let bit = |phase: u32, b: u32| phase >> b & 1 != 0;
        // Bits of the two make a square wave with no clear pitch, the ring of metal.
        let metal = |c: [bool; 2]| (bit(hat, 2) != bit(hat, 7)) || (bit(hat, 3) != c[1]) || (c[0] != c[1]);
        let cymbal_now = [bit(cymbal, 3), bit(cymbal, 5)];
        for ch in 0..9 {
            let drum = rhythm && ch >= 6;
            // The hi-hat, snare, tom and cymbal are one operator each, playing on their own.
            let alone = rhythm && ch >= 7;
            let mut modulation = 0;
            for o in 0..2 {
                let c = if o == 0 && ch < 3 { before[ch] } else { self.ch[ch] };
                let p = self.patch(ch, c.inst);
                let (block, fnum) = (u32::from(c.block), u32::from(c.fnum));
                let key_code = c.block << 1 | (c.fnum >> 8) as u8;
                let slot = Slot {
                    key: c.key || drum && self.rhythm & DRUM_KEYS[ch - 6][o] != 0,
                    sustain: c.sustain,
                    carrier: o == 1,
                    alone,
                    holds: p[o] & 0x20 != 0,
                    rates: [p[4 + o] >> 4, p[4 + o] & 15, p[6 + o] & 15],
                    decay_to: p[6 + o] >> 4,
                    key_rate: if p[o] & 0x10 != 0 { key_code } else { key_code >> 2 },
                };
                let mut op = self.ch[ch].ops[o];
                if op.eg == Eg::Off {
                    op = Op { phase: op.phase, ..Op::default() };
                }
                // The level: envelope, total level or volume, key scale, tremolo.
                let ksl = match p[2 + o] >> 6 {
                    0 => 0,
                    bits => (2 * (KSL[usize::from(c.fnum >> 5)] + 8 * block as i32)).max(0) as u32 >> (3 - bits),
                };
                let own = match o {
                    // The hi-hat's and tom's volumes are where a melody's instrument number goes.
                    0 if alone => u32::from(c.inst) * 8,
                    0 => u32::from(p[2] & 0x3F) * 2,
                    _ => u32::from(c.vol) * 8,
                };
                let level = (op.env as u32 + own + ksl + if p[o] & 0x80 != 0 { tremolo } else { 0 }).min(127);
                let place = op.phase >> 9;
                let phase = match (ch, o) {
                    (7, 0) if alone => {
                        let m = metal(self.run.cymbal);
                        u32::from(m) << 9 | if m != noise[0] { 0xD0 } else { 0x34 }
                    }
                    (7, 1) if alone => u32::from(bit(hat, 8)) << 9 | u32::from(bit(hat, 8) != noise[1]) << 8,
                    (8, 1) if alone => u32::from(metal(cymbal_now)) << 9 | 0x100,
                    _ if alone => place,
                    (_, 0) => match p[3] & 7 {
                        0 => place,
                        fb => place.wrapping_add(((op.out[0] + op.out[1]) >> 1 >> (7 - fb)) as u32),
                    },
                    _ => place.wrapping_add(modulation as u32),
                };
                let half = !alone && p[3] & if o == 0 { 0x08 } else { 0x10 } != 0;
                // At rest there is no sound at all, nor a sign.
                let v = if op.env as u8 == 127 { 0 } else { op_out(phase, level, half) };
                // On to the next sample: the envelope, then the wave.
                let begins = slot.step(&mut op, n, u32::from((ch, o) == (8, 1)));
                began |= u16::from(begins && o == 1) << ch;
                if if o == 1 || alone { begins } else { self.run.began >> ch & 1 != 0 } {
                    op.phase = 0;
                }
                let bend = if p[o] & 0x40 != 0 { PM[(fnum >> 6) as usize][vibrato] } else { 0 };
                let pitch = (2 * fnum as i32 + bend) as u32;
                op.phase = op.phase.wrapping_add((((pitch << block) >> 1) * MUL2[usize::from(p[o] & 15)]) >> 1);
                if o == 0 && !alone {
                    op.out = [op.out[1], v];
                    modulation = (v & 0x1FF) << 1;
                } else {
                    let v = v >> 3;
                    mix += (loud(v) + leak(v)) * i32::from(self.chan_vol[ch]);
                    if drum {
                        self.run.drums[DRUMS[ch - 6][o]] = v;
                    }
                }
                self.ch[ch].ops[o] = op;
            }
        }
        if rhythm {
            self.run.cymbal = cymbal_now;
        }
        self.run.began = began;
        self.run.before = now;
        self.run.known = true;
        self.am_phase = (self.am_phase + 1) % 13_440;
        self.pm_phase = n.wrapping_add(1);
        mix / 100
    }

    /// Takes over what `old`, about to be replaced by a loaded state, had worked out for its rate.
    pub fn keep_filter(&mut self, old: &mut Fm) {
        self.filter = std::mem::take(&mut old.filter);
    }

    /// Adds what the chip makes into `out` (stereo, the same on both sides), one output sample
    /// per pair, as the Master System mixes the FM unit with the other sound chip. Driven by the
    /// number of samples the other chip made, so the two can never drift apart. The chip runs on
    /// while the console has it switched off, unheard.
    pub fn mix_into(&mut self, rate: u32, out: &mut [i16]) {
        let per_out = RATE / f64::from(rate);
        self.filter.set(rate);
        for pair in out.chunks_mut(2) {
            self.carry += per_out;
            while self.carry >= 1.0 {
                self.carry -= 1.0;
                let v = self.sample() as f32;
                self.run.recent[self.run.at] = v;
                self.run.at = (self.run.at + 1) % TAPS;
            }
            if !self.enabled {
                continue;
            }
            let v = self.filter.at(&self.run.recent, self.run.at, self.carry) * LOUDNESS * f32::from(self.volume) / 100.0;
            for x in pair {
                *x = x.saturating_add(v as i16);
            }
        }
    }
}

/// A nine-bit level while its channel has the pin, counted from the pin at rest: the chip has no
/// zero of its own, only one up or one down.
fn loud(v: i32) -> i32 {
    v - i32::from(v < 0)
}

/// What gets on to the other pin, or on to this one out of turn: the level's sign.
fn leak(v: i32) -> i32 {
    -2 * i32::from(v < 0)
}

/// A nine-bit level of the chip's in the output's units.
const LOUDNESS: f32 = 24.0;

/// How many of the chip's samples go into one output sample.
const TAPS: usize = 32;
/// Places between two of the chip's samples the filter is worked out for.
const PLACES: usize = 64;

/// Turns the chip's 49.7 kHz into the output's rate: a windowed sine that lets through what both
/// can carry.
#[derive(Clone, Default)]
struct Filter {
    rate: u32,
    taps: Vec<[f32; TAPS]>,
}

impl Filter {
    fn set(&mut self, rate: u32) {
        if self.rate == rate {
            return;
        }
        self.rate = rate;
        let pi = std::f64::consts::PI;
        // The top of what is let through, as part of the chip's rate.
        let top = 0.46 * (f64::from(rate) / RATE).min(1.0);
        self.taps = (0..=PLACES).map(|p| {
            let mut t: [f64; TAPS] = std::array::from_fn(|i| {
                let x = i as f64 - (TAPS / 2 - 1) as f64 - p as f64 / PLACES as f64;
                let w = (x / (TAPS / 2) as f64).clamp(-1.0, 1.0);
                let window = 0.42 + 0.5 * (pi * w).cos() + 0.08 * (2.0 * pi * w).cos();
                let sine = if x == 0.0 { 2.0 * top } else { (2.0 * pi * top * x).sin() / (pi * x) };
                sine * window
            });
            let sum: f64 = t.iter().sum();
            t.iter_mut().for_each(|v| *v /= sum);
            t.map(|v| v as f32)
        }).collect();
    }

    /// The output `past` (0 to 1) of a sample after the newest but half the filter; `at` is where
    /// the oldest sample is.
    fn at(&self, recent: &[f32], at: usize, past: f64) -> f32 {
        let place = past * PLACES as f64;
        let (p, part) = (place as usize, place.fract() as f32);
        let (a, b) = (&self.taps[p], &self.taps[p + 1]);
        let (new, old) = recent.split_at(at);
        old.iter().chain(new).zip(a.iter().zip(b)).map(|(v, (a, b))| v * (a + (b - a) * part)).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn play(fm: &mut Fm, frames: usize) -> Vec<i16> {
        let mut out = vec![0i16; 1600 * frames];
        for chunk in out.chunks_mut(1600) {
            fm.mix_into(48_000, chunk);
        }
        out
    }

    #[test]
    fn the_quarter_sine_tables_turn_back_into_a_sine() {
        assert_eq!(op_out(0x100, 0, false), op_out(0xFF, 0, false));
        assert_eq!(op_out(0x100, 0, false), 2042, "full level at the top");
        assert_eq!(op_out(0x300, 0, false), -2043, "the second half is the first with its bits turned over");
        assert_eq!(op_out(0x300, 0, true), -1, "the half-sine wave is as good as silent there");
        assert_eq!(op_out(0x100, 16, false), 1021, "sixteen steps of 3/8 dB more is half");
    }

    #[test]
    fn a_note_plays_at_its_pitch_and_stops_when_released() {
        let mut fm = Fm { enabled: true, ..Fm::default() };
        // The user instrument as a pure sine: the modulator silenced (total level 63), both
        // multipliers 1, sustained, instant attack. Channel 0 at full volume; F-number 288 in
        // block 4 is 288 * 8 * 49716 / 2^18 = 437 Hz.
        for (r, v) in [0x21u8, 0x21, 0x3F, 0x00, 0xF0, 0xF0, 0x00, 0x0F].iter().enumerate() {
            fm.write_addr(r as u8);
            fm.write_data(*v);
        }
        fm.write_addr(0x30);
        fm.write_data(0x00);
        fm.write_addr(0x10);
        fm.write_data(0x20);
        fm.write_addr(0x20);
        fm.write_data(0x10 | 4 << 1 | 1);
        let out = play(&mut fm, 30);
        let left: Vec<i16> = out.chunks(2).map(|s| s[0]).collect();
        let tail = &left[left.len() - 24_000..];
        let rises = tail.windows(2).filter(|w| w[0] <= 0 && w[1] > 0).count();
        assert!((430..=444).contains(&(rises * 2)), "about 437 Hz: {}", rises * 2);
        assert!(tail.iter().map(|v| i32::from(*v).abs()).max().unwrap() > 1000, "and loud enough to hear");
        fm.write_addr(0x20);
        fm.write_data(4 << 1 | 1);
        let out = play(&mut fm, 60);
        assert!(out[out.len() - 2000..].iter().all(|v| v.abs() < 50), "silent once released");
    }

    #[test]
    fn a_built_in_instrument_sounds_and_its_release_dies_away() {
        let mut fm = Fm { enabled: true, ..Fm::default() };
        // Flute (instrument 4) on channel 3; it is a sustained instrument whose release rate is 7.
        fm.write_addr(0x33);
        fm.write_data(0x40);
        fm.write_addr(0x13);
        fm.write_data(0x20);
        fm.write_addr(0x23);
        fm.write_data(0x10 | 4 << 1 | 1);
        let out = play(&mut fm, 30);
        let loud = out[out.len() - 4800..].iter().map(|v| i32::from(*v).abs()).max().unwrap();
        assert!(loud > 1000, "it plays: {loud}");
        fm.write_addr(0x23);
        fm.write_data(4 << 1 | 1);
        // Release rate 7: 48 dB in 19.64 s / 2^6 = 0.31 s, so after a tenth it is quieter but on.
        let soon = play(&mut fm, 6);
        let still = soon[soon.len() - 1600..].iter().map(|v| i32::from(*v).abs()).max().unwrap();
        assert!(still > 0 && still < loud, "dying away: {still} of {loud}");
        let out = play(&mut fm, 60);
        assert!(out[out.len() - 2000..].iter().all(|v| v.abs() < 50), "silent once released");
    }

    /// The chip in rhythm mode, tuned as Yamaha's manual says for the drums, all at full volume.
    fn drums() -> Fm {
        let mut fm = Fm { enabled: true, ..Fm::default() };
        for (r, v) in [(0x16, 0x20), (0x17, 0x50), (0x18, 0xC0), (0x26, 0x05), (0x27, 0x05), (0x28, 0x01), (0x36, 0), (0x37, 0), (0x38, 0), (0x0E, 0x20)] {
            reg(&mut fm, r, v);
        }
        fm
    }

    fn reg(fm: &mut Fm, r: u8, v: u8) {
        fm.write_addr(r);
        fm.write_data(v);
    }

    /// Strikes the drums in `bits`, and gives `n` of the chip's samples from shortly after (once
    /// the key-on has run its course).
    fn strike(fm: &mut Fm, bits: u8, n: usize) -> Vec<i32> {
        reg(fm, 0x0E, 0x20 | bits);
        for _ in 0..600 {
            fm.sample();
        }
        (0..n).map(|_| fm.sample()).collect()
    }

    /// The same, but one drum's own levels, as they are before the pins.
    fn alone(fm: &mut Fm, bits: u8, which: usize, n: usize) -> Vec<i32> {
        strike(fm, bits, 0);
        (0..n).map(|_| { fm.sample(); fm.run.drums[which] }).collect()
    }

    fn peak(s: &[i32]) -> i32 {
        s.iter().map(|v| v.abs()).max().unwrap()
    }

    const HAT: u8 = 1;
    const CYMBAL: u8 = 2;
    const TOM: u8 = 4;
    const SNARE: u8 = 8;
    const BASS: u8 = 16;

    #[test]
    fn each_drum_has_its_own_volume() {
        // $36 low: bass drum; $37 high: hi-hat, low: snare; $38 high: tom, low: cymbal.
        for (drum, r, high) in [(BASS, 0x36, false), (HAT, 0x37, true), (SNARE, 0x37, false), (TOM, 0x38, true), (CYMBAL, 0x38, false)] {
            let loud = peak(&strike(&mut drums(), drum, 400));
            assert!(loud > 100, "drum {drum} plays: {loud}");
            // Four steps of 3 dB is a quarter as loud; the other half of the register is
            // the other drum's.
            let at = |v: u8| {
                let mut fm = drums();
                reg(&mut fm, r, v);
                peak(&strike(&mut fm, drum, 400))
            };
            let (own, other) = if high { (0x40, 0x0F) } else { (0x04, 0xF0) };
            let ratio = f64::from(at(own)) / f64::from(loud);
            assert!((0.22..0.29).contains(&ratio), "drum {drum}: {ratio}");
            assert_eq!(at(other), loud, "drum {drum} and its neighbour's volume");
        }
    }

    #[test]
    fn the_cymbal_is_a_square_wave_and_the_snare_a_square_wave_broken_up_by_noise() {
        // The cymbal's phase is always a quarter or three quarters round the sine: its full
        // height, one way or the other.
        let s = alone(&mut drums(), CYMBAL, 4, 200);
        assert!(s.windows(2).all(|w| (w[0].abs() - w[1].abs()).abs() <= 13), "only the envelope changes its height");
        assert!(s.iter().any(|v| *v > 0) && s.iter().any(|v| *v < 0));
        // The snare's is that or the start of its half: its full height or next to nothing.
        let s = alone(&mut drums(), SNARE, 3, 200);
        let top = peak(&s);
        let (high, low) = (s.iter().filter(|v| v.abs() * 10 > top * 6).count(), s.iter().filter(|v| v.abs() * 10 < top).count());
        assert_eq!(high + low, 200);
        assert!((60..140).contains(&high), "about as often one as the other: {high}");
    }

    #[test]
    fn the_hi_hat_hisses() {
        // A phase of $34 or $D0 (and the same in the other half): two heights, picked by the noise.
        let s = alone(&mut drums(), HAT, 0, 400);
        let top = peak(&s);
        let part = |lo: i32, hi: i32| s.iter().filter(|v| (lo..hi).contains(&(v.abs() * 100 / top))).count();
        assert!(part(20, 45) > 100 && part(70, 101) > 100, "{} {}", part(20, 45), part(70, 101));
        assert!(s.windows(2).filter(|w| w[0].abs() != w[1].abs()).count() > 100, "and it changes from one to the next");
    }

    #[test]
    fn drums_struck_together_sound_as_they_do_apart() {
        let (tom, cymbal) = (strike(&mut drums(), TOM, 300), strike(&mut drums(), CYMBAL, 300));
        let both = strike(&mut drums(), TOM | CYMBAL, 300);
        assert!((0..300).all(|i| both[i] == tom[i] + cymbal[i]));
    }

    #[test]
    fn a_drum_is_also_played_by_its_channels_key_and_stops_with_rhythm_mode() {
        let mut fm = drums();
        reg(&mut fm, 0x27, 0x15);
        assert!(peak(&strike(&mut fm, 0, 400)) > 100, "channel 8's key strikes the hi-hat and snare");
        let mut fm = drums();
        strike(&mut fm, TOM, 10);
        reg(&mut fm, 0x0E, 0x04);
        fm.sample();
        assert!(fm.ch[8].ops[0].eg == Eg::Release, "the drum bits only count in rhythm mode");
    }

    /// The chip's samples for a list of register writes (sample, register, value, in order).
    fn run(writes: &[(usize, u8, u8)], n: usize) -> Vec<i32> {
        let mut fm = Fm::default();
        let mut next = writes.iter().peekable();
        (0..n).map(|k| {
            while let Some((_, r, v)) = next.next_if(|w| w.0 <= k) {
                reg(&mut fm, *r, *v);
            }
            fm.sample()
        }).collect()
    }

    /// FM_SCRIPT=<file of "sample register value" lines>, FM_SAMPLES=<how many>: writes the chip's
    /// samples to FM_OUT, a line each, to compare with another model of the chip.
    #[test]
    fn a_script_for_comparing() {
        let Ok(path) = std::env::var("FM_SCRIPT") else { return };
        let writes: Vec<_> = std::fs::read_to_string(path).unwrap().lines().map(|l| {
            let f: Vec<usize> = l.split_whitespace().map(|x| x.parse().unwrap()).collect();
            (f[0], f[1] as u8, f[2] as u8)
        }).collect();
        let n = std::env::var("FM_SAMPLES").unwrap().parse().unwrap();
        let text: String = run(&writes, n).iter().map(|v| format!("{v}\n")).collect();
        std::fs::write(std::env::var("FM_OUT").unwrap(), text).unwrap();
    }

    /// A tune of random register writes, the same every time for a `seed`.
    fn random_writes(seed: u32, drums: bool) -> Vec<(usize, u8, u8)> {
        let mut x = seed;
        let mut next = |below: u32| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            (x >> 8) % below
        };
        let mut at = 3;
        // The drums' switch stays where it is: the one or two samples in which it goes over are
        // not taken apart here.
        let mut writes = vec![(1, 0x0E, if drums { 0x20 } else { 0 })];
        for _ in 0..300 {
            let (r, v) = match next(20) {
                0..=2 => (next(8), next(256)),
                3..=4 if drums => (0x0E, 0x20 | next(32)),
                3..=8 => (0x10 + next(9), next(256)),
                9..=15 => (0x20 + next(9), next(256)),
                _ => (0x30 + next(9), next(256) & 0xF3),
            };
            writes.push((at, r as u8, v as u8));
            at += [1, 1, 2, 5, 40, 300, 900][next(7) as usize];
        }
        writes
    }

    fn fingerprint(s: &[i32]) -> u64 {
        s.iter().fold(0xCBF2_9CE4_8422_2325, |h, v| (h ^ u64::from(*v as u32)).wrapping_mul(0x100_0000_01B3))
    }

    /// Seed, drums, and the fingerprint of 60,000 samples, each the same as Nuked-OPLL's to the
    /// last one (compared on 27 December 2026 with `a_script_for_comparing`).
    const PINNED: [(u32, bool, u64); 4] = [(1, false, 0x156DB2DE246E3FF9), (2, false, 0xEFFC01AB7B579CA2), (3, true, 0xE893CBD91DF5B3A2), (4, true, 0xC88FE34D4166143A)];

    #[test]
    fn random_tunes_come_out_as_the_model_made_from_the_chips_photographs() {
        for (seed, drums, want) in PINNED {
            let writes = random_writes(seed, drums);
            if let Ok(dir) = std::env::var("FM_PINNED_OUT") {
                let text: String = writes.iter().map(|w| format!("{} {} {}\n", w.0, w.1, w.2)).collect();
                std::fs::write(format!("{dir}/pinned{seed}.txt"), text).unwrap();
            }
            let s = run(&writes, 60_000);
            assert!(peak(&s) > 400, "it plays");
            assert_eq!(fingerprint(&s), want, "seed {seed}: {:#X}", fingerprint(&s));
        }
    }

    #[test]
    fn the_highest_notes_of_a_quick_instrument_sound() {
        // The piano's carrier, key scaled to the quickest attack there is (block 7).
        let s = run(&[(1, 0x30, 0x30), (2, 0x10, 0xFF), (3, 0x20, 0x1F)], 400);
        assert!(peak(&s[20..]) > 100, "{}", peak(&s[20..]));
    }

    #[test]
    fn switched_off_it_adds_nothing_but_runs_on() {
        let mut fm = Fm::default();
        let mut out = vec![7i16; 1600];
        fm.mix_into(48_000, &mut out);
        assert!(out.iter().all(|v| *v == 7));
        assert!((820..=830).contains(&fm.pm_phase), "a sixtieth of a second of the chip's samples: {}", fm.pm_phase);
    }

    #[test]
    fn the_rate_is_turned_into_the_outputs_without_new_tones() {
        // A 5 kHz sine through the filter alone: what comes out is that and next to nothing else.
        for rate in [48_000u32, 44_100, 32_000] {
            let mut f = Filter::default();
            f.set(rate);
            let (hz, tau) = (5000.0, 2.0 * std::f64::consts::PI);
            let input = |i: i64| (tau * hz * i as f64 / RATE).sin();
            let worst = (100..4000).map(|o| {
                let t = f64::from(o) * RATE / f64::from(rate);
                let newest = t.floor() as i64;
                let recent: Vec<f32> = (0..TAPS as i64).map(|i| input(newest - (TAPS as i64 - 1) + i) as f32).collect();
                let at = t - (TAPS / 2) as f64;
                (f64::from(f.at(&recent, 0, t.fract())) - (tau * hz * at / RATE).sin()).abs()
            }).fold(0.0, f64::max);
            assert!(worst < 0.002, "{rate}: {worst}");
        }
    }
}
