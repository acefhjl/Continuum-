//! The Super Game Boy's own sound: the effects a game asks for with the SOUND command, and the
//! music and sound programs it sends with SOU_TRN, played by the Super NES's sound unit
//! (`spc700.rs`, `sdsp.rs`) and mixed in with the Game Boy's own channels.
//!
//! On the console the unit runs a program and a set of recorded sounds that are part of the
//! Super Game Boy cartridge. Neither is here, because they are Nintendo's. What is:
//!
//! - a game's own sound program (SOU_TRN with a start address in it) is run for real, and hears
//!   the SOUND command through its four ports;
//! - a game's music (the score format of Nintendo's sound driver, at $2B00) is played by a player
//!   written for this, with the game's own recorded sounds where it sent any and plain waveforms
//!   made here where it did not;
//! - the 48 short effects and the 25 long ones are made up here from those waveforms after what
//!   the published list calls them. They are stand-ins, not the originals.

use serde::{Deserialize, Serialize};

use crate::sdsp::{self, Dsp};
use crate::spc700::Spc;

/// Where things are in the unit's memory (the Super Game Boy's published map).
const PROGRAM: u16 = 0x0400;
const SCORE: u16 = 0x2B00;
const DIRECTORY: u16 = 0x4B00;
const INSTRUMENTS: u16 = 0x4C30;
/// Our own waveforms: in the program area, which only a game's own program uses, and at the end
/// of the directory, where a game's own recordings are not.
const OWN_WAVES: u16 = 0x0500;
const OWN_FROM: u8 = 64;

/// The chip's samples a second.
const CHIP_HZ: u32 = 32_000;
/// Samples between two steps of the player: 2 ms, the driver's own clock.
const STEP: u8 = 64;
/// The voices effects take from the music.
const VOICE_A: usize = 7;
const VOICE_B: usize = 6;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
enum Program {
    /// The player in here.
    #[default]
    Own,
    /// What the game sent.
    Game,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Sound {
    ram: Vec<u8>,
    spc: Spc,
    dsp: Dsp,
    program: Program,
    /// Something was asked for: until then the unit costs nothing.
    awake: bool,
    /// The game has sent a sound program, or part of one.
    program_sent: bool,
    step: u8,
    effects: [Playing; 2],
    music: Music,
    /// The last four samples, oldest first, and how far past the second one the output is.
    near: [(i16, i16); 4],
    part: u32,
}

/// One effect under way.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
struct Playing {
    /// 1 on; 0 none.
    number: u8,
    piece: u8,
    /// Player steps into the piece.
    at: u16,
    pitch: u8,
    volume: u8,
}

/// A piece of an effect: a waveform going from one pitch and loudness to another.
#[derive(Clone, Copy)]
struct Piece {
    wave: Wave,
    hz: (u16, u16),
    loud: (u8, u8),
    ms: u16,
}

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
enum Wave {
    Sine,
    Square,
    Thin,
    Triangle,
    Saw,
    Noise,
    /// A short stretch of noise going round, which has a pitch of its own.
    Rattle,
}

const WAVES: [Wave; 7] = [Wave::Sine, Wave::Square, Wave::Thin, Wave::Triangle, Wave::Saw, Wave::Noise, Wave::Rattle];

impl Wave {
    fn samples(self) -> Vec<i16> {
        let turn = |f: &dyn Fn(f64) -> f64| (0..32).map(|i| (f((f64::from(i) + 0.5) / 32.0) * 14_000.0) as i16).collect();
        match self {
            Wave::Sine => turn(&|x| (x * std::f64::consts::TAU).sin()),
            Wave::Square => turn(&|x| if x < 0.5 { 0.7 } else { -0.7 }),
            Wave::Thin => turn(&|x| if x < 0.125 { 0.9 } else { -0.25 }),
            Wave::Triangle => turn(&|x| 1.0 - 4.0 * (x - 0.5).abs()),
            Wave::Saw => turn(&|x| 0.8 * (1.0 - 2.0 * x)),
            Wave::Noise | Wave::Rattle => {
                let mut r = 0x1D2Bu16;
                (0..if self == Wave::Noise { 4096 } else { 128 })
                    .map(|_| {
                        let bit = (r ^ r >> 2 ^ r >> 3 ^ r >> 5) & 1;
                        r = r >> 1 | bit << 15;
                        (r as i16) / 3
                    })
                    .collect()
            }
        }
    }

    /// The chip's pitch for a frequency: for noise, of the changes of its level.
    fn pitch(self, hz: f64) -> u16 {
        let per_turn = if matches!(self, Wave::Noise | Wave::Rattle) { 1.0 } else { 32.0 };
        (hz * per_turn * 4096.0 / 32_000.0).clamp(0.0, 16_383.0) as u16
    }
}

const fn p(wave: Wave, from: u16, to: u16, loud: u8, then: u8, ms: u16) -> Piece {
    Piece { wave, hz: (from, to), loud: (loud, then), ms }
}

/// The short effects, 1 to 48, each named as the published list does.
#[rustfmt::skip]
fn short_effect(n: u8) -> &'static [Piece] {
    use Wave::*;
    match n {
        0x01 => const { &[p(Sine, 1047, 1047, 90, 80, 70), p(Sine, 2093, 2093, 110, 0, 700)] }, // the start-up chime
        0x02 => const { &[p(Square, 523, 523, 80, 60, 160), p(Square, 415, 415, 80, 60, 160), p(Square, 349, 349, 80, 60, 160), p(Square, 262, 247, 80, 0, 600)] }, // game over
        0x03 => const { &[p(Sine, 1400, 180, 100, 30, 220), p(Noise, 2000, 800, 60, 0, 60)] }, // drop
        0x04 => const { &[p(Square, 988, 988, 70, 70, 60), p(Square, 1319, 1319, 70, 0, 200)] }, // OK, A
        0x05 => const { &[p(Sine, 1319, 1319, 90, 80, 60), p(Sine, 1760, 1760, 90, 0, 240)] }, // OK, B
        0x06 => const { &[p(Square, 1175, 1175, 70, 0, 70)] }, // select, A
        0x07 => const { &[p(Sine, 1568, 1568, 90, 0, 80)] }, // select, B
        0x08 => const { &[p(Thin, 880, 1175, 80, 0, 60)] }, // select, C
        0x09 => const { &[p(Saw, 130, 130, 90, 90, 130), p(Saw, 110, 110, 0, 0, 40), p(Saw, 110, 110, 90, 0, 300)] }, // a mistake
        0x0A => const { &[p(Sine, 1319, 1319, 90, 90, 50), p(Sine, 1568, 1568, 90, 90, 50), p(Sine, 2093, 2093, 90, 0, 250)] }, // catching an item
        0x0B => const { &[p(Saw, 620, 760, 50, 60, 250), p(Saw, 700, 560, 60, 40, 200), p(Saw, 600, 820, 60, 0, 300)] }, // a gate squeaks
        0x0C => const { &[p(Noise, 5000, 800, 100, 0, 350)] }, // explosion, small
        0x0D => const { &[p(Noise, 4000, 500, 115, 0, 700)] }, // medium
        0x0E => const { &[p(Noise, 3200, 250, 127, 0, 1400)] }, // large
        0x0F => const { &[p(Square, 900, 200, 90, 40, 120), p(Noise, 6000, 2000, 80, 0, 140)] }, // attacked, A
        0x10 => const { &[p(Thin, 1200, 150, 100, 30, 160), p(Noise, 4000, 1000, 80, 0, 180)] }, // attacked, B
        0x11 => const { &[p(Noise, 3500, 900, 110, 0, 90)] }, // a hit, A
        0x12 => const { &[p(Noise, 2200, 500, 120, 0, 130)] }, // a hit, B
        0x13 => const { &[p(Noise, 4000, 9000, 5, 60, 500), p(Noise, 9000, 5000, 60, 0, 200)] }, // a breath in air
        0x14 => const { &[p(Noise, 2000, 11000, 60, 90, 300), p(Noise, 11000, 4000, 90, 0, 500)] }, // a rocket shot, A
        0x15 => const { &[p(Noise, 1500, 7000, 80, 100, 400), p(Noise, 7000, 1500, 100, 0, 700)] }, // a rocket shot, B
        0x16 => const { &[p(Sine, 400, 900, 80, 60, 70), p(Sine, 500, 1200, 80, 60, 70), p(Sine, 650, 1600, 80, 0, 90)] }, // a bubble
        0x17 => const { &[p(Square, 300, 900, 80, 0, 200)] }, // a jump
        0x18 => const { &[p(Square, 450, 1500, 80, 0, 130)] }, // a fast jump
        0x19 => const { &[p(Noise, 1000, 9000, 40, 110, 900), p(Noise, 9000, 14000, 110, 0, 900)] }, // a jet takes off
        0x1A => const { &[p(Noise, 12000, 3000, 30, 110, 900), p(Noise, 3000, 600, 110, 0, 900)] }, // and lands
        0x1B => const { &[p(Rattle, 26000, 15000, 110, 40, 70), p(Rattle, 20000, 9000, 70, 0, 220)] }, // a cup breaks
        0x1C => const { &[p(Rattle, 32000, 24000, 120, 60, 90), p(Rattle, 30000, 14000, 90, 0, 450)] }, // glass breaks
        0x1D => const { &[p(Square, 523, 523, 80, 70, 70), p(Square, 659, 659, 80, 70, 70), p(Square, 784, 784, 80, 70, 70), p(Square, 1047, 1047, 80, 0, 350)] }, // level up
        0x1E => const { &[p(Noise, 7000, 12000, 80, 60, 250), p(Noise, 12000, 14000, 60, 0, 120)] }, // air let in
        0x1F => const { &[p(Noise, 4000, 14000, 20, 100, 90), p(Noise, 14000, 6000, 100, 0, 110)] }, // a sword
        0x20 => const { &[p(Sine, 900, 300, 70, 40, 90), p(Noise, 6000, 3000, 70, 0, 500)] }, // water falls
        0x21 => const { &[p(Noise, 1800, 3000, 90, 60, 200), p(Noise, 2600, 1500, 90, 60, 200), p(Noise, 2000, 900, 90, 0, 400)] }, // fire
        0x22 => const { &[p(Noise, 1800, 700, 120, 80, 250), p(Noise, 1400, 500, 120, 60, 250), p(Noise, 1000, 250, 110, 0, 700)] }, // a wall comes down
        0x23 => const { &[p(Square, 880, 880, 70, 60, 60), p(Square, 587, 587, 70, 0, 130)] }, // cancel
        0x24 => const { &[p(Noise, 2200, 1200, 80, 0, 50), p(Noise, 1000, 1000, 0, 0, 130), p(Noise, 1800, 1000, 80, 0, 50)] }, // walking
        0x25 => const { &[p(Rattle, 16000, 14000, 110, 0, 160)] }, // a strike blocked
        0x26 => const { &[p(Sine, 500, 1000, 60, 80, 250), p(Sine, 1000, 500, 80, 0, 250)] }, // a picture floats in and out
        0x27 => const { &[p(Sine, 220, 880, 5, 90, 700), p(Sine, 880, 880, 90, 0, 200)] }, // fade in
        0x28 => const { &[p(Sine, 880, 220, 90, 0, 900)] }, // fade out
        0x29 => const { &[p(Triangle, 400, 1200, 100, 40, 180)] }, // a window opens
        0x2A => const { &[p(Triangle, 1200, 400, 100, 0, 180)] }, // and closes
        0x2B => const { &[p(Saw, 2400, 300, 110, 80, 500), p(Saw, 300, 120, 80, 0, 400)] }, // a big laser
        0x2C => const { &[p(Noise, 700, 900, 100, 100, 700), p(Noise, 500, 200, 120, 0, 250)] }, // a stone gate
        0x2D => const { &[p(Sine, 300, 2400, 70, 90, 350), p(Sine, 2400, 300, 90, 60, 250), p(Sine, 300, 3000, 60, 0, 350)] }, // teleporting
        0x2E => const { &[p(Noise, 14000, 5000, 127, 60, 120), p(Noise, 3000, 300, 110, 0, 1100)] }, // lightning
        0x2F => const { &[p(Noise, 350, 500, 100, 127, 700), p(Noise, 500, 200, 127, 0, 1100)] }, // an earthquake
        0x30 => const { &[p(Saw, 3000, 700, 90, 0, 220)] }, // a small laser
        _ => &[],
    }
}

/// The long effects, 1 to 25, which go round until they are stopped.
#[rustfmt::skip]
fn long_effect(n: u8) -> &'static [Piece] {
    use Wave::*;
    match n {
        0x01 => const { &[p(Noise, 7000, 9000, 30, 45, 90), p(Noise, 9000, 7000, 45, 25, 80)] }, // applause, a few
        0x02 => const { &[p(Noise, 7000, 9500, 50, 65, 70), p(Noise, 9500, 7000, 65, 45, 60)] }, // some
        0x03 => const { &[p(Noise, 7500, 10000, 80, 95, 50), p(Noise, 10000, 7500, 95, 75, 50)] }, // many
        0x04 => const { &[p(Noise, 1200, 2600, 40, 80, 1300), p(Noise, 2600, 1200, 80, 40, 1500)] }, // wind
        0x05 => const { &[p(Noise, 13000, 14000, 55, 60, 400), p(Noise, 14000, 13000, 60, 55, 400)] }, // rain
        0x06 => const { &[p(Noise, 9000, 13000, 80, 100, 700), p(Noise, 13000, 9000, 100, 80, 700)] }, // a storm
        0x07 => const { &[p(Noise, 2000, 5000, 70, 110, 900), p(Noise, 5000, 2000, 110, 70, 900), p(Noise, 1500, 300, 127, 60, 900)] }, // with wind and thunder
        0x08 => const { &[p(Noise, 14000, 4000, 120, 50, 120), p(Noise, 2500, 300, 110, 0, 1100), p(Noise, 1000, 1000, 0, 0, 900)] }, // lightning
        0x09 => const { &[p(Noise, 300, 550, 110, 127, 250), p(Noise, 550, 300, 127, 110, 250)] }, // an earthquake
        0x0A => const { &[p(Noise, 600, 1400, 100, 127, 300), p(Noise, 1400, 600, 127, 100, 350)] }, // an avalanche
        0x0B => const { &[p(Noise, 2000, 7000, 10, 90, 1600), p(Noise, 7000, 2500, 90, 10, 2000)] }, // a wave
        0x0C => const { &[p(Noise, 4500, 5500, 50, 60, 300), p(Noise, 5500, 4500, 60, 50, 350)] }, // a river
        0x0D => const { &[p(Noise, 6000, 7000, 95, 105, 300), p(Noise, 7000, 6000, 105, 95, 300)] }, // a waterfall
        0x0E => const { &[p(Square, 900, 1200, 60, 0, 50), p(Square, 900, 900, 0, 0, 60)] }, // somebody small running
        0x0F => const { &[p(Noise, 1500, 700, 100, 0, 60), p(Noise, 1000, 1000, 0, 0, 60), p(Noise, 1300, 600, 100, 0, 60), p(Noise, 1000, 1000, 0, 0, 170)] }, // a horse running
        0x10 => const { &[p(Square, 880, 880, 80, 80, 250), p(Square, 660, 660, 80, 80, 250)] }, // a warning
        0x11 => const { &[p(Saw, 90, 130, 40, 110, 1200), p(Saw, 130, 85, 110, 40, 1000)] }, // a car coming
        0x12 => const { &[p(Noise, 6000, 7500, 90, 100, 500), p(Noise, 7500, 6000, 100, 90, 500)] }, // a jet flying
        0x13 => const { &[p(Sine, 700, 1100, 80, 80, 120), p(Sine, 1100, 700, 80, 80, 120)] }, // a flying saucer
        0x14 => const { &[p(Saw, 180, 900, 60, 70, 60), p(Saw, 900, 180, 70, 60, 60)] }, // electric waves
        0x15 => const { &[p(Square, 1568, 1568, 70, 30, 40), p(Square, 1568, 1568, 0, 0, 30)] }, // the score counting up
        0x16 => const { &[p(Noise, 1500, 2500, 70, 90, 180), p(Noise, 2500, 1300, 90, 60, 220)] }, // fire
        0x17 => const { &[p(Rattle, 24000, 14000, 100, 0, 40), p(Rattle, 1000, 1000, 0, 0, 80), p(Rattle, 18000, 10000, 100, 0, 50), p(Rattle, 1000, 1000, 0, 0, 600)] }, // a shutter
        0x18 => const { &[p(Saw, 130, 140, 70, 80, 300), p(Saw, 196, 190, 80, 70, 300)] }, // a voice-like hum
        0x19 => const { &[p(Triangle, 523, 523, 90, 60, 150), p(Triangle, 659, 659, 90, 60, 150), p(Triangle, 784, 784, 90, 60, 150), p(Triangle, 659, 659, 90, 60, 150)] }, // a title on show
        _ => &[],
    }
}

/// One of the eight tracks of a piece of music.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Track {
    at: u16,
    /// Beats left of the note, and beats until it is let go.
    left: u8,
    hold: u8,
    length: u8,
    /// How much of a note is held, and how hard it is struck, in 256ths.
    quant: u8,
    strike: u8,
    instrument: u8,
    volume: Slide,
    pan: Slide,
    transpose: i8,
    tuning: u8,
    /// Pitch in 256ths of a half tone, and where it is sliding to.
    pitch: i32,
    slide_to: i32,
    slide_by: i32,
    slide_wait: u8,
    /// Every note starts off pitch and comes to it, or leaves it: beats to wait, beats it takes,
    /// half tones, and whether it comes to the note.
    bend: (u8, u8, i8, bool),
    vibrato: (u8, u8, u8),
    tremolo: (u8, u8, u8),
    /// Beats into the note, for those two.
    age: u8,
    phase: u8,
    /// A subroutine: where to go back to, where it starts, and turns left.
    back: u16,
    again: u16,
    turns: u8,
    sounding: bool,
}

/// A value moving to another over some beats, in 256ths.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
struct Slide {
    now: i32,
    by: i32,
    to: i32,
    left: u8,
}

impl Slide {
    fn set(&mut self, v: u8) {
        *self = Slide { now: i32::from(v) << 8, ..Slide::default() };
    }

    fn go(&mut self, beats: u8, to: u8) {
        self.to = i32::from(to) << 8;
        self.left = beats.max(1);
        self.by = (self.to - self.now) / i32::from(self.left);
    }

    fn beat(&mut self) {
        if self.left > 0 {
            self.left -= 1;
            self.now = if self.left == 0 { self.to } else { self.now + self.by };
        }
    }

    fn get(&self) -> i32 {
        self.now >> 8
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Music {
    playing: bool,
    /// The next entry of the list of patterns, and turns left of its loop.
    list: u16,
    turns: u8,
    tracks: [Track; 8],
    tempo: Slide,
    volume: Slide,
    transpose: i8,
    beat: u16,
    drums_from: u8,
    echo: u8,
    echo_left: Slide,
    echo_right: Slide,
}

/// The driver's tables: how much of a note is held, how hard it is struck, and the two sides of
/// each of the 21 places from right to left.
const HOLDS: [u8; 8] = [0x32, 0x65, 0x7F, 0x98, 0xB2, 0xCB, 0xE5, 0xFC];
const STRIKES: [u8; 16] = [0x19, 0x32, 0x4C, 0x65, 0x72, 0x7F, 0x8C, 0x98, 0xA5, 0xB2, 0xBF, 0xCB, 0xD8, 0xE5, 0xF2, 0xFC];
const SIDES: [u8; 21] = [
    0x00, 0x01, 0x03, 0x07, 0x0D, 0x15, 0x1E, 0x29, 0x34, 0x42, 0x51, 0x5E, 0x67, 0x6E, 0x73, 0x77, 0x7A, 0x7C, 0x7D, 0x7E, 0x7F,
];
/// Bytes after each command from $E0 on.
const ARGUMENTS: [u8; 32] = [1, 1, 2, 3, 0, 1, 2, 1, 2, 1, 1, 3, 0, 1, 2, 3, 1, 3, 3, 0, 1, 3, 0, 3, 3, 3, 1, 2, 0, 0, 0, 0];
/// The echo filters a score picks from: none, and three duller or sharper ones.
const FILTERS: [[i8; 8]; 4] = [
    [0x7F, 0, 0, 0, 0, 0, 0, 0],
    [0x58, -0x41, -0x25, -0x10, -2, 7, 0xC, 0xC],
    [0xC, 0x21, 0x2B, 0x2B, 0x13, -2, -0xD, -7],
    [0x34, 0x33, 0, -0x27, -0x1B, 1, -4, -0x15],
];

impl Default for Sound {
    fn default() -> Self {
        Sound {
            ram: vec![0; 0x10000], spc: Spc::default(), dsp: Dsp::default(), program: Program::Own, awake: false, program_sent: false,
            step: 0, effects: Default::default(), music: Music::default(), near: Default::default(), part: 0,
        }
    }
}

impl Sound {
    /// The unit as the console has it once it is on: the waveforms in place and the chip on.
    fn wake(&mut self) {
        if self.awake {
            return;
        }
        self.awake = true;
        self.place_waves();
        // Instruments for a score that brings none, going round the waveforms: each fades the way
        // a struck string does, and is in tune (32 samples a turn at 2.0: note $24 is middle C).
        for i in 0..64usize {
            let wave = [Wave::Square, Wave::Triangle, Wave::Thin, Wave::Sine, Wave::Saw, Wave::Triangle, Wave::Noise, Wave::Rattle][i % 8];
            let drum = matches!(wave, Wave::Noise | Wave::Rattle);
            let entry = usize::from(INSTRUMENTS) + i * 6;
            let bytes = [OWN_FROM + wave as u8, 0xFE, if drum { 0x12 } else { 0x6C }, 0, if drum { 4 } else { 2 }, 0];
            self.ram[entry..entry + 6].copy_from_slice(&bytes);
        }
        self.set_up_chip();
    }

    /// Our waveforms and their places in the directory, again after a game has written there.
    fn place_waves(&mut self) {
        let mut at = OWN_WAVES;
        for (i, wave) in WAVES.iter().enumerate() {
            let packed = sdsp::pack(&wave.samples(), true);
            let entry = usize::from(DIRECTORY) + (usize::from(OWN_FROM) + i) * 4;
            // Where it starts, and where it goes round to.
            self.ram[entry..entry + 2].copy_from_slice(&at.to_le_bytes());
            self.ram[entry + 2..entry + 4].copy_from_slice(&at.to_le_bytes());
            self.ram[usize::from(at)..usize::from(at) + packed.len()].copy_from_slice(&packed);
            at += packed.len() as u16;
        }
    }

    fn set_up_chip(&mut self) {
        self.dsp = Dsp::default();
        for (reg, v) in [(sdsp::FLG, 0x20), (sdsp::DIR, (DIRECTORY >> 8) as u8), (sdsp::MVOLL, 0x7F), (sdsp::MVOLR, 0x7F), (sdsp::ESA, 0xF0)] {
            self.dsp.write(reg, v);
        }
        self.music = Music::default();
        self.effects = Default::default();
    }

    /// The SOUND command's four bytes: a short effect, a long one, how high and how loud each is,
    /// and a piece of the score.
    pub fn command(&mut self, short: u8, long: u8, how: u8, score: u8) {
        self.wake();
        self.spc.to_spc = [score, short, long, how];
        if self.program == Program::Game {
            return;
        }
        for (i, (number, how)) in [(short, how), (long, how >> 4)].into_iter().enumerate() {
            let known = if i == 0 { !short_effect(number).is_empty() } else { !long_effect(number).is_empty() };
            if known {
                self.effects[i] = Playing { number, piece: 0, at: 0, pitch: how & 3, volume: how >> 2 & 3 };
                self.begin_piece(i);
            } else if number & 0x80 != 0 {
                self.stop_effect(i);
            }
        }
        match score {
            0 => {}
            0x80.. => self.stop_music(),
            n => self.start_music(n),
        }
    }

    /// SOU_TRN: 4 KiB off the screen, as blocks of a length, a place and that many bytes. A
    /// length of 0 ends them, and its place is where the sound program starts.
    pub fn transfer(&mut self, data: &[u8]) {
        self.wake();
        self.receive(data);
        if self.program == Program::Own {
            self.place_waves();
        }
    }

    fn receive(&mut self, data: &[u8]) {
        let mut rest = data;
        while let [a, b, c, d, more @ ..] = rest {
            let (len, to) = (usize::from(u16::from_le_bytes([*a, *b])), u16::from_le_bytes([*c, *d]));
            if len == 0 {
                // A score ends with the start of the cartridge's own program, which is the player
                // here, so only a game that has sent something to run there gets it run.
                let there = self.ram[usize::from(to)..].iter().take(16).any(|b| *b != 0);
                if to >= 0x200 && there && (self.program_sent || !(PROGRAM..SCORE).contains(&to)) {
                    self.start_program(to);
                }
                return;
            }
            let Some(bytes) = more.get(..len) else { return };
            for (i, v) in bytes.iter().enumerate() {
                let at = to.wrapping_add(i as u16);
                self.ram[usize::from(at)] = *v;
            }
            self.program_sent |= (PROGRAM..SCORE).contains(&to);
            // New music under the old would be read half way through.
            if (SCORE..DIRECTORY).contains(&to) && self.program == Program::Own {
                self.stop_music();
            }
            rest = &more[len..];
        }
    }

    /// A sound unit from a save state, if its parts are the size they have to be.
    pub fn checked(self) -> Result<Self, String> {
        if self.ram.len() == 0x10000 && self.dsp.whole() && self.step < STEP {
            Ok(self)
        } else {
            Err("this save state is damaged".into())
        }
    }

    fn start_program(&mut self, at: u16) {
        self.program = Program::Game;
        self.dsp = Dsp::default();
        self.music = Music::default();
        self.effects = Default::default();
        self.spc.start(at);
    }

    /// Adds the unit's sound to the console's, a stereo pair at a time.
    /// The unit runs the same when it is not `mute`d as when it is.
    pub fn mix(&mut self, samples: &mut [i16], hz: u32, mute: bool) {
        if !self.awake || hz == 0 {
            return;
        }
        for pair in samples.chunks_exact_mut(2) {
            self.part += CHIP_HZ;
            while self.part >= hz {
                self.part -= hz;
                self.near.rotate_left(1);
                self.near[3] = self.next_sample();
            }
            if mute {
                continue;
            }
            let x = self.part as f32 / hz as f32;
            let between = |side: fn(&(i16, i16)) -> i16| {
                let [a, b, c, d] = [0, 1, 2, 3].map(|i| f32::from(side(&self.near[i])));
                // A cubic through the middle two that leaves each in the direction of its neighbours.
                b + 0.5 * x * (c - a + x * (2.0 * a - 5.0 * b + 4.0 * c - d + x * (3.0 * (b - c) + d - a)))
            };
            pair[0] = (f32::from(pair[0]) + between(|s| s.0)).clamp(-32768.0, 32767.0) as i16;
            pair[1] = (f32::from(pair[1]) + between(|s| s.1)).clamp(-32768.0, 32767.0) as i16;
        }
    }

    fn next_sample(&mut self) -> (i16, i16) {
        match self.program {
            Program::Game => self.spc.run_sample(&mut self.ram, &mut self.dsp),
            Program::Own => {
                self.step += 1;
                if self.step == STEP {
                    self.step = 0;
                    self.step_effects();
                    self.step_music();
                } else if !self.music.playing && self.effects.iter().all(|e| e.number == 0) && self.dsp.quiet() {
                    return (0, 0);
                }
            }
        }
        self.dsp.sample(&mut self.ram)
    }

    fn voice(&mut self, voice: usize, reg: u8, v: u8) {
        self.dsp.write((voice as u8) << 4 | reg, v);
    }

    fn set_pitch(&mut self, voice: usize, pitch: u16) {
        let [low, high] = pitch.min(0x3FFF).to_le_bytes();
        self.voice(voice, 2, low);
        self.voice(voice, 3, high);
    }

    fn key(&mut self, voice: usize, on: bool) {
        let kof = self.dsp.read(sdsp::KOF);
        let bit = 1 << voice;
        self.dsp.write(sdsp::KOF, if on { kof & !bit } else { kof | bit });
        if on {
            // Several notes can start in one step.
            let kon = self.dsp.keyed() | bit;
            self.dsp.write(sdsp::KON, kon);
        }
    }

    // ------------------------------------------------------------ the effects

    fn piece(&self, i: usize) -> Option<Piece> {
        let e = &self.effects[i];
        let all = if i == 0 { short_effect(e.number) } else { long_effect(e.number) };
        all.get(usize::from(e.piece)).copied()
    }

    fn begin_piece(&mut self, i: usize) {
        let Some(piece) = self.piece(i) else { return };
        let voice = [VOICE_A, VOICE_B][i];
        self.voice(voice, 4, OWN_FROM + piece.wave as u8);
        self.voice(voice, 5, 0);
        self.voice(voice, 7, 0x7F);
        self.shape_effect(i);
        self.key(voice, true);
    }

    fn shape_effect(&mut self, i: usize) {
        let Some(piece) = self.piece(i) else { return };
        let e = self.effects[i];
        let through = f64::from(e.at) * 2.0 / f64::from(piece.ms);
        let mix = |a: f64, b: f64| a + (b - a) * through.min(1.0);
        // The highest of the four pitches is the one an effect is made for; the others go down
        // by a third at a time.
        let hz = mix(f64::from(piece.hz.0), f64::from(piece.hz.1)) * 2f64.powf((f64::from(e.pitch) - 3.0) / 3.0);
        let loud = mix(f64::from(piece.loud.0), f64::from(piece.loud.1)) * [1.0, 0.66, 0.4, 0.0][usize::from(e.volume)];
        let voice = [VOICE_A, VOICE_B][i];
        self.set_pitch(voice, piece.wave.pitch(hz));
        self.voice(voice, 0, (loud * 0.8) as u8);
        self.voice(voice, 1, (loud * 0.8) as u8);
    }

    fn step_effects(&mut self) {
        for i in 0..2 {
            let Some(piece) = self.piece(i) else { continue };
            self.effects[i].at += 1;
            if self.effects[i].at * 2 < piece.ms {
                self.shape_effect(i);
                continue;
            }
            self.effects[i].at = 0;
            self.effects[i].piece += 1;
            if self.piece(i).is_none() {
                if i == 0 {
                    self.stop_effect(0);
                    continue;
                }
                self.effects[i].piece = 0;
            }
            // The same waveform goes on without a break.
            if self.piece(i).is_some_and(|next| next.wave == piece.wave) {
                self.shape_effect(i);
            } else {
                self.begin_piece(i);
            }
        }
    }

    fn stop_effect(&mut self, i: usize) {
        if self.effects[i].number != 0 {
            self.effects[i] = Playing::default();
            self.key([VOICE_A, VOICE_B][i], false);
        }
    }

    /// An effect has this voice, so the music's part on it is not heard.
    fn taken(&self, voice: usize) -> bool {
        (voice == VOICE_A && self.effects[0].number != 0) || (voice == VOICE_B && self.effects[1].number != 0)
    }

    // ------------------------------------------------------------ the music

    fn word(&self, at: u16) -> u16 {
        u16::from_le_bytes([self.ram[usize::from(at)], self.ram[usize::from(at.wrapping_add(1))]])
    }

    fn start_music(&mut self, n: u8) {
        let list = self.word(SCORE + u16::from(n - 1) * 2);
        self.stop_music();
        if !(0x200..0xFF00).contains(&list) {
            return;
        }
        let m = &mut self.music;
        *m = Music { playing: true, list, ..Music::default() };
        m.tempo.set(0x20);
        m.volume.set(0xC0);
        m.beat = 0xFF;
        for t in &mut m.tracks {
            t.volume.set(0xFF);
            t.pan.set(10);
            (t.length, t.quant, t.strike) = (24, 0xFC, 0xFC);
        }
        self.next_pattern();
    }

    fn stop_music(&mut self) {
        if self.music.playing {
            self.music.playing = false;
            for v in 0..8 {
                if !self.taken(v) {
                    self.key(v, false);
                }
            }
            for reg in [sdsp::EVOLL, sdsp::EVOLR, sdsp::EFB, sdsp::EON] {
                self.dsp.write(reg, 0);
            }
            self.dsp.write(sdsp::FLG, 0x20);
        }
    }

    /// The next entry of the list: a pattern's eight tracks, a loop, or the end.
    fn next_pattern(&mut self) {
        for _ in 0..64 {
            let entry = self.word(self.music.list);
            self.music.list = self.music.list.wrapping_add(2);
            match entry {
                0 => break,
                0x01..=0xFF => {
                    let to = self.word(self.music.list);
                    self.music.list = self.music.list.wrapping_add(2);
                    // $80 and up go round for ever; the rest that many times.
                    if entry >= 0x82 {
                        self.music.list = to;
                    } else if entry < 0x80 {
                        self.music.turns = if self.music.turns == 0 { entry as u8 } else { self.music.turns - 1 };
                        if self.music.turns != 0 {
                            self.music.list = to;
                        }
                    } else {
                        // Running on fast, on and off: no place follows.
                        self.music.list = self.music.list.wrapping_sub(2);
                    }
                }
                _ => {
                    for i in 0..8u16 {
                        let at = self.word(entry.wrapping_add(i * 2));
                        let t = &mut self.music.tracks[usize::from(i)];
                        (t.at, t.left, t.turns) = (at, 0, 0);
                    }
                    if self.music.tracks.iter().any(|t| t.at != 0) {
                        return;
                    }
                    break;
                }
            }
        }
        self.stop_music();
    }

    fn step_music(&mut self) {
        if !self.music.playing {
            return;
        }
        self.music.beat += self.music.tempo.get() as u16;
        if self.music.beat >= 0x100 {
            self.music.beat &= 0xFF;
            // A pattern that ends where it starts goes straight on to the next.
            for _ in 0..16 {
                if self.beat() {
                    return;
                }
            }
            self.stop_music();
        }
    }

    /// One beat of every track. False when the pattern ended instead.
    fn beat(&mut self) -> bool {
        for i in 0..8 {
            if self.music.tracks[i].at == 0 {
                continue;
            }
            if self.music.tracks[i].left > 0 {
                self.music.tracks[i].left -= 1;
            }
            if self.music.tracks[i].left == 0 {
                if !self.read_track(i) {
                    // The first track to end ends the pattern, for all of them.
                    self.next_pattern();
                    return !self.music.playing;
                }
            } else {
                let t = &mut self.music.tracks[i];
                t.age = t.age.saturating_add(1);
                if t.hold > 0 {
                    t.hold -= 1;
                    if t.hold == 0 && t.sounding && !self.tie_follows(i) {
                        self.music.tracks[i].sounding = false;
                        if !self.taken(i) {
                            self.key(i, false);
                        }
                    }
                }
            }
        }
        let m = &mut self.music;
        for s in [&mut m.tempo, &mut m.volume, &mut m.echo_left, &mut m.echo_right] {
            s.beat();
        }
        for i in 0..8 {
            self.shape_track(i);
        }
        let (left, right) = (self.music.echo_left.get() as u8, self.music.echo_right.get() as u8);
        self.dsp.write(sdsp::EVOLL, left);
        self.dsp.write(sdsp::EVOLR, right);
        true
    }

    /// The note goes on into a tie, so it is not let go.
    fn tie_follows(&self, i: usize) -> bool {
        let mut at = self.music.tracks[i].at;
        for _ in 0..32 {
            match self.ram[usize::from(at)] {
                0xC8 => return true,
                0x01..=0x7F => at = at.wrapping_add(1),
                c @ 0xE0..=0xFF if c != 0xEF => at = at.wrapping_add(1 + u16::from(ARGUMENTS[usize::from(c - 0xE0)])),
                _ => return false,
            }
        }
        false
    }

    /// Reads a track up to its next note. False at its end.
    fn read_track(&mut self, i: usize) -> bool {
        // A track that never comes to a note would be read for ever.
        for _ in 0..1024 {
            let t = &mut self.music.tracks[i];
            let v = self.ram[usize::from(t.at)];
            t.at = t.at.wrapping_add(1);
            match v {
                0 => {
                    if t.turns == 0 {
                        return false;
                    }
                    t.turns -= 1;
                    t.at = if t.turns == 0 { t.back } else { t.again };
                }
                0x01..=0x7F => {
                    t.length = v;
                    let next = self.ram[usize::from(t.at)];
                    if next < 0x80 {
                        t.at = t.at.wrapping_add(1);
                        t.quant = HOLDS[usize::from(next >> 4)];
                        t.strike = STRIKES[usize::from(next & 0xF)];
                    }
                }
                0x80..=0xDF => {
                    t.left = t.length;
                    t.hold = 0;
                    if v != 0xC9 {
                        t.hold = ((u16::from(t.length) * u16::from(t.quant)) >> 8).clamp(1, u16::from(t.length.max(1))) as u8;
                    }
                    match v {
                        0xC8 => {}
                        0xC9 => {
                            if std::mem::take(&mut t.sounding) && !self.taken(i) {
                                self.key(i, false);
                            }
                        }
                        0xCA.. => {
                            let drum = v - 0xCA + self.music.drums_from;
                            self.music.tracks[i].instrument = drum;
                            self.strike(i, 0x24);
                        }
                        _ => self.strike(i, v & 0x7F),
                    }
                    return true;
                }
                _ => {
                    let n = u16::from(ARGUMENTS[usize::from(v - 0xE0)]);
                    let args = [0, 1, 2].map(|k: u16| self.ram[usize::from(t.at.wrapping_add(k))]);
                    t.at = t.at.wrapping_add(n);
                    self.track_command(i, v, args);
                }
            }
        }
        false
    }

    fn track_command(&mut self, i: usize, command: u8, [a, b, c]: [u8; 3]) {
        let m = &mut self.music;
        let t = &mut m.tracks[i];
        match command {
            0xE0 => t.instrument = if a & 0x80 != 0 { (a - 0x80).wrapping_add(m.drums_from) } else { a },
            0xE1 => t.pan.set(a & 0x1F),
            0xE2 => t.pan.go(a, b & 0x1F),
            0xE3 => t.vibrato = (a, b, c),
            0xE4 => t.vibrato = (0, 0, 0),
            0xE5 => m.volume.set(a),
            0xE6 => m.volume.go(a, b),
            0xE7 => m.tempo.set(a),
            0xE8 => m.tempo.go(a, b),
            0xE9 => m.transpose = a as i8,
            0xEA => t.transpose = a as i8,
            0xEB => t.tremolo = (a, b, c),
            0xEC => t.tremolo = (0, 0, 0),
            0xED => t.volume.set(a),
            0xEE => t.volume.go(a, b),
            0xEF => {
                (t.back, t.again, t.turns) = (t.at, u16::from_le_bytes([a, b]), c.max(1));
                t.at = t.again;
            }
            0xF1 | 0xF2 => t.bend = (a, b, c as i8, command == 0xF2),
            0xF3 => t.bend = (0, 0, 0, false),
            0xF4 => t.tuning = a,
            0xF5 => {
                m.echo = a;
                m.echo_left.set(b);
                m.echo_right.set(c);
                self.dsp.write(sdsp::EON, a);
            }
            0xF6 => {
                m.echo_left.set(0);
                m.echo_right.set(0);
                m.echo = 0;
                self.dsp.write(sdsp::EON, 0);
            }
            0xF7 => {
                // The echo's memory ends where the unit's does.
                let delay = a & 0xF;
                self.dsp.write(sdsp::EDL, delay);
                self.dsp.write(sdsp::ESA, 0xFF - (delay << 3));
                self.dsp.write(sdsp::EFB, b);
                for (k, v) in FILTERS[usize::from(c & 3)].iter().enumerate() {
                    self.dsp.write((k as u8) << 4 | 0xF, *v as u8);
                }
                self.dsp.write(sdsp::FLG, 0);
            }
            0xF8 => {
                m.echo_left.go(a, b);
                m.echo_right.go(a, c);
            }
            0xF9 => {
                let to = i32::from(c & 0x7F) + i32::from(m.transpose) + i32::from(t.transpose);
                t.slide_wait = a;
                t.slide_to = to << 8 | i32::from(t.tuning);
                t.slide_by = (t.slide_to - t.pitch) / i32::from(b.max(1));
            }
            0xFA => m.drums_from = a,
            _ => {} // the vibrato's fade and what the driver keeps for its makers
        }
    }

    fn strike(&mut self, i: usize, note: u8) {
        let m = &mut self.music;
        let t = &mut m.tracks[i];
        t.pitch = (i32::from(note) + i32::from(m.transpose) + i32::from(t.transpose)) << 8 | i32::from(t.tuning);
        (t.slide_by, t.age, t.phase, t.sounding) = (0, 0, 0, true);
        let (wait, over, by, comes) = t.bend;
        if over > 0 {
            let far = i32::from(by) << 8;
            if comes {
                t.slide_to = t.pitch;
                t.pitch -= far;
            } else {
                t.slide_to = t.pitch + far;
            }
            (t.slide_wait, t.slide_by) = (wait, far / i32::from(over));
        }
        if self.taken(i) {
            return;
        }
        let at = usize::from(INSTRUMENTS) + usize::from(self.music.tracks[i].instrument) * 6;
        for (reg, k) in [(4, 0), (5, 1), (6, 2), (7, 3)] {
            self.voice(i, reg, self.ram[at + k]);
        }
        self.shape_track(i);
        self.key(i, true);
    }

    /// A track's volume and pitch as they are this beat.
    fn shape_track(&mut self, i: usize) {
        let taken = self.taken(i);
        let m = &mut self.music;
        let master = m.volume.get();
        let t = &mut m.tracks[i];
        t.volume.beat();
        t.pan.beat();
        if t.slide_by != 0 {
            if t.slide_wait > 0 {
                t.slide_wait -= 1;
            } else {
                t.pitch += t.slide_by;
                if (t.pitch - t.slide_to) * t.slide_by.signum() >= 0 {
                    (t.pitch, t.slide_by) = (t.slide_to, 0);
                }
            }
        }
        let wave = |phase: u8| (f64::from(phase) / 256.0 * std::f64::consts::TAU).sin();
        let mut pitch = t.pitch;
        let (wait, rate, depth) = t.vibrato;
        if depth > 0 && t.age >= wait {
            pitch += (wave((t.age - wait).wrapping_mul(rate)) * f64::from(depth)) as i32;
        }
        let mut loud = t.volume.get() * i32::from(t.strike) >> 8;
        let (wait, rate, depth) = t.tremolo;
        if depth > 0 && t.age >= wait {
            let dip = (1.0 - wave((t.age - wait).wrapping_mul(rate))) / 2.0 * f64::from(depth);
            loud = loud * (256 - dip as i32) >> 8;
        }
        loud = loud * master >> 8;
        loud = loud * loud >> 8;
        let place = t.pan.get().clamp(0, 20) as usize;
        let instrument = usize::from(t.instrument);
        if taken {
            return;
        }
        let (left, right) = (loud * i32::from(SIDES[place]) >> 8, loud * i32::from(SIDES[20 - place]) >> 8);
        self.voice(i, 0, left.min(127) as u8);
        self.voice(i, 1, right.min(127) as u8);
        // The driver's table starts at $10BE for a C six octaves up, times the instrument's own
        // tuning in 256ths.
        let at = usize::from(INSTRUMENTS) + instrument * 6;
        let tuned = f64::from(u16::from_be_bytes([self.ram[at + 4], self.ram[at + 5]])) / 256.0;
        let step = f64::from(0x10BE) / 64.0 * 2f64.powf(f64::from(pitch) / 256.0 / 12.0);
        self.set_pitch(i, (step * tuned).clamp(0.0, 16_383.0) as u16);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Half a second at 48 kHz.
    fn listen(s: &mut Sound) -> Vec<i16> {
        let mut out = vec![0i16; 48_000];
        s.mix(&mut out, 48_000, false);
        out
    }

    fn loudest(out: &[i16]) -> u16 {
        out.iter().map(|v| v.unsigned_abs()).max().unwrap_or(0)
    }

    /// Times a second the left side goes from below 0 to above.
    fn hz(out: &[i16]) -> usize {
        let left: Vec<i16> = out.iter().step_by(2).copied().collect();
        left.windows(2).filter(|w| w[0] < 0 && w[1] >= 0).count() * 48_000 / left.len()
    }

    /// Blocks as SOU_TRN has them, ended by `start`, in 4 KiB.
    fn blocks(parts: &[(u16, &[u8])], start: u16) -> Vec<u8> {
        let mut out = Vec::new();
        for (at, bytes) in parts {
            out.extend((bytes.len() as u16).to_le_bytes());
            out.extend(at.to_le_bytes());
            out.extend(*bytes);
        }
        out.extend([0, 0]);
        out.extend(start.to_le_bytes());
        out.resize(4096, 0);
        out
    }

    #[test]
    fn nothing_is_heard_until_it_is_asked_for() {
        let mut s = Sound::default();
        assert_eq!(loudest(&listen(&mut s)), 0);
        s.command(0, 0, 0, 0);
        assert_eq!(loudest(&listen(&mut s)), 0);
    }

    #[test]
    fn every_effect_is_heard_and_the_short_ones_end() {
        for n in 1..=0x30 {
            let mut s = Sound::default();
            s.command(n, 0, 3, 0);
            assert!(loudest(&listen(&mut s)) > 1500, "short {n:02X}");
            for _ in 0..5 {
                listen(&mut s);
            }
            assert_eq!(loudest(&listen(&mut s)), 0, "short {n:02X} ends");
        }
        for n in 1..=0x19 {
            let mut s = Sound::default();
            s.command(0, n, 0x30, 0);
            for _ in 0..6 {
                listen(&mut s);
            }
            assert!((0..6).map(|_| loudest(&listen(&mut s))).max() > Some(1500), "long {n:02X} goes on");
            s.command(0, 0x80, 0, 0);
            listen(&mut s);
            assert_eq!(loudest(&listen(&mut s)), 0, "long {n:02X} stops");
        }
    }

    #[test]
    fn an_effect_is_as_high_and_as_loud_as_asked() {
        let play = |how: u8| {
            let mut s = Sound::default();
            s.command(0, 0x13, how << 4, 0); // the flying saucer: 700 to 1100 and back
            let out = listen(&mut s);
            (hz(&out), loudest(&out))
        };
        let (high, loud) = play(3);
        assert!((800..1000).contains(&high), "{high}");
        assert!((390..510).contains(&play(0).0), "an octave down");
        assert!(play(3 | 2 << 2).1 < loud / 2);
        assert_eq!(play(3 | 3 << 2).1, 0, "muted");
    }

    /// A score of one song: middle C, a rest, then the A above it in a loop.
    fn score() -> Vec<u8> {
        let mut m = vec![0u8; 0x60];
        m[0x00..0x02].copy_from_slice(&0x2B10u16.to_le_bytes()); // song 1
        for (i, w) in [0x2B20u16, 0x2B30, 0x00FF, 0x2B12].iter().enumerate() {
            m[0x10 + i * 2..0x12 + i * 2].copy_from_slice(&w.to_le_bytes());
        }
        m[0x20..0x22].copy_from_slice(&0x2B40u16.to_le_bytes());
        m[0x30..0x32].copy_from_slice(&0x2B50u16.to_le_bytes());
        // Tempo $40 (4 beats every 32 ms), instrument 3 (a sine), 60 beats of C, 40 of rest.
        m[0x40..0x4C].copy_from_slice(&[0xE7, 0x40, 0xE0, 0x03, 0xED, 0xFF, 60, 0x7F, 0xA4, 40, 0xC9, 0x00]);
        m[0x50..0x54].copy_from_slice(&[60, 0x7F, 0xAD, 0x00]);
        m
    }

    #[test]
    fn a_games_music_is_played() {
        let mut s = Sound::default();
        s.transfer(&blocks(&[(0x2B00, &score())], 0x0400));
        assert_eq!(s.program, Program::Own, "the start address of the cartridge's own program");
        s.command(0, 0, 0, 1);
        let part = |s: &mut Sound, ms: usize| {
            let mut out = vec![0i16; ms * 96];
            s.mix(&mut out, 48_000, false);
            out
        };
        let c = part(&mut s, 400);
        assert!((255..=268).contains(&hz(&c)), "middle C is 262: {}", hz(&c));
        assert!(loudest(&c) > 3000);
        part(&mut s, 200);
        assert!(loudest(&part(&mut s, 150)) < 100, "the rest");
        part(&mut s, 100);
        let a = part(&mut s, 300);
        assert!((430..=450).contains(&hz(&a)), "A is 440: {}", hz(&a));
        part(&mut s, 400);
        assert!((430..=450).contains(&hz(&part(&mut s, 250))), "and round again");
        s.command(0, 0, 0, 0x80);
        part(&mut s, 100);
        assert_eq!(loudest(&part(&mut s, 100)), 0);
    }

    /// The game's own program: it waits for a number on its first port, then plays a sample of
    /// its own.
    #[test]
    fn a_games_own_sound_program_runs() {
        let wave: Vec<i16> = (0..32).map(|i| if i < 16 { 12_000 } else { -12_000 }).collect();
        let packed = sdsp::pack(&wave, true);
        let mut code = Vec::new();
        for (reg, v) in [(0x5D, 0x20), (0x6C, 0x20), (0x0C, 0x7F), (0x1C, 0x7F), (0x00, 0x7F), (0x01, 0x7F), (0x02, 0), (0x03, 0x08), (0x04, 0), (0x05, 0), (0x07, 0x7F)] {
            code.extend([0x8F, reg, 0xF2, 0x8F, v, 0xF3]); // MOV $F2,#reg / MOV $F3,#v
        }
        code.extend([0xE4, 0xF4, 0xF0, 0xFC]); // MOV A,$F4 / BEQ back
        code.extend([0x8F, 0x4C, 0xF2, 0x8F, 0x01, 0xF3, 0xC4, 0xF4, 0x2F, 0xFE]); // key on, answer, stay
        let mut s = Sound::default();
        let directory = [0x00, 0x21, 0x00, 0x21];
        s.transfer(&blocks(&[(0x0400, &code), (0x2000, &directory), (0x2100, &packed)], 0x0400));
        assert_eq!(s.program, Program::Game);
        assert_eq!(loudest(&listen(&mut s)), 0, "it waits");
        s.command(0, 0, 0, 5);
        let out = listen(&mut s);
        assert!(loudest(&out) > 5000);
        assert!((490..=510).contains(&hz(&out)), "{}", hz(&out));
        assert_eq!(s.spc.from_spc[0], 5);
    }

    /// Whatever a game sends, nothing falls over.
    #[test]
    fn rubbish_does_no_harm() {
        let mut r = 0x1234_5678u32;
        let mut next = || {
            r ^= r << 13;
            r ^= r >> 17;
            r ^= r << 5;
            r as u8
        };
        for round in 0..60 {
            let mut s = Sound::default();
            let junk: Vec<u8> = (0..4096).map(|_| next()).collect();
            s.transfer(&junk);
            let start = if round % 2 == 0 { 0x0400 } else { 0x3000 };
            let bytes: Vec<u8> = (0..4000).map(|_| next()).collect();
            s.transfer(&blocks(&[(if round % 3 == 0 { 0x0400 } else { 0x2B00 }, &bytes)], start));
            for n in 1..5 {
                s.command(next(), next(), next(), n);
                let mut out = vec![0i16; 9600];
                s.mix(&mut out, 48_000, false);
            }
        }
    }
}
