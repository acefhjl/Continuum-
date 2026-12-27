//! The e-Reader: a cartridge with a slot, a camera and two lights, that reads the dots printed
//! along the edge of a card.
//!
//! The cartridge's own registers sit at the top of the ROM space ($0DF80000 on) and of the save
//! space ($0E00FF80 on); the camera behind them has registers of its own on a two-wire bus. Here
//! a card given as a file (`.raw`, the bytes as printed, or `.bin`, the bytes before the error
//! correction is added) is turned back into its dots and slid past the camera, so the cartridge's
//! own program finds and decodes it as it would a printed one. Written from GBATEK's description.

use serde::{Deserialize, Serialize};

/// The camera's picture: 320 dots across (sent as 40 bytes), 246 lines down.
pub const PIXELS: usize = 320;
pub const LINES: u32 = 246;
/// The camera sees 1,000 dots an inch and the print has 342, close to three to one.
const ZOOM: i32 = 3;
/// Where the print's top edge is in the picture. The 35 blank dots under it reach the card's edge.
const TOP: i32 = 10;
/// How far a card moves between two pictures: a swipe of about a second for a long strip.
const SLIDE: i32 = 52;
/// Rows of dots in the print, from the top of the upper sync marks to the bottom of the lower.
pub const ROWS: usize = 40;
/// Columns from one block to the next.
const BLOCK: usize = 35;
/// Bytes in a block: two of the header, 102 of data.
const BLOCK_BYTES: usize = 104;
/// The most bytes a strip has printed on it (28 blocks).
const STRIP_MAX: usize = 28 * BLOCK_BYTES;

/// Control register 0.
const DATA: u8 = 1;
const CLOCK: u8 = 1 << 1;
const OUTPUT: u8 = 1 << 2;
const LIGHT: u8 = 1 << 3;
const SCAN: u8 = 1 << 4;
const PHI: u8 = 1 << 5;
const POWER: u8 = 1 << 6;
/// Control register 1: a line of the picture is ready.
const READY: u8 = 1 << 1;

/// Where the settings made at the factory are in the save memory, and their copy.
const SETTINGS: [usize; 2] = [0xD000, 0xE000];
const SETTINGS_NAME: &[u8; 20] = b"Card-E Reader 2001\0\0";

/// Who the two-wire bus is waiting for.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug, Serialize, Deserialize)]
enum Talk {
    #[default]
    Idle,
    Command,
    Index,
    Write,
    Read,
}

/// The camera's end of the two-wire bus.
#[derive(Clone, Default, Serialize, Deserialize)]
struct Wire {
    talk: Talk,
    index: u8,
    shift: u8,
    bits: u8,
    /// The clock has gone up in this bit.
    clocked: bool,
    /// The ninth bit: 1 when the camera says it heard, 2 when the console does.
    ack: u8,
    enough: bool,
}

/// A card on its way past the camera.
#[derive(Clone, Default, Serialize, Deserialize)]
struct Swipe {
    /// The strip's printed bytes. Always `STRIP_MAX` long, so a save state keeps its size.
    raw: Vec<u8>,
    blocks: u8,
    /// Where the picture's left edge is over the print, in camera dots.
    at: i32,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct EReader {
    spare: u16,
    reset: u16,
    bounds: Vec<u8>,
    control: [u8; 2],
    led: u16,
    camera: Vec<u8>,
    wire: Wire,
    line: Vec<u8>,
    y: u32,
    /// When the next line is ready (`u64::MAX`: the camera is off).
    due: u64,
    /// The brightest dot of each of the 48 fields and the darkest of all, last picture's and the
    /// one being taken.
    bright: Vec<u8>,
    dark: u8,
    bright_now: Vec<u8>,
    dark_now: u8,
    swipe: Swipe,
    /// Strips waiting for the slot, and the dots of the one in it: made again after a load.
    #[serde(skip)]
    waiting: std::collections::VecDeque<Vec<u8>>,
    /// The last strip that went into the slot, and when.
    #[serde(skip)]
    last: Option<(u64, Vec<u8>)>,
    #[serde(skip)]
    print: Vec<bool>,
    /// The save memory has been looked at for the factory's settings.
    #[serde(skip)]
    settled: bool,
}

/// Whether a cartridge is an e-Reader, by its game code (the American, the Japanese and the
/// Japanese "+").
pub fn detect(rom: &[u8]) -> bool {
    rom.len() >= 0xB0 && matches!(&rom[0xAC..0xAF], b"PEA" | b"PSA")
}

impl Default for EReader {
    fn default() -> Self {
        EReader {
            spare: 0,
            reset: 4,
            bounds: vec![0; 48],
            control: [0, 0x80],
            led: 0,
            camera: camera_reset(),
            wire: Wire::default(),
            line: vec![0; 40],
            y: 0,
            due: u64::MAX,
            bright: vec![0; 48],
            dark: 0,
            bright_now: vec![0; 48],
            dark_now: 0x7F,
            swipe: Swipe { raw: vec![0; STRIP_MAX], blocks: 0, at: 0 },
            waiting: Default::default(),
            last: None,
            print: Vec::new(),
            settled: false,
        }
    }
}

fn camera_reset() -> Vec<u8> {
    let mut r = vec![0; 0x80];
    r[0] = 0x12;
    // 402 by 302 dots at power-on.
    (r[0x14], r[0x15], r[0x16], r[0x17]) = (0x01, 0x2E, 0x01, 0x92);
    (r[0x20], r[0x21]) = (0x00, 0xC4);
    r
}

impl EReader {
    /// A state's lists have the lengths this code counts on.
    pub fn sound(&self) -> bool {
        self.bounds.len() == 48
            && self.camera.len() == 0x80
            && self.line.len() == 40
            && self.bright.len() == 48
            && self.bright_now.len() == 48
            && self.swipe.raw.len() == STRIP_MAX
            && usize::from(self.swipe.blocks) * BLOCK_BYTES <= STRIP_MAX
    }

    /// Carries on with the cards the player had in hand after a state was loaded. `from` and
    /// `to` are the time before and the state's: run-ahead goes back a few frames all the time,
    /// and a card that went in during those has not gone in yet.
    pub fn take_over(&mut self, before: &mut EReader, from: u64, to: u64) {
        self.waiting = std::mem::take(&mut before.waiting);
        if let Some((at, strip)) = before.last.take() {
            if to <= at && from.saturating_sub(to) < 10 * super::FRAME_CYCLES {
                self.waiting.push_front(strip);
            } else {
                self.last = Some((at, strip));
            }
        }
        self.settled = before.settled;
        self.print = self.printed();
    }

    /// Puts a card in the slot: it goes past the camera the next time the program looks.
    /// `strip` is one strip's bytes as printed (see `strips`).
    pub fn swipe(&mut self, strip: Vec<u8>) {
        if strip.len() <= STRIP_MAX && strip.len() % BLOCK_BYTES == 0 && !strip.is_empty() {
            self.waiting.push_back(strip);
        }
    }

    /// Whether a card is in the slot or waiting to go in.
    pub fn busy(&self) -> bool {
        self.swipe.blocks != 0 || !self.waiting.is_empty()
    }

    /// Gives save memory that has never been used the settings the factory writes there, without
    /// which the program says the reader is broken. Settings already there are left alone.
    pub fn settle(&mut self, flash: &mut [u8]) {
        if std::mem::replace(&mut self.settled, true) || flash.len() < 0x10000 {
            return;
        }
        if SETTINGS.iter().all(|&at| flash[at..at + 0x1000].iter().all(|b| *b == 0xFF)) {
            let sector = factory_settings();
            for at in SETTINGS {
                flash[at..at + 0x1000].copy_from_slice(&sector);
            }
        }
    }

    // ------------------------------------------------------------ registers

    /// A halfword at $0D800000 and up. `None` where nothing answers.
    pub fn read_high(&self, addr: u32) -> Option<u16> {
        match addr & 0xFF_FFFF {
            0xF8_0000..=0xF9_FFFF => Some(self.spare),
            0xFA_0000..=0xFB_FFFF => Some(self.reset),
            0xFC_0000..=0xFD_FFFF => {
                let a = (addr & 0xFE) as usize;
                Some(match a {
                    0..=0x27 => u16::from_le_bytes([self.line[a], self.line[a + 1]]),
                    0x28..=0x87 => u16::from(self.bright[(a - 0x28) / 2]),
                    0x88 => u16::from(self.dark),
                    _ => 0,
                })
            }
            _ => None,
        }
    }

    pub fn write_high(&mut self, addr: u32, v: u16) {
        match addr & 0xFF_FFFF {
            0xF8_0000..=0xF9_FFFF => self.spare = v & 0xF,
            0xFA_0000..=0xFB_FFFF => {
                self.reset = v & 0x10A | 4;
                if v & 2 != 0 {
                    self.control = [0, 0x80];
                    self.led = 0;
                    self.bounds.fill(0);
                    self.camera = camera_reset();
                    self.wire = Wire::default();
                    self.stop();
                }
            }
            _ => {}
        }
    }

    /// A byte at $0E00FF80-$0E00FFFF. `None` below that: the flash chip's.
    pub fn read_low(&self, addr: u32) -> Option<u8> {
        let a = (addr & 0xFFFF) as usize;
        (a >= 0xFF80).then(|| match a & 0x3F {
            i @ 0..=0x2F => self.bounds[i],
            0x30 if self.control[0] & OUTPUT == 0 => self.control[0] & !DATA | u8::from(self.wire_out()),
            i @ (0x30 | 0x31) => self.control[i - 0x30],
            0x32 => self.led as u8,
            0x33 => (self.led >> 8) as u8,
            _ => 0,
        })
    }

    /// `true` when the byte was the reader's and not the flash chip's.
    pub fn write_low(&mut self, addr: u32, v: u8, now: u64) -> bool {
        let a = (addr & 0xFFFF) as usize;
        if a < 0xFF80 {
            return false;
        }
        match a & 0x3F {
            i @ 0..=0x2F => self.bounds[i] = v & 0x7F,
            0x30 => self.write_control(v & 0x7F, now),
            // The program can only put the flag down.
            0x31 => self.control[1] = 0x80 | v & 0x30 | self.control[1] & v & READY,
            0x32 => self.led = self.led & 0xFF00 | u16::from(v),
            0x33 => self.led = self.led & 0xFF | u16::from(v) << 8,
            _ => {}
        }
        true
    }

    fn write_control(&mut self, v: u8, now: u64) {
        let was = std::mem::replace(&mut self.control[0], v);
        self.wire_moves(was, v);
        const ON: u8 = SCAN | PHI | POWER;
        if v & ON == ON {
            if was & ON != ON {
                self.y = 0;
                self.due = now + self.line_time();
                self.clear_meter();
            }
        } else {
            self.stop();
        }
    }

    // ------------------------------------------------------------ the two-wire bus

    fn wire_moves(&mut self, was: u8, v: u8) {
        // A line nobody drives is high.
        let level = |c: u8| c & OUTPUT == 0 || c & DATA != 0;
        let (sda_was, sda) = (level(was), level(v));
        let w = &mut self.wire;
        if was & CLOCK != 0 && v & CLOCK != 0 {
            // The data line moving while the clock is high: down starts, up ends.
            if was & v & OUTPUT != 0 && sda_was != sda {
                *w = Wire { talk: if sda { Talk::Idle } else { Talk::Command }, index: w.index, ..Wire::default() };
            }
            return;
        }
        if was & CLOCK == v & CLOCK || w.talk == Talk::Idle {
            return;
        }
        if v & CLOCK != 0 {
            w.clocked = true;
            match w.ack {
                0 if w.talk != Talk::Read => w.shift = w.shift << 1 | u8::from(sda),
                2 => w.enough = sda,
                _ => {}
            }
            return;
        }
        if !std::mem::replace(&mut w.clocked, false) {
            return;
        }
        if w.ack != 0 {
            let theirs = std::mem::replace(&mut w.ack, 0) == 2;
            w.bits = 0;
            if theirs && w.enough {
                w.talk = Talk::Idle;
            } else if w.talk == Talk::Read {
                w.shift = self.camera[usize::from(w.index & 0x7F)];
                w.index = w.index.wrapping_add(1);
            }
            return;
        }
        w.bits += 1;
        if w.bits < 8 {
            return;
        }
        w.ack = if w.talk == Talk::Read { 2 } else { 1 };
        match w.talk {
            Talk::Command => {
                w.talk = match w.shift {
                    0x22 => Talk::Index,
                    0x23 => Talk::Read,
                    _ => Talk::Idle,
                }
            }
            Talk::Index => {
                w.index = w.shift;
                w.talk = Talk::Write;
            }
            Talk::Write => {
                let i = usize::from(w.index & 0x7F);
                match i {
                    0 | 0x57..=0x5A => {}
                    0x53..=0x55 => self.camera[i] = w.shift & 3,
                    _ => self.camera[i] = w.shift,
                }
                w.index = w.index.wrapping_add(1);
            }
            Talk::Read | Talk::Idle => {}
        }
    }

    /// What the camera puts on the data line.
    fn wire_out(&self) -> bool {
        let w = &self.wire;
        match (w.ack, w.talk) {
            (1, _) => false,
            (0, Talk::Read) => w.shift >> (7 - w.bits.min(7)) & 1 != 0,
            _ => true,
        }
    }

    // ------------------------------------------------------------ the camera

    fn register(&self, i: usize) -> u32 {
        u32::from(self.camera[i]) << 8 | u32::from(self.camera[i + 1])
    }

    /// Lines in a picture and processor cycles in a line: the camera runs at half the speed.
    fn lines(&self) -> u32 {
        self.register(0x14).clamp(1, 302)
    }

    fn line_time(&self) -> u64 {
        u64::from((self.register(0x16) + self.register(0x20)).max(64)) * 2
    }

    pub fn next_event(&self) -> u64 {
        self.due
    }

    fn stop(&mut self) {
        self.due = u64::MAX;
        self.y = 0;
        // Pulled back before the camera saw all of it, the card goes through again. Otherwise
        // it is done with.
        if self.swipe.at + PIXELS as i32 >= self.width() {
            self.swipe.blocks = 0;
        }
        self.swipe.at = -(PIXELS as i32);
    }

    fn width(&self) -> i32 {
        (usize::from(self.swipe.blocks) * BLOCK + 5) as i32 * ZOOM
    }

    fn clear_meter(&mut self) {
        self.bright_now.fill(0);
        self.dark_now = 0x7F;
    }

    /// Takes the picture's next line when it is time. `true` when the console is to be told.
    pub fn tick(&mut self, now: u64) -> bool {
        if now < self.due {
            return false;
        }
        if self.y == 0 && self.swipe.blocks == 0 && self.lit() {
            if let Some(strip) = self.waiting.pop_front() {
                self.swipe.blocks = (strip.len() / BLOCK_BYTES) as u8;
                self.swipe.raw.fill(0);
                self.swipe.raw[..strip.len()].copy_from_slice(&strip);
                self.swipe.at = -(PIXELS as i32);
                self.print = self.printed();
                self.last = Some((now, strip));
            }
        }
        self.take_line();
        self.due += self.line_time();
        self.y += 1;
        if self.y >= self.lines() {
            self.y = 0;
            // Some time passes between two pictures (register $22, in the camera's clocks).
            self.due += u64::from(self.register(0x22)) * 2;
            self.bright.copy_from_slice(&self.bright_now);
            self.dark = self.dark_now;
            self.clear_meter();
            if self.swipe.blocks != 0 && self.lit() {
                self.swipe.at += SLIDE;
                if self.swipe.at >= self.width() {
                    self.swipe.blocks = 0;
                }
            }
        }
        let new = self.control[1] & READY == 0;
        self.control[1] |= READY;
        new && self.control[0] & LIGHT != 0
    }

    fn lit(&self) -> bool {
        self.control[0] & LIGHT != 0 && self.led != 0
    }

    fn take_line(&mut self) {
        // Paper and ink as the camera sees them. How bright depends on how long the lights are
        // on; without them it is dark in there.
        let (paper, ink) = match self.lit() {
            true => (0x40 + (u32::from(self.led.min(0x2000)) * 0x3F / 0x2000) as u8, 8),
            false => (0, 0),
        };
        let row = (self.y as i32 - TOP).div_euclid(ZOOM);
        let columns = usize::from(self.swipe.blocks) * BLOCK + 5;
        let row = (self.swipe.blocks != 0 && (0..ROWS as i32).contains(&row) && self.print.len() == columns * ROWS)
            .then(|| &self.print[row as usize * columns..][..columns]);
        self.line.fill(0);
        for x in 0..PIXELS {
            let black = row.is_some_and(|r| {
                usize::try_from((self.swipe.at + x as i32).div_euclid(ZOOM)).is_ok_and(|c| r.get(c) == Some(&true))
            });
            let seen = if black { ink } else { paper };
            // The first field is the upper right one.
            let field = ((self.y / 41).min(5) * 8) as usize + 7 - x / 40;
            self.bright_now[field] = self.bright_now[field].max(seen);
            self.dark_now = self.dark_now.min(seen);
            if seen > self.bounds[field] {
                // The first dot is the last byte's lowest bit.
                self.line[39 - x / 8] |= 1 << (x % 8);
            }
        }
    }

    fn printed(&self) -> Vec<bool> {
        match usize::from(self.swipe.blocks) {
            0 => Vec::new(),
            n => print(&self.swipe.raw[..n * BLOCK_BYTES]),
        }
    }
}

/// The sector of settings a reader leaves the factory with: how bright each field has to be to
/// count as white (lower at the edges, which get less light), the lights' strength, the camera.
fn factory_settings() -> [u8; 0x1000] {
    let mut s = [0u8; 0x1000];
    s[..20].copy_from_slice(SETTINGS_NAME);
    for y in 0..6usize {
        for x in 0..8usize {
            let edge = x.min(7 - x).min(3) + y.min(5 - y);
            s[0x16 + y * 8 + x] = 0x28 + (edge * 12 / 5) as u8;
        }
    }
    s[0x46] = 0x1B; // vertical scroll, the middle of its range
    s[0x47] = 0x0B; // brightness
    s[0x48..0x4A].copy_from_slice(&0x0800u16.to_le_bytes());
    s[0x4E..0x52].copy_from_slice(&0x77u32.to_le_bytes());
    s[0x52] = 1;
    let sum: u32 = s[0x16..].chunks(2).chain(s[..0x14].chunks(2)).map(|h| u32::from(u16::from_le_bytes([h[0], h[1]]))).sum();
    s[0x14..0x16].copy_from_slice(&(!(sum + (sum >> 16)) as u16).to_le_bytes());
    s
}

// ---------------------------------------------------------------- cards

/// Four bits as printed: five dots, never more than two black ones in a row.
const FIVE: [u8; 16] = [0x00, 0x01, 0x02, 0x12, 0x04, 0x05, 0x06, 0x16, 0x08, 0x09, 0x0A, 0x14, 0x0C, 0x0D, 0x11, 0x10];

/// The number printed down each column between two blocks.
fn column_number(i: u32) -> u16 {
    let mut a = 0x3FFu32;
    for i in 1..=i {
        a ^= (i & i.wrapping_neg()) * 0x769;
        if i & 7 == 0 {
            a ^= 0x769;
        }
        if i & 15 == 0 {
            a ^= 0x769 * 2;
        }
        if i & 31 == 0 {
            a ^= 0x769 * 4 ^ 0x769;
        }
    }
    a as u16
}

/// A strip's dots, row by row, `true` for black.
fn print(raw: &[u8]) -> Vec<bool> {
    let blocks = raw.len() / BLOCK_BYTES;
    let columns = blocks * BLOCK + 5;
    let mut dots = vec![false; columns * ROWS];
    let mut black = |x: usize, y: usize| dots[y * columns + x] = true;
    // A short strip's numbers start at 1, a long one's at 25.
    let first = if blocks > 18 { 25 } else { 1 };
    for b in 0..=blocks {
        let left = b * BLOCK;
        for top in [0, ROWS - 5] {
            for (y, from, to) in [(0, 1, 4), (1, 0, 5), (2, 0, 5), (3, 0, 5), (4, 1, 4)] {
                (from..to).for_each(|x| black(left + x, top + y));
            }
        }
        black(left + 2, 7);
        let number = column_number(first + b as u32);
        (0..16).filter(|i| number >> (15 - i) & 1 != 0).for_each(|i| black(left + 2, 16 + i));
    }
    for (b, bytes) in raw.chunks_exact(BLOCK_BYTES).enumerate() {
        let left = b * BLOCK;
        for y in [2, ROWS - 3] {
            (0..6).for_each(|i| {
                black(left + 8 + i * 2, y);
                black(left + 21 + i * 2, y);
            });
        }
        let mut place = data_places();
        for byte in bytes {
            for four in [byte >> 4, byte & 15] {
                for bit in (0..5).rev() {
                    let (x, y) = place.next().unwrap_or((0, 0));
                    if FIVE[usize::from(four)] >> bit & 1 != 0 {
                        black(left + x, y);
                    }
                }
            }
        }
    }
    dots
}

/// Where a block's 1,040 data dots go: three short rows, 26 long ones, three short ones.
fn data_places() -> impl Iterator<Item = (usize, usize)> {
    (4..36).flat_map(|y| {
        let (from, n) = if (7..33).contains(&y) { (3, 34) } else { (7, 26) };
        (from..from + n).map(move |x| (x, y))
    })
}

/// The arithmetic of the error correction: bytes as powers of 2 under the polynomial $187.
struct Field {
    pow: [u8; 256],
    log: [u8; 256],
}

/// The bytes of error correction after each fragment, and the first root of its generator.
const CHECKS: usize = 16;
const FIRST_ROOT: usize = 0x78;

impl Field {
    fn new() -> Field {
        let mut f = Field { pow: [0; 256], log: [0xFF; 256] };
        let mut x = 1u16;
        for i in 0..255 {
            f.pow[i] = x as u8;
            f.log[usize::from(x)] = i as u8;
            x <<= 1;
            if x > 0xFF {
                x ^= 0x187;
            }
        }
        f
    }

    fn mul(&self, a: u8, b: u8) -> u8 {
        match (a, b) {
            (0, _) | (_, 0) => 0,
            _ => self.pow[(usize::from(self.log[usize::from(a)]) + usize::from(self.log[usize::from(b)])) % 255],
        }
    }

    /// The 16 bytes that go after `data` (which reads as a polynomial, highest power first).
    fn checks(&self, data: &[u8]) -> [u8; CHECKS] {
        let mut generator = [0u8; CHECKS + 1];
        generator[0] = 1;
        for i in 0..CHECKS {
            let root = self.pow[(FIRST_ROOT + i) % 255];
            for j in (0..=i).rev() {
                generator[j + 1] ^= self.mul(generator[j], root);
            }
        }
        let mut rest = [0u8; CHECKS];
        for &d in data {
            let lead = d ^ rest[0];
            rest.rotate_left(1);
            rest[CHECKS - 1] = 0;
            for (r, g) in rest.iter_mut().zip(&generator[1..]) {
                *r ^= self.mul(lead, *g);
            }
        }
        rest.map(|b| !b)
    }
}

/// The two sizes of strip: blocks, fragments (of 48 bytes, the first the data's header), the
/// number that says which it is, and the first column's number.
const SHORT: (usize, usize, u8, u8) = (18, 0x1C, 2, 1);
const LONG: (usize, usize, u8, u8) = (28, 0x2C, 3, 0x19);

/// Adds to a strip's data what is printed with it: the error correction, the shuffling and the
/// header spread over the blocks.
fn encode(data: &[u8], (blocks, fragments, kind, first): (usize, usize, u8, u8)) -> Vec<u8> {
    let field = Field::new();
    let mut raw = vec![0u8; blocks * BLOCK_BYTES];
    let mut header = vec![0, kind, 0, first, 0x40, CHECKS as u8, 0, fragments as u8];
    header.extend(field.checks(&header));
    for (b, block) in raw.chunks_exact_mut(BLOCK_BYTES).enumerate() {
        block[..2].copy_from_slice(&header[b % 12 * 2..][..2]);
    }
    for (f, part) in data.chunks_exact(48).enumerate() {
        let checks = field.checks(part);
        for (i, byte) in part.iter().chain(&checks).enumerate() {
            let at = f + i * fragments;
            raw[at / 102 * BLOCK_BYTES + 2 + at % 102] = *byte;
        }
    }
    raw
}

/// Fills an old 12-byte header out to the 48 bytes printed.
fn full_header(old: &[u8], body: &[u8], long: bool) -> [u8; 48] {
    let mut h = [0u8; 48];
    h[..12].copy_from_slice(&[0, 0x30, 1, if long { 2 } else { 1 }, 0, 1, 0, 0, 0, 0, 0x10, 0x12]);
    h[6..8].copy_from_slice(&(body.len() as u16).to_be_bytes());
    (h[0x0D], h[0x0C]) = (old[0], old[1]);
    h[0x0E] = if long { 1 } else { 2 };
    h[0x10..0x12].copy_from_slice(&old[2..4]);
    h[0x12] = 0x10;
    let sum = body.chunks(2).fold(0u16, |a, p| a.wrapping_add(u16::from_be_bytes([p[0], p[1]])));
    h[0x13..0x15].copy_from_slice(&(!sum).to_be_bytes());
    h[0x15..0x1A].copy_from_slice(&[0x19, 0, 0, 0, 8]);
    h[0x1A..0x22].copy_from_slice(b"NINTENDO");
    h[0x22..0x26].copy_from_slice(&[0, 0x22, 0, 9]);
    h[0x26..0x2E].copy_from_slice(&old[4..12]);
    h[0x2E] = [0x0C, 0x0D, 0x10, 0x11].into_iter().chain(0x26..0x2E).fold(0, |a, i| a ^ h[i]);
    let each = body.chunks(48).map(|f| f.iter().fold(0, |a, b| a ^ b));
    h[0x2F] = !h[..0x2F].iter().copied().chain(each).fold(0u8, u8::wrapping_add);
    h
}

/// The strips in a card file, as printed. A `.raw` file holds them that way already, a `.bin`
/// file holds the data only; which it is shows in its size. `None`: not a card file.
pub fn strips(file: &[u8]) -> Option<Vec<Vec<u8>>> {
    for size in [SHORT, LONG] {
        let (blocks, fragments, kind, _) = size;
        let raw = blocks * BLOCK_BYTES;
        if !file.is_empty() && file.len() % raw == 0 && file.chunks(raw).all(|s| s[1] == kind) {
            return Some(file.chunks(raw).map(<[u8]>::to_vec).collect());
        }
        let data = fragments * 48;
        if !file.is_empty() && file.len() % data == 0 && file.chunks(data).all(|s| s[..2] == [0, 0x30]) {
            return Some(file.chunks(data).map(|s| encode(s, size)).collect());
        }
        if file.len() == data - 36 {
            let mut whole = full_header(&file[..12], &file[12..], size == LONG).to_vec();
            whole.extend(&file[12..]);
            return Some(vec![encode(&whole, size)]);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The printed header of every short and every long strip, error correction and all: the same
    /// 24 bytes on every card there is.
    #[test]
    fn the_header_is_the_one_on_every_card() {
        let short = [0x00, 0x02, 0x00, 0x01, 0x40, 0x10, 0x00, 0x1C, 0x10, 0x6F, 0x40, 0xDA, 0x39, 0x25, 0x8E, 0xE0, 0x7B, 0xB5, 0x98, 0xB6, 0x5B, 0xCF, 0x7F, 0x72];
        let long = [0x00, 0x03, 0x00, 0x19, 0x40, 0x10, 0x00, 0x2C, 0x0E, 0x88, 0xED, 0x82, 0x50, 0x67, 0xFB, 0xD1, 0x43, 0xEE, 0x03, 0xC6, 0xC6, 0x2B, 0x2C, 0x93];
        for (size, want) in [(SHORT, short), (LONG, long)] {
            let raw = encode(&vec![0; size.1 * 48], size);
            let header: Vec<u8> = (0..12).flat_map(|b| raw[b * BLOCK_BYTES..][..2].to_vec()).collect();
            assert_eq!(header, want);
        }
    }

    /// Every fragment with its correction bytes has the generator's roots.
    #[test]
    fn the_error_correction_checks_out() {
        let f = Field::new();
        let data: Vec<u8> = (0..48u32).map(|i| (i * 37 + 11) as u8).collect();
        let whole: Vec<u8> = data.iter().copied().chain(f.checks(&data).map(|b| !b)).collect();
        for i in 0..CHECKS {
            let root = f.pow[FIRST_ROOT + i];
            assert_eq!(whole.iter().fold(0, |a, d| f.mul(a, root) ^ d), 0, "root {i}");
        }
    }

    #[test]
    fn a_print_has_the_right_shape() {
        let raw = vec![0xFF; 18 * BLOCK_BYTES];
        let dots = print(&raw);
        assert_eq!(dots.len(), (18 * 35 + 5) * 40);
        assert_eq!(data_places().count(), 1040);
        // The first column's number, 1: $3FF ^ $769.
        assert_eq!(column_number(1), 0x3FF ^ 0x769);
    }

    #[test]
    fn a_12_byte_header_grows_back() {
        let mut file = vec![0x01, 0x02, 0, 0, 0x04, 0x05, 0x06, 0x02, 1, 0, 0, 0];
        file.resize(0x1C * 48 - 36, 0x5A);
        let strip = strips(&file).unwrap().remove(0);
        // Undo the shuffle of the first fragment.
        let h: Vec<u8> = (0..48).map(|i| { let at = i * 0x1C; strip[at / 102 * 104 + 2 + at % 102] }).collect();
        assert_eq!(&h[0x1A..0x22], b"NINTENDO");
        assert_eq!((h[0x0C], h[0x0D]), (2, 1));
        assert_eq!(h[6..8], [0x05, 0x10]);
        assert_eq!([0x0C, 0x0D, 0x10, 0x11].into_iter().chain(0x26..0x2E).fold(0, |a, i| a ^ h[i]), h[0x2E]);
        assert_eq!(strips(&vec![0; 1344]), None, "a file of that size that is no card");
    }

    #[test]
    fn used_settings_are_left_alone() {
        let mut flash = vec![0xFF; 0x20000];
        flash[0xD123] = 0;
        let before = flash.clone();
        EReader::default().settle(&mut flash);
        assert!(flash == before);
    }
}
