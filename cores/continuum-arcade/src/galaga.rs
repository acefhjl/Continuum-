//! Namco's three-Z80 boards: Bosconian (1981), Galaga (1981), Dig Dug (1982) and Xevious (1982), and Gatsbee's changed
//! Galaga board.
//!
//! Three Z80s at 3.072 MHz (the 18.432 MHz crystal / 6) share every memory and register; each has only its
//! program ROM (0000h-3FFFh) to itself. The first runs the game and talks to the helper chips through the
//! 06xx (`namco_io`), the second moves things, the third plays the sound: Pac-Man's own sound chip
//! (`namco_wsg`), and on Galaga, Bosconian and Xevious the 54xx's explosions (`namco_54xx`).
//!
//! - **6800h-6807h** read a pair of DIP switches each (all but Dig Dug); **6800h-681Fh** write the sound
//!   chip.
//! - **6820h-6827h** is a latch of eight bits: the first Z80's interrupt (0) and the second's (1), given at
//!   VBLANK and taken back by clearing the bit; the third's NMI, on while the bit is clear (2), at lines 64 and 192;
//!   the other two Z80s and the helper chips run (3); Dig Dug's mode lines to the 53xx (5-7).
//! - **6830h** kicks the watchdog. **7000h** and **7100h** are the 06xx's data and control.
//! - **A000h-A007h** is a second latch: Galaga's star field (speed, which stars, on) and flip, Dig Dug's
//!   background picture, colours and flip.
//! - Xevious scrolls two layers (D000h-D07Fh), and reads its ground map through a pair of address latches
//!   and three ROMs (F000h).
//! - Bosconian has a second 06xx (9000h, 9100h) for the second Z80, with another 50xx and the voice
//!   (`namco_52xx`) behind it. It scrolls its playfield (9810h, 9820h) beside a radar strip, which its dots
//!   (9800h-980Fh) are drawn over, and has its star field at 9830h-9840h and a latch of its own at 9870h-9877h: flip
//!   (0), which stars (4, 5), the second 06xx's chips run (7). Its monitor is upright the usual way round.
//! - Dig Dug keeps its high scores in a 64-byte ER2055 (B800h), which is the game's battery save.
//!
//! The picture is 288 x 224 on a monitor on its side, 60.606 times a second. It is drawn from the memories
//! as they stand at VBLANK, as MAME draws it: these games change nothing while the beam is on the screen.
//!
//! The three Z80s run in step, always the one furthest behind next, an instruction at a time.

use serde::{Deserialize, Serialize};

use crate::namco_54xx::{Explosions, Shapes};
use crate::namco_52xx;
use crate::namco_io::{self, Kind, NamcoIo, Panel};
use crate::namco_wsg::{self, Wsg};
use crate::z80::{Bus, Z80};

/// The picture as the player sees it, upright (`Variant::size` has Bosconian's).
pub const WIDTH: usize = 224;
pub const HEIGHT: usize = 288;
/// The raster's own way round.
const NATIVE_W: usize = 288;
const NATIVE_H: usize = 224;

pub const CPU_HZ: u32 = 3_072_000;
/// 384 pixels by 264 lines at 6.144 MHz: 192 Z80 cycles a line.
const CYCLES_PER_LINE: u64 = 192;
pub const CYCLES_PER_FRAME: u64 = CYCLES_PER_LINE * 264;
pub const FPS: f64 = 6_144_000.0 / (384.0 * 264.0);
/// The sound chip's model makes a sample every 16 cycles; four make one of the 48 kHz ones.
const CYCLES_PER_WSG: u64 = (CPU_HZ / namco_wsg::RATE) as u64;
pub const SAMPLES_PER_FRAME: usize = (CYCLES_PER_FRAME / CYCLES_PER_WSG / 4) as usize;

/// What happens inside a frame, which starts as VBLANK does (line 224).
const LINE_0: u64 = 40 * CYCLES_PER_LINE;
const LINE_64: u64 = 104 * CYCLES_PER_LINE;
const LINE_192: u64 = 232 * CYCLES_PER_LINE;
const FRAME_EVENTS: [u64; 4] = [LINE_0, LINE_64, LINE_192, CYCLES_PER_FRAME];

/// Where the Z80s' cycles stand to the picture's after a reset, which on a real board is chance. This much is
/// how MAME's fall, so the tests can hold the two together to the cycle.
const PHASE: u64 = 2;

/// The sound chip's and the explosions' shares of the board's output, as MAME mixes them: the chip's
/// resistor is 16 kohm to the filters' 10.
const WSG_SHARE: f64 = 0.9 * 10.0 / 16.0;
const NOISE_SHARE: f64 = 0.9;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Variant {
    Galaga,
    /// Galaga's board with a second bank of tiles, switched by a latch the first Z80 writes over its ROM.
    Gatsbee,
    /// The bootlegs whose fourth Z80 stands in for the helper chips, and which have no 54xx.
    Gallag,
    DigDug,
    Xevious,
    Bosco,
}

impl Variant {
    /// The helper chips and the 06xx line each is on.
    pub fn helpers(self) -> &'static [(u8, Kind)] {
        match self {
            Variant::Galaga | Variant::Gatsbee => &[(0, Kind::C51), (3, Kind::C54)],
            Variant::Gallag => &[(0, Kind::C51)],
            Variant::DigDug => &[(0, Kind::C51), (1, Kind::C53)],
            Variant::Xevious | Variant::Bosco => &[(0, Kind::C51), (2, Kind::C50), (3, Kind::C54)],
        }
    }

    /// Bosconian's second 06xx's.
    pub fn second_helpers(self) -> &'static [(u8, Kind)] {
        if self == Variant::Bosco { &[(0, Kind::C50), (1, Kind::C52)] } else { &[] }
    }

    /// The kinds of helper chip the board has, each once.
    pub fn helper_kinds(self) -> Vec<Kind> {
        let mut kinds: Vec<Kind> = self.helpers().iter().chain(self.second_helpers()).map(|h| h.1).collect();
        kinds.sort_by_key(|k| k.file().0);
        kinds.dedup();
        kinds
    }

    /// The picture's width and height as the player sees it.
    pub fn size(self) -> (usize, usize) {
        if self == Variant::Bosco { (NATIVE_W, NATIVE_H) } else { (WIDTH, HEIGHT) }
    }

    fn galaga(self) -> bool {
        matches!(self, Variant::Galaga | Variant::Gatsbee | Variant::Gallag)
    }

    /// The board's memories: where each starts and how long it is.
    fn rams(self) -> &'static [(u16, usize)] {
        match self {
            Variant::Galaga | Variant::Gatsbee | Variant::Gallag => {
                &[(0x8000, 0x800), (0x8800, 0x400), (0x9000, 0x400), (0x9800, 0x400)]
            }
            Variant::DigDug => &[(0x8000, 0x800), (0x8800, 0x400), (0x9000, 0x400), (0x9800, 0x400)],
            Variant::Bosco => &[(0x7800, 0x1800)],
            Variant::Xevious => {
                &[(0x7800, 0x800), (0x8000, 0x800), (0x9000, 0x800), (0xA000, 0x800), (0xB000, 0x2000)]
            }
        }
    }
}

/// The set's chips, as MAME's regions hold them.
#[derive(Clone, Debug, Default)]
pub struct Roms {
    /// Each Z80's program, 16 KB or less.
    pub main: Vec<u8>,
    pub sub: Vec<u8>,
    pub sound: Vec<u8>,
    /// gfx1 (the text layer), gfx2, gfx3 and gfx4, whatever each is on the board.
    pub gfx: [Vec<u8>; 4],
    pub proms: Vec<u8>,
    /// The sound chip's waveforms.
    pub wave: Vec<u8>,
    /// Bosconian's speech.
    pub speech: Vec<u8>,
    /// The helper chips' own programs, the ones the game's files have.
    pub helpers: Vec<(Kind, Vec<u8>)>,
}

/// The input ports. IN0 and IN1 go to the 51xx; the switches to the Z80s or the 53xx.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ports {
    pub in0: u8,
    pub in1: u8,
    pub dsw_a: u8,
    pub dsw_b: u8,
}

impl Default for Ports {
    fn default() -> Self {
        Ports { in0: 0xFF, in1: 0xFF, dsw_a: 0xF7, dsw_b: 0x97 }
    }
}

/// Everything the ROMs decide, decoded once.
struct Rom {
    /// The three Z80s' programs.
    program: [Vec<u8>; 3],
    /// The text layer's tiles and the picture layer's, a pen a byte, 64 a tile.
    text: Vec<u8>,
    tiles: Vec<u8>,
    /// The sprites, a pen a byte, 256 each.
    sprites: Vec<u8>,
    /// Pens to colours (0x00RRGGBB), or CLEAR for one that shows what's behind.
    text_pens: Vec<u32>,
    tile_pens: Vec<u32>,
    sprite_pens: Vec<u32>,
    star_pens: [u32; 64],
    /// Dig Dug's background pictures; Xevious's ground map ROMs; Bosconian's radar dots.
    map: Vec<u8>,
    wave: [u8; 256],
    /// Which 1 KB pages of the address space are memory.
    is_ram: [bool; 64],
    shapes: Shapes,
    voice_shapes: namco_52xx::Shapes,
}

const CLEAR: u32 = 0xFF00_0000;

/// Dig Dug's ER2055: 64 bytes that keep without power, worked by three control lines and a clock.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Earom {
    bytes: Vec<u8>,
    address: u8,
    data: u8,
    /// Bit 0 the clock, 1 C1, 2 C2, 3 chip select.
    control: u8,
}

impl Earom {
    fn control(&mut self, val: u8) {
        let clock = self.control & 1;
        // C1's line is inverted on the board.
        let new = clock | u8::from(val & 2 == 0) << 1 | (val & 4) | (val & 8);
        if new & 8 != 0 && new != self.control {
            self.control = new;
            self.erase_or_write();
        }
        self.control = new;
        let was = self.control;
        self.control = (was & !1) | (val & 1);
        if was & 1 != 0 && val & 1 == 0 && was & 8 != 0 {
            if was & 2 != 0 {
                self.data = self.bytes[usize::from(self.address)];
            }
            self.erase_or_write();
        }
    }

    fn erase_or_write(&mut self) {
        let at = usize::from(self.address);
        match self.control & 6 {
            0 => self.bytes[at] &= self.data,
            4 => self.bytes[at] = 0xFF,
            _ => {}
        }
    }
}

/// The star field's own state (the 05xx).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Stars {
    on: bool,
    shift: u16,
    /// Steps of the generator before the first line and after the last.
    before: u32,
    after: u32,
    sets: [u8; 2],
}

/// What only Bosconian's board has.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Bosco {
    /// The second 06xx, which the second Z80 works.
    io: NamcoIo,
    nmi: bool,
    /// Each radar dot's shape and ninth bit of place.
    dots: [u8; 16],
    star_control: u8,
    stars_on: bool,
    voice: namco_52xx::Voice,
}

/// The board but for its Z80s.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Hw {
    variant: Variant,
    /// 7800h-CFFFh, of which each board has only some.
    ram: Vec<u8>,
    latch: u8,
    video_latch: u8,
    /// Gatsbee's tile bank.
    bank: u8,
    /// The interrupts waiting for each Z80 and when they came. A Z80 looks as an instruction ends, so one that
    /// comes at that very cycle waits for the next instruction's end.
    main_irq: Option<u64>,
    sub_irq: Option<u64>,
    sound_nmi: Option<u64>,
    /// Xevious: scroll registers (picture x, text x, picture y, text y), flip, and the map's address.
    scroll: [u16; 4],
    flip: bool,
    map_at: [u8; 2],
    earom: Earom,
    stars: Stars,
    io: NamcoIo,
    /// The first Z80 has an NMI waiting from a helper access in the middle of an instruction.
    nmi: bool,
    ports: Ports,
    /// VBLANKs left before the watchdog bites; on Dig Dug, the time it bites.
    watchdog: u64,
    wsg: Wsg,
    explosions: Explosions,
    /// Sound made so far: the chip's 192 kHz samples and the explosions' 48 kHz ones, by count.
    wsg_made: u64,
    noise_made: u64,
    /// Samples of the next frame that the end of the last one already made.
    wsg_out: Vec<i32>,
    #[serde(skip)]
    noise_out: Vec<f64>,
    /// The frame's start and the next of its events.
    frame_start: u64,
    event: u8,
    /// Apart from the rest in a save state, so that the other boards' stay as they were.
    #[serde(skip)]
    bosco: Option<Box<Bosco>>,
}

/// One Z80 and its clock.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Cpu {
    z80: Z80,
    now: u64,
}

pub struct Galaga {
    cpus: [Cpu; 3],
    hw: Hw,
    rom: Rom,
    video: Vec<u32>,
    native: Vec<u32>,
    audio: Vec<i16>,
}

/// One of a colour gun's levels, from the resistors on the PROM's outputs (all on is full), `load`
/// the conductance of a resistor to ground beside them.
fn gun(bits: u8, ohms: &[f64], load: f64) -> f64 {
    let total: f64 = ohms.iter().map(|r| 1.0 / r).sum::<f64>() + load;
    ohms.iter().enumerate().filter(|&(i, _)| bits >> i & 1 != 0).map(|(_, r)| 255.0 / r / total).sum()
}

fn level(v: f64) -> u32 {
    (v + 0.5) as u32
}

/// The one 32-byte palette PROM Galaga and Dig Dug have, as Pac-Man's.
pub fn palette(prom: &[u8]) -> Vec<u32> {
    prom[..32]
        .iter()
        .map(|&v| {
            let r = level(gun(v & 7, &[1000.0, 470.0, 220.0], 0.0));
            let g = level(gun(v >> 3 & 7, &[1000.0, 470.0, 220.0], 0.0));
            let b = level(gun(v >> 6, &[470.0, 220.0], 0.0));
            r << 16 | g << 8 | b
        })
        .collect()
}

/// The stars' two bits a gun, through 470 and 220 ohm; red and green's third resistor, 1 kohm, has nothing on it
/// and pulls down.
pub fn star_pens() -> [u32; 64] {
    std::array::from_fn(|i| {
        let i = i as u8;
        let red = level(gun(i & 3, &[470.0, 220.0], 1e-3));
        let green = level(gun(i >> 2 & 3, &[470.0, 220.0], 1e-3));
        let blue = level(gun(i >> 4 & 3, &[470.0, 220.0], 0.0));
        red << 16 | green << 8 | blue
    })
}

/// A pen of a two-bit tile or sprite: the planes sit four pixels apart in a byte.
fn two_bits(byte: u8, x: usize) -> u8 {
    (byte >> (7 - x) & 1) << 1 | (byte >> (3 - x) & 1)
}

/// Two-bit 8 x 8 tiles, 16 bytes each: the right four columns first. From tile 128 on of every 256, Galaga's
/// board keeps them left to right mirrored for a flipped screen; `flipped` puts those the same way round.
fn tiles_2bpp(rom: &[u8], flipped: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity(rom.len() * 4);
    for (code, t) in rom.chunks_exact(16).enumerate() {
        let swap = flipped && code & 0x80 != 0;
        for y in 0..8 {
            for x in 0..8 {
                let half = if (x < 4) != swap { 8 } else { 0 };
                out.push(two_bits(t[half + y], x & 3));
            }
        }
    }
    out
}

/// The byte of a 64-byte sprite that holds pixel (x, y).
fn sprite_byte(x: usize, y: usize) -> usize {
    (x >> 2) * 8 + (y & 7) + if y >= 8 { 32 } else { 0 }
}

/// `turn`: which of the four columns comes first.
fn sprites_2bpp(rom: &[u8], turn: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(rom.len() * 4);
    for s in rom.chunks_exact(64) {
        for y in 0..16 {
            for x in 0..16 {
                out.push(two_bits(s[sprite_byte((x + 4 * turn) & 15, y)], x & 3));
            }
        }
    }
    out
}

/// One-bit tiles, 8 bytes each. Dig Dug's have their leftmost pixel in bit 0, Xevious's in bit 7.
fn tiles_1bpp(rom: &[u8], left_is_low: bool) -> Vec<u8> {
    rom.iter().flat_map(|&b| (0..8).map(move |x| if left_is_low { b >> x & 1 } else { b >> (7 - x) & 1 })).collect()
}

impl Rom {
    fn new(variant: Variant, roms: &Roms) -> Result<Rom, String> {
        let need = |what: &str, v: &[u8], len: usize| {
            if v.len() < len {
                Err(format!("{what} is {} bytes, the board needs {len}", v.len()))
            } else {
                Ok(())
            }
        };
        let program = [&roms.main, &roms.sub, &roms.sound].map(|p| {
            let mut v = p[..p.len().min(0x4000)].to_vec();
            v.resize(0x4000, 0);
            v
        });
        need("the first program", &roms.main, 0x4000)?;
        need("the sound PROM", &roms.wave, 0x100)?;
        let mut wave = [0; 256];
        for (w, &v) in wave.iter_mut().zip(&roms.wave) {
            *w = v & 0x0F;
        }
        let mut is_ram = [false; 64];
        for &(at, len) in variant.rams() {
            let page = usize::from(at) >> 10;
            is_ram[page..page + (len >> 10)].fill(true);
        }
        let mut r = Rom {
            program,
            text: Vec::new(),
            tiles: Vec::new(),
            sprites: Vec::new(),
            text_pens: Vec::new(),
            tile_pens: Vec::new(),
            sprite_pens: Vec::new(),
            star_pens: [0; 64],
            map: Vec::new(),
            wave,
            is_ram,
            shapes: Shapes::default(),
            voice_shapes: namco_52xx::Shapes::default(),
        };
        let p = &roms.proms;
        match variant {
            Variant::Galaga | Variant::Gatsbee | Variant::Gallag => {
                need("the tiles", &roms.gfx[0], if variant == Variant::Gatsbee { 0x2000 } else { 0x1000 })?;
                need("the sprites", &roms.gfx[1], 0x2000)?;
                need("the colour PROMs", p, 0x220)?;
                r.text = tiles_2bpp(&roms.gfx[0], true);
                r.sprites = sprites_2bpp(&roms.gfx[1][..0x2000], 0);
                let rgb = palette(p);
                let pens = |from: &[u8], base: usize, clear: u8| -> Vec<u32> {
                    from.iter().map(|&v| if v & 15 == clear { CLEAR } else { rgb[usize::from(v & 15) + base] }).collect()
                };
                r.text_pens = pens(&p[0x20..0x120], 16, 15);
                r.sprite_pens = pens(&p[0x120..0x220], 0, 15);
                r.star_pens = star_pens();
            }
            Variant::Bosco => {
                need("the tiles", &roms.gfx[0], 0x1000)?;
                need("the sprites", &roms.gfx[1], 0x1000)?;
                need("the radar dots", &roms.gfx[2], 0x100)?;
                need("the colour PROMs", p, 0x120)?;
                r.text = tiles_2bpp(&roms.gfx[0][..0x1000], false);
                r.sprites = sprites_2bpp(&roms.gfx[1][..0x1000], 1);
                r.map = roms.gfx[2][..0x100].to_vec();
                let rgb = palette(p);
                // One PROM for both, with the tiles' colours in the palette's second half.
                let pens = |base: usize| -> Vec<u32> {
                    p[0x20..0x120].iter().map(|&v| if v & 15 == 15 { CLEAR } else { rgb[usize::from(v & 15) + base] }).collect()
                };
                r.text_pens = pens(16);
                r.sprite_pens = pens(0);
                // The radar dots'. (MAME's stars slip four places into these on this board alone: its star code counts
                // pens from where the other boards' stars start. The chip and its resistors are the same on all.)
                r.tile_pens = (0..4).map(|i| rgb[31 - i]).collect();
                r.star_pens = star_pens();
            }
            Variant::DigDug => {
                need("the letters", &roms.gfx[0], 0x800)?;
                need("the sprites", &roms.gfx[1], 0x4000)?;
                need("the ground", &roms.gfx[2], 0x1000)?;
                need("the pictures", &roms.gfx[3], 0x1000)?;
                need("the colour PROMs", p, 0x220)?;
                r.text = tiles_1bpp(&roms.gfx[0][..0x800], true);
                r.sprites = sprites_2bpp(&roms.gfx[1][..0x4000], 0);
                r.tiles = tiles_2bpp(&roms.gfx[2][..0x1000], false);
                r.map = roms.gfx[3][..0x1000].to_vec();
                let rgb = palette(p);
                // The letters take one of the first sixteen colours straight.
                r.text_pens = (0..32).map(|i| if i & 1 == 0 { CLEAR } else { rgb[i >> 1] }).collect();
                r.sprite_pens = p[0x20..0x120]
                    .iter()
                    .map(|&v| if v & 15 == 15 { CLEAR } else { rgb[usize::from(v & 15) + 16] })
                    .collect();
                r.tile_pens = p[0x120..0x220].iter().map(|&v| rgb[usize::from(v & 15)]).collect();
            }
            Variant::Xevious => {
                need("the letters", &roms.gfx[0], 0x1000)?;
                need("the ground", &roms.gfx[1], 0x2000)?;
                need("the sprites", &roms.gfx[2], 0x7000)?;
                need("the ground map", &roms.gfx[3], 0x4000)?;
                need("the colour PROMs", p, 0xB00)?;
                r.text = tiles_1bpp(&roms.gfx[0][..0x1000], false);
                let g = &roms.gfx[1];
                r.tiles = (0..0x1000)
                    .flat_map(|i| (0..8).map(move |x| (i, 7 - x)))
                    .map(|(i, bit)| (g[i] >> bit & 1) << 1 | (g[0x1000 + i] >> bit & 1))
                    .collect();
                // 128 sprites of three bits, 128 more whose third bit is in the other half of the same bytes, and 64 of
                // two bits.
                let s = &roms.gfx[2];
                for code in 0..320usize {
                    for y in 0..16 {
                        for x in 0..16 {
                            let at = code * 64 + sprite_byte(x, y);
                            let third = match code >> 7 {
                                0 => s[0x5000 + at] >> (3 - (x & 3)) & 1,
                                1 => s[0x5000 + at - 0x2000] >> (7 - (x & 3)) & 1,
                                _ => 0,
                            };
                            r.sprites.push(third << 2 | two_bits(s[at], x & 3));
                        }
                    }
                }
                r.map = roms.gfx[3][..0x4000].to_vec();
                // A PROM a gun, four bits through 2.2 kohm, 1 kohm, 470 and 220 ohm.
                let rgb: Vec<u32> = (0..128)
                    .map(|i| {
                        let gun = |v: u8| -> u32 {
                            [0x0E, 0x1F, 0x43, 0x8F].iter().enumerate().filter(|&(b, _)| v >> b & 1 != 0).map(|(_, w)| w).sum()
                        };
                        gun(p[i]) << 16 | gun(p[0x100 + i]) << 8 | gun(p[0x200 + i])
                    })
                    .collect();
                let joined = |low: usize, i: usize| (p[low + i] & 15) | (p[low + 0x200 + i] & 15) << 4;
                r.tile_pens = (0..512).map(|i| rgb[usize::from(joined(0x300, i) & 0x7F)]).collect();
                r.sprite_pens = (0..512)
                    .map(|i| {
                        let c = joined(0x700, i);
                        if c & 0x80 != 0 { rgb[usize::from(c & 0x7F)] } else { CLEAR }
                    })
                    .collect();
                r.text_pens = (0..128).map(|i| if i & 1 == 0 { CLEAR } else { rgb[i >> 1] }).collect();
            }
        }
        Ok(r)
    }
}

/// One Z80's view of the board while an instruction runs. `at` follows the bus cycles, so a write that
/// matters to the sound or the helper chips lands when it should.
struct View<'a> {
    hw: &'a mut Hw,
    rom: &'a Rom,
    cpu: usize,
    at: u64,
    /// The reset line to the other Z80s changed: to held (true) or running, and when.
    reset_line: Option<(bool, u64)>,
}

impl View<'_> {
    fn load(&mut self, addr: u16) -> u8 {
        if addr < 0x4000 {
            return self.rom.program[self.cpu][usize::from(addr)];
        }
        self.hw.load(self.rom, addr, self.at)
    }
}

impl Bus for View<'_> {
    fn read(&mut self, addr: u16) -> u8 {
        let v = self.load(addr);
        self.at += 3;
        v
    }

    fn fetch(&mut self, addr: u16) -> u8 {
        let v = self.load(addr);
        self.at += 4;
        v
    }

    fn write(&mut self, addr: u16, val: u8) {
        if addr == 0x6823 && (self.hw.latch >> 3 ^ val) & 1 != 0 {
            // The others stop or start as the write ends.
            self.reset_line = Some((val & 1 == 0, self.at + 3));
        }
        self.hw.store(self.rom, self.cpu, addr, val, self.at);
        self.at += 3;
    }

    // Nothing is wired to the I/O ports.
    fn input(&mut self, _port: u16) -> u8 {
        self.at += 4;
        0
    }

    fn output(&mut self, _port: u16, _val: u8) {
        self.at += 4;
    }
}

impl Hw {
    fn new(variant: Variant, helpers: &[(Kind, Vec<u8>)], speech: &[u8]) -> Hw {
        let chips = |list: &[(u8, Kind)]| {
            list.iter().map(|&(line, kind)| {
                let program = helpers.iter().find(|(k, _)| *k == kind).map(|(_, p)| p.clone());
                (line, kind, program)
            })
            .collect::<Vec<_>>()
        };
        // The second 06xx is clocked at 6 kHz, about once a line.
        let bosco = (variant == Variant::Bosco).then(|| {
            Box::new(Bosco {
                io: NamcoIo::with(chips(variant.second_helpers()), namco_io::CYCLES_PER_06XX * 8, speech),
                nmi: false,
                dots: [0; 16],
                star_control: 0,
                stars_on: false,
                voice: namco_52xx::Voice::default(),
            })
        });
        Hw {
            variant,
            ram: vec![0; 0xD000 - 0x7800],
            latch: 0,
            video_latch: 0,
            bank: 0,
            main_irq: None,
            sub_irq: None,
            sound_nmi: None,
            scroll: [0; 4],
            flip: false,
            map_at: [0; 2],
            earom: Earom { bytes: vec![0xFF; 64], address: 0, data: 0, control: 0 },
            stars: Stars { on: false, shift: 0x7FFF, before: 0, after: 0, sets: [0; 2] },
            io: NamcoIo::new(chips(variant.helpers())),
            nmi: false,
            ports: Ports::default(),
            watchdog: if variant == Variant::DigDug { 3 * u64::from(CPU_HZ) } else { 8 },
            wsg: Wsg { enabled: true, ..Wsg::new() },
            explosions: Explosions::new(),
            wsg_made: 0,
            noise_made: 0,
            wsg_out: Vec::new(),
            noise_out: Vec::new(),
            frame_start: 0,
            event: 0,
            bosco,
        }
    }

    fn panel(&self) -> Panel {
        let p = self.ports;
        Panel { in0: p.in0, in1: p.in1, dsw_a: p.dsw_a, dsw_b: p.dsw_b, mode: self.latch >> 5 }
    }

    #[inline]
    fn ram_at(&self, addr: u16) -> usize {
        usize::from(addr) - 0x7800
    }

    /// A read above the ROMs. What nothing answers reads 0, as in MAME.
    fn load(&mut self, rom: &Rom, addr: u16, at: u64) -> u8 {
        if rom.is_ram[usize::from(addr >> 10)] {
            return self.ram[self.ram_at(addr)];
        }
        match addr {
            0x6800..=0x6807 if self.variant != Variant::DigDug => {
                let bit = addr & 7;
                (self.ports.dsw_b >> bit & 1) | (self.ports.dsw_a >> bit & 1) << 1
            }
            0x7000..=0x70FF => {
                let panel = self.panel();
                self.nmi |= self.io.run_until(at, panel);
                self.io.read()
            }
            0x7100 => self.io.control(),
            0x9000..=0x9100 if self.bosco.is_some() => {
                let b = self.bosco.as_mut().expect("just checked");
                if addr == 0x9100 {
                    return b.io.control();
                }
                b.nmi |= b.io.run_until(at, Panel::default());
                b.io.read()
            }
            0xB800..=0xB83F if self.variant == Variant::DigDug => self.earom.data,
            0xF000..=0xFFFF if self.variant == Variant::Xevious => self.ground_map(rom, addr & 1 != 0),
            _ => 0,
        }
    }

    fn store(&mut self, rom: &Rom, cpu: usize, addr: u16, val: u8, at: u64) {
        if rom.is_ram[usize::from(addr >> 10)] {
            let i = self.ram_at(addr);
            self.ram[i] = val;
            return;
        }
        let bit = (addr & 7) as u8;
        let on = val & 1 != 0;
        match addr {
            0x0000..=0x3FFF if self.variant == Variant::Gatsbee && cpu == 0 && bit == 0 => self.bank = val & 1,
            0x6800..=0x681F => {
                // It changes the samples that start at or after it.
                self.wsg_until(rom, at.div_ceil(CYCLES_PER_WSG));
                self.wsg.write((addr & 0x1F) as u8, val);
            }
            0x6820..=0x6827 => {
                let panel = self.panel();
                if bit >= 5 {
                    self.nmi |= self.io.run_until(at, panel);
                }
                self.latch = (self.latch & !(1 << bit)) | u8::from(on) << bit;
                if let (Some(b), 3) = (&mut self.bosco, bit) {
                    // While the second Z80 is held, its 06xx's NMIs are lost on it.
                    b.nmi |= b.io.run_until(at, panel);
                    b.nmi &= on;
                }
                match bit {
                    0 if !on => self.main_irq = None,
                    1 if !on => self.sub_irq = None,
                    3 => self.nmi |= self.io.hold(at, !on, panel),
                    _ => {}
                }
            }
            0x6830 => self.kick(at),
            0x7000..=0x70FF => {
                let panel = self.panel();
                self.nmi |= self.io.write(at, val, panel);
            }
            0x7100 => {
                let panel = self.panel();
                self.nmi |= self.io.write_control(at, val, panel);
            }
            0x9000..=0x98FF if self.bosco.is_some() => self.store_bosco(addr, val, at),
            0xA000..=0xA007 => self.video_latch = (self.video_latch & !(1 << bit)) | u8::from(on) << bit,
            0xB800..=0xB83F if self.variant == Variant::DigDug => {
                self.earom.address = (addr & 0x3F) as u8;
                self.earom.data = val;
            }
            0xB840 if self.variant == Variant::DigDug => self.earom.control(val),
            0xD000..=0xD07F if self.variant == Variant::Xevious => {
                let v = u16::from(val) | (addr & 1) << 8;
                match addr >> 4 & 7 {
                    n @ 0..=3 => self.scroll[usize::from(n)] = v,
                    7 => self.flip = on,
                    _ => {}
                }
            }
            0xF000..=0xFFFF if self.variant == Variant::Xevious => self.map_at[usize::from(addr & 1)] = val,
            _ => {}
        }
    }

    /// Bosconian's own registers.
    fn store_bosco(&mut self, addr: u16, val: u8, at: u64) {
        let Some(b) = &mut self.bosco else { return };
        let panel = Panel::default();
        match addr {
            0x9000..=0x90FF => b.nmi |= b.io.write(at, val, panel),
            0x9100 => b.nmi |= b.io.write_control(at, val, panel),
            0x9800..=0x980F => b.dots[usize::from(addr & 15)] = val,
            0x9810 => self.scroll[0] = u16::from(val),
            0x9820 => self.scroll[2] = u16::from(val),
            0x9830 => b.star_control = val,
            // Any write lights the stars, for good.
            0x9840 => b.stars_on = true,
            0x9870..=0x9877 => {
                let (bit, on) = (addr & 7, val & 1);
                self.video_latch = (self.video_latch & !(1 << bit)) | on << bit;
                if bit == 7 {
                    b.nmi |= b.io.hold(at, on == 0, panel);
                }
            }
            _ => {}
        }
    }

    fn kick(&mut self, at: u64) {
        self.watchdog = if self.variant == Variant::DigDug { at + 3 * u64::from(CPU_HZ) } else { 8 };
    }

    /// Xevious's ground: the latched position picks a block from ROMs 2A and 2B, which says which tiles
    /// make it (ROM 2C) and which way round it lies.
    fn ground_map(&self, rom: &Rom, attributes: bool) -> u8 {
        let [low, high] = self.map_at.map(usize::from);
        let at = (high & 0x7E) << 6 | low >> 1;
        let a = usize::from(rom.map[at >> 1]);
        let top = if at & 1 != 0 { a >> 4 } else { a & 0x0F };
        let block = top << 8 | usize::from(rom.map[0x1000 + at]);
        let (across, up) = (block & 0x400 != 0, block & 0x200 != 0);
        let corner = ((high & 1) << 1 | low & 1) ^ usize::from(across) ^ usize::from(up) << 1;
        let tile = (block & 0x1FF) << 2 | corner;
        if attributes {
            return rom.map[0x3000 + (tile | 0x800)];
        }
        let v = rom.map[0x3000 + tile];
        // Its top two bits are crossed, then turned with the block.
        let v = (v & 0x3F) | (v & 0x40) << 1 | (v & 0x80) >> 1;
        v ^ u8::from(across) << 6 ^ u8::from(up) << 7
    }

    fn wsg_until(&mut self, rom: &Rom, upto: u64) {
        while self.wsg_made < upto {
            let s = self.wsg.sample(&rom.wave);
            self.wsg_out.push(s);
            self.wsg_made += 1;
        }
    }

    /// The explosions up to (not including) 48 kHz sample `upto`, with the 54xx's outputs as they changed.
    fn noise_until(&mut self, rom: &Rom, upto: u64) {
        const STEP: u64 = CPU_HZ as u64 / namco_wsg::RATE as u64 * 4;
        let mut changes = std::mem::take(&mut self.io.noise);
        if let Some(b) = &mut self.bosco {
            changes.append(&mut b.io.noise);
            changes.sort_by_key(|c| c.at);
        }
        let mut next = changes.iter().peekable();
        while self.noise_made < upto {
            while let Some(c) = next.next_if(|c| c.at <= self.noise_made * STEP) {
                match &mut self.bosco {
                    Some(b) if c.output == namco_52xx::OUTPUT => b.voice.level = c.level,
                    _ => self.explosions.set(c.output, c.level),
                }
            }
            self.noise_out.push(match &mut self.bosco {
                Some(b) => self.explosions.sample_with(b.voice.sample(&rom.voice_shapes), &rom.shapes),
                None => self.explosions.sample(&rom.shapes),
            });
            self.noise_made += 1;
        }
        self.io.noise = next.copied().collect();
    }

    /// The first line starts: the star field takes its settings for the frame.
    fn first_line(&mut self) {
        self.io.vblank(false);
        // How many steps early or late the generator starts, which slides the stars sideways.
        const SLIDE: [i32; 8] = [0, 1, 2, 3, -4, -3, -2, -1];
        if let Some(b) = &self.bosco {
            // The same for up and down, in lines before the picture and after it.
            const BEFORE: [i32; 8] = [22, 23, 22, 23, 19, 20, 20, 22];
            const AFTER: [u32; 8] = [10, 10, 12, 12, 9, 9, 10, 9];
            let (across, down) = (usize::from(b.star_control & 7), usize::from(b.star_control >> 3 & 7));
            self.stars = Stars {
                on: b.stars_on,
                shift: if b.stars_on { self.stars.shift } else { 0x7FFF },
                before: (BEFORE[down] * 256 + SLIDE[across]) as u32,
                after: AFTER[down] * 256,
                sets: [self.video_latch >> 4 & 1, self.video_latch >> 5 & 1 | 2],
            };
        }
        if self.variant.galaga() {
            let v = self.video_latch;
            self.stars = Stars {
                on: v & 0x20 != 0,
                shift: if v & 0x20 != 0 { self.stars.shift } else { 0x7FFF },
                before: (22 * 256 + SLIDE[usize::from(v & 7)]) as u32,
                after: 10 * 256,
                sets: [v >> 3 & 1, v >> 4 & 1 | 2],
            };
        }
    }
}

impl Galaga {
    pub fn new(variant: Variant, roms: &Roms) -> Result<Galaga, String> {
        let rom = Rom::new(variant, roms)?;
        for (kind, program) in &roms.helpers {
            let (name, len, _) = kind.file();
            if program.len() != len {
                return Err(format!("{name} is {} bytes, not {len}", program.len()));
            }
        }
        let cpu = || Cpu { z80: Z80::new(), now: PHASE };
        Ok(Galaga {
            cpus: [cpu(), cpu(), cpu()],
            hw: Hw::new(variant, &roms.helpers, &roms.speech),
            rom,
            video: vec![0; WIDTH * HEIGHT],
            native: vec![0; NATIVE_W * NATIVE_H],
            audio: Vec::with_capacity(SAMPLES_PER_FRAME),
        })
    }

    pub fn variant(&self) -> Variant {
        self.hw.variant
    }

    pub fn set_ports(&mut self, ports: Ports) {
        self.hw.ports = ports;
    }

    /// The last frame, upright, 0x00RRGGBB.
    pub fn video(&self) -> &[u32] {
        &self.video
    }

    /// The last frame's sound, mono, 48 kHz (792 samples).
    pub fn audio(&self) -> &[i16] {
        &self.audio
    }

    /// A byte as the first Z80 would read it from the memories.
    pub fn peek(&self, addr: u16) -> u8 {
        if self.rom.is_ram[usize::from(addr >> 10)] { self.hw.ram[self.hw.ram_at(addr)] } else { 0 }
    }

    /// The board's reset, which the watchdog gives: the Z80s start again and the latches clear. The
    /// memories keep what they held.
    fn reset(&mut self, at: u64) {
        let panel = self.hw.panel();
        for c in &mut self.cpus {
            c.z80.reset();
            c.z80.set_irq(false);
            c.now = at + PHASE;
        }
        let hw = &mut self.hw;
        hw.io.hold(at, true, panel);
        hw.io.reset();
        if let Some(b) = &mut hw.bosco {
            b.io.hold(at, true, panel);
            b.io.reset();
            b.nmi = false;
        }
        hw.latch = 0;
        hw.video_latch = 0;
        hw.bank = 0;
        hw.main_irq = None;
        hw.sub_irq = None;
        hw.sound_nmi = None;
        hw.nmi = false;
        hw.stars = Stars { on: false, shift: 0x7FFF, before: 0, after: 0, sets: [0; 2] };
        hw.kick(at);
    }

    /// Runs one frame, VBLANK to VBLANK.
    pub fn run_frame(&mut self) {
        let start = self.hw.frame_start;
        loop {
            let held = self.hw.latch & 8 == 0;
            // The Z80 furthest behind goes next; the first one on a tie.
            let mut next = 0;
            if !held {
                for i in 1..3 {
                    if self.cpus[i].now < self.cpus[next].now {
                        next = i;
                    }
                }
            }
            let now = self.cpus[next].now;
            let event = usize::from(self.hw.event);
            let due = start + FRAME_EVENTS[event];
            if now >= due {
                self.hw.event += 1;
                match event {
                    0 => {
                        let panel = self.hw.panel();
                        self.hw.nmi |= self.hw.io.run_until(due, panel);
                        self.hw.first_line();
                    }
                    1 | 2 => {
                        if self.hw.latch & 0x0C == 0x08 {
                            self.hw.sound_nmi = Some(due);
                        }
                    }
                    _ => break,
                }
                continue;
            }
            self.step(next);
            if self.hw.variant == Variant::DigDug && self.cpus[0].now >= self.hw.watchdog {
                let at = self.hw.watchdog;
                self.reset(at);
            }
        }
        self.hw.event = 0;
        self.end_frame(start + CYCLES_PER_FRAME);
    }

    /// One instruction of one Z80.
    fn step(&mut self, n: usize) {
        let cpu = &mut self.cpus[n];
        let start = cpu.now;
        if n == 0 {
            let panel = self.hw.panel();
            self.hw.nmi |= self.hw.io.run_until(start.saturating_sub(1), panel);
            if std::mem::take(&mut self.hw.nmi) {
                cpu.z80.nmi();
            }
        }
        if let (1, Some(b)) = (n, &mut self.hw.bosco) {
            b.nmi |= b.io.run_until(start.saturating_sub(1), Panel::default());
            if std::mem::take(&mut b.nmi) {
                cpu.z80.nmi();
            }
        }
        if n == 2 && self.hw.sound_nmi.take_if(|at| *at < start).is_some() {
            cpu.z80.nmi();
        }
        let line = [self.hw.main_irq, self.hw.sub_irq, None][n];
        cpu.z80.set_irq(line.is_some_and(|at| at < start));
        let mut view = View { hw: &mut self.hw, rom: &self.rom, cpu: n, at: start, reset_line: None };
        let t = cpu.z80.step(&mut view);
        let line = view.reset_line;
        cpu.now = start + u64::from(t);
        if let Some((held, at)) = line {
            for c in &mut self.cpus[1..] {
                if held {
                    c.z80.reset();
                }
                c.now = c.now.max(at);
            }
        }
    }

    /// VBLANK: the picture and the sound of the frame that ends, then the interrupts.
    fn end_frame(&mut self, end: u64) {
        let panel = self.hw.panel();
        // The two Z80s the reset line holds wait here with the first.
        for c in &mut self.cpus {
            c.now = c.now.max(end);
        }
        self.render();
        self.hw.nmi |= self.hw.io.run_until(end, panel);
        let running = self.hw.latch & 8 != 0;
        if let Some(b) = &mut self.hw.bosco {
            b.nmi |= b.io.run_until(end, panel);
            b.nmi &= running;
        }
        self.hw.wsg_until(&self.rom, end / CYCLES_PER_WSG);
        self.hw.noise_until(&self.rom, end / CYCLES_PER_WSG / 4);
        let wsg = std::mem::take(&mut self.hw.wsg_out);
        let noise = std::mem::take(&mut self.hw.noise_out);
        self.audio.clear();
        for (four, n) in wsg.chunks_exact(4).zip(&noise) {
            let chip = four.iter().map(|&s| f64::from(namco_wsg::to_i16(s))).sum::<f64>() / 4.0;
            self.audio.push((chip * WSG_SHARE + n * NOISE_SHARE).round().clamp(-32768.0, 32767.0) as i16);
        }
        // What an instruction that ran past the frame's end already made waits for the next one.
        self.hw.wsg_out = wsg[self.audio.len() * 4..].to_vec();
        self.hw.frame_start = end;

        self.hw.io.vblank(true);
        if self.hw.variant != Variant::DigDug {
            self.hw.watchdog -= 1;
            if self.hw.watchdog == 0 {
                self.reset(end);
            }
        }
        if self.hw.latch & 1 != 0 {
            self.hw.main_irq.get_or_insert(end);
        }
        if self.hw.latch & 2 != 0 {
            self.hw.sub_irq.get_or_insert(end);
        }
    }

    fn flipped(&self) -> bool {
        match self.hw.variant {
            Variant::Xevious => self.hw.flip,
            Variant::Bosco => self.hw.video_latch & 1 == 0,
            _ => self.hw.video_latch & 0x80 != 0,
        }
    }

    fn render(&mut self) {
        self.native.fill(0);
        match self.hw.variant {
            Variant::Galaga | Variant::Gatsbee | Variant::Gallag => {
                self.draw_stars();
                self.galaga_sprites();
                self.galaga_text();
            }
            Variant::DigDug => {
                self.digdug_layers();
                self.digdug_sprites();
            }
            Variant::Xevious => {
                self.xevious_layer(true);
                self.xevious_sprites();
                self.xevious_layer(false);
            }
            Variant::Bosco => {
                self.render_bosco();
                self.video.copy_from_slice(&self.native);
                return;
            }
        }
        // Turned a quarter clockwise: the raster's left edge is the screen's top.
        for (y, row) in self.video.chunks_exact_mut(WIDTH).enumerate() {
            for (x, p) in row.iter_mut().enumerate() {
                *p = self.native[(NATIVE_H - 1 - x) * NATIVE_W + y];
            }
        }
    }

    /// The 05xx: a 16-bit shift register steps once a pixel, and shows a star wherever it holds one of a
    /// few patterns. It runs a little short of or past a whole round each frame, which makes the stars scroll.
    fn draw_stars(&mut self) {
        // Where its first column falls, and how many of its 256 are shown.
        let (left, shown) = match self.hw.variant {
            Variant::Bosco => (if self.flipped() { 64 } else { 0 }, 224),
            _ => (16, 256),
        };
        let s = &mut self.hw.stars;
        if !s.on {
            return;
        }
        let mut v = s.shift;
        let step = |v: &mut u16| {
            let bit = (*v ^ *v >> 3 ^ *v >> 5 ^ *v >> 10) & 1;
            *v = *v >> 1 | bit << 15;
        };
        for _ in 0..s.before {
            step(&mut v);
        }
        for y in 0..NATIVE_H {
            for x in 0..256 {
                if v & 0xFA14 == 0x7800 && x < shown {
                    let set = (v >> 10 & 1) << 1 | v >> 8 & 1;
                    if s.sets.contains(&(set as u8)) {
                        let colour = !(v >> 5 & 7 | v << 3 & 0x18 | v << 2 & 0x20) & 0x3F;
                        self.native[y * NATIVE_W + left + x] = self.rom.star_pens[usize::from(colour)];
                    }
                }
                step(&mut v);
            }
        }
        for _ in 0..s.after {
            step(&mut v);
        }
        s.shift = v;
    }

    /// Bosconian's picture: the playfield's 224 columns, then the radar's 64, which the board shows three pixels
    /// to the left, over the playfield's last three.
    fn render_bosco(&mut self) {
        let flip = self.flipped();
        let field = if flip { (64, 288) } else { (0, 224) };
        self.draw_stars();
        // Six sprites, at the end of the two halves of the radar's memory.
        for i in 0..6 {
            let at = 0x83D4 - 0x7800 + 2 * i;
            let (r, more) = (&self.hw.ram, at + 0x800);
            let (what, across, down, colour) = (r[at], r[at + 1], r[more], r[more + 1]);
            let sx = i32::from(across) - 2 + if flip { 31 } else { 0 };
            let sy = 224 - i32::from(down);
            self.sprite(usize::from(what >> 2), usize::from(colour & 0x3F), 4, what & 1 != 0, what & 2 != 0, sx, sy, field);
        }
        let [sx, _, sy, _] = self.hw.scroll.map(usize::from);
        for y in 0..NATIVE_H {
            // The picture starts at the raster's line 16.
            let line = y + 16;
            for x in 0..NATIVE_W {
                let ours = (field.0 as usize..field.1 as usize).contains(&x);
                // Where that is in the layer, which a flipped screen turns round as a whole.
                let (cells, wide, lx, ly) = if ours {
                    let (lx, ly) = if flip { (!(x + 480 - sx), !(line + 256 - sy)) } else { (x + sx, line + sy) };
                    (0x8400 - 0x7800, 32, lx & 255, ly & 255)
                } else {
                    let (lx, ly) = if flip { (!(x + 32), !line) } else { (x, line) };
                    (0x8000 - 0x7800, 32, lx & 63, ly & 255)
                };
                let cell = cells + (ly >> 3) * wide + (lx >> 3);
                let (code, attr) = (usize::from(self.hw.ram[cell]), self.hw.ram[cell + 0x800]);
                let px = if attr & 0x40 == 0 { lx & 7 ^ 7 } else { lx & 7 };
                let py = if attr & 0x80 != 0 { ly & 7 ^ 7 } else { ly & 7 };
                let p = self.rom.text[code * 64 + py * 8 + px];
                let pen = self.rom.text_pens[usize::from(attr & 0x3F) * 4 + usize::from(p)];
                if pen != CLEAR {
                    self.native[y * NATIVE_W + x] = pen;
                }
            }
        }
        self.radar_dots(flip);
        for row in self.native.chunks_exact_mut(NATIVE_W) {
            if flip {
                row.copy_within(0..64, 3);
                row[..3].fill(0);
            } else {
                row.copy_within(224.., 221);
                row[285..].fill(0);
            }
        }
    }

    /// The shots and the radar's ships: twelve dots of 4 x 4, in one of eight shapes.
    fn radar_dots(&mut self, flip: bool) {
        let Some(b) = &self.hw.bosco else { return };
        for i in 4..16 {
            let attr = b.dots[i];
            let at = 0x83F0 - 0x7800 + i;
            let (across, down) = (self.hw.ram[at], self.hw.ram[at + 0x800]);
            let left = i32::from(across) + if attr & 1 == 0 { 256 } else { 0 } - if flip { 3 } else { 2 };
            let top = 235 - i32::from(down) + if flip { 2 } else { 0 };
            let shape = &self.rom.map[usize::from(attr >> 1 & 7 ^ 7) * 16..][..16];
            for (n, &v) in shape.iter().enumerate() {
                let n = if flip { n } else { 15 - n } as i32;
                let (x, y) = (left + (n & 3), top + (n >> 2));
                if v & 4 == 0 && (0..NATIVE_W as i32).contains(&x) && (0..NATIVE_H as i32).contains(&y) {
                    self.native[y as usize * NATIVE_W + x as usize] = self.rom.tile_pens[usize::from(v & 3)];
                }
            }
        }
    }

    /// Draws a sprite's 16 x 16 pixels with its top left at (sx, sy), between columns `from` and `to`.
    #[allow(clippy::too_many_arguments)]
    fn sprite(&mut self, code: usize, colour: usize, per_colour: usize, fx: bool, fy: bool, sx: i32, sy: i32, span: (i32, i32)) {
        let count = self.rom.sprites.len() / 256;
        let pix = &self.rom.sprites[code % count * 256..][..256];
        let pens = &self.rom.sprite_pens[colour * per_colour..][..per_colour];
        for dy in 0..16i32 {
            let y = sy + dy;
            if !(0..NATIVE_H as i32).contains(&y) {
                continue;
            }
            let from_y = if fy { 15 - dy } else { dy } as usize;
            for dx in 0..16i32 {
                let x = sx + dx;
                if x < span.0 || x >= span.1 {
                    continue;
                }
                let from_x = if fx { 15 - dx } else { dx } as usize;
                let pen = pens[usize::from(pix[from_y * 16 + from_x])];
                if pen != CLEAR {
                    self.native[y as usize * NATIVE_W + x as usize] = pen;
                }
            }
        }
    }

    /// The three bytes pairs that make sprite `i` of 64, from the ends of three memories.
    fn sprite_bytes(&self, at: [u16; 3], i: usize) -> [[u8; 2]; 3] {
        at.map(|a| {
            let p = self.hw.ram_at(a) + 2 * i;
            [self.hw.ram[p], self.hw.ram[p + 1]]
        })
    }

    fn galaga_sprites(&mut self) {
        let flip = self.flipped();
        for i in 0..64 {
            let [what, place, shape] = self.sprite_bytes([0x8B80, 0x9380, 0x9B80], i);
            let code = usize::from(what[0] & 0x7F);
            let colour = usize::from(what[1] & 0x3F);
            let (wide, tall) = (usize::from(shape[0] >> 2 & 1), usize::from(shape[0] >> 3 & 1));
            let sx = i32::from(place[1]) - 40 + 0x100 * i32::from(shape[1] & 3);
            // The sprite hardware draws a line behind.
            let sy = ((257 - i32::from(place[0]) - 16 * tall as i32) & 0xFF) - 32;
            let (fx, fy) = ((shape[0] & 1 != 0) != flip, (shape[0] & 2 != 0) != flip);
            for y in 0..=tall {
                for x in 0..=wide {
                    let part = (y ^ (tall & usize::from(fy))) * 2 + (x ^ (wide & usize::from(fx)));
                    let at = (sx + 16 * x as i32, sy + 16 * y as i32);
                    self.sprite(code + part, colour, 4, fx, fy, at.0, at.1, (0, NATIVE_W as i32));
                }
            }
        }
    }

    fn digdug_sprites(&mut self) {
        let flip = self.flipped();
        for i in 0..64 {
            let [what, place, shape] = self.sprite_bytes([0x8B80, 0x9380, 0x9B80], i);
            let colour = usize::from(what[1] & 0x3F);
            let big = usize::from(what[0] >> 7);
            let code = usize::from(what[0]);
            // A big sprite's number counts big ones, from the second half of the set on.
            let code = if big != 0 { code & 0xC0 | (code & 0x3F) << 2 } else { code };
            let sx = i32::from(place[1]) - 39;
            let sy = ((257 - i32::from(place[0]) - 16 * big as i32) & 0xFF) - 32;
            let (fx, fy) = ((shape[0] & 1 != 0) != flip, (shape[0] & 2 != 0) != flip);
            for y in 0..=big {
                for x in 0..=big {
                    let part = (y ^ (big & usize::from(fy))) * 2 + (x ^ (big & usize::from(fx)));
                    let x = (sx + 16 * x as i32) & 0xFF;
                    for x in [x, x + 0x100] {
                        // The two columns of letters at each end stay clear of sprites.
                        self.sprite(code + part, colour, 4, fx, fy, x, sy + 16 * y as i32, (16, 272));
                    }
                }
            }
        }
    }

    /// Where the letter at (column, row) of the 36 x 28 screen is kept: the middle 32 columns row by row,
    /// the two at each end past them, as on Pac-Man's board.
    fn text_cell(col: usize, row: usize) -> usize {
        let (r, c) = (row + 2, col.wrapping_sub(2));
        if c & 0x20 != 0 { r + ((c & 0x1F) << 5) } else { c + (r << 5) }
    }

    /// Draws an 8 x 8 tile of `pix` at (column, row), the whole layer turned round when `flip`.
    fn tile(native: &mut [u32], pix: &[u8], pens: &[u32], col: usize, row: usize, flip: bool) {
        for (i, &p) in pix.iter().enumerate() {
            let pen = pens[usize::from(p)];
            if pen == CLEAR {
                continue;
            }
            let (x, y) = (col * 8 + (i & 7), row * 8 + (i >> 3));
            let (x, y) = if flip { (NATIVE_W - 1 - x, NATIVE_H - 1 - y) } else { (x, y) };
            native[y * NATIVE_W + x] = pen;
        }
    }

    /// A flipped screen takes its letters from the set's second half, which holds them mirrored; the
    /// layer is turned round as a whole, so they're mirrored back.
    fn letter(pix: &[u8], flip: bool) -> [u8; 64] {
        std::array::from_fn(|i| pix[if flip { i ^ 7 } else { i }])
    }

    fn galaga_text(&mut self) {
        let flip = self.flipped();
        for row in 0..28 {
            for col in 0..36 {
                let at = 0x800 + Self::text_cell(col, row);
                let code = usize::from(self.hw.ram[at] & 0x7F) | usize::from(flip) << 7 | usize::from(self.hw.bank) << 8;
                let colour = usize::from(self.hw.ram[at + 0x400] & 0x3F) * 4;
                let pix = Self::letter(&self.rom.text[code * 64..][..64], flip);
                Self::tile(&mut self.native, &pix, &self.rom.text_pens[colour..][..4], col, row, flip);
            }
        }
    }

    fn digdug_layers(&mut self) {
        let flip = self.flipped();
        let v = self.hw.video_latch;
        let picture = usize::from(v & 3) << 10;
        for row in 0..28 {
            for col in 0..36 {
                let cell = Self::text_cell(col, row);
                let ground = usize::from(self.rom.map[picture | cell]);
                // Switched off, the ground is still drawn, in a colour that is all black.
                let colour = if v & 8 != 0 { 15 } else { ground >> 4 } | usize::from(v & 0x30);
                let pix = &self.rom.tiles[ground * 64..][..64];
                Self::tile(&mut self.native, pix, &self.rom.tile_pens[colour * 4..][..4], col, row, flip);

                let code = usize::from(self.hw.ram[0x800 + cell]);
                let colour = if v & 4 != 0 { code & 15 } else { code >> 4 & 0x0E | code >> 3 & 2 };
                let pix = Self::letter(&self.rom.text[(code & 0x7F | usize::from(flip) << 7) * 64..][..64], flip);
                Self::tile(&mut self.native, &pix, &self.rom.text_pens[colour * 2..][..2], col, row, flip);
            }
        }
    }

    /// One of Xevious's two scrolling layers, 64 x 32 tiles, round and round.
    fn xevious_layer(&mut self, ground: bool) {
        let flip = self.hw.flip;
        let [gx, tx, gy, ty] = self.hw.scroll.map(i32::from);
        // Where the layer's first pixel falls on the screen, from the board's own offsets.
        let (left, top) = match (ground, flip) {
            (true, false) => (-20 - gx, -16 - gy),
            (true, true) => (288 - 512 - (288 + 27 - gx), 224 - 256 - (-16 - gy)),
            (false, false) => (-32 - tx, -18 - ty),
            (false, true) => (288 - 512 - (288 + 32 - tx), 224 - 256 - (-10 - ty)),
        };
        let (codes, attributes) = if ground { (0x5000, 0x4000) } else { (0x4800, 0x3800) };
        for y in 0..NATIVE_H {
            let ly = (y as i32 - top) as usize & 0xFF;
            for x in 0..NATIVE_W {
                let lx = (x as i32 - left) as usize & 0x1FF;
                // The layer turned round as a whole.
                let (lx, ly) = if flip { (511 - lx, 255 - ly) } else { (lx, ly) };
                let cell = (ly >> 3) * 64 + (lx >> 3);
                let code = usize::from(self.hw.ram[codes + cell]);
                let attr = usize::from(self.hw.ram[attributes + cell]);
                let (mut px, mut py) = (lx & 7, ly & 7);
                if attr & 0x40 != 0 {
                    px ^= 7;
                }
                if attr & 0x80 != 0 {
                    py ^= 7;
                }
                let pen = if ground {
                    let colour = attr >> 2 & 15 | code >> 3 & 0x10 | (attr & 3) << 5;
                    let p = self.rom.tiles[(code | (attr & 1) << 8) * 64 + py * 8 + px];
                    self.rom.tile_pens[colour * 4 + usize::from(p)]
                } else {
                    let colour = (attr & 3) << 4 | attr >> 2 & 15;
                    if flip {
                        px ^= 7;
                    }
                    let p = self.rom.text[(code | usize::from(flip) << 8) * 64 + py * 8 + px];
                    self.rom.text_pens[colour * 2 + usize::from(p)]
                };
                if pen != CLEAR {
                    self.native[y * NATIVE_W + x] = pen;
                }
            }
        }
    }

    fn xevious_sprites(&mut self) {
        let flip = self.hw.flip;
        for i in 0..64 {
            let [what, place, shape] = self.sprite_bytes([0xA780, 0x8780, 0x9780], i);
            if what[1] & 0x40 != 0 {
                continue;
            }
            let code =
                if shape[0] & 0x80 != 0 { usize::from(what[0] & 0x3F) + 0x100 } else { usize::from(what[0]) };
            let colour = usize::from(what[1] & 0x3F);
            let (wide, tall) = (usize::from(shape[0] & 1), usize::from(shape[0] >> 1 & 1));
            let (fx, fy) = ((shape[0] & 4 != 0) != flip, (shape[0] & 8 != 0) != flip);
            let sx = i32::from(place[1]) - 40 + 0x100 * i32::from(shape[1] & 1);
            let sy = 223 - i32::from(place[0]);
            let code = code & !(wide | tall << 1);
            // The place given is the bottom left piece's. A wide one that isn't tall sits a piece higher when it's
            // turned over, and a tall one that isn't wide a piece to the right when it's mirrored.
            let bottom = if wide != 0 && tall == 0 && fy { sy - 16 } else { sy };
            let sx = if tall != 0 && wide == 0 && fx { sx + 16 } else { sx };
            for y in 0..=tall {
                for x in 0..=wide {
                    let part = (if fy { tall - y } else { y }) * 2 + if fx { wide - x } else { x };
                    let at = (sx + 16 * x as i32, bottom - 16 * (tall - y) as i32);
                    self.sprite(code + part, colour, 8, fx, fy, at.0, at.1, (0, NATIVE_W as i32));
                }
            }
        }
    }

    /// The byte of the board's memory at `addr`, if memory is what's there (for cheat codes).
    pub fn memory_byte(&mut self, addr: u16) -> Option<&mut u8> {
        let at = self.rom.is_ram[usize::from(addr >> 10)].then(|| self.hw.ram_at(addr))?;
        self.hw.ram.get_mut(at)
    }

    /// The first Z80's program byte at `addr`, if the program is what's there.
    pub fn program_bytes(&mut self, addr: u16) -> Vec<&mut u8> {
        self.rom.program[0].get_mut(usize::from(addr)).into_iter().collect()
    }

    /// How much memory these boards share with the app, in the layout RetroAchievements numbers it by (measured,
    /// tests/shared_memory.rs). FinalBurn Neo shares none of Bosconian's, so that one's is ours: as the Z80s see it.
    pub fn shared_size(&self) -> usize {
        match self.hw.variant {
            Variant::Xevious => 0x5800,
            Variant::Bosco => 0x1800,
            _ => 0x1400,
        }
    }

    /// The board's memories and where each sits in the shared memory.
    pub fn memory(&mut self) -> Vec<(usize, &mut [u8])> {
        // Each piece's place there, its address here and its length, in address order.
        let pieces: &[(usize, usize, usize)] = match self.hw.variant {
            Variant::Xevious => {
                &[(0, 0x7800, 0x1000), (0x1800, 0x9000, 0x800), (0x2800, 0xA000, 0x800), (0x3800, 0xB000, 0x2000)]
            }
            Variant::Bosco => &[(0, 0x7800, 0x1800)],
            _ => &[(0, 0x8000, 0xC00), (0xC00, 0x9000, 0x400), (0x1000, 0x9800, 0x400)],
        };
        let (mut rest, mut at) = (self.hw.ram.as_mut_slice(), 0x7800);
        let mut out = Vec::with_capacity(pieces.len());
        for &(place, start, len) in pieces {
            let (piece, after) = std::mem::take(&mut rest)[start - at..].split_at_mut(len);
            out.push((place, piece));
            (rest, at) = (after, start + len);
        }
        out
    }

    /// Dig Dug's 64 bytes that outlast the power.
    pub fn save_ram(&mut self) -> Option<&mut [u8]> {
        (self.hw.variant == Variant::DigDug).then_some(self.hw.earom.bytes.as_mut_slice())
    }

    /// A save state: the Z80s and the board, bincode.
    pub fn save_state(&self) -> Vec<u8> {
        let mut out = bincode::serialize(&(&self.cpus, &self.hw)).expect("a board state always serialises");
        if let Some(b) = &self.hw.bosco {
            bincode::serialize_into(&mut out, b).expect("a board state always serialises");
        }
        out
    }

    /// Restores `save_state`'s bytes. On an error the board is unchanged.
    pub fn load_state(&mut self, data: &[u8]) -> Result<(), String> {
        let bad = |e| format!("not a Galaga, Bosconian, Dig Dug or Xevious board state: {e}");
        let mut data = data;
        let (cpus, mut hw): ([Cpu; 3], Hw) = bincode::deserialize_from(&mut data).map_err(bad)?;
        if hw.variant != self.hw.variant || hw.ram.len() != self.hw.ram.len() || hw.earom.bytes.len() != 64 {
            return Err("that state is from a different board".into());
        }
        hw.io.take_programs(&self.hw.io)?;
        if let Some(ours) = &self.hw.bosco {
            let mut b: Box<Bosco> = bincode::deserialize_from(&mut data).map_err(bad)?;
            b.io.take_programs(&ours.io)?;
            hw.bosco = Some(b);
        }
        self.cpus = cpus;
        self.hw = hw;
        Ok(())
    }
}
