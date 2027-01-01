//! Boards of two Z80s, one for the game and one for the sound (`z80_pair_sound`): Konami's Time Pilot (1982),
//! Power Surge (1988, on Time Pilot's board) and Pooyan (1982), Tehkan's Bomb Jack (1984) and Capcom's 1942
//! (1984).
//!
//! All five show 256 x 224 pixels on a monitor on its side: a layer or two of tiles and a couple of dozen
//! sprites, with the colours in PROMs (Bomb Jack's in memory). They differ in where things are:
//!
//! | | Time Pilot | Pooyan | Bomb Jack | 1942 |
//! |---|---|---|---|---|
//! | Z80 | 3.072 MHz | 3.072 MHz | 4 MHz | 3 MHz |
//! | memory | A800h | 8800h | 8000h | E000h |
//! | tiles | A000h | 8000h | 9000h | D000h text, D800h ground |
//! | sprites | B000h, B400h | 9000h, 9400h | 9800h | CC00h |
//! | registers | C000h, C300h | A000h-A1FFh | 9A00h, 9E00h, B000h, B800h | C800h-C806h |
//! | interrupt | NMI at VBLANK | NMI at VBLANK | NMI at VBLANK | RST 8 and RST 10h, by a PROM's lines |
//!
//! **Time Pilot** changes its sprites while the beam is on the screen, so that it has more than 24 (the clouds
//! are made of them); its picture is drawn a line at a time, each with what the memories hold as the
//! line starts. The others' pictures are drawn at VBLANK, from what the memories hold then, as MAME draws
//! them. Time Pilot's exact video timing isn't known: like MAME, this has 256 lines at 60 Hz.
//!
//! A frame here starts as VBLANK does, at line 240.

use serde::{Deserialize, Serialize};

use crate::z80::{Bus, Z80};
use crate::z80_pair_sound::{self as sound, Event, Sound};

/// The picture as the player sees it, upright.
pub const WIDTH: usize = 224;
pub const HEIGHT: usize = 256;
/// The raster's own way round, and its first line on the screen.
const NATIVE_W: usize = 256;
const TOP: usize = 16;
const VBLANK: u64 = 240;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Variant {
    TimePilot,
    /// Time Pilot's board with a monitor the other way up, an interrupt that can't be switched off, and a
    /// chip that answers 80h at 6004h.
    PowerSurge,
    Pooyan,
    BombJack,
    C1942,
}

impl Variant {
    pub const fn cpu_hz(self) -> u32 {
        match self {
            Variant::TimePilot | Variant::PowerSurge | Variant::Pooyan => 3_072_000,
            Variant::BombJack => 4_000_000,
            Variant::C1942 => 3_000_000,
        }
    }

    const fn lines(self) -> u64 {
        match self {
            Variant::TimePilot | Variant::PowerSurge => 256,
            Variant::Pooyan | Variant::BombJack => 264,
            Variant::C1942 => 262,
        }
    }

    const fn cycles_per_line(self) -> u64 {
        match self {
            Variant::TimePilot | Variant::PowerSurge => 200,
            Variant::Pooyan | Variant::C1942 => 192,
            Variant::BombJack => 256,
        }
    }

    /// Where the beam stands to the Z80's cycles is chance on a real board. This is how MAME's arithmetic has it
    /// (the two crystals' periods, rounded), so that the tests can hold the two together to the cycle.
    const fn early(self) -> u64 {
        if self.time_pilot() { 0 } else { 1 }
    }

    pub const fn cycles_per_frame(self) -> u64 {
        self.lines() * self.cycles_per_line()
    }

    pub fn frames_per_second(self) -> f64 {
        f64::from(self.cpu_hz()) / self.cycles_per_frame() as f64
    }

    const fn sound(self) -> sound::Kind {
        match self {
            Variant::TimePilot | Variant::PowerSurge | Variant::Pooyan => sound::Kind::Konami,
            Variant::BombJack => sound::Kind::Tehkan,
            Variant::C1942 => sound::Kind::Capcom,
        }
    }

    const fn time_pilot(self) -> bool {
        matches!(self, Variant::TimePilot | Variant::PowerSurge)
    }

    /// What a read nothing answers gives, as in MAME.
    const fn open_bus(self) -> u8 {
        if matches!(self, Variant::Pooyan | Variant::BombJack) { 0 } else { 0xFF }
    }

    /// The address the board's memories start at, and how far they go.
    const fn ram(self) -> (u16, usize) {
        match self {
            Variant::TimePilot | Variant::PowerSurge => (0xA000, 0x2000),
            Variant::Pooyan => (0x8000, 0x2000),
            Variant::BombJack => (0x8000, 0x1E00),
            Variant::C1942 => (0xCC00, 0x2400),
        }
    }

    /// Where in the board's memories `addr` is, if memory answers there. Some of it can only be written.
    fn place(self, addr: u16, write: bool) -> Option<usize> {
        let a = match (self, addr) {
            (Variant::TimePilot | Variant::PowerSurge, 0xA000..=0xAFFF) | (Variant::Pooyan, 0x8000..=0x8FFF) => addr,
            (Variant::TimePilot | Variant::PowerSurge, 0xB000..=0xBFFF) | (Variant::Pooyan, 0x9000..=0x9FFF) => {
                addr & !0x0B00
            }
            (Variant::BombJack, 0x8000..=0x97FF) => addr,
            (Variant::BombJack, 0x9800..=0x99FF) if write => addr & !0x0180,
            (Variant::BombJack, 0x9A00..=0x9BFF) if write => addr & !0x01FE,
            (Variant::BombJack, 0x9C00..=0x9DFF) => addr & !0x0100,
            (Variant::C1942, 0xCC00..=0xCC7F) if write => addr,
            (Variant::C1942, 0xD000..=0xDBFF | 0xE000..=0xEFFF) => addr,
            _ => return None,
        };
        Some(usize::from(a - self.ram().0))
    }
}

/// The set's chips, as MAME's regions hold them.
#[derive(Clone, Debug, Default)]
pub struct Roms {
    pub main: Vec<u8>,
    pub sound: Vec<u8>,
    /// The letters (on Time Pilot and Pooyan, all the tiles), 1942's and Bomb Jack's ground tiles, and the
    /// sprites.
    pub text: Vec<u8>,
    pub tiles: Vec<u8>,
    pub sprites: Vec<u8>,
    /// Bomb Jack's background pictures.
    pub maps: Vec<u8>,
    /// Time Pilot's and Pooyan's PROMs; 1942's three colour PROMs, then the lookup tables of its letters, tiles
    /// and sprites.
    pub proms: Vec<u8>,
    /// 1942's interrupt PROM.
    pub irq_prom: Vec<u8>,
}

/// The five input ports, in MAME's order: Time Pilot and Pooyan IN0, IN1, IN2, DSW0, DSW1; Bomb Jack P1, P2,
/// SYSTEM, SW1, SW2; 1942 SYSTEM, P1, P2, DSWA, DSWB.
pub type Ports = [u8; 5];

/// A pen that shows what's behind.
const CLEAR: u32 = 0xFF00_0000;

/// Everything the ROMs decide, decoded once. Tiles and sprites are a pen a byte; the pens are colours
/// (0x00RRGGBB) or CLEAR.
struct Rom {
    program: Vec<u8>,
    text: Vec<u8>,
    tiles: Vec<u8>,
    sprites: Vec<u8>,
    /// Bomb Jack's sprites again, as 32 x 32 ones.
    big: Vec<u8>,
    maps: Vec<u8>,
    text_pens: Vec<u32>,
    tile_pens: Vec<u32>,
    sprite_pens: Vec<u32>,
    irq: Vec<u8>,
}

/// Unpacks `count` pictures of `w` by `h` pixels: `pen(code, x, y)` reads one pixel.
fn unpack(count: usize, w: usize, h: usize, pen: impl Fn(usize, usize, usize) -> u8) -> Vec<u8> {
    let mut out = Vec::with_capacity(count * w * h);
    for code in 0..count {
        for y in 0..h {
            out.extend((0..w).map(|x| pen(code, x, y)));
        }
    }
    out
}

/// Two bits of a pixel from a byte that holds four: the low nibble's the high bit.
fn two_bits(byte: u8, x: usize) -> u8 {
    (byte >> (3 - (x & 3)) & 1) << 1 | byte >> (7 - (x & 3)) & 1
}

fn three_planes(rom: &[u8], at: usize, x: usize) -> u8 {
    let plane = rom.len() / 3;
    (0..3).fold(0, |v, p| v << 1 | rom[p * plane + at] >> (7 - (x & 7)) & 1)
}

/// The byte of Bomb Jack's 16 x 16 pictures, and 1942's ground tiles, that holds (x, y).
fn block_byte(x: usize, y: usize) -> usize {
    (x & 8) + (y & 7) + ((y & 8) << 1)
}

fn weigh(bits: u32, weights: &[u32]) -> u32 {
    weights.iter().enumerate().filter(|(i, _)| bits >> i & 1 != 0).map(|(_, w)| w).sum()
}

fn rgb(r: u32, g: u32, b: u32) -> u32 {
    r << 16 | g << 8 | b
}

/// The level of a gun fed through these resistors with 1 kohm to ground beside them, where all of `full` on is
/// full brightness.
fn gun(bits: u32, ohms: &[f64], full: &[f64]) -> u32 {
    let share = |on: f64, ohms: &[f64]| on / (ohms.iter().map(|r| 1.0 / r).sum::<f64>() + 1e-3);
    let on: f64 = ohms.iter().enumerate().filter(|(i, _)| bits >> i & 1 != 0).map(|(_, r)| 1.0 / r).sum();
    (255.0 * share(on, ohms) / share(full.iter().map(|r| 1.0 / r).sum(), full) + 0.5) as u32
}

impl Rom {
    fn new(v: Variant, roms: &Roms) -> Result<Rom, String> {
        let need = |what: &str, v: &[u8], len: usize| {
            if v.len() < len { Err(format!("{what} is {} bytes, the board needs {len}", v.len())) } else { Ok(()) }
        };
        let sizes: (usize, usize, usize, usize, usize, usize) = match v {
            Variant::TimePilot | Variant::PowerSurge => (0x6000, 0x2000, 0, 0x4000, 0, 0x1C0),
            Variant::Pooyan => (0x8000, 0x2000, 0, 0x2000, 0, 0x220),
            Variant::BombJack => (0xE000, 0x3000, 0x6000, 0x6000, 0x1000, 0),
            Variant::C1942 => (0x20000, 0x2000, 0xC000, 0x10000, 0, 0x600),
        };
        need("the program", &roms.main, sizes.0)?;
        need("the letters", &roms.text, sizes.1)?;
        need("the tiles", &roms.tiles, sizes.2)?;
        need("the sprites", &roms.sprites, sizes.3)?;
        need("the background map", &roms.maps, sizes.4)?;
        need("the colour PROMs", &roms.proms, sizes.5)?;
        let p = &roms.proms;
        let (text, tiles, sprites) = (&roms.text[..], &roms.tiles[..], &roms.sprites[..]);
        let mut r = Rom {
            program: roms.main[..sizes.0].to_vec(),
            text: Vec::new(),
            tiles: Vec::new(),
            sprites: Vec::new(),
            big: Vec::new(),
            maps: roms.maps.clone(),
            text_pens: Vec::new(),
            tile_pens: Vec::new(),
            sprite_pens: Vec::new(),
            irq: Vec::new(),
        };
        // Konami's two-bit tiles, 16 bytes each, and sprites, 64 each.
        let tile = |t: &[u8], code: usize, x: usize, y: usize| two_bits(t[code * 16 + (x >> 2) * 8 + y], x);
        let sprite = |t: &[u8], code: usize, x: usize, y: usize| {
            two_bits(t[code * 64 + (x >> 2) * 8 + (y & 7) + if y >= 8 { 32 } else { 0 }], x)
        };
        match v {
            Variant::TimePilot | Variant::PowerSurge => {
                r.text = unpack(text.len() / 16, 8, 8, |c, x, y| tile(text, c, x, y));
                r.sprites = unpack(sprites.len() / 64, 16, 16, |c, x, y| sprite(sprites, c, x, y));
                // Five bits a gun, over two PROMs.
                let colours: Vec<u32> = (0..32)
                    .map(|i| {
                        let v = u32::from(p[i]) << 8 | u32::from(p[32 + i]);
                        let five = |from: u32| weigh(v >> from & 31, &[0x19, 0x24, 0x35, 0x40, 0x4D]);
                        rgb(five(1), five(6), five(11))
                    })
                    .collect();
                let colour = |v: u8, bank: usize| colours[usize::from(v & 15) + bank];
                r.sprite_pens =
                    (0..256).map(|i| if i & 3 == 0 { CLEAR } else { colour(p[0x40 + i], 0) }).collect();
                r.text_pens = (0..128).map(|i| colour(p[0x140 + i], 16)).collect();
            }
            Variant::Pooyan => {
                // Four bits: the second half of the set has the high two.
                let half = text.len() / 2;
                r.text = unpack(half / 16, 8, 8, |c, x, y| tile(&text[half..], c, x, y) << 2 | tile(text, c, x, y));
                let half = sprites.len() / 2;
                r.sprites = unpack(half / 64, 16, 16, |c, x, y| {
                    sprite(&sprites[half..], c, x, y) << 2 | sprite(sprites, c, x, y)
                });
                const THREE: [f64; 3] = [1000.0, 470.0, 220.0];
                let colours: Vec<u32> = p[..32]
                    .iter()
                    .map(|&v| {
                        let v = u32::from(v);
                        rgb(gun(v & 7, &THREE, &THREE), gun(v >> 3 & 7, &THREE, &THREE), gun(v >> 6, &THREE[1..], &THREE))
                    })
                    .collect();
                r.text_pens = p[0x20..0x120].iter().map(|&v| colours[usize::from(v & 15) + 16]).collect();
                // Here it's the colour, not the pixel, that says what can be seen through.
                r.sprite_pens = p[0x120..0x220]
                    .iter()
                    .map(|&v| if v & 15 == 0 { CLEAR } else { colours[usize::from(v & 15)] })
                    .collect();
            }
            Variant::BombJack => {
                let (text, tiles, sprites) = (&text[..0x3000], &tiles[..0x6000], &sprites[..0x6000]);
                r.text = unpack(512, 8, 8, |c, x, y| three_planes(text, c * 8 + y, x));
                r.tiles = unpack(256, 16, 16, |c, x, y| three_planes(tiles, c * 32 + block_byte(x, y), x));
                r.sprites = unpack(256, 16, 16, |c, x, y| three_planes(sprites, c * 32 + block_byte(x, y), x));
                // Four 16 x 16 ones make a big one: left and right, then the two below.
                r.big = unpack(64, 32, 32, |c, x, y| {
                    let part = (x >> 4) + (y >> 4) * 2;
                    three_planes(sprites, c * 128 + part * 32 + block_byte(x & 15, y & 15), x)
                });
            }
            Variant::C1942 => {
                need("the interrupt PROM", &roms.irq_prom, 0x100)?;
                r.irq = roms.irq_prom[..0x100].to_vec();
                // Each pair of bytes has a row's left half and its right.
                let pair = |t: &[u8], at: usize, x: usize| two_bits(t[at + (x >> 2 & 1)], x);
                r.text = unpack(512, 8, 8, |c, x, y| pair(text, c * 16 + y * 2, x));
                r.tiles = unpack(512, 16, 16, |c, x, y| {
                    let at = c * 32 + (x & 8) * 2 + y;
                    three_planes(&tiles[..0xC000], at, x)
                });
                r.sprites = unpack(512, 16, 16, |c, x, y| {
                    let at = c * 64 + (x & 8) * 4 + y * 2;
                    pair(&sprites[0x8000..], at, x) << 2 | pair(sprites, at, x)
                });
                let gun = |v: u8| weigh(u32::from(v), &[0x0E, 0x1F, 0x43, 0x8F]);
                let colours: Vec<u32> =
                    (0..256).map(|i| rgb(gun(p[i] & 15), gun(p[0x100 + i] & 15), gun(p[0x200 + i] & 15))).collect();
                let colour = |v: u8, bank: usize| colours[usize::from(v & 15) | bank];
                r.text_pens = (0..256).map(|i| if i & 3 == 0 { CLEAR } else { colour(p[0x300 + i], 0x80) }).collect();
                r.tile_pens = (0..1024).map(|i| colour(p[0x400 + (i & 255)], i >> 8 << 4)).collect();
                r.sprite_pens =
                    (0..256).map(|i| if i & 15 == 15 { CLEAR } else { colour(p[0x500 + i], 0x40) }).collect();
            }
        }
        Ok(r)
    }
}

/// The board but for its Z80s.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Hw {
    variant: Variant,
    ram: Vec<u8>,
    /// Konami's latch of eight bits.
    latch: u8,
    nmi_on: bool,
    /// The NMI line is down, and since when it has been, until the Z80 has seen it.
    nmi_line: bool,
    nmi: Option<u64>,
    /// 1942's interrupt: when it came and its instruction (RST 8 or RST 10h).
    irq: Option<(u64, u8)>,
    flip: bool,
    /// Bomb Jack's background picture; 1942's program bank, colours and scroll, and the sound Z80's reset.
    background: u8,
    bank: u8,
    colours: u8,
    scroll: [u8; 2],
    sound_held: bool,
    ports: Ports,
    /// Konami: when the watchdog bites, if it has been kicked once. Bomb Jack: the VBLANKs left.
    watchdog: Option<u64>,
    bite: bool,
    /// The frame's start, the next of its lines to start, and whether its end has come.
    frame_start: u64,
    line: u64,
    frame_over: bool,
    /// What the main Z80 did that the sound board has to hear, by this Z80's clock.
    sent: Vec<(u64, Event)>,
    /// The picture, the raster's way round. Time Pilot's stays as it was while the game has the video off.
    #[serde(skip)]
    native: Vec<u32>,
}

/// The main Z80's view of the board while an instruction runs; `at` follows the bus cycles.
struct View<'a> {
    hw: &'a mut Hw,
    rom: &'a Rom,
    at: u64,
}

impl Bus for View<'_> {
    fn read(&mut self, addr: u16) -> u8 {
        let v = self.hw.load(self.rom, addr, self.at);
        self.at += 3;
        v
    }

    fn fetch(&mut self, addr: u16) -> u8 {
        let v = self.hw.load(self.rom, addr, self.at);
        self.at += 4;
        v
    }

    fn write(&mut self, addr: u16, val: u8) {
        self.hw.advance(self.rom, self.at);
        self.hw.store(addr, val, self.at);
        self.at += 3;
    }

    // Nothing is wired to the I/O ports.
    fn input(&mut self, _port: u16) -> u8 {
        self.at += 4;
        self.hw.variant.open_bus()
    }

    fn output(&mut self, _port: u16, _val: u8) {
        self.at += 4;
    }

    fn int_ack(&mut self) -> u8 {
        self.hw.irq.take().map_or(0xFF, |(_, op)| op)
    }
}

impl Hw {
    fn new(variant: Variant) -> Hw {
        let mut hw = Hw {
            variant,
            ram: vec![0; variant.ram().1],
            latch: 0,
            nmi_on: false,
            nmi_line: false,
            nmi: None,
            irq: None,
            flip: false,
            background: 0,
            bank: 0,
            colours: 0,
            scroll: [0; 2],
            sound_held: false,
            ports: [0; 5],
            watchdog: None,
            bite: false,
            frame_start: 0,
            // The power comes on with the VBLANK already begun.
            line: 1,
            frame_over: false,
            sent: Vec::new(),
            native: Vec::new(),
        };
        hw.reset();
        hw
    }

    /// What a reset clears. Bomb Jack's registers keep what they have.
    fn reset(&mut self) {
        self.nmi = None;
        match self.variant {
            Variant::BombJack => self.watchdog = Some(8),
            Variant::C1942 => {}
            _ => {
                self.latch = 0;
                self.flip = true;
                self.nmi_line = false;
                self.watchdog = None;
            }
        }
        self.nmi_on &= self.variant == Variant::BombJack;
    }

    fn at_ram(&self, addr: u16) -> usize {
        usize::from(addr - self.variant.ram().0)
    }

    fn load(&mut self, rom: &Rom, addr: u16, at: u64) -> u8 {
        let a = usize::from(addr);
        if let Some(i) = self.variant.place(addr, false) {
            return self.ram[i];
        }
        let port = |n: u16| usize::from(n);
        match self.variant {
            Variant::TimePilot | Variant::PowerSurge => match addr {
                0..=0x5FFF => rom.program[a],
                0x6004 if self.variant == Variant::PowerSurge => 0x80,
                0xC000..=0xCFFF => match addr & 0x0300 {
                    0x0000 => ((at.saturating_sub(self.frame_start)) / self.variant.cycles_per_line() + VBLANK) as u8,
                    0x0200 => self.ports[4],
                    0x0300 => self.ports[port(addr >> 5 & 3)],
                    _ => 0xFF,
                },
                _ => 0xFF,
            },
            Variant::Pooyan => match addr {
                0..=0x7FFF => rom.program[a],
                0xA000.. => match addr & 0x01FF {
                    a if a & 0x0180 == 0 => self.ports[4],
                    a if a & 0x0180 == 0x80 => self.ports[port(a >> 5 & 3)],
                    _ => 0,
                },
                _ => 0,
            },
            Variant::BombJack => match addr {
                0..=0x7FFF | 0xC000..=0xDFFF => rom.program[a],
                0xB000..=0xB7FF => match addr & 7 {
                    3 => {
                        if self.watchdog.is_some() {
                            self.watchdog = Some(8);
                        }
                        0
                    }
                    n @ 0..=2 => self.ports[port(n)],
                    n @ 4..=5 => self.ports[port(n - 1)],
                    _ => 0,
                },
                _ => 0,
            },
            Variant::C1942 => match addr {
                0..=0x7FFF => rom.program[a],
                0x8000..=0xBFFF => rom.program[0x10000 + usize::from(self.bank) * 0x4000 + (a & 0x3FFF)],
                0xC000..=0xC004 => self.ports[a & 7],
                _ => 0xFF,
            },
        }
    }

    fn store(&mut self, addr: u16, val: u8, at: u64) {
        if let Some(i) = self.variant.place(addr, true) {
            let sizes = self.variant == Variant::BombJack && addr & 0xFE00 == 0x9A00;
            self.ram[i] = if sizes { val & 15 } else { val };
            return;
        }
        let three_seconds = Some(at + 3 * u64::from(self.variant.cpu_hz()));
        match self.variant {
            Variant::TimePilot | Variant::PowerSurge => match addr {
                0xC000..=0xCFFF => match addr & 0x0300 {
                    0x0000 => self.sent.push((at, Event::Latch(0, val))),
                    0x0200 => self.watchdog = three_seconds,
                    0x0300 if addr & 0x0CF0 == 0 => self.latch_bit((addr >> 1 & 7) as u8, val & 1 != 0, at),
                    _ => {}
                },
                _ => {}
            },
            Variant::Pooyan => {
                if addr >= 0xA000 {
                    match addr & 0x0180 {
                        0x000 => self.watchdog = three_seconds,
                        0x100 => self.sent.push((at, Event::Latch(0, val))),
                        0x180 => self.latch_bit((addr & 7) as u8, val & 1 != 0, at),
                        _ => {}
                    }
                }
            }
            Variant::BombJack => match addr {
                0x9E00..=0x9FFF => self.background = val & 0x1F,
                0xB000..=0xB7FF => match addr & 7 {
                    0 => self.switch_nmi(val & 1 != 0),
                    3 if val & 1 == 0 => self.watchdog = None,
                    3 => self.watchdog = self.watchdog.or(Some(8)),
                    4 => self.flip = val & 1 != 0,
                    _ => {}
                },
                0xB800..=0xBFFF => self.sent.push((at, Event::Latch(0, val))),
                _ => {}
            },
            Variant::C1942 => match addr {
                0xC800 | 0xC801 => self.sent.push((at, Event::Latch((addr & 1) as u8, val))),
                0xC802 | 0xC803 => self.scroll[usize::from(addr & 1)] = val,
                0xC804 => {
                    self.flip = val & 0x80 != 0;
                    let hold = val & 0x10 != 0;
                    if hold != self.sound_held {
                        self.sound_held = hold;
                        self.sent.push((at, Event::Hold(hold)));
                    }
                }
                0xC805 => self.colours = val & 3,
                0xC806 => self.bank = val & 3,
                _ => {}
            },
        }
    }

    fn switch_nmi(&mut self, on: bool) {
        self.nmi_on = on;
        // Switching it off lets go of the line; one that came before is still taken.
        self.nmi_line &= on;
    }

    /// Time Pilot's latch and Pooyan's have the same things on different bits.
    fn latch_bit(&mut self, bit: u8, on: bool, at: u64) {
        let was = self.latch >> bit & 1 != 0;
        self.latch = self.latch & !(1 << bit) | u8::from(on) << bit;
        let (flip, irq, mute) = if self.variant == Variant::Pooyan { (7, 1, 2) } else { (1, 2, 3) };
        if bit == 0 {
            self.switch_nmi(on);
        } else if bit == flip {
            self.flip = !on;
        } else if bit == irq && on && !was {
            self.sent.push((at, Event::Irq));
        } else if bit == mute {
            self.sent.push((at, Event::Mute(on)));
        }
    }

    /// The beam moves on to where it is at `at`: each line that starts by then does what it does.
    fn advance(&mut self, rom: &Rom, at: u64) {
        let v = self.variant;
        loop {
            let due = (self.frame_start + self.line * v.cycles_per_line()).saturating_sub(v.early());
            if at < due {
                return;
            }
            if self.line == v.lines() {
                self.frame_over = true;
                self.frame_start += v.cycles_per_frame();
                self.line = 0;
                if !v.time_pilot() {
                    for y in TOP..TOP + WIDTH {
                        self.draw_line(rom, y);
                    }
                }
                self.vblank(due);
            }
            let y = (self.line + VBLANK) % v.lines();
            if v.time_pilot() {
                // The video switch; Power Surge's board has none.
                let on = v == Variant::PowerSurge || self.latch & 0x10 != 0;
                if on && (TOP..TOP + WIDTH).contains(&(y as usize)) {
                    self.draw_line(rom, y as usize);
                }
            }
            // The PROM's counter starts with the first line of the first whole picture.
            if v == Variant::C1942 && due >= (v.lines() - VBLANK) * v.cycles_per_line() {
                let p = rom.irq[(y & 0xFF) as usize];
                if p & 8 != 0 {
                    self.irq = Some((due, 0xC7 | p << 3 & 0x18));
                }
                if p & 4 != 0 {
                    self.sent.push((due, Event::Irq));
                }
            }
            self.line += 1;
        }
    }

    fn vblank(&mut self, at: u64) {
        match self.variant {
            Variant::C1942 => return,
            Variant::PowerSurge => self.nmi_line = false,
            Variant::BombJack => {
                self.sent.push((at, Event::Nmi));
                if let Some(left) = &mut self.watchdog {
                    *left -= 1;
                    self.bite = *left == 0;
                }
            }
            _ => {}
        }
        if (self.nmi_on || self.variant == Variant::PowerSurge) && !self.nmi_line {
            self.nmi_line = true;
            self.nmi = Some(at);
        }
    }

    // ---- The picture ------------------------------------------------------------------------

    /// Line `y` of the raster, from what the memories hold now.
    fn draw_line(&mut self, rom: &Rom, y: usize) {
        let mut row = [0u32; NATIVE_W];
        match self.variant {
            Variant::TimePilot | Variant::PowerSurge => {
                let mut over = [false; NATIVE_W];
                self.konami_tiles(rom, y, &mut row, &mut over);
                let mut sprites = [CLEAR; NATIVE_W];
                self.konami_sprites(rom, y, &mut sprites);
                for ((p, s), over) in row.iter_mut().zip(sprites).zip(over) {
                    if s != CLEAR && !over {
                        *p = s;
                    }
                }
            }
            Variant::Pooyan => {
                self.konami_tiles(rom, y, &mut row, &mut [false; NATIVE_W]);
                self.konami_sprites(rom, y, &mut row);
            }
            Variant::BombJack => self.bombjack_line(rom, y, &mut row),
            Variant::C1942 => self.line_1942(rom, y, &mut row),
        }
        self.native[(y - TOP) * NATIVE_W..][..NATIVE_W].copy_from_slice(&row);
    }

    /// The one layer of 32 x 32 tiles; `over` marks the pixels of tiles that go in front of the sprites.
    fn konami_tiles(&self, rom: &Rom, y: usize, row: &mut [u32; NATIVE_W], over: &mut [bool; NATIVE_W]) {
        let pooyan = self.variant == Variant::Pooyan;
        let turn = if self.flip { 0xFF } else { 0 };
        let y = y ^ turn;
        let pens = if pooyan { 16 } else { 4 };
        for (x, (p, over)) in row.iter_mut().zip(over).enumerate() {
            let x = x ^ turn;
            let cell = (y >> 3) * 32 + (x >> 3);
            let attr = usize::from(self.ram[cell]);
            let mut code = usize::from(self.ram[0x400 + cell]);
            let mut colour = attr & 0x0F;
            if !pooyan {
                code |= (attr & 0x20) << 3;
                colour = attr & 0x1F;
                *over = attr & 0x10 != 0;
            }
            let tx = (x & 7) ^ if attr & 0x40 != 0 { 7 } else { 0 };
            let ty = (y & 7) ^ if attr & 0x80 != 0 { 7 } else { 0 };
            *p = rom.text_pens[colour * pens + usize::from(rom.text[code * 64 + ty * 8 + tx])];
        }
    }

    /// 24 sprites, the last drawn in front: Time Pilot goes down its list, Pooyan up.
    fn konami_sprites(&self, rom: &Rom, y: usize, row: &mut [u32; NATIVE_W]) {
        let pooyan = self.variant == Variant::Pooyan;
        let (s1, s2) = (&self.ram[0x1000..0x1040], &self.ram[0x1400..0x1440]);
        for i in 0..24 {
            let at = if pooyan { 0x10 + 2 * i } else { 0x3E - 2 * i };
            let top = if pooyan { 240 } else { 241 } - i32::from(s2[at + 1]);
            let line = y as i32 - top;
            if !(0..16).contains(&line) {
                continue;
            }
            let attr = s2[at];
            let line = line as usize ^ if attr & 0x80 != 0 { 15 } else { 0 };
            let pix = &rom.sprites[usize::from(s1[at + 1]) % (rom.sprites.len() / 256) * 256 + line * 16..][..16];
            let pens = if pooyan {
                &rom.sprite_pens[usize::from(attr & 0x0F) * 16..][..16]
            } else {
                &rom.sprite_pens[usize::from(attr & 0x3F) * 4..][..4]
            };
            // Bit 6 clear mirrors it.
            sprite_row(row, pix, pens, usize::from(s1[at]), attr & 0x40 == 0);
        }
    }

    fn bombjack_line(&self, rom: &Rom, y: usize, row: &mut [u32; NATIVE_W]) {
        let palette = &self.ram[self.at_ram(0x9C00)..][..0x100];
        // Three colours of four bits, in two bytes.
        let colour = |i: usize| {
            let v = u32::from(palette[2 * i]) | u32::from(palette[2 * i + 1]) << 8;
            rgb((v & 15) * 0x11, (v >> 4 & 15) * 0x11, (v >> 8 & 15) * 0x11)
        };
        let turn = if self.flip { 0xFF } else { 0 };
        let y = y ^ turn;
        let mut line = [colour(0); NATIVE_W];
        for (x, p) in line.iter_mut().enumerate() {
            if self.background & 0x10 != 0 {
                let cell = usize::from(self.background & 15) << 9 | (y >> 4) * 16 + (x >> 4);
                let byte = |i: usize| rom.maps.get(i).copied().unwrap_or(0);
                let attr = byte(cell + 0x100);
                let ty = (y & 15) ^ if attr & 0x80 != 0 { 15 } else { 0 };
                let pen = rom.tiles[usize::from(byte(cell)) * 256 + ty * 16 + (x & 15)];
                *p = colour(usize::from(attr & 15) * 8 + usize::from(pen));
            }
            let cell = 0x1000 + (y >> 3) * 32 + (x >> 3);
            let attr = usize::from(self.ram[cell + 0x400]);
            let code = usize::from(self.ram[cell]) | (attr & 0x10) << 4;
            let pen = rom.text[code * 64 + (y & 7) * 8 + (x & 7)];
            if pen != 0 {
                *p = colour((attr & 15) * 8 + usize::from(pen));
            }
        }
        // 24 of the 32 sprites, the lowest in front. Two registers say which pairs make one of 32 x 32.
        let sizes = &self.ram[self.at_ram(0x9A00)..][..2];
        let (low, high) = (sizes[0].min(sizes[1]), sizes[0].max(sizes[1]));
        for i in (8..32usize).rev() {
            let [code, attr, sy, sx] = self.ram[self.at_ram(0x9800) + 4 * i..][..4] else { unreachable!() };
            let big = (i >> 1) as u8 > low && (i >> 1) as u8 <= high;
            if big && i & 1 != 0 {
                continue;
            }
            let size = if big { 32 } else { 16 };
            let down = y as i32 - (257 - size as i32 - i32::from(sy));
            if !(0..size as i32).contains(&down) {
                continue;
            }
            let down = down as usize ^ if attr & 0x80 != 0 { size - 1 } else { 0 };
            let (set, code) = if big { (&rom.big, usize::from(code & 0x3F)) } else { (&rom.sprites, usize::from(code)) };
            let pix = &set[(code * size + down) * size..][..size];
            let pens: [u32; 8] =
                std::array::from_fn(|n| if n == 0 { CLEAR } else { colour(usize::from(attr & 15) * 8 + n) });
            sprite_row(&mut line, pix, &pens, usize::from(sx), attr & 0x40 != 0);
        }
        for (x, p) in row.iter_mut().enumerate() {
            *p = line[x ^ turn];
        }
    }

    fn line_1942(&self, rom: &Rom, y: usize, row: &mut [u32; NATIVE_W]) {
        let turn = if self.flip { 0xFF } else { 0 };
        // Sprites 16-23 are only in the picture's first half and 24-31 in the second, so that a game can use them
        // twice; turned round, the board changes over two lines early.
        let second_half = if self.flip { (256 - y) & 0x80 != 0 } else { (y - 1) & 0x80 != 0 };
        let y = y ^ turn;
        let mut line = [0u32; NATIVE_W];
        let ground = self.at_ram(0xD800);
        let pens = &rom.tile_pens[usize::from(self.colours) << 8..][..256];
        let scroll = usize::from(self.scroll[0]) | usize::from(self.scroll[1]) << 8;
        for (x, p) in line.iter_mut().enumerate() {
            let x = (x + scroll) & 0x1FF;
            // Column by column: 16 tiles, then their 16 attributes.
            let cell = ground + (x >> 4) * 32 + (y >> 4);
            let attr = usize::from(self.ram[cell + 16]);
            let code = usize::from(self.ram[cell]) | (attr & 0x80) << 1;
            let tx = (x & 15) ^ if attr & 0x20 != 0 { 15 } else { 0 };
            let ty = (y & 15) ^ if attr & 0x40 != 0 { 15 } else { 0 };
            *p = pens[(attr & 0x1F) * 8 + usize::from(rom.tiles[code * 256 + ty * 16 + tx])];
        }
        for i in (0..24).rev() {
            let i = if i >= 16 && second_half { i + 8 } else { i };
            let [what, attr, sy, sx] = self.ram[4 * i..][..4] else { unreachable!() };
            // One, two, four or sixteen tiles high.
            let tall = [1, 2, 4, 16][usize::from(attr >> 6)];
            let Some(down) = y.checked_sub(usize::from(sy)).filter(|d| *d < tall * 16) else { continue };
            let code = usize::from(what & 0x7F) | usize::from(attr & 0x20) << 2 | usize::from(what & 0x80) << 1;
            let code = code & !(tall - 1) | down >> 4;
            let pix = &rom.sprites[code * 256 + (down & 15) * 16..][..16];
            let pens = &rom.sprite_pens[usize::from(attr & 15) * 16..][..16];
            // Bit 4 puts it a screen to the left.
            let left = usize::from(sx).wrapping_sub(usize::from(attr & 0x10) << 4);
            sprite_row(&mut line, pix, pens, left, false);
        }
        let text = self.at_ram(0xD000);
        for (x, p) in line.iter_mut().enumerate() {
            let cell = text + (y >> 3) * 32 + (x >> 3);
            let attr = usize::from(self.ram[cell + 0x400]);
            let code = usize::from(self.ram[cell]) | (attr & 0x80) << 1;
            let pen = rom.text_pens[(attr & 0x3F) * 4 + usize::from(rom.text[code * 64 + (y & 7) * 8 + (x & 7)])];
            if pen != CLEAR {
                *p = pen;
            }
        }
        for (x, p) in row.iter_mut().enumerate() {
            *p = line[x ^ turn];
        }
    }
}

/// Draws a row of a sprite with its left edge at `left` (which can be off the screen's left, wrapped round).
fn sprite_row(row: &mut [u32; NATIVE_W], pix: &[u8], pens: &[u32], left: usize, mirror: bool) {
    for dx in 0..pix.len() {
        let pen = pens[usize::from(pix[if mirror { pix.len() - 1 - dx } else { dx }])];
        if let Some(p) = row.get_mut(left.wrapping_add(dx)).filter(|_| pen != CLEAR) {
            *p = pen;
        }
    }
}

/// The main Z80 and its clock.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Cpu {
    z80: Z80,
    now: u64,
}

pub struct Z80Pair {
    cpu: Cpu,
    hw: Hw,
    rom: Rom,
    sound: Sound,
    video: Vec<u32>,
    audio: Vec<i16>,
}

impl Z80Pair {
    pub fn new(variant: Variant, roms: &Roms) -> Result<Z80Pair, String> {
        let rom = Rom::new(variant, roms)?;
        let mut hw = Hw::new(variant);
        // Before the game has the video on, a Time Pilot board shows its first colour.
        let blank = rom.text_pens.first().copied().filter(|_| variant.time_pilot()).unwrap_or(0);
        hw.native = vec![blank; NATIVE_W * WIDTH];
        Ok(Z80Pair {
            cpu: Cpu { z80: Z80::new(), now: 0 },
            hw,
            rom,
            sound: Sound::new(variant.sound(), &roms.sound),
            video: vec![0; WIDTH * HEIGHT],
            audio: Vec::new(),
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

    /// The last frame's sound, mono, 48 kHz.
    pub fn audio(&self) -> &[i16] {
        &self.audio
    }

    /// A byte as the main Z80 would read it from the memories.
    pub fn peek(&self, addr: u16) -> u8 {
        self.hw.variant.place(addr, false).map_or(0, |i| self.hw.ram[i])
    }

    /// Runs one frame, VBLANK to VBLANK.
    pub fn run_frame(&mut self) {
        loop {
            self.hw.advance(&self.rom, self.cpu.now);
            if self.hw.variant != Variant::BombJack {
                self.hw.bite = self.hw.watchdog.is_some_and(|at| self.cpu.now >= at);
            }
            if std::mem::take(&mut self.hw.bite) {
                let at = match self.hw.variant {
                    Variant::BombJack => self.hw.frame_start,
                    _ => self.hw.watchdog.unwrap_or(self.cpu.now),
                };
                self.cpu.z80.reset();
                self.cpu.now = at;
                self.hw.reset();
                self.hw.sent.push((at, Event::Reset));
            }
            if std::mem::take(&mut self.hw.frame_over) {
                break;
            }
            let start = self.cpu.now;
            if self.hw.nmi.take_if(|at| *at <= start).is_some() {
                self.cpu.z80.nmi();
            }
            self.cpu.z80.set_irq(self.hw.irq.is_some_and(|(at, _)| at <= start));
            let mut view = View { hw: &mut self.hw, rom: &self.rom, at: start };
            self.cpu.now += u64::from(self.cpu.z80.step(&mut view));
        }
        self.end_frame();
    }

    fn end_frame(&mut self) {
        // The sound board's clock against this one's: a byte is there from the cycle that starts with or after
        // the write; an interrupt is looked for as an instruction ends, so it has to have come before that.
        let (ours, theirs) = (u128::from(self.hw.variant.cpu_hz()), u128::from(self.hw.variant.sound().cpu_hz()));
        for (at, e) in self.hw.sent.drain(..) {
            let t = u128::from(at) * theirs;
            let t = if matches!(e, Event::Irq | Event::Nmi) { t / ours + 1 } else { t.div_ceil(ours) };
            self.sound.post(t as u64, e);
        }
        self.audio.clear();
        self.sound.run((u128::from(self.hw.frame_start) * theirs / ours) as u64, &mut self.audio);
        // Turned a quarter: clockwise, or on Power Surge and 1942 the other way.
        let clockwise = !matches!(self.hw.variant, Variant::PowerSurge | Variant::C1942);
        for (y, row) in self.video.chunks_exact_mut(WIDTH).enumerate() {
            for (x, p) in row.iter_mut().enumerate() {
                *p = self.hw.native[if clockwise {
                    (WIDTH - 1 - x) * NATIVE_W + y
                } else {
                    x * NATIVE_W + NATIVE_W - 1 - y
                }];
            }
        }
    }

    /// The byte of the board's memory at `addr`, if memory is what's there (for cheat codes).
    pub fn memory_byte(&mut self, addr: u16) -> Option<&mut u8> {
        let at = self.hw.variant.place(addr, true)?;
        self.hw.ram.get_mut(at)
    }

    /// The main Z80's program byte at `addr`, in each of the programs the board can show there.
    pub fn program_bytes(&mut self, addr: u16) -> Vec<&mut u8> {
        let a = usize::from(addr);
        let p = &mut self.rom.program;
        match (self.hw.variant, addr) {
            (Variant::C1942, 0x8000..=0xBFFF) => {
                p[0x10000..].chunks_exact_mut(0x4000).map(|bank| &mut bank[a & 0x3FFF]).collect()
            }
            (_, 0..=0x7FFF) | (Variant::BombJack, 0xC000..=0xDFFF) => p.get_mut(a).into_iter().collect(),
            _ => Vec::new(),
        }
    }

    /// How much memory the board shares with the app, in the layout RetroAchievements numbers it by (measured,
    /// tests/shared_memory.rs).
    pub fn shared_size(&self) -> usize {
        match self.hw.variant {
            Variant::TimePilot | Variant::PowerSurge | Variant::BombJack => 0x1E00,
            Variant::Pooyan => 0x1600,
            Variant::C1942 => 0x2480,
        }
    }

    /// The board's memories and where each sits in the shared memory.
    pub fn memory(&mut self) -> Vec<(usize, &mut [u8])> {
        // Each piece's place there, its address here and its length, in address order.
        let pieces: &[(usize, u16, usize)] = match self.hw.variant {
            Variant::TimePilot | Variant::PowerSurge => {
                &[(0x1800, 0xA000, 0x400), (0x1400, 0xA400, 0x400), (0, 0xA800, 0x800), (0x1C00, 0xB000, 0x100), (0x1D00, 0xB400, 0x100)]
            }
            Variant::Pooyan => &[(0xE00, 0x8000, 0x800), (0x200, 0x8800, 0x800), (0, 0x9000, 0x100), (0x100, 0x9400, 0x100)],
            Variant::BombJack => {
                &[(0, 0x8000, 0x1000), (0x1400, 0x9000, 0x800), (0x1D00, 0x9800, 0x80), (0x1C00, 0x9C00, 0x100)]
            }
            Variant::C1942 => &[(0x1800, 0xCC00, 0x80), (0x1880, 0xD000, 0xC00), (0, 0xE000, 0x1000)],
        };
        let (mut rest, mut at) = (self.hw.ram.as_mut_slice(), self.hw.variant.ram().0);
        let mut out = Vec::with_capacity(pieces.len());
        for &(place, start, len) in pieces {
            let (piece, after) = std::mem::take(&mut rest)[usize::from(start - at)..].split_at_mut(len);
            out.push((place, piece));
            (rest, at) = (after, start.wrapping_add(len as u16));
        }
        out
    }

    /// A save state: the Z80s and the board, bincode.
    pub fn save_state(&self) -> Vec<u8> {
        bincode::serialize(&(&self.cpu, &self.hw, &self.sound.state)).expect("a board state always serialises")
    }

    /// Restores `save_state`'s bytes. On an error the board is unchanged.
    pub fn load_state(&mut self, data: &[u8]) -> Result<(), String> {
        let (cpu, mut hw, state): (Cpu, Hw, sound::State) =
            bincode::deserialize(data).map_err(|e| format!("not a state of this board: {e}"))?;
        if hw.variant != self.hw.variant || hw.ram.len() != self.hw.ram.len() || !self.sound.fits(&state) {
            return Err("that state is from a different board".into());
        }
        hw.native = std::mem::take(&mut self.hw.native);
        self.cpu = cpu;
        self.hw = hw;
        self.sound.state = state;
        Ok(())
    }
}
