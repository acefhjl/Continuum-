//! The Advance's picture, drawn the way the console draws it: every fetch from the video memories
//! on its own cycle, every dot put together on its own cycle, from the registers as they stand at
//! that moment ("Advance picture drawing: Exact"). `ppu.rs` is the other drawer, which paints whole
//! spans and is about twice as fast.
//!
//! Nothing here runs a cycle at a time while the machine does. The machine calls `run_to` before
//! anything that could change the picture (a register, palette, video or object memory write),
//! before the processor's own use of those memories (to know whether the picture unit has them), and
//! at the end of every line. Between two calls nothing the drawer reads can change, so each of its
//! four parts runs through those cycles in a loop of its own:
//!
//! - backgrounds: 1 to 1232, counted from the start of the line. The four text backgrounds take
//!   turns, one cycle each; a rotated one takes two of every four, a bitmap one of every four;
//! - objects: 1232 cycles from cycle 40, for the line after, into a line buffer;
//! - windows: dot x is decided at cycle 4x;
//! - the mixer: dot x reads its colour at cycle 46 + 4x, and a second one, if it needs it, two
//!   cycles later.
//!
//! The cycle numbers and the rules marked "measured" come from fleroviux's hardware tests
//! (nba-emu/hw-test) and research, and from mGBA's suite.

use serde::{Deserialize, Serialize};

use super::ppu::{to_xrgb, H, W};

/// Cycles in a line.
const LINE: u32 = 1232;
/// The cycle a line's DISPCNT is sampled at, and the objects of the next line begin.
const SAMPLE_AT: u32 = 40;
/// The first background cycle after which nothing new is fetched for a line.
const FETCH_END: u32 = 1007;
/// The mixer's first cycle, and the first after its last.
const MIX_AT: u32 = 46;
const MIX_END: u32 = 1006;
/// Set on a colour that is one already (bitmaps), not a place in the palette.
const DIRECT: u32 = 0x8000_0000;
/// Object cycles in a line when DISPCNT bit 5 gives HBlank to the processor.
const OBJ_CYCLES_FREE_HBLANK: u32 = 964;
/// And where the drawing half reads no more of an object's dots. Alyosha's two tests of the last
/// read, which a console passes, only both pass with it here.
const OBJ_DOTS_FREE_HBLANK: u32 = 960;

/// An object dot in the line buffer: its colour's place, then these.
const OBJ_PRIO: u16 = 8;
const OBJ_SEMI: u16 = 1 << 10;
const OBJ_WINDOW: u16 = 1 << 11;
const OBJ_MOSAIC: u16 = 1 << 12;

const OBJ_SIZE: [[(i32, i32); 4]; 4] = [
    [(8, 8), (16, 16), (32, 32), (64, 64)],
    [(16, 8), (32, 8), (32, 16), (64, 32)],
    [(8, 16), (8, 32), (16, 32), (32, 64)],
    [(8, 8), (8, 8), (8, 8), (8, 8)],
];

/// The machine's memories, as the drawer sees them.
pub struct Mem<'a> {
    pub io: &'a [u8],
    pub vram: &'a [u8],
    pub pal: &'a [u8],
    pub oam: &'a [u8],
}

/// Player's switches and the picture itself.
pub struct Out<'a> {
    pub frame: &'a mut [u32],
    /// As `Ppu::layers`.
    pub layers: u8,
    /// Off: a line's objects are all drawn, however long they take.
    pub obj_limit: bool,
    pub draw: bool,
}

#[inline(always)]
fn r16(m: &[u8], a: usize) -> u16 {
    u16::from(m[a]) | u16::from(m[a + 1]) << 8
}

fn ref_point(io: &[u8], a: usize) -> i32 {
    let v = u32::from(r16(io, a)) | u32::from(r16(io, a + 2)) << 16;
    ((v << 4) as i32) >> 4
}

/// A text background's fetcher: the tile row it is reading and the dots waiting to go out.
#[derive(Clone, Copy, Default)]
struct Text {
    /// Halfwords of the tile row still to fetch.
    fetches: u8,
    addr: u32,
    bank: u32,
    flip: bool,
    dots: u16,
    /// Dots left in `dots`, in fours of bits. It goes on below nothing when no tile follows.
    left: i32,
    /// The last tile row as it was read, which stays until the next one replaces it.
    held: [u16; 4],
}

#[derive(Clone, Copy, Default)]
struct Affine {
    x: i32,
    y: i32,
    outside: bool,
    tile: u32,
}

/// An object on its way through the drawing half of the object unit.
#[derive(Clone, Copy, Default)]
struct Obj {
    w: i32,
    h: i32,
    mode: u16,
    mosaic: bool,
    affine: bool,
    at: i32,
    left: i32,
    pa: i32,
    pb: i32,
    pc: i32,
    pd: i32,
    tile: u32,
    prio: u16,
    bank: u16,
    flip: bool,
    bpp8: bool,
    tx: i32,
    ty: i32,
}

/// What the attribute half does next.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Look {
    /// Attributes 0 and 1 of the next object.
    #[default]
    First,
    /// Attribute 2.
    Second,
    /// PA to PD.
    Matrix(u8),
    Done,
}

/// The object unit: one half reads attributes while the other draws the object before.
#[derive(Clone, Default)]
struct Objs {
    /// Cycles of this line's run done so far; `LINE` when there is none.
    done: u32,
    limit: u32,
    /// The line being drawn.
    y: i32,
    mosaic_y: i32,
    index: usize,
    look: Look,
    wait: i32,
    next_wait: i32,
    /// The first step after an object was handed over.
    handed: bool,
    drawing: bool,
    /// The object being drawn, and the one being read.
    cur: Obj,
    next: Obj,
    x0: i32,
    y0: i32,
    matrix: usize,
}

/// What has to outlive a save state: a state is made as the blank starts, when no line is under
/// way, so this is all there is.
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Kept {
    /// DISPCNT as sampled on the last two lines, newest first.
    sampled: [u16; 2],
    /// Inside each window's lines, and its dots: both are set by one edge and cleared by the
    /// other, so an edge that never comes leaves them as they are.
    win_v: [bool; 2],
    win_h: [bool; 2],
    /// Where the rotated backgrounds have got to, and whether a new place was written.
    x: [i32; 2],
    y: [i32; 2],
    new_x: [bool; 2],
    new_y: [bool; 2],
    /// Lines into the mosaic block, for backgrounds and objects.
    bg_mos: u8,
    obj_mos: u8,
}

#[derive(Clone)]
pub struct Dots {
    pub on: bool,
    pub kept: Kept,
    /// A line has been started since the drawer was switched on.
    ready: bool,
    line: u32,
    /// The machine's cycle the line started at, and how far into it the drawer has run.
    base: u64,
    done: u32,
    /// DISPCNT as sampled two lines ago: a layer shows if it was on then and still is.
    then: u16,
    text: [Text; 4],
    affine: [Affine; 2],
    /// The last halfword a background fetched: what one out of its memory gets.
    bg_bus: u16,
    bg: Box<[[u32; 256]; 4]>,
    objs: Objs,
    objs_begun: bool,
    obj_line: Box<[[u16; 256]; 2]>,
    /// Which of the two the mixer reads.
    front: usize,
    win: Box<[u8; 256]>,
    // The mixer.
    mos_x: [u8; 2],
    held_obj: u16,
    blank: bool,
    top: (u32, u8),
    under: (u32, u8),
    semi: bool,
    left_dot: u16,
    /// The last cycle each memory was in use by the picture unit, as the processor finds it.
    pub pal_busy: u64,
    pub bg_busy: u64,
    pub obj_busy: u64,
    pub oam_busy: u64,
}

impl Default for Dots {
    fn default() -> Self {
        Dots {
            on: false,
            kept: Kept::default(),
            ready: false,
            line: 0,
            base: 0,
            done: LINE,
            then: 0,
            text: Default::default(),
            affine: Default::default(),
            bg_bus: 0,
            bg: Box::new([[0; 256]; 4]),
            objs: Objs { done: LINE, limit: LINE, ..Objs::default() },
            objs_begun: true,
            obj_line: Box::new([[0; 256]; 2]),
            front: 0,
            win: Box::new([0; 256]),
            mos_x: [0; 2],
            held_obj: 0,
            blank: false,
            top: (0, 5),
            under: (0, 5),
            semi: false,
            left_dot: 0,
            pal_busy: 0,
            bg_busy: 0,
            obj_busy: 0,
            oam_busy: 0,
        }
    }
}

impl Dots {
    /// Switched on, or a state loaded: what is on now has been on, and drawing starts with the
    /// next line.
    pub fn restart(&mut self, io: &[u8], kept: Option<Kept>) {
        let on = self.on;
        *self = Dots { on, ..Dots::default() };
        self.kept = kept.unwrap_or_else(|| {
            let mut k = Kept { sampled: [r16(io, 0); 2], new_x: [true; 2], new_y: [true; 2], ..Kept::default() };
            for i in 0..2 {
                k.x[i] = ref_point(io, 0x28 + i * 16);
                k.y[i] = ref_point(io, 0x2C + i * 16);
            }
            k
        });
    }

    /// BGxX or BGxY was written: the background starts from there on the next line.
    pub fn moved(&mut self, a: usize) {
        let i = usize::from(a >= 0x38);
        if a & 4 == 0 { self.kept.new_x[i] = true } else { self.kept.new_y[i] = true }
    }

    /// The machine starts line `line` at its cycle `now`; the one before has been run to its end.
    pub fn begin_line(&mut self, line: u32, now: u64, io: &[u8]) {
        self.ready = true;
        self.line = line;
        self.base = now;
        self.done = 0;
        // Measured: a line whose backgrounds were off a line earlier still has its first tile, so
        // this moves on before the first map read and not where DISPCNT is sampled.
        self.then = self.kept.sampled[1];
        self.objs_begun = false;
        for i in 0..2 {
            let v = r16(io, 0x44 + i * 2);
            if line == u32::from(v >> 8) {
                self.kept.win_v[i] = true;
            }
            if line == u32::from(v & 0xFF) {
                self.kept.win_v[i] = false;
            }
        }
        if line >= H as u32 {
            return;
        }
        self.text.iter_mut().for_each(|t| t.fetches = 0);
        let k = &mut self.kept;
        for i in 0..2 {
            if std::mem::take(&mut k.new_x[i]) || line == 0 {
                k.x[i] = ref_point(io, 0x28 + i * 16);
            }
            if std::mem::take(&mut k.new_y[i]) || line == 0 {
                k.y[i] = ref_point(io, 0x2C + i * 16);
            }
            self.affine[i].x = k.x[i];
            self.affine[i].y = k.y[i];
        }
        self.mos_x = [0; 2];
        self.held_obj = 0;
        self.blank = false;
    }

    /// Runs everything up to cycle `to` of the line.
    #[inline]
    pub fn run_to(&mut self, to: u32, mem: &Mem, out: &mut Out) {
        if to > self.done && self.ready {
            self.run(to, mem, out);
        }
    }

    fn run(&mut self, to: u32, mem: &Mem, out: &mut Out) {
        let from = std::mem::replace(&mut self.done, to);
        if !self.objs_begun {
            // Still the run that began on the line before.
            self.objects(to + LINE - SAMPLE_AT, mem, out);
            if to >= SAMPLE_AT {
                self.objs_begun = true;
                self.kept.sampled = [r16(mem.io, 0), self.kept.sampled[0]];
                self.next_objects(mem, out);
                self.objects(to - SAMPLE_AT, mem, out);
            }
        } else {
            self.objects(to - SAMPLE_AT, mem, out);
        }
        self.windows(from, to, mem.io);
        if self.line < H as u32 {
            self.backgrounds(from + 1, to, mem);
            // Measured (mGBA's "Layer toggle 2"): the dot on a write's own cycle still goes by what
            // was there before, as the backgrounds' reads do.
            self.mix(from + 1, to + 1, mem, out);
        }
    }

    // ------------------------------------------------------------ backgrounds

    fn backgrounds(&mut self, from: u32, to: u32, mem: &Mem) {
        let cnt = r16(mem.io, 0);
        let shows = cnt & self.then;
        let mode = cnt & 7;
        let blank = (cnt | self.then) & 0x80 != 0;
        let limit = if mode >= 3 { 0x14000 } else { 0x10000 };
        let on = |bg: usize| shows & (0x100 << bg) != 0;
        if mode <= 1 {
            let last = if mode == 0 { 4 } else { 2 };
            // The backgrounds only meet in the last value fetched, which is what a tile past the
            // end of their memory comes out as. So each runs through on its own, and only if one
            // has such a tile are they run again in turns.
            let (text, bus) = (self.text, self.bg_bus);
            let mut stray = false;
            for bg in (0..last).filter(|&bg| on(bg)) {
                stray |= self.text_run(bg, from, to, mem, blank, limit);
            }
            if stray {
                (self.text, self.bg_bus) = (text, bus);
                for c in from..=to {
                    let bg = (c & 3) as usize;
                    if bg < last && on(bg) {
                        self.text_run(bg, c, c, mem, blank, limit);
                    }
                }
            }
        }
        if mode == 1 || mode == 2 {
            if on(2) {
                self.affine_run(0, from, to, mem, blank, limit);
            }
            if mode == 2 && on(3) {
                self.affine_run(1, from, to, mem, blank, limit);
            }
        }
        if (3..=5).contains(&mode) && on(2) {
            self.bitmap_run(mode, from, to, mem, blank);
        }
        if to >= LINE && from <= LINE {
            self.end_backgrounds(mem.io, mode, shows);
        }
    }

    #[inline(always)]
    fn fetch(vram: &[u8], addr: u32, limit: u32, blank: bool, bus: &mut u16, busy: &mut u32, c: u32) -> u16 {
        if blank {
            return 0;
        }
        if addr < limit {
            *busy = c;
            *bus = r16(vram, (addr & !1) as usize);
        }
        *bus
    }

    /// Text background `bg`'s cycles from `from` to `to`: each puts out a dot, starts by reading
    /// two more bytes of the tile when it has run out, and every eighth reads the map. Says
    /// whether a tile was past the end of the backgrounds' memory.
    fn text_run(&mut self, bg: usize, from: u32, to: u32, mem: &Mem, blank: bool, limit: u32) -> bool {
        let cnt = r16(mem.io, 8 + bg * 2);
        let hofs = u32::from(r16(mem.io, 0x10 + bg * 4) & 0x1FF);
        let vofs = u32::from(r16(mem.io, 0x12 + bg * 4) & 0x1FF);
        let bpp8 = cnt & 0x80 != 0;
        let char_base = u32::from((cnt >> 2) & 3) << 14;
        let y = self.line + vofs - if cnt & 0x40 != 0 { u32::from(self.kept.bg_mos) } else { 0 };
        let (bits, step_bits, per) = if bpp8 { (0xFF, 8, 2) } else { (0xF, 4, 1) };
        let mut t = self.text[bg];
        let mut bus = self.bg_bus;
        let mut busy = 0;
        let mut stray = false;
        let line = &mut self.bg[bg];
        let mut c = from + ((bg as u32).wrapping_sub(from) & 3);
        while c <= to {
            if t.fetches > 0 && t.left == 0 {
                stray |= t.addr >= limit;
                let mut v = Self::fetch(mem.vram, t.addr, limit, blank, &mut bus, &mut busy, c);
                if t.flip {
                    v = v.swap_bytes();
                    if !bpp8 {
                        v = (v & 0xF0F0) >> 4 | (v & 0x0F0F) << 4;
                    }
                    t.addr = t.addr.wrapping_sub(2);
                } else {
                    t.addr += 2;
                }
                t.held[usize::from(if bpp8 { 4 } else { 2 } - t.fetches) & 3] = v;
                t.dots = v;
                t.left = 4;
                t.fetches -= 1;
            }
            let at = c >> 2;
            let step = at + (hofs & 7);
            let mut i = if t.left > 0 {
                u32::from(t.dots & bits)
            } else {
                // Measured (mGBA's "Layer toggle 2"): one switched on after the line's first map
                // read shows the tile it read last, lines ago, until its next.
                let dot = step.wrapping_sub(1) & 7;
                u32::from(t.held[(dot * step_bits / 16) as usize] >> (dot * step_bits % 16) & bits)
            };
            if !bpp8 && i != 0 {
                i |= t.bank;
            }
            t.dots = t.dots.checked_shr(step_bits).unwrap_or(0);
            t.left -= per;
            // The first is off the left edge, and past the right one it goes on to the line's end.
            if (9..9 + W as u32).contains(&at) {
                line[(at - 9) as usize & 255] = i;
            }
            if step & 7 == 0 && step >= 8 && c < FETCH_END {
                let gx = (hofs >> 3) + (step >> 3) - 1;
                let gy = y >> 3;
                let screen = u32::from((cnt >> 8) & 0x1F)
                    + match cnt >> 14 {
                        0 => 0,
                        1 => (gx >> 5) & 1,
                        2 => (gy >> 5) & 1,
                        _ => (gx >> 5) & 1 | (gy >> 5 & 1) << 1,
                    };
                let a = (screen << 11) + ((gy & 31) << 6) + ((gx & 31) << 1);
                let entry = Self::fetch(mem.vram, a, limit, blank, &mut bus, &mut busy, c);
                // Measured: a map read in the last three cycles is not followed up.
                if c < FETCH_END - 3 {
                    let row = if entry & 0x800 != 0 { 7 - (y & 7) } else { y & 7 };
                    let n = u32::from(entry & 0x3FF);
                    t.bank = u32::from(entry >> 12) << 4;
                    t.flip = entry & 0x400 != 0;
                    (t.addr, t.fetches) = if bpp8 {
                        (char_base + (n << 6) + (row << 3) + if t.flip { 6 } else { 0 }, 4)
                    } else {
                        (char_base + (n << 5) + (row << 2) + if t.flip { 2 } else { 0 }, 2)
                    };
                    t.left = 0;
                }
            }
            c += 4;
        }
        self.text[bg] = t;
        self.bg_bus = bus;
        if busy != 0 {
            self.bg_busy = self.bg_busy.max(self.base + u64::from(busy));
        }
        stray
    }

    /// A rotated background's cycles: the map on one, the dot on the next, twice every four.
    fn affine_run(&mut self, i: usize, from: u32, to: u32, mem: &Mem, blank: bool, limit: u32) {
        let cnt = r16(mem.io, 0xC + i * 2);
        let pa = i32::from(r16(mem.io, 0x20 + i * 16) as i16);
        let pc = i32::from(r16(mem.io, 0x24 + i * 16) as i16);
        let shift = 4 + u32::from(cnt >> 14);
        let size = 8 << shift;
        let wraps = cnt & 0x2000 != 0;
        let map = u32::from((cnt >> 8) & 0x1F) << 11;
        let tiles = u32::from((cnt >> 2) & 3) << 14;
        let mut p = self.affine[i];
        let mut bus = self.bg_bus;
        let mut busy = 0;
        let line = &mut self.bg[2 + i];
        let to = to.min(FETCH_END - 1);
        // BG2's map comes on the third cycle of the four, BG3's on the first.
        let map_at = if i == 0 { 2 } else { 0 };
        for c in from.max(32)..=to {
            if c & 2 != map_at {
                continue;
            }
            if c & 1 == 0 {
                let (mut x, mut y) = (p.x >> 8, p.y >> 8);
                p.x = p.x.wrapping_add(pa);
                p.y = p.y.wrapping_add(pc);
                p.outside = !wraps && (x | y) & -size != 0;
                x &= size - 1;
                y &= size - 1;
                let a = (map + (((y as u32) >> 3) << shift) + (x as u32 >> 3)) & 0xFFFF;
                let v = Self::fetch(mem.vram, a, limit, blank, &mut bus, &mut busy, c);
                let n = u32::from(v >> ((a & 1) * 8) & 0xFF);
                p.tile = (tiles + (n << 6) + ((y as u32 & 7) << 3) + (x as u32 & 7)) & 0xFFFF;
            } else {
                let v = Self::fetch(mem.vram, p.tile, limit, blank, &mut bus, &mut busy, c);
                let v = u32::from(v >> ((p.tile & 1) * 8) & 0xFF);
                line[((c - 32) >> 2) as usize & 255] = if p.outside { 0 } else { v };
            }
        }
        self.affine[i] = p;
        self.bg_bus = bus;
        if busy != 0 {
            self.bg_busy = self.bg_busy.max(self.base + u64::from(busy));
        }
    }

    /// The bitmaps: a dot every fourth cycle.
    fn bitmap_run(&mut self, mode: u16, from: u32, to: u32, mem: &Mem, blank: bool) {
        let pa = i32::from(r16(mem.io, 0x20) as i16);
        let pc = i32::from(r16(mem.io, 0x24) as i16);
        let page = if mode != 3 && r16(mem.io, 0) & 0x10 != 0 { 0xA000 } else { 0 };
        let (w, h) = if mode == 5 { (160, 128) } else { (W as i32, H as i32) };
        let bytes = if mode == 4 { 1 } else { 2 };
        let mut p = self.affine[0];
        let mut bus = self.bg_bus;
        let mut busy = 0;
        let line = &mut self.bg[2];
        let mut c = from.max(32) | 3;
        while c <= to.min(FETCH_END - 1) {
            let (x, y) = (p.x >> 8, p.y >> 8);
            p.x = p.x.wrapping_add(pa);
            p.y = p.y.wrapping_add(pc);
            let a = (page + (y.wrapping_mul(w).wrapping_add(x) as u32).wrapping_mul(bytes)) & 0x1_FFFF;
            let v = Self::fetch(mem.vram, a, 0x14000, blank, &mut bus, &mut busy, c);
            let inside = (0..w).contains(&x) && (0..h).contains(&y);
            line[((c - 32) >> 2) as usize & 255] = match (inside, mode) {
                (false, _) => 0,
                (true, 4) => u32::from(v >> ((a & 1) * 8) & 0xFF),
                (true, _) => u32::from(v) | DIRECT,
            };
            c += 4;
        }
        self.affine[0] = p;
        self.bg_bus = bus;
        if busy != 0 {
            self.bg_busy = self.bg_busy.max(self.base + u64::from(busy));
        }
    }

    /// A line's last cycle: the rotated backgrounds go down a line, a mosaic block at a time.
    fn end_backgrounds(&mut self, io: &[u8], mode: u16, shows: u16) {
        let size = (io[0x4C] >> 4) + 1;
        let k = &mut self.kept;
        k.bg_mos += 1;
        k.bg_mos = if self.line >= H as u32 - 1 || k.bg_mos == size { 0 } else { k.bg_mos & 15 };
        for i in 0..2 {
            // Measured: only one that shows moves.
            let used = if i == 0 { (1..=5).contains(&mode) } else { mode == 2 };
            if !used || shows & (0x400 << i) == 0 {
                continue;
            }
            let lines = match r16(io, 0xC + i * 2) & 0x40 != 0 {
                true if k.bg_mos != 0 => continue,
                true => i32::from(size),
                false => 1,
            };
            k.x[i] = k.x[i].wrapping_add(lines * i32::from(r16(io, 0x22 + i * 16) as i16));
            k.y[i] = k.y[i].wrapping_add(lines * i32::from(r16(io, 0x26 + i * 16) as i16));
        }
    }

    // ------------------------------------------------------------ windows

    /// Dot x is looked at on cycle 4x, up to 255: the counter has to meet an edge for it to count.
    fn windows(&mut self, from: u32, to: u32, io: &[u8]) {
        let (a, b) = (from.div_ceil(4), to.div_ceil(4).min(256));
        if a >= b {
            return;
        }
        let shown = self.line < H as u32;
        if shown {
            self.win[a as usize..b as usize].fill(0);
        }
        for i in 0..2 {
            let v = r16(io, 0x40 + i * 2);
            let (on_at, off_at) = (u32::from(v >> 8), u32::from(v & 0xFF));
            let mut x = a;
            while x < b {
                if x == on_at {
                    self.kept.win_h[i] = true;
                }
                if x == off_at {
                    self.kept.win_h[i] = false;
                }
                // Up to the next edge nothing changes.
                let next = [on_at, off_at].into_iter().filter(|&e| e > x).min().unwrap_or(b).min(b);
                if shown && self.kept.win_h[i] && self.kept.win_v[i] {
                    self.win[x as usize..next as usize].iter_mut().for_each(|w| *w |= 1 << i);
                }
                x = next;
            }
        }
    }

    // ------------------------------------------------------------ objects

    /// Cycle 40: the line drawn since the last one is handed to the mixer, and the next begins.
    fn next_objects(&mut self, mem: &Mem, out: &Out) {
        if self.line != 227 && self.line >= H as u32 {
            return;
        }
        if !out.obj_limit {
            // The player wants every object: the rest are drawn outside the console's time.
            self.objs.limit = u32::MAX;
            self.obj_steps(LINE, u32::MAX, mem);
        }
        self.front ^= 1;
        if self.line == H as u32 - 1 {
            return;
        }
        self.obj_line[self.front ^ 1].fill(0);
        self.objs = Objs {
            y: if self.line == 227 { 0 } else { self.line as i32 + 1 },
            mosaic_y: i32::from(self.kept.obj_mos),
            limit: if mem.io[0] & 0x20 != 0 { OBJ_CYCLES_FREE_HBLANK } else { LINE },
            ..Objs::default()
        };
    }

    fn objects(&mut self, to: u32, mem: &Mem, _out: &Out) {
        let from = self.objs.done;
        if to <= from {
            return;
        }
        self.objs.done = to;
        self.obj_steps(from, to, mem);
        // The end of the line the objects are being drawn on.
        const STEP_AT: u32 = LINE - SAMPLE_AT;
        if from <= STEP_AT && to > STEP_AT {
            let size = (mem.io[0x4D] >> 4) + 1;
            let k = &mut self.kept;
            k.obj_mos += 1;
            k.obj_mos = if self.objs.y >= H as i32 - 1 || k.obj_mos == size { 0 } else { k.obj_mos & 15 };
        }
    }

    /// The object unit's cycles from `from` up to `to`: it does something on every other one.
    fn obj_steps(&mut self, from: u32, to: u32, mem: &Mem) {
        let cnt = r16(mem.io, 0);
        if cnt & 0x1000 == 0 {
            return; // it stands still
        }
        let to = to.min(self.objs.limit);
        let dots_to = if self.objs.limit == OBJ_CYCLES_FREE_HBLANK { OBJ_DOTS_FREE_HBLANK } else { u32::MAX };
        // The machine's cycle this run's first one was at, one on: when the processor meets it.
        let start = if self.objs_begun { self.base + 41 } else { self.base + 41 - u64::from(LINE) };
        let one_d = cnt & 0x40 != 0;
        let floor = if cnt & 7 >= 3 { 0x14000 } else { 0x10000 };
        let line = &mut self.obj_line[self.front ^ 1];
        let u = &mut self.objs;
        let (mut vram_at, mut oam_at) = (u32::MAX, u32::MAX);
        let mut s = from.next_multiple_of(2);
        while s < to {
            if !u.drawing && u.look == Look::Done {
                break;
            }
            // The drawing half.
            if u.drawing && s < dots_to && !(u.cur.affine && u.handed) {
                if u.draw_step(mem.vram, line, one_d, floor) {
                    vram_at = s;
                }
                u.drawing = u.cur.left > 0;
            }
            // The half that reads ahead.
            if u.wait > 0 && !u.handed {
                u.wait -= 1;
            } else {
                u.handed = false;
                if u.look != Look::Done && u.look_step(mem.oam) {
                    oam_at = s;
                }
            }
            s += 2;
        }
        if from < LINE {
            if vram_at != u32::MAX {
                self.obj_busy = start + u64::from(vram_at);
            }
            if oam_at != u32::MAX {
                self.oam_busy = start + u64::from(oam_at);
            }
        }
    }

    // ------------------------------------------------------------ the mixer

    fn mix(&mut self, from: u32, to: u32, mem: &Mem, out: &mut Out) {
        let to = to.min(MIX_END);
        // The next cycle it does anything on: a dot's first or its third.
        let mut m = from.max(MIX_AT);
        m += (MIX_AT.wrapping_sub(m)) & 1;
        if m >= to {
            return;
        }
        let io = mem.io;
        let cnt = r16(io, 0);
        let shows = cnt & self.then & (u16::from(out.layers & 0x1F) << 8);
        let blank = (cnt | self.then) & 0x80 != 0;
        let bgs: &[usize] = match cnt & 7 {
            0 => &[0, 1, 2, 3],
            1 => &[0, 1, 2],
            2 => &[2, 3],
            3..=5 => &[2],
            _ => &[],
        };
        // The backgrounds that show, front to back: (which, priority, mosaic).
        let mut order = [(0usize, 0u16, false); 4];
        let mut n = 0;
        for prio in 0..4 {
            for &bg in bgs {
                let c = r16(io, 8 + bg * 2);
                if c & 3 == prio && shows & (0x100 << bg) != 0 {
                    order[n] = (bg, prio, c & 0x40 != 0);
                    n += 1;
                }
            }
        }
        let order = &order[..n];
        let objs = shows & 0x1000 != 0;
        let wins = cnt & !(u16::from((!out.layers >> 5) & 7) << 13);
        let (win0, win1, winobj) = (wins & 0x2000 != 0, wins & 0x4000 != 0, wins & 0x8000 != 0 && objs);
        let windowed = win0 || win1 || winobj;
        let (winin, winout) = ([io[0x48] & 0x3F, io[0x49] & 0x3F], [io[0x4A] & 0x3F, io[0x4B] & 0x3F]);
        let bld = r16(io, 0x50);
        let (first, second, effect) = (bld as u8 & 0x3F, (bld >> 8) as u8 & 0x3F, (bld >> 6) & 3);
        let eva = i32::from(io[0x52] & 0x1F).min(16);
        let evb = i32::from(io[0x53] & 0x1F).min(16);
        let evy = i32::from(io[0x54] & 0x1F).min(16);
        let swap = io[2] & 1 != 0;
        let (bg_mos, obj_mos) = ((io[0x4C] & 15) + 1, (io[0x4D] & 15) + 1);
        let row = self.line as usize * W;
        let row = &mut out.frame[row..row + W];
        let obj_line = &self.obj_line[self.front];
        let mut read_at = u32::MAX;
        let mask_at = |win: &[u8; 256], x: usize| -> u8 {
            let w = win[x];
            if win0 && w & 1 != 0 {
                winin[0]
            } else if win1 && w & 2 != 0 {
                winin[1]
            } else if winobj && obj_line[x] & OBJ_WINDOW != 0 {
                winout[1]
            } else {
                winout[0]
            }
        };
        while m < to {
            let x = ((m - MIX_AT) >> 2) as usize & 255;
            let mask = if windowed { mask_at(&self.win, x) } else { 0x3F };
            if (m - MIX_AT) & 2 == 0 {
                self.blank = blank;
                if blank {
                    self.top = (0x7FFF, 5);
                } else {
                    // The two layers in front, the backdrop behind them.
                    let mut top = (0, 5u8, 3);
                    let mut under = (0, 5u8, 3);
                    let mut found = 0;
                    for &(bg, prio, mosaic) in order {
                        if mask & (1 << bg) == 0 {
                            continue;
                        }
                        let mx = if mosaic { x - usize::from(self.mos_x[0]) } else { x };
                        let c = self.bg[bg][mx & 255];
                        if c != 0 {
                            if found == 0 {
                                top = (c, bg as u8, prio);
                                found = 1;
                            } else {
                                under = (c, bg as u8, prio);
                                break;
                            }
                        }
                    }
                    self.semi = false;
                    let o = if objs { obj_line[x] } else { 0 };
                    // The mosaic holds a dot until the next block, but only from one mosaic object
                    // to another, and never behind one in front.
                    let prio = |o: u16| (o >> OBJ_PRIO) & 3;
                    if o & self.held_obj & OBJ_MOSAIC == 0 || prio(o) < prio(self.held_obj) || self.mos_x[1] == 0 {
                        self.held_obj = o;
                    }
                    let o = self.held_obj;
                    if objs && mask & 0x10 != 0 && o & 0xFF != 0 {
                        let c = u32::from(o & 0xFF) | 0x100;
                        if prio(o) <= top.2 {
                            under = top;
                            top = (c, 4, 0);
                            self.semi = o & OBJ_SEMI != 0;
                        } else if prio(o) <= under.2 {
                            under = (c, 4, 0);
                        }
                    }
                    if top.0 & DIRECT == 0 {
                        top.0 = u32::from(r16(mem.pal, top.0 as usize * 2));
                        read_at = m;
                    }
                    self.top = (top.0, top.1);
                    self.under = (under.0, under.1);
                }
            } else {
                let mut c = self.top.0 as u16;
                if !self.blank {
                    let behind = second & (1 << self.under.1) != 0;
                    let front = first & (1 << self.top.1) != 0;
                    let effects = mask & 0x20 != 0;
                    if behind && (self.semi || effects && effect == 1 && front) {
                        let mut b = self.under.0;
                        if b & DIRECT == 0 {
                            b = u32::from(r16(mem.pal, b as usize * 2));
                            read_at = m;
                        }
                        c = blend(c, b as u16, eva, evb);
                    } else if effects && front && effect >= 2 {
                        c = fade(c, evy, effect == 2);
                    }
                }
                if x & 1 == 0 {
                    self.left_dot = c;
                } else {
                    let (mut l, mut r) = (self.left_dot, c);
                    if swap {
                        // Two dots at a time change greens.
                        const GREEN: u16 = 31 << 5;
                        (l, r) = (l & !GREEN | r & GREEN, r & !GREEN | l & GREEN);
                    }
                    if out.draw {
                        row[x - 1] = to_xrgb(l);
                        row[x] = to_xrgb(r);
                    }
                }
                for (at, size) in self.mos_x.iter_mut().zip([bg_mos, obj_mos]) {
                    *at += 1;
                    if *at == size {
                        *at = 0;
                    }
                }
            }
            m += 2;
        }
        if read_at != u32::MAX {
            self.pal_busy = self.base + u64::from(read_at) + 1;
        }
    }
}

impl Objs {
    /// Reads the next piece of an object's attributes. Always a use of the object memory, except
    /// when it finds it has been through them all.
    fn look_step(&mut self, oam: &[u8]) -> bool {
        match self.look {
            Look::Done => return false,
            Look::First => {
                if self.index == 128 {
                    self.look = Look::Done;
                    return false;
                }
                if self.wants(r16(oam, self.index * 8), r16(oam, self.index * 8 + 2)) {
                    self.look = Look::Second;
                } else {
                    self.index += 1;
                }
            }
            Look::Second => {
                let a2 = r16(oam, self.index * 8 + 4);
                self.next.tile = u32::from(a2 & 0x3FF);
                self.next.prio = (a2 >> 10) & 3;
                self.next.bank = a2 >> 12 << 4;
                if self.next.affine { self.look = Look::Matrix(0) } else { self.hand_over() }
            }
            Look::Matrix(n) => {
                let v = i32::from(r16(oam, self.matrix + usize::from(n) * 8) as i16);
                let o = &mut self.next;
                match n {
                    0 => o.pa = v,
                    1 => o.pb = v,
                    2 => o.pc = v,
                    _ => {
                        o.pd = v;
                        o.tx = o.pa * self.x0 + o.pb * self.y0 + (o.w << 7);
                        o.ty = o.pc * self.x0 + o.pd * self.y0 + (o.h << 7);
                        self.hand_over();
                        return true;
                    }
                }
                self.look = Look::Matrix(n + 1);
            }
        }
        true
    }

    fn hand_over(&mut self) {
        self.cur = self.next;
        self.drawing = true;
        self.index += 1;
        self.look = Look::First;
        self.wait = self.next_wait;
        self.handed = true;
    }

    /// Whether the object with these attributes is on this line, and what drawing it takes.
    fn wants(&mut self, a0: u16, a1: u16) -> bool {
        let affine = a0 & 0x100 != 0;
        let mode = (a0 >> 10) & 3;
        if a0 & 0x300 == 0x200 || mode == 3 {
            return false;
        }
        let (w, h) = OBJ_SIZE[usize::from(a0 >> 14)][usize::from(a1 >> 14)];
        let big = affine && a0 & 0x200 != 0;
        let (bw, bh) = if big { (w * 2, h * 2) } else { (w, h) };
        let mut row = (self.y - i32::from(a0 & 0xFF)) & 0xFF;
        if row >= bh {
            return false;
        }
        let mosaic = a0 & 0x1000 != 0 && mode != 2;
        if mosaic {
            row = (row - self.mosaic_y).max(0);
        }
        let mut x = i32::from(a1 & 0x1FF);
        if x >= W as i32 {
            x -= 512;
        }
        let o = &mut self.next;
        *o = Obj { w, h, mode, mosaic, affine, at: x, left: bw, bpp8: a0 & 0x2000 != 0, ..Obj::default() };
        if affine {
            self.x0 = -bw / 2;
            self.y0 = row - bh / 2;
            self.next_wait = bw - 1;
            self.matrix = usize::from((a1 >> 9) & 31) * 32 + 6;
        } else {
            o.flip = a1 & 0x1000 != 0;
            o.ty = if a1 & 0x2000 != 0 { h - 1 - row } else { row };
            self.next_wait = bw / 2 - 2;
        }
        if x < 0 {
            // What is off the left edge takes no time (two dots at a time unless rotated).
            let cut = if affine { -x } else { -x & !1 };
            o.at += cut;
            o.left -= cut;
            if affine {
                self.next_wait -= cut;
                self.x0 += cut;
            } else {
                self.next_wait -= cut / 2;
                o.tx = cut;
            }
        }
        o.left > 0
    }

    /// Draws the object's next dot, or two when it is not rotated. Says whether it read a tile.
    #[inline]
    fn draw_step(&mut self, vram: &[u8], line: &mut [u16; 256], one_d: bool, floor: u32) -> bool {
        let o = &mut self.cur;
        let (tx, ty) = if o.affine { (o.tx >> 8, o.ty >> 8) } else { (o.tx ^ if o.flip { o.w - 1 } else { 0 }, o.ty) };
        let mut read = false;
        let inside = !o.affine || (tx & !(o.w - 1)) == 0 && (ty & !(o.h - 1)) == 0;
        if inside {
            let (tx, ty) = (tx as u32, ty as u32);
            let (bx, by) = (tx >> 3, ty >> 3);
            let across = o.w as u32 >> 3;
            let wide = u32::from(o.bpp8);
            let tile = if one_d {
                o.tile + ((by * across + bx) << wide)
            } else {
                // The tiles are a sheet 32 across, and an object goes round its edges.
                (o.tile + (by << 5)) & 0x3E0 | ((o.tile & !wide) + (bx << wide)) & 0x1F
            } & 0x3FF;
            let a = if o.bpp8 { (ty & 7) * 8 + (tx & 7) } else { (ty & 7) * 4 + (tx & 7) / 2 };
            let a = 0x10000 + ((tile * 32 + a) & 0x7FFF);
            read = a >= floor;
            let bank = if o.bpp8 { 0 } else { o.bank };
            if o.affine {
                let b = if read { u16::from(vram[a as usize]) } else { 0 };
                let c = if o.bpp8 { b } else { b >> ((tx & 1) * 4) & 15 };
                o.put(line, o.at, if c != 0 { c | bank } else { 0 });
            } else {
                let mut two = match (read, o.bpp8) {
                    (false, _) => [0, 0],
                    (true, true) => {
                        let v = r16(vram, a as usize & !1);
                        [v & 0xFF, v >> 8]
                    }
                    (true, false) => {
                        let b = u16::from(vram[a as usize]);
                        [b & 15, b >> 4]
                    }
                };
                if o.flip {
                    two.swap(0, 1);
                }
                for (i, c) in two.into_iter().enumerate() {
                    o.put(line, o.at + i as i32, if c != 0 { c | bank } else { 0 });
                }
            }
        }
        if o.affine {
            o.at += 1;
            o.left -= 1;
            o.tx += o.pa;
            o.ty += o.pc;
        } else {
            o.at += 2;
            o.left -= 2;
            o.tx += 2;
        }
        read
    }
}

impl Obj {
    /// Measured: a see-through dot still leaves its priority and mosaic behind where there is no
    /// colour yet, unless it belongs to a window object's own shape.
    #[inline(always)]
    fn put(&self, line: &mut [u16; 256], x: i32, c: u16) {
        if !(0..W as i32).contains(&x) {
            return;
        }
        let p = &mut line[x as usize];
        if self.mode == 2 && c != 0 {
            *p |= OBJ_WINDOW;
        } else if *p & 0xFF == 0 || self.prio < (*p >> OBJ_PRIO) & 3 {
            let (colour, semi) = if c != 0 { (c, u16::from(self.mode == 1) * OBJ_SEMI) } else { (*p & 0xFF, *p & OBJ_SEMI) };
            *p = *p & OBJ_WINDOW | colour | semi | self.prio << OBJ_PRIO | u16::from(self.mosaic) * OBJ_MOSAIC;
        }
    }
}

/// A colour's red, green and blue. Green has a sixth bit, the colour's top one, which nothing
/// shows on its own but every blend works with.
#[inline(always)]
fn parts(c: u16) -> [i32; 3] {
    [i32::from(c & 31), i32::from(c >> 4 & 62 | c >> 15), i32::from(c >> 10 & 31)]
}

#[inline(always)]
fn colour(p: [i32; 3]) -> u16 {
    (p[0] | p[1] >> 1 << 5 | p[2] << 10) as u16
}

/// Two colours by weight, rounded to the nearest step.
fn blend(a: u16, b: u16, eva: i32, evb: i32) -> u16 {
    let (a, b) = (parts(a), parts(b));
    let mix = |i: usize, max: i32| ((a[i] * eva + b[i] * evb + 8) >> 4).min(max);
    colour([mix(0, 31), mix(1, 63), mix(2, 31)])
}

/// Towards white, or black.
fn fade(c: u16, evy: i32, up: bool) -> u16 {
    let p = parts(c);
    let f = |i: usize, max: i32| if up { p[i] + (((max - p[i]) * evy + 8) >> 4) } else { p[i] - ((p[i] * evy + 7) >> 4) };
    colour([f(0, 31), f(1, 63), f(2, 31)])
}

#[cfg(test)]
mod tests {
    use crate::gba::Gba;

    fn heavy() -> Gba {
        let mut g = Gba::new(include_bytes!("../../tests/data/heavy.gba").to_vec());
        g.bus.set_exact(true);
        (0..20).for_each(|_| g.run_frame());
        g
    }

    /// A state made in the middle of a game goes on drawing the very same pictures.
    #[test]
    fn a_loaded_state_draws_what_the_first_run_drew() {
        let mut g = heavy();
        let state = g.save_state();
        let mut other = Gba::new(include_bytes!("../../tests/data/heavy.gba").to_vec());
        other.bus.set_exact(true);
        other.load_state(&state).unwrap();
        for _ in 0..3 {
            g.run_frame();
            other.run_frame();
            assert!(g.bus.ppu.frame == other.bus.ppu.frame);
        }
        assert!(g.save_state() == other.save_state());
    }

    /// A background switched on again after the line's first map read, with what was latched two
    /// lines before still on: its last tile comes out once more, from the dot of the write.
    #[test]
    fn a_background_switched_on_late_shows_the_tile_it_had() {
        use super::*;
        let (mut io, mut vram) = (vec![0u8; 0x400], vec![0u8; 0x1_8000]);
        let (mut pal, oam) = (vec![0u8; 0x400], vec![0u8; 0x400]);
        for i in 0..16usize {
            pal[i * 2] = i as u8;
        }
        (io[1], io[8], io[9]) = (1, 8, 1); // BG0, tiles at $8000, map at $800
        for i in 0..1024 {
            vram[0x800 + i * 2] = 1;
        }
        for (y, row) in [0x7654_3217u32, 0x1111_1111, 0xFEDC_BA98].iter().enumerate() {
            vram[0x8020 + y * 4..0x8024 + y * 4].copy_from_slice(&row.to_le_bytes());
        }
        let mut frame = vec![0u32; W * H];
        let mut d = Dots::default();
        d.restart(&io, None);
        let mut now = 0;
        for line in 0..3 {
            d.begin_line(line, now, &io);
            for (at, on) in match line {
                0 => [(1100, 0), (LINE, 0)],
                1 => [(LINE, 0), (LINE, 0)],
                _ => [(50, 1), (LINE, 1)],
            } {
                let mem = Mem { io: &io, vram: &vram, pal: &pal, oam: &oam };
                let mut out = Out { frame: &mut frame, layers: 0xFF, obj_limit: true, draw: true };
                d.run_to(at, &mem, &mut out);
                io[1] = on;
            }
            now += u64::from(LINE);
        }
        let shown: Vec<u32> = frame[2 * W..2 * W + 16].to_vec();
        let want = [0, 0, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15].map(to_xrgb);
        assert_eq!(shown, want);
    }
}
