//! The Pac-Man board's relatives: machines built from the same picture, sprites and (mostly) sound
//! as Namco's board, each with a map, latches and extras of its own. Sega's Pengo and Ali Baba, Jr.
//! Pac-Man, Epos' The Glob and its casino games, Van-Van Car and Dream Shopper, the later Pac-Man
//! hacks, Number Crash, the Super ABC kit and the two trivia games.
//!
//! `at` says where each machine's addresses land, `Fam` holds what it has besides the plain
//! board's memories, and `picture` says how its banks, colours and scroll change the picture.
//! `pacman` runs them all, the way it runs the plain board.
//!
//! Written from how MAME's pacman, jrpacman and pengo drivers describe each machine, which is what
//! the tests compare against (tests/common/family.rs).

use serde::{Deserialize, Serialize};

use crate::ay8910::Ay8910;
use crate::sn76496::Sn76496;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Family {
    /// Bally Midway's Jr. Pac-Man: more program, a maze wider than the screen that scrolls, twice
    /// the tiles, sprites and colours.
    JrPacman,
    /// A bootleg of it on Pengo's board.
    JrPacmanPengo,
    /// Sega's Pengo.
    Pengo,
    /// Pacman Club: two players on one screen. `shared` is the set whose sticks come in on the same
    /// four lines, each switched in by a bit of the latch.
    ClubPacman { shared: bool },
    /// Ms Pac Man Twin: the same latch, an encrypted program, and a title drawn as the beam passes.
    Twin,
    NumberCrash,
    /// Ali Baba and 40 Thieves: more RAM, its ports in other places, and a clock in the maze that
    /// says when the mystery item may appear.
    AliBaba,
    /// Dream Shopper: an AY-3-8910 for sound and an NMI every frame.
    DreamShopper,
    /// Van-Van Car: the same with two SN76496s.
    VanVan,
    /// Epos' daughterboard: the program decoded four ways, one at a time, picked by a counter that
    /// reads of the I/O ports move.
    Epos(Epos),
    /// MTV Rock-N-Roll Trivia: question ROMs and a protection latch, no sprites.
    RockTrivia,
    /// Big Bucks: question ROMs read through the I/O ports, a 1,200 Hz interrupt, no sprites.
    BigBucks,
    /// The Super ABC kit: up to eight games in one ROM, and high scores that last.
    SuperAbc,
    /// Sidam's Crush Roller bootleg, with an AY-3-8912 for sound.
    CrushAy,
}

/// Which of Epos' daughterboards: each has its own chip decoding the program.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Epos {
    Glob,
    AtlanticCity,
    Eeekk,
}

/// Where an address lands on a machine's map.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum At {
    /// The program (or question) ROMs: an index into `Rom::image`.
    Rom(usize),
    Video(usize),
    Colour(usize),
    /// The work RAM: 4800h-4FFFh on most, whose first half some machines don't have.
    Ram(usize),
    SpriteXy(usize),
    /// A bit of the plain board's latch (0 the interrupt, 1 sound, 3 flip), whatever address the
    /// machine has it at.
    Latch(u8),
    /// A bit of the machine's second latch.
    Latch2(u8),
    Sound(u8),
    Watchdog,
    /// The four input ports: IN0, IN1, DSW1, DSW2.
    Port(u8),
    /// Jr. Pac-Man's scroll.
    Scroll,
    /// The two-player hacks' latch, written at 5080h and read back at 50C0h.
    Sublatch,
    /// Ali Baba's clock control, its random mystery item and whether the item is lit.
    ClockControl,
    Mystery,
    Lit,
    /// The trivia games' question bank, and Rock-N-Roll Trivia's four protection latches.
    QuestionBank,
    Protection(u8),
    /// Super ABC's game select.
    Game,
    /// Nothing there: a read gives this.
    Open(u8),
}

/// 4000h-7FFFh and its copies as the plain board decodes them (A13 and A15 aren't looked at),
/// with `low` for a machine that has RAM at 4800h-4BFFh.
fn plain(addr: u16, write: bool, low: bool) -> At {
    let a = usize::from(addr & 0x1FFF);
    match a {
        0x000..=0x3FF => At::Video(a),
        0x400..=0x7FF => At::Colour(a - 0x400),
        0x800..=0xBFF if !low => At::Open(0xBF),
        0x800..=0xFFF => At::Ram(a - 0x800),
        _ if write => match a & 0xFF {
            0x00..=0x3F => At::Latch((a & 7) as u8),
            0x40..=0x5F => At::Sound((a & 0x1F) as u8),
            0x60..=0x6F => At::SpriteXy(a & 0x0F),
            0x70..=0xBF => At::Open(0),
            _ => At::Watchdog,
        },
        _ => At::Port((a >> 6 & 3) as u8),
    }
}

/// The same memories and registers with nothing repeated: each at its one address, the ports at
/// `ports` addresses each.
fn exact(addr: u16, write: bool, ports: u16) -> At {
    let a = usize::from(addr);
    match addr {
        0x4000..=0x43FF => At::Video(a - 0x4000),
        0x4400..=0x47FF => At::Colour(a - 0x4400),
        0x4C00..=0x4FFF => At::Ram(a - 0x4800),
        0x5000..=0x5007 if write => At::Latch((a & 7) as u8),
        0x5040..=0x505F if write => At::Sound((a & 0x1F) as u8),
        0x5060..=0x506F if write => At::SpriteXy(a & 0x0F),
        0x50C0 if write => At::Watchdog,
        0x5000..=0x50FF if !write && addr & 0x3F < ports => At::Port((a >> 6 & 3) as u8),
        _ => At::Open(0),
    }
}

/// Where `addr` lands on this machine, for a write or a read.
pub fn at(family: Family, fam: &Fam, addr: u16, write: bool) -> At {
    let a = usize::from(addr);
    let there = match family {
        Family::JrPacman => match addr {
            0x0000..=0x3FFF | 0x8000..=0xDFFF => At::Rom(a),
            0x4000..=0x47FF => At::Video(a - 0x4000),
            0x4800..=0x4FFF => At::Ram(a - 0x4800),
            0x5070..=0x5077 if write => At::Latch2((a & 7) as u8),
            0x5080 if write => At::Scroll,
            0x50C0..=0x50FF if !write => At::Open(0),
            _ => exact(addr, write, 0x40),
        },
        Family::Pengo | Family::JrPacmanPengo => {
            let jr = family == Family::JrPacmanPengo;
            match addr {
                0x0000..=0x7FFF => At::Rom(a),
                0x8000..=0x87FF if jr => At::Video(a - 0x8000),
                0x8000..=0x83FF => At::Video(a - 0x8000),
                0x8400..=0x87FF => At::Colour(a - 0x8400),
                0x8800..=0x8FFF => At::Ram(a - 0x8800),
                0x9000..=0x901F if write => At::Sound((a & 0x1F) as u8),
                0x9020..=0x902F if write => At::SpriteXy(a & 0x0F),
                0x9030 if write && jr => At::Scroll,
                0x9040..=0x9047 if write => At::Latch((a & 7) as u8),
                0x9070 if write => At::Watchdog,
                _ if write => At::Open(0),
                0x9000..=0x903F if !jr => At::Port(3),
                0x9040..=0x904F => At::Port(2),
                0x9050..=0x907F if !jr => At::Port(2),
                0x9080..=0x90BF => At::Port(1),
                0x90C0..=0x90FF => At::Port(0),
                _ => At::Open(0),
            }
        }
        Family::ClubPacman { .. } if addr & 0x4000 != 0 => match (plain(addr, write, false), addr & 0xC0) {
            (At::Open(0), 0x80) if write => At::Sublatch,
            (At::Port(3), _) => At::Sublatch,
            (there, _) => there,
        },
        Family::Twin => match (addr, addr & 0x1FFF) {
            (0x0000..=0x3FFF | 0x8000..=0xBFFF, _) => At::Rom(a),
            // The top two address lines aren't looked at in full: the program shows again at
            // 6000h-67FFh, and the video RAM only at C000h.
            (0x6000..=0x67FF, _) if !write => At::Rom(a - 0x4000),
            (0x6000..=0x67FF | 0xE000..=0xE7FF, _) => At::Open(0),
            (0x5008..=0x500F | 0x5018..=0x501F | 0x5028..=0x502F | 0x5038..=0x503F, _) if write => At::Open(0),
            (0x5000..=0x503F, _) if write => At::Latch((a & 7) as u8),
            (_, 0x1000..=0x1FFF) if write && addr & 0xC0 == 0 => At::Open(0),
            _ => match (plain(addr, write, false), addr & 0xC0) {
                (At::Open(0), 0x80) if write => At::Sublatch,
                (At::Port(3), _) => At::Sublatch,
                (there, _) => there,
            },
        },
        Family::NumberCrash => match addr {
            0x0000..=0x27FF | 0x3000..=0x37FF | 0x8000..=0x9FFF => At::Rom(a),
            0x50C0 if !write => At::Open(0),
            _ => match exact(addr, write, 1) {
                // The screen flip isn't wired.
                At::Latch(3) => At::Open(0),
                there => there,
            },
        },
        Family::AliBaba => match addr {
            0x0000..=0x3FFF | 0x8000..=0x8FFF => At::Rom(a),
            0x9000..=0x9FFF => At::Ram(a & 0x3FF),
            0xA000..=0xBFFF => At::Rom(0xA000 + (a & 0x7FF)),
            _ if a & 0x1000 == 0 => plain(addr, write, false),
            _ if write => match a & 0xFF {
                0x00..=0x3F if a & 7 == 0 => At::Watchdog,
                0x40..=0x4F => At::Sound((a & 0x0F) as u8),
                0x50..=0x5F => At::SpriteXy(a & 0x0F),
                0x60..=0x6F => At::Sound(0x10 | (a & 0x0F) as u8),
                0x80..=0xBF => At::ClockControl,
                // Its latch has the sound, the flip and the interrupt in another order.
                0xC0 => At::Latch(1),
                0xC1 => At::Latch(3),
                0xC2 => At::Latch(0),
                _ => At::Open(0),
            },
            _ => match a & 0xFF {
                0xC0 => At::Mystery,
                0xC1 => At::Lit,
                0xC2..=0xFF => At::Open(0xBF),
                _ => plain(addr, write, false),
            },
        },
        Family::DreamShopper | Family::VanVan if addr & 0x4000 != 0 => match plain(addr, write, true) {
            At::Sound(_) => At::Open(0),
            there => there,
        },
        Family::Epos(_) if addr & 0x4000 == 0 => At::Rom(usize::from(fam.bank) * 0x4000 + (a & 0x3FFF)),
        Family::Epos(_) => plain(addr, write, false),
        Family::RockTrivia => match addr {
            0x0000..=0x3FFF | 0x6000..=0x7FFF => At::Rom(a),
            0x8000..=0xFFFF => At::Rom(0x10000 + usize::from(fam.question_bank & 7) * 0x8000 + (a - 0x8000)),
            0x5FE0..=0x5FE3 if write => At::Protection((a & 3) as u8),
            0x5FE0 | 0x5FE4 | 0x5FE8 | 0x5FEC if !write => At::Protection((a >> 2 & 3) as u8),
            0x5FF0 if write => At::QuestionBank,
            0x5FFF if !write => At::Port(3),
            0x5040..=0x507F if !write => At::Port(1),
            _ => exact(addr, write, 1),
        },
        Family::BigBucks => match addr {
            0x0000..=0x3FFF | 0x8000..=0x9FFF => At::Rom(a),
            0x6000 if write => At::QuestionBank,
            _ => exact(addr, write, 0x40),
        },
        Family::SuperAbc => {
            let game = usize::from(fam.bank) * 0x10000;
            match addr {
                0x0000..=0x3FFF => At::Rom(game + a),
                0x8000..=0x9FFF => At::Rom(game + 0x4000 + (a - 0x8000)),
                0xA000..=0xBFFF => At::Rom(game + a),
                _ => match plain(addr, write, true) {
                    At::Latch(2 | 6) => At::Game,
                    there => there,
                },
            }
        }
        Family::CrushAy if addr & 0x4000 == 0 => At::Rom(a & 0x3FFF),
        Family::CrushAy => match plain(addr, write, false) {
            At::Sound(_) | At::Port(1 | 3) => At::Open(0),
            At::Port(2) => At::Port(1),
            there => there,
        },
        _ => At::Rom(a),
    };
    match there {
        At::Rom(_) if write => At::Open(0),
        there => there,
    }
}

/// What a machine has besides the plain board's memories and latch.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fam {
    pub latch2: u8,
    pub sublatch: u8,
    pub scroll: u8,
    /// Epos' counter, and the decoding (or Super ABC's game) it last picked.
    pub counter: u8,
    pub bank: u8,
    pub question_bank: u8,
    pub protection: [u8; 4],
    /// Ali Baba's clock: its control, its hand (0-31), the frames until it moves, and the state of
    /// the generator behind the mystery item.
    pub clock_control: u8,
    pub clock: u8,
    pub prescaler: u8,
    pub random: u32,
    /// The NMI line is held: the next VBLANK can't pull it again until the game lets it go.
    pub nmi: bool,
    /// When Big Bucks' next timer interrupt comes, in CPU cycles.
    pub timer: u64,
    pub chips: Chips,
    /// Where the beam has drawn up to this frame: a line, and dots into it.
    #[serde(skip)]
    pub beam: (usize, usize),
    /// Video RAM writes the running instruction made, for a machine whose picture shows them as
    /// the beam passes: which byte, and what it held before and after.
    #[serde(skip)]
    pub drawn_writes: Vec<(usize, u8, u8)>,
}

impl Fam {
    pub fn new(family: Family) -> Fam {
        let mut fam = Fam {
            latch2: 0,
            sublatch: 0,
            scroll: 0,
            counter: 0,
            bank: 0,
            question_bank: 0,
            protection: [0; 4],
            clock_control: 0,
            clock: 0,
            prescaler: 0,
            random: 0x9D14_ABD7,
            nmi: false,
            timer: TIMER_CYCLES,
            chips: Chips::new(family),
            beam: (0, 0),
            drawn_writes: Vec::new(),
        };
        fam.reset(family);
        fam
    }

    /// The board's reset.
    pub fn reset(&mut self, family: Family) {
        self.latch2 = 0;
        self.nmi = false;
        self.bank = 0;
        if let Family::Epos(which) = family {
            self.counter = match which {
                Epos::Glob => 0x0A,
                Epos::AtlanticCity => 0x0B,
                Epos::Eeekk => 0x09,
            };
            self.bank = self.counter & 3;
        }
        if let Some(ay) = self.chips.ay.as_mut() {
            ay.reset();
        }
    }

    /// A read of an I/O port moves Epos' counter: up from an even port, down from an odd one. Only
    /// four of its sixteen values decode the program; at the others the last one stays.
    pub fn count(&mut self, port: u8) {
        self.counter = self.counter.wrapping_add(if port & 1 != 0 { 0x0F } else { 1 }) & 0x0F;
        if (0x08..=0x0B).contains(&self.counter) {
            self.bank = self.counter & 3;
        }
    }

    /// The next random number, for Ali Baba's mystery item.
    pub fn next_random(&mut self) -> u8 {
        self.random = self.random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.random >> 16) as u8 & 0x0F
    }

    /// Ali Baba's clock control: bit 0 runs it (starting or stopping it puts it back to 0), bit 1
    /// shows it.
    pub fn control_clock(&mut self, v: u8) {
        if (self.clock_control ^ v) & 1 != 0 {
            self.prescaler = 0;
            self.clock = 0;
        }
        self.clock_control = v;
    }

    /// A VBLANK: Ali Baba's clock moves every 64 of them.
    pub fn vblank(&mut self) {
        self.prescaler = (self.prescaler + 1) & 0x3F;
        if self.prescaler == 0 && self.clock_control & 1 != 0 {
            self.clock = (self.clock + 1) & 0x1F;
        }
    }
}

/// Big Bucks' interrupt: 1,200 times a second.
pub const TIMER_CYCLES: u64 = 3_072_000 / 1200;

/// The sound chips of the machines without Namco's: an AY-3-8910, or two SN76496s, all clocked at
/// 1.78975 MHz.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Chips {
    pub ay: Option<Ay8910>,
    pub sn: Vec<Sn76496>,
    /// Clocks left of the tick being played, and its level.
    left: u32,
    level: i32,
    /// A channel's loudness, in hundredths of full.
    gain: i32,
}

const CHIP_HZ: u32 = 1_789_750;
/// The sound model's rate, as Namco's sound has it.
const RATE: u32 = 192_000;

/// The AY's levels into its load as MAME models the chip on its own, as a rise above silence at
/// half volume: fixed amplitudes, and the envelope's.
const FIXED: [i32; 16] =
    [0, 112, 145, 189, 258, 358, 480, 780, 963, 1576, 2182, 2898, 3872, 4905, 6492, 8192];
const ENVELOPE: [i32; 16] =
    [0, 74, 108, 153, 221, 321, 444, 746, 929, 1546, 2154, 2873, 3852, 4890, 6484, 8192];

impl Chips {
    fn new(family: Family) -> Chips {
        let (ay, sn, gain) = match family {
            Family::DreamShopper => (true, 0, 100),
            Family::CrushAy => (true, 0, 150),
            Family::VanVan => (false, 2, 75),
            _ => (false, 0, 0),
        };
        Chips { ay: ay.then(Ay8910::new), sn: vec![Sn76496::new(); sn], left: 0, level: 0, gain }
    }

    pub fn any(&self) -> bool {
        self.gain != 0
    }

    fn tick(&mut self) -> i32 {
        if let Some(ay) = self.ay.as_mut() {
            let levels = ay.tick();
            (0..3)
                .map(|ch| {
                    let table = if ay.regs[8 + ch] & 0x10 != 0 { &ENVELOPE } else { &FIXED };
                    table[usize::from(levels[ch] & 0x0F)]
                })
                .sum()
        } else {
            self.sn.iter_mut().map(Sn76496::tick).sum()
        }
    }

    /// One 192 kHz sample, 16 bits: the chips' output over its length.
    pub fn sample(&mut self) -> i32 {
        // Time in units both rates divide: a sample is CHIP_HZ of them, a clock is RATE.
        let tick = RATE * if self.ay.is_some() { 8 } else { crate::sn76496::CLOCKS_PER_TICK };
        let mut need = CHIP_HZ;
        let mut sum = 0i64;
        while need > 0 {
            if self.left == 0 {
                self.level = self.tick();
                self.left = tick;
            }
            let n = need.min(self.left);
            sum += i64::from(self.level) * i64::from(n);
            self.left -= n;
            need -= n;
        }
        ((sum * i64::from(self.gain) / 100 / i64::from(CHIP_HZ)) as i32).clamp(-32768, 32767)
    }
}

/// How the picture is put together on a machine right now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Picture {
    /// Added to every tile code and sprite code.
    pub tile_bank: usize,
    pub sprite_bank: usize,
    /// Added to every colour (the second half of the lookup PROM), and to the palette entry it
    /// gives (the second half of the palette).
    pub colour_bank: usize,
    pub palette_bank: u8,
    /// The tiles go over the sprites, their pen 0 see-through.
    pub tiles_on_top: bool,
    /// Sprites 0-2 sit one pixel further along than the rest.
    pub sprite_quirk: bool,
    pub sprites: bool,
    /// The columns of the raster sprites show in.
    pub sprite_clip: (i32, i32),
    /// Jr. Pac-Man's tile layer, 54 tiles wide, and how far its middle 32 columns have scrolled.
    pub wide: Option<u8>,
    /// Ali Baba's clock, where its hand is.
    pub clock: Option<u8>,
}

impl Picture {
    pub const PLAIN: Picture = Picture {
        tile_bank: 0,
        sprite_bank: 0,
        colour_bank: 0,
        palette_bank: 0,
        tiles_on_top: false,
        sprite_quirk: true,
        sprites: true,
        sprite_clip: (16, 272),
        wide: None,
        clock: None,
    };
}

pub fn picture(family: Family, fam: &Fam, latch: u8) -> Picture {
    let plain = Picture::PLAIN;
    // Banks from a latch's bits: tiles, sprites, colours, palette, and which has priority.
    let banks = |l: u8, tile: u8, sprite: u8, colour: u8, palette: u8| Picture {
        tile_bank: usize::from(l >> tile & 1) << 8,
        sprite_bank: usize::from(l >> sprite & 1) << 6,
        colour_bank: usize::from(l >> colour & 1) << 5,
        palette_bank: (l >> palette & 1) << 4,
        ..plain
    };
    match family {
        Family::JrPacman => Picture {
            tiles_on_top: fam.latch2 & 8 != 0,
            wide: Some(fam.scroll),
            ..banks(fam.latch2, 4, 5, 1, 0)
        },
        Family::JrPacmanPengo => {
            Picture { tiles_on_top: latch & 0x10 != 0, wide: Some(fam.scroll), ..banks(latch, 7, 5, 6, 2) }
        }
        Family::Pengo => Picture { sprite_quirk: false, ..banks(latch, 7, 7, 6, 2) },
        Family::SuperAbc => Picture {
            tile_bank: usize::from(fam.bank) << 8,
            sprite_bank: usize::from(fam.bank) << 6,
            ..plain
        },
        Family::AliBaba => Picture {
            sprite_clip: if latch & 8 != 0 { (48, 272) } else { (16, 240) },
            clock: (fam.clock_control & 2 != 0).then_some(fam.clock),
            ..plain
        },
        Family::RockTrivia | Family::BigBucks => Picture { sprites: false, ..plain },
        _ => plain,
    }
}

/// Which byte of Jr. Pac-Man's 2 KB of video RAM holds the tile at a column (0-35) and row (0-53)
/// of its layer, and which holds its colour. The middle 32 columns have one colour each, the
/// status rows at each end their own for every tile.
pub fn wide_tile(col: usize, row: usize) -> (usize, usize) {
    let (r, c) = (row + 2, col.wrapping_sub(2));
    let tile = if c & 0x20 == 0 {
        c + (r << 5)
    } else if r & 0x20 != 0 {
        0x77F
    } else {
        r + ((c & 3 | 0x38) << 5)
    };
    (tile, if tile < 0x700 { tile & 0x1F } else { tile + 0x80 })
}

/// Jump Shot's program decoder: like Pac-Man Plus's, the data lines are crossed and inverted in one
/// of six ways, picked by address bits 0, 2, 5, 7 and 9, a neighbouring way when bit 11 is set.
pub fn jump_shot_decode(addr: usize, v: u8) -> u8 {
    const WAYS: [([u8; 8], u8); 6] = [
        ([7, 6, 5, 4, 3, 2, 1, 0], 0x00),
        ([7, 6, 3, 4, 5, 2, 1, 0], 0x20),
        ([5, 0, 4, 3, 7, 1, 2, 6], 0xA4),
        ([5, 0, 4, 3, 7, 1, 2, 6], 0x8C),
        ([2, 3, 1, 7, 4, 6, 0, 5], 0x6E),
        ([2, 3, 4, 7, 1, 6, 0, 5], 0x4E),
    ];
    const PICK: [u8; 32] = [
        0, 2, 4, 4, 4, 2, 0, 2, 2, 0, 2, 4, 4, 2, 0, 2, 5, 3, 5, 1, 5, 3, 5, 3, 1, 5, 1, 5, 5, 3,
        5, 3,
    ];
    let sel = (addr & 1)
        | (addr >> 2 & 1) << 1
        | (addr >> 5 & 1) << 2
        | (addr >> 7 & 1) << 3
        | (addr >> 9 & 1) << 4;
    let (bits, xor) = WAYS[usize::from(PICK[sel]) ^ (addr >> 11 & 1)];
    cross(v, bits) ^ xor
}

/// A byte with its bits taken from these places, the top one first.
fn cross(v: u8, from: [u8; 8]) -> u8 {
    from.iter().fold(0, |out, &b| out << 1 | (v >> b & 1))
}

/// Jr. Pac-Man's program: a chip flips bits 0, 2 and 7 of the ROMs in runs along the address
/// space (how many bytes, which bits).
const JR_RUNS: &[(u16, u8)] = &[
    (0x00C1, 0x00), (0x0002, 0x80), (0x0004, 0x00), (0x0006, 0x80), (0x0003, 0x00), (0x0002, 0x80),
    (0x0009, 0x00), (0x0004, 0x80), (0x9968, 0x00), (0x0001, 0x80), (0x0002, 0x00), (0x0001, 0x80),
    (0x0009, 0x00), (0x0002, 0x80), (0x0009, 0x00), (0x0001, 0x80), (0x00AF, 0x00), (0x000E, 0x04),
    (0x0002, 0x00), (0x0004, 0x04), (0x001E, 0x00), (0x0001, 0x80), (0x0002, 0x00), (0x0001, 0x80),
    (0x0002, 0x00), (0x0002, 0x80), (0x0009, 0x00), (0x0002, 0x80), (0x0009, 0x00), (0x0002, 0x80),
    (0x0083, 0x00), (0x0001, 0x04), (0x0001, 0x01), (0x0001, 0x00), (0x0002, 0x05), (0x0001, 0x00),
    (0x0003, 0x04), (0x0003, 0x01), (0x0002, 0x00), (0x0001, 0x04), (0x0003, 0x01), (0x0003, 0x00),
    (0x0003, 0x04), (0x0001, 0x01), (0x002E, 0x00), (0x0078, 0x01), (0x0001, 0x04), (0x0001, 0x05),
    (0x0001, 0x00), (0x0001, 0x01), (0x0001, 0x04), (0x0002, 0x00), (0x0001, 0x01), (0x0001, 0x04),
    (0x0002, 0x00), (0x0001, 0x01), (0x0001, 0x04), (0x0002, 0x00), (0x0001, 0x01), (0x0001, 0x04),
    (0x0001, 0x05), (0x0001, 0x00), (0x0001, 0x01), (0x0001, 0x04), (0x0002, 0x00), (0x0001, 0x01),
    (0x0001, 0x04), (0x0002, 0x00), (0x0001, 0x01), (0x0001, 0x04), (0x0001, 0x05), (0x0001, 0x00),
    (0x01B0, 0x01), (0x0001, 0x00), (0x0002, 0x01), (0x00AD, 0x00), (0x0031, 0x01), (0x005C, 0x00),
    (0x0005, 0x01), (0x604E, 0x00),
];

/// Sega's 315-5010, a Z80 that decodes its own program (Pengo): bits 3, 5 and 7 of each byte come
/// from a table picked by address bits 0, 4, 8 and 12, one for opcodes and one for everything else.
fn sega_5010(addr: usize, v: u8) -> (u8, u8) {
    // Per address row: the opcodes' four values, then the data's.
    const TABLE: [[u8; 8]; 16] = [
        [0xA0, 0x80, 0xA8, 0x88, 0x28, 0xA8, 0x08, 0x88],
        [0x28, 0xA8, 0x08, 0x88, 0xA0, 0x80, 0xA8, 0x88],
        [0xA0, 0x80, 0x20, 0x00, 0xA0, 0x80, 0x20, 0x00],
        [0x08, 0x28, 0x88, 0xA8, 0xA0, 0x80, 0xA8, 0x88],
        [0x08, 0x00, 0x88, 0x80, 0x28, 0xA8, 0x08, 0x88],
        [0xA0, 0x80, 0x20, 0x00, 0x08, 0x00, 0x88, 0x80],
        [0xA0, 0x80, 0x20, 0x00, 0xA0, 0x80, 0x20, 0x00],
        [0xA0, 0x80, 0x20, 0x00, 0x00, 0x08, 0x20, 0x28],
        [0x88, 0x80, 0x08, 0x00, 0xA0, 0x80, 0x20, 0x00],
        [0x88, 0x80, 0x08, 0x00, 0x00, 0x08, 0x20, 0x28],
        [0x08, 0x28, 0x88, 0xA8, 0x08, 0x28, 0x88, 0xA8],
        [0xA0, 0x80, 0xA8, 0x88, 0xA0, 0x80, 0x20, 0x00],
        [0x08, 0x00, 0x88, 0x80, 0x88, 0x80, 0x08, 0x00],
        [0x00, 0x08, 0x20, 0x28, 0x88, 0x80, 0x08, 0x00],
        [0x08, 0x28, 0x88, 0xA8, 0x08, 0x28, 0x88, 0xA8],
        [0x08, 0x00, 0x88, 0x80, 0xA0, 0x80, 0x20, 0x00],
    ];
    let row = (addr & 1) | (addr >> 4 & 1) << 1 | (addr >> 8 & 1) << 2 | (addr >> 12 & 1) << 3;
    let mut col = usize::from(v >> 3 & 1 | (v >> 5 & 1) << 1);
    let mut flip = 0;
    if v & 0x80 != 0 {
        // The table's other half is its mirror image.
        col = 3 - col;
        flip = 0xA8;
    }
    let decode = |entry: u8| v & !0xA8 | entry ^ flip;
    (decode(TABLE[row][col]), decode(TABLE[row][col + 4]))
}

/// Sega's 315-5007 (Pengo's Japanese boards and their bootlegs): the same idea by inverting, the
/// table's column from bits 1, 3 and 5.
fn sega_5007(addr: usize, v: u8) -> (u8, u8) {
    const DATA: [[u8; 8]; 2] =
        [[0xA0, 0x82, 0x28, 0x0A, 0x82, 0xA0, 0x0A, 0x28], [0x88, 0x0A, 0x82, 0x00, 0x88, 0x0A, 0x82, 0x00]];
    const LATER: [u8; 8] = [0x88, 0x0A, 0x82, 0x00, 0xA0, 0x22, 0xAA, 0x28];
    const OPCODES: [[u8; 8]; 8] = [
        [0x02, 0x08, 0x2A, 0x20, 0x20, 0x2A, 0x08, 0x02],
        [0x88, 0x88, 0x00, 0x00, 0x88, 0x88, 0x00, 0x00],
        LATER,
        LATER,
        [0x2A, 0x08, 0x2A, 0x08, 0x8A, 0xA8, 0x8A, 0xA8],
        [0x2A, 0x08, 0x2A, 0x08, 0x8A, 0xA8, 0x8A, 0xA8],
        LATER,
        LATER,
    ];
    let mut col = usize::from(v >> 1 & 1 | (v >> 3 & 1) << 1 | (v >> 5 & 1) << 2);
    if v & 0x80 != 0 {
        col = 7 - col;
    }
    let row = (addr >> 4 & 1) | (addr >> 8 & 1) << 1 | (addr >> 12 & 1) << 2;
    (v ^ OPCODES[row][col], v ^ DATA[addr & 1][col])
}

/// How a machine's program is encrypted, where some of its sets are and some aren't.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Sega {
    Z5010,
    Z5007,
}

/// The program as the Z80 sees it, and as it fetches opcodes where that differs, from the ROMs as
/// MAME's set lays them out and the question ROMs.
pub fn program(family: Family, sega: Option<Sega>, roms: &[u8], questions: &[u8]) -> (Vec<u8>, Option<Vec<u8>>) {
    let mut p = roms.to_vec();
    p.resize(p.len().max(0x10000), 0);
    match family {
        Family::JrPacman => {
            let mut at = 0;
            for &(run, flip) in JR_RUNS {
                for b in p.iter_mut().skip(at).take(usize::from(run)) {
                    *b ^= flip;
                }
                at += usize::from(run);
            }
        }
        Family::Pengo => {
            let Some(sega) = sega else { return (p, None) };
            let mut opcodes = vec![0; 0x10000];
            for a in 0..0x8000 {
                let (op, data) = match sega {
                    Sega::Z5010 => sega_5010(a, p[a]),
                    Sega::Z5007 => sega_5007(a, p[a]),
                };
                opcodes[a] = op;
                p[a] = data;
            }
            return (p, Some(opcodes));
        }
        Family::Twin => {
            // Even and odd bytes have their lines crossed differently, and opcodes differently again.
            let mut opcodes = vec![0; 0x10000];
            for a in (0..0x4000).chain(0x8000..0xC000) {
                let v = p[a];
                (opcodes[a], p[a]) = if a & 1 == 0 {
                    (cross(v, [4, 5, 6, 7, 0, 1, 2, 3]), v.reverse_bits())
                } else {
                    (cross(v ^ 0x9A, [6, 4, 5, 7, 2, 0, 3, 1]), cross(v ^ 0xA3, [2, 4, 6, 3, 7, 0, 5, 1]))
                };
            }
            // Opcodes show at 4000h-7FFFh too, except in the lower half.
            opcodes.copy_within(0x2000..0x4000, 0x6000);
            return (p, Some(opcodes));
        }
        Family::Epos(which) => {
            // Four decodings of the same 16 KB, one after the other.
            let ways: [(u8, [u8; 8]); 4] = match which {
                Epos::Glob => [
                    (0xFC, [3, 7, 0, 6, 4, 1, 2, 5]),
                    (0xF6, [1, 7, 0, 3, 4, 6, 2, 5]),
                    (0x7D, [3, 0, 4, 6, 7, 1, 2, 5]),
                    (0x77, [1, 0, 4, 3, 7, 6, 2, 5]),
                ],
                Epos::AtlanticCity => [
                    (0xB5, [1, 6, 7, 3, 4, 0, 2, 5]),
                    (0xA7, [7, 6, 1, 3, 4, 0, 2, 5]),
                    (0xFC, [1, 0, 7, 6, 4, 3, 2, 5]),
                    (0xEE, [7, 0, 1, 6, 4, 3, 2, 5]),
                ],
                Epos::Eeekk => [
                    (0xFD, [7, 6, 1, 3, 0, 4, 2, 5]),
                    (0xBF, [7, 1, 4, 3, 0, 6, 2, 5]),
                    (0x75, [7, 6, 1, 0, 3, 4, 2, 5]),
                    (0x37, [7, 1, 4, 0, 3, 6, 2, 5]),
                ],
            };
            let image =
                ways.iter().flat_map(|&(flip, bits)| p[..0x4000].iter().map(move |&v| cross(v ^ flip, bits))).collect();
            return (image, None);
        }
        Family::RockTrivia => {
            // The known copies of the set have a bad question ROM; the program checks them, and MAME
            // plays the game with the check's two answers put right.
            p[0x7FFE] = 0xA7;
            p[0x7FEE] = 0x6D;
            p.truncate(0x10000);
            p.extend(questions);
            p.resize(0x10000 + 0x40000, 0);
        }
        Family::BigBucks => {
            p.truncate(0x10000);
            p.extend(questions);
            p.resize(0x10000 + 0x60000, 0);
        }
        Family::SuperAbc => p.resize(0x80000, 0),
        _ => {}
    }
    (p, None)
}

/// Super ABC's graphics chip: its address lines are crossed on the way to where each game's tiles
/// (the first half) and sprites belong.
pub fn super_abc_graphics(chip: &[u8]) -> Vec<u8> {
    (0..0x10000usize)
        .map(|i| {
            let from = (i & 0xFFF)
                | (i >> 15 & 1) << 12
                | (i >> 16 & 1) << 13
                | (i >> 14 & 1) << 14
                | (i >> 13 & 1) << 15
                | (i >> 12 & 1) << 16;
            chip.get(from).copied().unwrap_or(0)
        })
        .collect()
}

/// Ali Baba's clock pictures: 32 of 24 × 16 dots, one bit each, from its own ROM. Each is 64 bytes:
/// three strips 8 dots wide, right to left, the bottom half's first (after 8 bytes nothing reads).
pub fn clock_pictures(chip: &[u8]) -> Vec<u8> {
    let mut out = vec![0; 32 * 24 * 16];
    for (i, dot) in out.iter_mut().enumerate() {
        let (code, y, x) = (i / 384, i / 24 % 16, i % 24);
        let half = if y < 8 { 0x20 } else { 0x08 };
        let byte = chip.get(code * 64 + half + 16 - x / 8 * 8 + y % 8).copied().unwrap_or(0);
        *dot = byte >> (x % 8) & 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jr_pac_mans_runs_cover_the_address_space() {
        let sum: usize = JR_RUNS.iter().map(|&(n, _)| usize::from(n)).sum();
        assert!(sum <= 0x10000 && sum >= 0xE000, "{sum:#x}");
    }

    /// Every machine's map gives reads and writes a place inside the memory they name.
    #[test]
    fn every_address_lands_inside_its_memory() {
        use Family::*;
        for f in [
            JrPacman, JrPacmanPengo, Pengo, ClubPacman { shared: true }, Twin, NumberCrash, AliBaba, DreamShopper, VanVan,
            Epos(super::Epos::Glob), RockTrivia, BigBucks, SuperAbc, CrushAy,
        ] {
            let mut fam = Fam::new(f);
            let len = match f {
                RockTrivia => 0x50000,
                SuperAbc => 0x80000,
                _ => 0x10000,
            };
            let video = if matches!(f, JrPacman | JrPacmanPengo) { 0x800 } else { 0x400 };
            for bank in 0..if f == SuperAbc { 8 } else { 4 } {
                fam.bank = bank;
                fam.question_bank = 0xFF;
                for addr in 0..=0xFFFFu16 {
                    for write in [false, true] {
                        let ok = match at(f, &fam, addr, write) {
                            At::Rom(i) => i < len && !write,
                            At::Video(i) => i < video,
                            At::Colour(i) => i < 0x400,
                            At::Ram(i) => i < 0x800,
                            At::SpriteXy(i) => i < 16,
                            _ => true,
                        };
                        assert!(ok, "{f:?} {addr:04X}");
                    }
                }
            }
        }
        for col in 0..36 {
            for row in 0..54 {
                let (t, c) = wide_tile(col, row);
                assert!(t < 0x800 && c < 0x800, "{col} {row}");
            }
        }
    }
}
