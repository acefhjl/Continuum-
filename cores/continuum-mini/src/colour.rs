//! Unofficial colour. The console has none; PokeMini's author gave it some with a file kept beside
//! the game (`Game.min` and `Game.minc`), which says for every tile of the cartridge which colours
//! its light and dark dots have, two for the whole tile or two for each of its quarters. A few
//! programs also talk to a made-up colour chip at $20F0 (`machine::ColorPrc`): two 8 KiB pages
//! they can draw on themselves, and the colours for dots drawn straight into the frame buffer or
//! the LCD.
//!
//! With a colour file, the picture chip's drawing is done a second time here, in colour. The game
//! can't tell: its own frame buffer, LCD and timing stay the console's. So a saved state holds the
//! colours apart from the console, and two phones on infrared needn't both have the file.
//!
//! As PokeMini draws them, checked against it colour by colour (`tests/console_pokemini.rs`).

use crate::lcd::{Lcd, HEIGHT, WIDTH};
use crate::minx::Bus;
use crate::prc::Drawing;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

const DOTS: usize = WIDTH * HEIGHT;
/// One of the two pages: the picture, then room only programs use.
const PAGE: usize = 0x2000;
const HEADER: usize = 32;
/// The most tiles a cartridge has (2 MiB).
const TILES_MAX: usize = 0x4_0000;
/// Tiles the file says nothing about: white, and black.
const PLAIN: [u8; 8] = [0x00, 0xF0, 0x00, 0xF0, 0x00, 0xF0, 0x00, 0xF0];

/// The colour a number stands for, 0xRRGGBB. The low four bits are the hue (0 grey, 1 blue, round
/// by way of green, yellow and red to 15 violet); the high four go from white (0) through the pure
/// hue (7) to black (15).
pub fn rgb(number: u8) -> u32 {
    /// Red, green and blue in eighths.
    const HUES: [[u32; 3]; 16] = [
        [4, 4, 4], [0, 0, 8], [0, 4, 8], [0, 6, 8], [0, 8, 8], [0, 8, 5], [0, 8, 0], [6, 8, 0],
        [8, 8, 0], [8, 6, 0], [8, 4, 0], [8, 0, 0], [8, 0, 6], [8, 0, 8], [6, 0, 8], [4, 0, 8],
    ];
    let n = u32::from(number >> 4);
    HUES[usize::from(number & 15)].iter().fold(0, |all, &k| {
        let part = match n {
            // Lighter by the square, to white. (254.1 and not 255: PokeMini's table, to the last
            // digit.)
            0..=6 => 255 - ((8 - k) * n * n * 2541).div_ceil(8 * 49 * 10),
            7 => (255 * k).div_ceil(8),
            // Darker evenly, to black.
            _ => 255 * k * (15 - n) / 64,
        };
        all << 8 | part
    })
}

/// A colour file.
#[derive(Debug, PartialEq, Eq)]
pub struct ColourMap {
    /// Two colours for each quarter of a tile (4×4 dots) rather than for all of it.
    quarters: bool,
    /// Its maker wants what the picture chip writes to the frame buffer coloured too.
    colours_buffer: bool,
    /// Where in `colours` the cartridge's first tile would be, if the file began there.
    before: i64,
    colours: Vec<u8>,
}

impl ColourMap {
    /// The file's contents, or `None` for anything that isn't a whole colour file's start. One that
    /// ends early has white for the rest.
    pub fn read(file: &[u8]) -> Option<Self> {
        let head = file.get(..HEADER)?;
        let (kind, flags) = (head[5], head[6]);
        if &head[..4] != b"MINc" || head[4] != 1 || kind > 1 {
            return None;
        }
        let word = |at: usize| u32::from_le_bytes([head[at], head[at + 1], head[at + 2], head[at + 3]]) as usize;
        let (tiles, first) = (word(8), word(12));
        if tiles > TILES_MAX || first > TILES_MAX || file.len() == HEADER {
            return None;
        }
        let each = if kind == 1 { 8 } else { 2 };
        let mut colours: Vec<u8> = file[HEADER..].iter().copied().take(tiles * each).collect();
        colours.resize(tiles * each, 0);
        if flags & 1 == 0 {
            // The first files had one blue-green fewer: hues 3 to 5 are 4 to 6 now.
            for c in &mut colours {
                if (3..=5).contains(&(*c & 15)) {
                    *c += 1;
                }
            }
        }
        Some(Self { quarters: kind == 1, colours_buffer: flags & 2 != 0, before: (first * each) as i64, colours })
    }

    /// A tile's colours, light and dark for each quarter (top left, top right, bottom left, bottom
    /// right). `base` is where the chip's tiles begin, `tile` which one it is.
    fn tile(&self, base: u32, tile: i32) -> [u8; 8] {
        let each = if self.quarters { 8 } else { 2 };
        let at = i64::from(base) / 8 * each + i64::from(tile) * each - self.before;
        let found = usize::try_from(at).ok().and_then(|at| self.colours.get(at..at + each as usize));
        match found {
            None => PLAIN,
            Some(c) => std::array::from_fn(|k| c[k % c.len()]),
        }
    }
}

/// The colour chip's part in what the machine writes: the colours for dots drawn directly, which
/// kinds of drawing are switched off, and the page in use.
#[derive(Clone, Copy, Debug)]
pub struct Ink {
    /// Light and dark, for a byte's low four dots and then its high four.
    pub low: [u8; 2],
    pub high: [u8; 2],
    pub buffer_off: bool,
    pub lcd_off: bool,
    pub chip_off: bool,
    pub second_page: bool,
}

/// The picture in colour. Not part of the console's own state (`Kept` is what a saved state has).
#[derive(Clone, Debug)]
pub struct Colours {
    map: Arc<ColourMap>,
    /// Both pages.
    pub memory: Vec<u8>,
    /// The picture before this one.
    before: Vec<u8>,
    /// Where the page on the screen begins. A program's change of page shows from the next picture.
    shown: usize,
}

/// The colours a saved state keeps.
#[derive(Serialize, Deserialize)]
pub struct Kept {
    memory: Vec<u8>,
    before: Vec<u8>,
    second_page: bool,
}

impl Colours {
    /// The colours for a game that is already running: what the LCD shows, uncoloured until the
    /// chip draws again.
    pub fn new(map: Arc<ColourMap>, lcd: &Lcd, ink: &Ink) -> Self {
        let shown = if ink.second_page { PAGE } else { 0 };
        let mut c = Self { map, memory: vec![0; 2 * PAGE], before: vec![0; DOTS], shown };
        for page in 0..8 {
            for x in 0..WIDTH {
                let at = page * 256 + x;
                c.byte(page, x, lcd.memory[at], ink);
            }
        }
        c.keep_before();
        c
    }

    pub fn map(&self) -> &Arc<ColourMap> {
        &self.map
    }

    pub fn kept(&self) -> Kept {
        Kept { memory: self.memory.clone(), before: self.before.clone(), second_page: self.shown != 0 }
    }

    /// Back to what a saved state kept. False, and nothing changed, for sizes that aren't a
    /// picture's.
    pub fn take(&mut self, kept: Kept) -> bool {
        let whole = kept.memory.len() == 2 * PAGE && kept.before.len() == DOTS;
        if whole {
            self.memory = kept.memory;
            self.before = kept.before;
            self.shown = if kept.second_page { PAGE } else { 0 };
        }
        whole
    }

    /// The numbers of the colours on the screen, row by row.
    pub fn picture(&self) -> &[u8] {
        &self.memory[self.shown..self.shown + DOTS]
    }

    pub fn before(&self) -> &[u8] {
        &self.before
    }

    /// Dot `i`'s colour, half mixed with the picture before (`soft`) or on its own.
    pub fn rgb(&self, i: usize, soft: bool) -> u32 {
        self.mixed(i, soft, |c| c)
    }

    fn mixed(&self, i: usize, soft: bool, change: impl Fn(u8) -> u8) -> u32 {
        let now = rgb(change(self.picture()[i]));
        if !soft {
            return now;
        }
        let was = rgb(change(self.before[i]));
        [16, 8, 0].iter().fold(0, |all, k| all << 8 | (127 * (was >> k & 255) + 128 * (now >> k & 255)) >> 8)
    }

    /// Dot (x, y) as the panel shows it: blank while the game has the LCD off, moved up or turned
    /// over as it has set the LCD, dark all over, or light for dark. (PokeMini leaves its colour
    /// picture as it is through all of these.)
    pub fn on_panel(&self, lcd: &Lcd, x: usize, y: usize, soft: bool) -> u32 {
        if !lcd.display_on {
            return rgb(PLAIN[0]);
        }
        if lcd.all_on() {
            return rgb(PLAIN[1]);
        }
        let i = lcd.line(y) * WIDTH + x;
        self.mixed(i, soft, |c| if lcd.inverted() { 0xF0 - (c & 0xF0) | c & 0x0F } else { c })
    }

    fn keep_before(&mut self) {
        let Self { memory, before, shown, .. } = self;
        before.copy_from_slice(&memory[*shown..*shown + DOTS]);
    }

    /// The picture chip has come to its drawing time: this picture becomes the one before.
    pub fn next_picture(&mut self) {
        self.keep_before();
    }

    /// The page the program has chosen is the one on the screen from now on.
    pub fn turn_page(&mut self, ink: &Ink) {
        self.shown = if ink.second_page { PAGE } else { 0 };
    }

    /// Eight dots, one under the other, in the colours for dots drawn directly.
    fn byte(&mut self, page: usize, x: usize, dots: u8, ink: &Ink) {
        for k in 0..8 {
            let pair = if k < 4 { ink.low } else { ink.high };
            self.memory[self.shown + (page * 8 + k) * WIDTH + x] = pair[usize::from(dots >> k & 1)];
        }
    }

    /// A byte written into the frame buffer, `at` from its start; by the picture chip, or by the
    /// program.
    pub fn buffer(&mut self, at: usize, dots: u8, by_chip: bool, ink: &Ink) {
        if !ink.buffer_off && (!by_chip || self.map.colours_buffer) {
            self.byte(at / WIDTH, at % WIDTH, dots, ink);
        }
    }

    /// A byte the program wrote into the LCD's memory at `at`.
    pub fn lcd(&mut self, at: usize, dots: u8, ink: &Ink) {
        let (page, x) = (at >> 8, at & 0xFF);
        if !ink.lcd_off && page < 8 && x < WIDTH {
            self.byte(page, x, dots, ink);
        }
    }

    pub fn paint(&mut self, i: usize, colour: u8) {
        self.memory[self.shown + i] = colour;
    }
}

/// The console's memory with the colour picture in reach, for drawing.
pub trait Canvas: Bus {
    fn paint(&mut self, i: usize, colour: u8);
}

/// The picture chip's drawing in the file's colours. The game's contrast setting makes them all
/// lighter or darker.
pub fn draw(map: &ColourMap, d: &Drawing, contrast: u8, to: &mut impl Canvas) {
    let level = (i32::from(contrast + 2 & 0x3C) << 2) - 0x80;
    let at_level = |c: u8| (level + i32::from(c)).clamp(0, 255) as u8;
    if d.mode & 0x02 != 0 {
        background(map, d, at_level, to);
    }
    if d.mode & 0x04 != 0 {
        sprites(map, d, at_level, to);
    }
}

/// Which of a tile's colours dot (x, y) of it has.
fn pick(x: i32, y: i32, dark: bool) -> usize {
    ((y & 4) + ((x & 4) >> 1)) as usize + usize::from(dark)
}

fn background(map: &ColourMap, d: &Drawing, at_level: impl Fn(u8) -> u8, to: &mut impl Canvas) {
    let mut last = -1;
    let (mut tile, mut colours) = (0, PLAIN);
    for y in 0..HEIGHT as i32 {
        let ty = y + d.map_y;
        for x in 0..WIDTH as i32 {
            let tx = x + d.map_x;
            let at = 0x1360 + (ty >> 3) * d.map_w + (tx >> 3);
            if at != last {
                last = at;
                let number = to.read(at as u32);
                tile = d.bg_base + u32::from(number) * 8;
                colours = map.tile(d.bg_base, i32::from(number));
            }
            let dots = to.read(tile + (tx & 7) as u32) ^ if d.mode & 0x01 != 0 { 0xFF } else { 0 };
            let colour = colours[pick(tx, ty, dots >> (ty & 7) & 1 != 0)];
            to.paint((y * WIDTH as i32 + x) as usize, at_level(colour));
        }
    }
}

fn sprites(map: &ColourMap, d: &Drawing, at_level: impl Fn(u8) -> u8, to: &mut impl Canvas) {
    for sprite in (0..24).rev() {
        let at = 0x1300 + sprite * 4;
        let cfg = to.read(at + 3);
        let tile = i32::from(to.read(at + 2)) * 8;
        let y = i32::from(to.read(at + 1) & 0x7F) - 16;
        let x = i32::from(to.read(at) & 0x7F) - 16;
        if cfg & 0x08 == 0 {
            continue;
        }
        let fx = if cfg & 0x01 != 0 { 8 } else { 0 };
        let fy = if cfg & 0x02 != 0 { 8 } else { 0 };
        // Its four 8×8 tiles, each after its mask: down the left, then down the right.
        for (dx, dy, mask) in [(fx, fy, 0), (fx, 8 - fy, 1), (8 - fx, fy, 4), (8 - fx, 8 - fy, 5)] {
            let (mask, drawn) = (tile + mask, tile + mask + 2);
            let colours = map.tile(d.spr_base, drawn);
            for row in 0..8 {
                for column in 0..8 {
                    let (px, py) = (x + dx + column, y + dy + row);
                    if !(0..WIDTH as i32).contains(&px) || !(0..HEIGHT as i32).contains(&py) {
                        continue;
                    }
                    // The dot of the tile that lands here, mirrored and turned over with it.
                    let tx = if cfg & 0x01 != 0 { 7 - column } else { column };
                    let ty = if cfg & 0x02 != 0 { 7 - row } else { row };
                    let mut dot = |tile: i32| to.read(d.spr_base + (tile * 8 + tx) as u32) >> ty & 1 != 0;
                    if dot(mask) {
                        continue;
                    }
                    let dark = dot(drawn) != (cfg & 0x04 != 0);
                    to.paint((py * WIDTH as i32 + px) as usize, at_level(colours[pick(tx, ty, dark)]));
                }
            }
        }
    }
}
