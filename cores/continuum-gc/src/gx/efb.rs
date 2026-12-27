//! The pixel engine: depth test, blending and logic operations into the embedded framebuffer
//! (EFB), and EFB copies out to main memory, both to the external framebuffer (XFB, the
//! picture VI shows, in YUV) and to textures (every texture format the hardware can write).

use super::{Gx, Ram};
use std::sync::Arc;

pub const EFB_WIDTH: usize = 640;
pub const EFB_HEIGHT: usize = 528;
/// Lines a picture with anti-aliasing has (the console's memory holds no more: each of its
/// pixels is three samples).
pub const AA_HEIGHT: usize = 264;
/// Rows kept for the EFB: three planes of samples (`AA_HEIGHT` rows each) when a program draws
/// with anti-aliasing; everything else uses the first `EFB_HEIGHT`.
pub const EFB_ROWS: usize = 3 * AA_HEIGHT;
/// The most the picture can be drawn sharper than the console did, in each direction.
pub const MAX_SCALE: usize = 4;

/// The EFB's colour or depth words: the drawer's own memory, or (with the GPU drawer) memory the
/// graphics chip draws into and the processor reads directly (gpu/mod.rs), the same words in the
/// same order. Everything else (copies, clears, peeks, save states) sees a plain slice either way,
/// and only after `Gx::sync` has waited for the drawing.
pub struct EfbMem {
    ptr: *mut u32,
    len: usize,
    /// How many pixels, each way, stand for one of the console's (1: exactly the console's).
    scale: usize,
    /// The memory itself: a Vec, or the GPU buffer it lives in (kept alive while it is used).
    _own: Vec<u32>,
    _gpu: Option<Arc<dyn std::any::Any + Send + Sync>>,
}

// SAFETY: `ptr` points into `own` or into the GPU buffer `_gpu` keeps alive; access follows the
// usual borrow rules through Deref/DerefMut.
unsafe impl Send for EfbMem {}
unsafe impl Sync for EfbMem {}

impl EfbMem {
    pub fn owned(mut v: Vec<u32>, scale: usize) -> EfbMem {
        debug_assert_eq!(v.len(), Self::words(scale));
        EfbMem { ptr: v.as_mut_ptr(), len: v.len(), scale, _own: v, _gpu: None }
    }

    pub fn filled(v: u32, scale: usize) -> EfbMem {
        Self::owned(vec![v; Self::words(scale)], scale)
    }

    /// Words the colours (or the depths) take at a scale.
    pub fn words(scale: usize) -> usize {
        EFB_WIDTH * scale * EFB_ROWS * scale
    }

    pub fn scale(&self) -> usize {
        self.scale
    }

    /// Pixels in a row.
    pub fn width(&self) -> usize {
        EFB_WIDTH * self.scale
    }

    /// The same picture at another scale: pixels repeated, or one picked (the middle one) out of
    /// each square.
    pub fn at_scale(&self, scale: usize) -> Vec<u32> {
        if scale == self.scale {
            return self.to_vec();
        }
        let (from, w) = (self.scale, self.width());
        let mut out = Vec::with_capacity(Self::words(scale));
        for y in 0..EFB_ROWS * scale {
            let row = &self[((2 * y + 1) * from / (2 * scale)) * w..][..w];
            out.extend((0..EFB_WIDTH * scale).map(|x| row[(2 * x + 1) * from / (2 * scale)]));
        }
        out
    }

    /// Words in GPU memory.
    ///
    /// # Safety
    /// `ptr` must be valid for `words(scale)` words for as long as `keep` lives, and nothing else may use
    /// them while this does (the GPU only while `Gx::sync` is not holding it back).
    pub unsafe fn mapped(ptr: *mut u32, scale: usize, keep: Arc<dyn std::any::Any + Send + Sync>) -> EfbMem {
        EfbMem { ptr, len: Self::words(scale), scale, _own: Vec::new(), _gpu: Some(keep) }
    }

    pub fn is_mapped(&self) -> bool {
        self._gpu.is_some()
    }
}

impl std::ops::Deref for EfbMem {
    type Target = [u32];
    fn deref(&self) -> &[u32] {
        // SAFETY: see the type's notes.
        unsafe { std::slice::from_raw_parts(self.ptr, self.len) }
    }
}

impl std::ops::DerefMut for EfbMem {
    fn deref_mut(&mut self) -> &mut [u32] {
        // SAFETY: see the type's notes.
        unsafe { std::slice::from_raw_parts_mut(self.ptr, self.len) }
    }
}

/// A copy is for a save state, so it is at the console's own size.
impl Clone for EfbMem {
    fn clone(&self) -> Self {
        EfbMem::owned(self.at_scale(1), 1)
    }
}

// The same bytes as the Vec<u32> it used to be, at the console's own size, so save states work
// whatever the size they were made or are loaded at, and older ones still load. The rows past the
// console's picture (anti-aliasing's third plane) are there only when something is in them.
impl serde::Serialize for EfbMem {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut v = self.at_scale(1);
        let end = EFB_WIDTH * EFB_HEIGHT;
        if v[end..].iter().all(|w| *w == 0) {
            v.truncate(end);
        }
        v.serialize(s)
    }
}

impl<'de> serde::Deserialize<'de> for EfbMem {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<EfbMem, D::Error> {
        let mut v = Vec::<u32>::deserialize(d)?;
        v.resize(EfbMem::words(1), 0);
        Ok(EfbMem::owned(v, 1))
    }
}

/// The pixel engine's settings, unpacked from BP registers once per primitive.
#[derive(Clone, Copy, Default, Debug)]
pub struct PeState {
    pub z_enable: bool,
    pub z_func: u32,
    pub z_update: bool,
    pub z_early: bool,
    pub blend: bool,
    pub logic: bool,
    pub subtract: bool,
    pub src_factor: u32,
    pub dst_factor: u32,
    pub logic_op: u32,
    pub color_update: bool,
    pub alpha_update: bool,
    pub dst_alpha: Option<u8>,
    /// The EFB's pixel format: 0 RGB8 with 24-bit depth, 1 RGBA6 with 24-bit depth, 2 RGB565 with
    /// 16-bit depth, 3 24-bit depth (for copies).
    pub format: u32,
    /// How 16-bit depth is squeezed (`squeeze_z`); None for 24-bit depth.
    pub z16: Option<u8>,
    /// Colours rounded to the EFB's format with the console's 2x2 dot pattern.
    pub dither: bool,
    /// The player asked for full colours: they are not rounded to the EFB's format at all.
    pub full_color: bool,
}

/// How a program stores depth in 16 bits: (the most leading ones counted, bits kept after them).
/// Near, middle and far spend 2, 3 and 4 bits on the count, so precision moves toward the far end.
fn z16_shape(kind: u8) -> (u32, u32) {
    match kind & 3 {
        1 => (3, 14),
        2 => (7, 13),
        3 => (12, 12),
        _ => (0, 16),
    }
}

/// 24-bit depth as the 16 bits the console stores.
pub fn squeeze_z(z: u32, kind: u8) -> u32 {
    let (most, keep) = z16_shape(kind);
    let ones = (!(z << 8)).leading_zeros().min(most);
    // The zero that ends the run is implied (when the run is not as long as it can be).
    let used = if ones < most { ones + 1 } else { ones };
    let used = if most == 0 { 0 } else { used };
    let rest = (z << (8 + used)) >> 8 & 0xFF_FFFF;
    (ones << keep) | (rest >> (24 - keep))
}

/// The 24-bit depth 16 stored bits stand for (the bits that were dropped as zeros).
pub fn unsqueeze_z(v: u32, kind: u8) -> u32 {
    let (most, keep) = z16_shape(kind);
    let ones = (v >> keep).min(most);
    let used = if most == 0 {
        0
    } else if ones < most {
        ones + 1
    } else {
        ones
    };
    let run = ((1u32 << ones) - 1) << (24 - ones);
    run | (((v & ((1 << keep) - 1)) << (24 - keep)) >> used)
}

/// A depth as the EFB keeps it.
#[inline]
pub fn round_z(z: u32, z16: Option<u8>) -> u32 {
    match z16 {
        None => z,
        Some(kind) => unsqueeze_z(squeeze_z(z, kind), kind),
    }
}

#[inline]
pub fn z_pass(func: u32, z: u32, old: u32) -> bool {
    match func {
        0 => false,
        1 => z < old,
        2 => z == old,
        3 => z <= old,
        4 => z > old,
        5 => z != old,
        6 => z >= old,
        _ => true,
    }
}

#[inline]
fn unpack(c: u32) -> [i32; 4] {
    [(c >> 24) as i32, ((c >> 16) & 0xFF) as i32, ((c >> 8) & 0xFF) as i32, (c & 0xFF) as i32]
}

#[inline]
fn pack(c: [i32; 4]) -> u32 {
    ((c[0] as u32 & 0xFF) << 24) | ((c[1] as u32 & 0xFF) << 16) | ((c[2] as u32 & 0xFF) << 8) | (c[3] as u32 & 0xFF)
}

/// Rounds a colour to what the EFB's pixel format can hold.
#[inline]
fn quantize(c: [i32; 4], format: u32) -> [i32; 4] {
    match format {
        1 => {
            let q = |v: i32| {
                let s = v >> 2;
                (s << 2) | (s >> 4)
            };
            [q(c[0]), q(c[1]), q(c[2]), q(c[3])]
        }
        2 => {
            let q5 = |v: i32| {
                let s = v >> 3;
                (s << 3) | (s >> 2)
            };
            let q6 = |v: i32| {
                let s = v >> 2;
                (s << 2) | (s >> 4)
            };
            [q5(c[0]), q6(c[1]), q5(c[2]), 255]
        }
        _ => [c[0], c[1], c[2], 255],
    }
}

#[inline]
fn mul(v: i32, f: i32) -> i32 {
    (v * (f + (f >> 7))) >> 8
}

/// The console's dot pattern: what is added to a colour before its lowest two bits are dropped, by
/// the pixel's place in a 2x2 square. (Five-bit colours get twice as much.)
const DOTS: [[i32; 2]; 2] = [[0, 2], [3, 1]];

/// `quantize`, with the dot pattern: the colours in between two stored ones become a mix of both.
#[inline]
fn quantize_dots(c: [i32; 4], format: u32, x: u32, y: u32) -> [i32; 4] {
    let d = DOTS[(y & 1) as usize][(x & 1) as usize];
    let six = |v: i32| v - (v >> 6) + d;
    let five = |v: i32| v - (v >> 5) + 2 * d;
    match format {
        1 => quantize([six(c[0]), six(c[1]), six(c[2]), c[3]], 1),
        2 => quantize([five(c[0]), six(c[1]), five(c[2]), c[3]], 2),
        _ => quantize(c, format),
    }
}

/// Blends one shaded pixel `src` with the EFB pixel `dst_px` (as stored) at (x, y): the new stored
/// value.
#[inline]
pub(super) fn blend(pe: &PeState, dst_px: u32, src: [i32; 4], x: u32, y: u32) -> u32 {
        let dst = unpack(dst_px);
        let has_alpha = pe.format == 1;
        let dst_a = if has_alpha { dst[3] } else { 255 };
        let mut out = src;
        if pe.blend {
            if pe.subtract {
                for c in 0..4 {
                    out[c] = (dst[c] - src[c]).clamp(0, 255);
                }
            } else {
                let sf = |c: usize| -> i32 {
                    match pe.src_factor {
                        0 => 0,
                        1 => 255,
                        2 => dst[c],
                        3 => 255 - dst[c],
                        4 => src[3],
                        5 => 255 - src[3],
                        6 => dst_a,
                        _ => 255 - dst_a,
                    }
                };
                let df = |c: usize| -> i32 {
                    match pe.dst_factor {
                        0 => 0,
                        1 => 255,
                        2 => src[c],
                        3 => 255 - src[c],
                        4 => src[3],
                        5 => 255 - src[3],
                        6 => dst_a,
                        _ => 255 - dst_a,
                    }
                };
                for c in 0..4 {
                    let d = if c == 3 { dst_a } else { dst[c] };
                    out[c] = (mul(src[c], sf(c)) + mul(d, df(c))).clamp(0, 255);
                }
            }
        } else if pe.logic {
            for c in 0..4 {
                let (s, d) = (src[c] as u8, dst[c] as u8);
                out[c] = match pe.logic_op {
                    0 => 0,
                    1 => s & d,
                    2 => s & !d,
                    3 => s,
                    4 => !s & d,
                    5 => d,
                    6 => s ^ d,
                    7 => s | d,
                    8 => !(s | d),
                    9 => !(s ^ d),
                    10 => !d,
                    11 => s | !d,
                    12 => !s,
                    13 => !s | d,
                    14 => !(s & d),
                    _ => 255,
                } as i32;
            }
        }
        if let Some(a) = pe.dst_alpha {
            out[3] = a as i32;
        }
        let mut q = if pe.dither { quantize_dots(out, pe.format, x, y) } else { quantize(out, pe.format) };
        if pe.full_color {
            q = [out[0], out[1], out[2], q[3]];
        }
        let mut result = dst;
        if pe.color_update {
            result[0] = q[0];
            result[1] = q[1];
            result[2] = q[2];
        }
        if pe.alpha_update || pe.dst_alpha.is_some() {
            result[3] = if has_alpha { q[3] } else { 255 };
        }
        pack(result)
}

/// The copy filter's taps: (line above, this one or below; sample plane; weight out of 64).
struct Filter {
    taps: Vec<(i32, usize, i32)>,
}

/// What the rows of one EFB copy share.
struct Copying {
    filter: Filter,
    top: usize,
    bottom: usize,
    /// Whether the filter stops at the copy's own first and last line.
    clamp: (bool, bool),
    planes: usize,
}

impl Gx {
    pub(super) fn pe_state(&self) -> PeState {
        let z = self.bp[0x40];
        let c0 = self.bp[0x41];
        let c1 = self.bp[0x42];
        let ctl = self.bp[0x43];
        PeState {
            z_enable: z & 1 != 0,
            z_func: (z >> 1) & 7,
            z_update: z & 0x10 != 0,
            z_early: ctl & 0x40 != 0,
            blend: c0 & 1 != 0,
            logic: c0 & 2 != 0,
            subtract: c0 & 0x800 != 0,
            src_factor: (c0 >> 8) & 7,
            dst_factor: (c0 >> 5) & 7,
            logic_op: (c0 >> 12) & 15,
            color_update: c0 & 8 != 0,
            alpha_update: c0 & 0x10 != 0,
            dst_alpha: if c1 & 0x100 != 0 { Some((c1 & 0xFF) as u8) } else { None },
            format: ctl & 7,
            z16: if ctl & 7 == 2 { Some(((ctl >> 3) & 3) as u8) } else { None },
            dither: c0 & 4 != 0 && matches!(ctl & 7, 1 | 2) && !self.look.full_color,
            full_color: self.look.full_color,
        }
    }

    /// Whether the program draws with anti-aliasing now (three samples a pixel): the RGB565 format
    /// with multisampling on, and the player has not switched it off.
    pub(super) fn antialiased(&self) -> bool {
        self.bp[0x43] & 7 == 2 && self.bp[0] & 0x200 != 0 && self.look.antialias
    }

    /// Rows an EFB sample plane is away from the next, in stored rows.
    pub(super) fn plane_rows(&self) -> usize {
        AA_HEIGHT * self.efb_color.scale()
    }

    // ------------------------------------------------------------------ EFB copies

    pub(super) fn efb_copy(&mut self, ram: &mut Ram, ctl: u32) {
        // Everything drawn so far must be in the EFB first.
        self.sync();
        let t = std::time::Instant::now();
        let x0 = (self.bp[0x49] & 0x3FF) as usize;
        let y0 = ((self.bp[0x49] >> 10) & 0x3FF) as usize;
        let w = ((self.bp[0x4A] & 0x3FF) + 1) as usize;
        let h = (((self.bp[0x4A] >> 10) & 0x3FF) + 1) as usize;
        let dest = (self.bp[0x4B] & 0x00FF_FFFF) << 5;
        let stride = (self.bp[0x4D] & 0x3FF) << 5;
        if ctl & (1 << 14) != 0 {
            self.stats.xfb_copies += 1;
            self.copy_to_xfb(ram, ctl, x0, y0, w, h, dest, stride);
        } else {
            self.stats.efb_copies += 1;
            self.copy_to_texture(ram, ctl, x0, y0, w, h, dest, stride);
        }
        if ctl & (1 << 11) != 0 {
            self.efb_clear(x0, y0, w, h);
        }
        self.stats.copy_time += t.elapsed();
    }

    fn efb_clear(&mut self, x0: usize, y0: usize, w: usize, h: usize) {
        let pe = self.pe_state();
        let ar = self.bp[0x4F];
        let gb = self.bp[0x50];
        let color = [(ar & 0xFF) as i32, ((gb >> 8) & 0xFF) as i32, (gb & 0xFF) as i32, ((ar >> 8) & 0xFF) as i32];
        let mut q = quantize(color, pe.format);
        if pe.full_color {
            q = [color[0], color[1], color[2], q[3]];
        }
        let z = round_z(self.bp[0x51] & 0xFF_FFFF, pe.z16);
        // What is kept of the old pixel, and what the new one brings.
        let new = pack(q);
        let keep = if pe.color_update { 0 } else { 0xFFFF_FF00 } | if pe.alpha_update { 0 } else { 0xFF };
        let (scale, width) = (self.efb_color.scale(), self.efb_color.width());
        let (planes, rows) = if self.antialiased() { (3, AA_HEIGHT) } else { (1, EFB_HEIGHT) };
        let (left, right) = (x0.min(EFB_WIDTH) * scale, (x0 + w).min(EFB_WIDTH) * scale);
        for plane in 0..planes {
            let first = plane * self.plane_rows();
            for y in y0.min(rows) * scale..(y0 + h).min(rows) * scale {
                let at = (first + y) * width + left..(first + y) * width + right;
                if keep == 0 {
                    self.efb_color[at.clone()].fill(new);
                } else if keep != 0xFFFF_FFFF {
                    for c in &mut self.efb_color[at.clone()] {
                        *c = (*c & keep) | (new & !keep);
                    }
                }
                if pe.z_update {
                    self.efb_depth[at].fill(z);
                }
            }
        }
    }

    /// The copy filter: which rows (lines up or down, and which sample plane) make one copied
    /// line, and how much of each, out of 64. The console's seven weights are spread over the
    /// line's own three samples and the nearest two of the lines above and below; without
    /// anti-aliasing a line has one sample, which gets all of its line's weights.
    fn copy_filter(&self) -> Filter {
        let a = self.bp[0x53];
        let b = self.bp[0x54];
        let c = |v: u32, k: u32| ((v >> (6 * k)) & 0x3F) as i32;
        let w = [c(a, 0), c(a, 1), c(a, 2), c(a, 3), c(b, 0), c(b, 1), c(b, 2)];
        let blur = self.look.deflicker;
        let taps = match (self.antialiased(), blur) {
            (true, true) => vec![(-1, 1, w[0]), (-1, 2, w[1]), (0, 0, w[2]), (0, 1, w[3]), (0, 2, w[4]), (1, 0, w[5]), (1, 1, w[6])],
            (true, false) => vec![(0, 0, w[0] + w[1] + w[2]), (0, 1, w[3]), (0, 2, w[4] + w[5] + w[6])],
            (false, true) => vec![(-1, 0, w[0] + w[1]), (0, 0, w[2] + w[3] + w[4]), (1, 0, w[5] + w[6])],
            (false, false) => vec![(0, 0, w.iter().sum())],
        };
        Filter { taps: taps.into_iter().filter(|t| t.2 != 0).collect() }
    }

    /// Stored row `sub` (of the `scale` that stand for it) of EFB line `y`, through the copy
    /// filter: `n` stored pixels from `x` (past the right edge, the last one again).
    fn filtered_row(&self, c: &Copying, y: usize, sub: usize, x: usize, n: usize, out: &mut Vec<[i32; 4]>) {
        let (scale, width) = (self.efb_color.scale(), self.efb_color.width());
        let rows = if c.planes > 1 { AA_HEIGHT } else { EFB_HEIGHT };
        let row = |dy: i32, plane: usize| -> &[u32] {
            let line = match dy {
                -1 if y == c.top && c.clamp.0 => y,
                -1 => y.saturating_sub(1),
                1 if y + 1 >= c.bottom && c.clamp.1 => y,
                1 => y + 1,
                _ => y,
            };
            let at = (line.min(rows - 1) + plane * AA_HEIGHT) * scale + sub;
            &self.efb_color[at * width..(at + 1) * width]
        };
        out.clear();
        let x = x.min(width - 1);
        let inside = n.min(width - x);
        let own = &row(0, 0)[x..x + inside];
        if let [(0, 0, 64)] = c.filter.taps[..] {
            out.extend(own.iter().map(|p| unpack(*p)));
        } else {
            out.resize(inside, [0; 4]);
            for (dy, plane, w) in &c.filter.taps {
                for (o, p) in out.iter_mut().zip(&row(*dy, *plane)[x..x + inside]) {
                    let p = unpack(*p);
                    for k in 0..3 {
                        o[k] += p[k] * w;
                    }
                }
            }
            for (o, p) in out.iter_mut().zip(own) {
                for v in &mut o[..3] {
                    *v = (*v >> 6).clamp(0, 255);
                }
                o[3] = (*p & 0xFF) as i32;
            }
        }
        let last = out[inside - 1];
        out.resize(n, last);
    }

    #[allow(clippy::too_many_arguments)]
    fn copy_to_xfb(&mut self, ram: &mut Ram, ctl: u32, x0: usize, y0: usize, w: usize, h: usize, dest: u32, stride: u32) {
        let gamma = match (ctl >> 7) & 3 {
            1 => 1.7f32,
            2 => 2.2,
            _ => 1.0,
        };
        let mut lut = [0i32; 256];
        for (v, l) in lut.iter_mut().enumerate() {
            *l = if gamma == 1.0 { v as i32 } else { ((v as f32 / 255.0).powf(1.0 / gamma) * 255.0 + 0.5) as i32 };
        }
        let copying = self.copying(ctl, y0, h);
        let f2f = (ctl >> 12) & 3;
        let (first, step, lines_in) = if f2f >= 2 { ((f2f - 2) as usize, 2, h.div_ceil(2)) } else { (0, 1, h) };
        let yscale = if ctl & (1 << 10) != 0 { (self.bp[0x4E] & 0x1FF).max(1) as usize } else { 256 };
        let lines_out = if yscale == 256 { lines_in } else { ((lines_in - 1) * 256 / yscale + 1).min(1024) };
        // Line by line, each from its EFB rows through the filter. Big copies are shared out over
        // threads: a picture a frame, on the CPU's own thread, was a sixth of the time in 2D games.
        // At a sharper scale each line is `scale` rows, kept for the screen (sharp.rs), and what
        // main memory gets is their average.
        let scale = self.efb_color.scale();
        let this = &*self;
        let line_of = |j: usize, line: &mut [u8], sharp: &mut [u32], rgb: &mut Vec<[i32; 4]>, sums: &mut Vec<[i32; 3]>| {
            sums.clear();
            sums.resize(w, [0; 3]);
            for k in 0..scale {
                let (y, sub) = if step == 1 {
                    let row = ((j * scale + k) * yscale >> 8).min(lines_in * scale - 1);
                    (y0 + row / scale, row % scale)
                } else {
                    (y0 + first + ((j * yscale) >> 8).min(lines_in - 1) * step, k)
                };
                this.filtered_row(&copying, y, sub, x0 * scale, w * scale, rgb);
                for c in rgb.iter_mut() {
                    for v in &mut c[..3] {
                        *v = lut[*v as usize];
                    }
                }
                for (s, px) in sums.iter_mut().zip(rgb.chunks_exact(scale)) {
                    for c in px {
                        for n in 0..3 {
                            s[n] += c[n];
                        }
                    }
                }
                if scale > 1 {
                    for (o, c) in sharp[k * w * scale..].iter_mut().zip(rgb.iter()) {
                        *o = ((c[0] as u32) << 16) | ((c[1] as u32) << 8) | c[2] as u32;
                    }
                }
            }
            if scale > 1 {
                let n = (scale * scale) as i32;
                for s in sums.iter_mut() {
                    *s = s.map(|v| (v + n / 2) / n);
                }
            }
            let y = |c: [i32; 3]| ((66 * c[0] + 129 * c[1] + 25 * c[2] + 128) >> 8) + 16;
            for xp in (0..w).step_by(2) {
                let a = sums[xp];
                let b = if xp + 1 < w { sums[xp + 1] } else { a };
                let (ra, ga, ba) = ((a[0] + b[0]) / 2, (a[1] + b[1]) / 2, (a[2] + b[2]) / 2);
                let u = ((-38 * ra - 74 * ga + 112 * ba + 128) >> 8) + 128;
                let v = ((112 * ra - 94 * ga - 18 * ba + 128) >> 8) + 128;
                line[xp * 2] = y(a).clamp(0, 255) as u8;
                line[xp * 2 + 1] = u.clamp(0, 255) as u8;
                if xp + 1 < w {
                    line[xp * 2 + 2] = y(b).clamp(0, 255) as u8;
                    line[xp * 2 + 3] = v.clamp(0, 255) as u8;
                }
            }
        };
        let bytes = w * 2;
        let mut out = vec![0u8; lines_out * bytes];
        // Rows of the sharper picture one line takes (none at the console's own size).
        let row = if scale > 1 { w * scale * scale } else { 0 };
        let mut sharp = vec![0u32; lines_out * row];
        let threads = if lines_out * w * scale * scale >= 100_000 { (self.draw.count() + 1).min(8) } else { 1 };
        let per = lines_out.div_ceil(threads);
        let run = |t: usize, chunk: &mut [u8], mut sharp: &mut [u32]| {
            let mut rgb = Vec::with_capacity(w * scale);
            let mut sums = Vec::with_capacity(w);
            for (k, line) in chunk.chunks_mut(bytes).enumerate() {
                let (a, b) = sharp.split_at_mut(row);
                line_of(t * per + k, line, a, &mut rgb, &mut sums);
                sharp = b;
            }
        };
        std::thread::scope(|sc| {
            let mut rest = &mut sharp[..];
            for (t, chunk) in out.chunks_mut(per * bytes).enumerate() {
                let (mine, others) = std::mem::take(&mut rest).split_at_mut(chunk.len() / bytes * row);
                rest = others;
                let run = &run;
                if threads > 1 {
                    sc.spawn(move || {
                        super::draw::interactive_thread();
                        run(t, chunk, mine);
                    });
                } else {
                    run(t, chunk, mine);
                }
            }
        });
        for j in 0..lines_out {
            ram.write(dest + j as u32 * stride, &out[j * bytes..(j + 1) * bytes]);
        }
        if scale > 1 {
            self.sharp.keep_picture(super::sharp::Picture { dest, stride, width: w, lines: lines_out, scale, rgb: sharp, yuv: out, serial: 0 });
        }
    }

    fn copying(&self, ctl: u32, y0: usize, h: usize) -> Copying {
        Copying { filter: self.copy_filter(), top: y0, bottom: y0 + h, clamp: (ctl & 1 != 0, ctl & 2 != 0), planes: if self.antialiased() { 3 } else { 1 } }
    }

    #[allow(clippy::too_many_arguments)]
    fn copy_to_texture(&mut self, ram: &mut Ram, ctl: u32, x0: usize, y0: usize, w: usize, h: usize, dest: u32, stride: u32) {
        let fmt = ((ctl >> 4) & 7) | (ctl & 8);
        let intensity = ctl & (1 << 15) != 0;
        let half = ctl & (1 << 9) != 0;
        let depth = self.pe_state().format == 3;
        let copying = self.copying(ctl, y0, h);
        let (ow, oh) = if half { (w.div_ceil(2), h.div_ceil(2)) } else { (w, h) };
        let scale = self.efb_color.scale();
        let width = self.efb_color.width();
        let lum = |c: &[i32; 4]| (((66 * c[0] + 129 * c[1] + 25 * c[2] + 128) >> 8) + 16).clamp(0, 255);
        // One texel as the format stores it.
        let encode = |c: &[i32; 4]| -> u32 {
            let one8 = || -> i32 {
                if depth {
                    match fmt {
                        9 => c[1],
                        10 => c[2],
                        _ => c[0],
                    }
                } else if intensity {
                    lum(c)
                } else {
                    match fmt {
                        7 => c[3],
                        9 => c[1],
                        10 => c[2],
                        _ => c[0],
                    }
                }
            };
            let v = match fmt {
                0 => one8() >> 4,
                1 | 7 | 8 | 9 | 10 => one8(),
                2 => (c[3] & 0xF0) | (if intensity { lum(c) } else { c[0] } >> 4),
                3 | 11 | 12 => {
                    let (hi, lo) = if depth {
                        match fmt {
                            12 => (c[1], c[2]),
                            _ => (c[0], c[1]),
                        }
                    } else {
                        match fmt {
                            3 => (c[3], if intensity { lum(c) } else { c[0] }),
                            11 => (c[1], c[0]),
                            _ => (c[2], c[1]),
                        }
                    };
                    (hi << 8) | lo
                }
                4 => ((c[0] >> 3) << 11) | ((c[1] >> 2) << 5) | (c[2] >> 3),
                5 if c[3] >= 0xE0 => 0x8000 | ((c[0] >> 3) << 10) | ((c[1] >> 3) << 5) | (c[2] >> 3),
                5 => ((c[3] >> 5) << 12) | ((c[0] >> 4) << 8) | ((c[1] >> 4) << 4) | (c[2] >> 4),
                6 => {
                    let c = if intensity && !depth {
                        // YUVA8.
                        let u = (((-38 * c[0] - 74 * c[1] + 112 * c[2] + 128) >> 8) + 128).clamp(0, 255);
                        let v = (((112 * c[0] - 94 * c[1] - 18 * c[2] + 128) >> 8) + 128).clamp(0, 255);
                        [lum(c), u, v, c[3]]
                    } else {
                        *c
                    };
                    (c[3] << 24) | (c[0] << 16) | (c[1] << 8) | c[2]
                }
                _ => 0,
            };
            v as u32
        };
        // Bits per texel, the block shape the format is stored in, and a block's bytes.
        let (bits, bw, bh, bytes) = match fmt {
            0 => (4, 8, 8, 32),
            1 | 2 | 7 | 8 | 9 | 10 => (8, 8, 4, 32),
            6 => (32, 4, 4, 64),
            _ => (16, 4, 4, 32),
        };
        // The texels row by row: colour, or depth as (z >> 16, z >> 8, z, 255). At a sharper scale
        // `scale` rows a line are kept for drawing (sharp.rs) and main memory gets their average
        // (for a depth, the middle one).
        let source = |g: &Gx, row: usize, out: &mut Vec<[i32; 4]>| {
            let (y, sub) = (y0 + row / scale, row % scale);
            let n = if half { 2 * ow * scale } else { ow * scale };
            if depth {
                let at = (y.min(EFB_HEIGHT - 1) * scale + sub) * width;
                let line = &g.efb_depth[at..at + width];
                out.clear();
                out.extend((x0 * scale..x0 * scale + n).map(|x| {
                    let z = line[x.min(width - 1)];
                    [((z >> 16) & 255) as i32, ((z >> 8) & 255) as i32, (z & 255) as i32, 255]
                }));
            } else {
                g.filtered_row(&copying, y, sub, x0 * scale, n, out);
            }
        };
        let mut raw = vec![0u32; ow * oh];
        let mut sharp = vec![0u32; if scale > 1 { ow * oh * scale * scale } else { 0 }];
        let (mut a, mut b) = (Vec::new(), Vec::new());
        let mut sums: Vec<[i32; 4]> = Vec::new();
        for y in 0..oh {
            sums.clear();
            sums.resize(ow, [0; 4]);
            for k in 0..scale {
                let row = y * scale + k;
                if half {
                    source(self, 2 * row, &mut a);
                    source(self, 2 * row + 1, &mut b);
                    for x in 0..ow * scale {
                        a[x] = std::array::from_fn(|c| (a[2 * x][c] + a[2 * x + 1][c] + b[2 * x][c] + b[2 * x + 1][c] + 2) >> 2);
                    }
                    a.truncate(ow * scale);
                } else {
                    source(self, row, &mut a);
                }
                if scale == 1 {
                    std::mem::swap(&mut a, &mut sums);
                    break;
                }
                for (o, c) in sharp[row * ow * scale..].iter_mut().zip(&a) {
                    *o = encode(c);
                }
                for (s, px) in sums.iter_mut().zip(a.chunks_exact(scale)) {
                    if depth {
                        if k == scale / 2 {
                            *s = px[scale / 2];
                        }
                    } else {
                        px.iter().for_each(|c| (0..4).for_each(|n| s[n] += c[n]));
                    }
                }
            }
            if scale > 1 && !depth {
                let n = (scale * scale) as i32;
                sums.iter_mut().for_each(|s| *s = s.map(|v| (v + n / 2) / n));
            }
            for (o, c) in raw[y * ow..].iter_mut().zip(&sums) {
                *o = encode(c);
            }
        }
        let mut block = [0u8; 64];
        for by in 0..oh.div_ceil(bh) {
            for bx in 0..ow.div_ceil(bw) {
                block.fill(0);
                for i in 0..bw * bh {
                    let (x, y) = ((bx * bw + i % bw).min(ow - 1), (by * bh + i / bw).min(oh - 1));
                    let v = raw[y * ow + x];
                    match bits {
                        4 => block[i / 2] |= if i & 1 == 0 { (v << 4) as u8 } else { v as u8 },
                        8 => block[i] = v as u8,
                        16 => block[i * 2..i * 2 + 2].copy_from_slice(&(v as u16).to_be_bytes()),
                        _ => {
                            block[i * 2..i * 2 + 2].copy_from_slice(&((v >> 16) as u16).to_be_bytes());
                            block[32 + i * 2..32 + i * 2 + 2].copy_from_slice(&(v as u16).to_be_bytes());
                        }
                    }
                }
                ram.write(dest + by as u32 * stride + (bx * bytes) as u32, &block[..bytes]);
            }
        }
        if scale > 1 {
            let row_bytes = (ow.div_ceil(bw) * bytes) as u32;
            self.sharp.keep_texture(ram, dest, stride == row_bytes, row_bytes as usize * oh.div_ceil(bh), (ow as u32, oh as u32), bits, scale, sharp);
        }
    }

    /// The CPU's direct EFB access (physical 0x08000000): colour or (bit 22) depth.
    pub fn efb_peek(&mut self, pa: u32) -> u32 {
        self.sync();
        let x = ((pa >> 2) & 0x3FF) as usize;
        let y = ((pa >> 12) & 0x3FF) as usize;
        if x >= EFB_WIDTH || y >= EFB_HEIGHT {
            return 0;
        }
        // The middle of the pixels that stand for this one.
        let scale = self.efb_color.scale();
        let i = (y * scale + scale / 2) * self.efb_color.width() + x * scale + scale / 2;
        if pa & (1 << 22) != 0 {
            let z = self.efb_depth[i];
            // 16-bit depth reads as it is stored.
            self.pe_state().z16.map_or(z, |kind| squeeze_z(z, kind))
        } else {
            // ARGB, with the alpha a program asked to see: none, full, or the pixel's own.
            let c = self.efb_color[i].rotate_right(8);
            match self.pe_regs[4] & 3 {
                0 => c & 0x00FF_FFFF,
                1 => c | 0xFF00_0000,
                _ => c,
            }
        }
    }

    pub fn efb_poke(&mut self, pa: u32, v: u32) {
        self.sync();
        let x = ((pa >> 2) & 0x3FF) as usize;
        let y = ((pa >> 12) & 0x3FF) as usize;
        if x >= EFB_WIDTH || y >= EFB_HEIGHT {
            return;
        }
        let z = self.pe_state().z16.map_or(v & 0xFF_FFFF, |kind| unsqueeze_z(v & 0xFFFF, kind));
        let planes = if self.antialiased() { 3 } else { 1 };
        let (scale, w) = (self.efb_color.scale(), self.efb_color.width());
        for row in (0..planes).flat_map(|p| (0..scale).map(move |k| (y + p * AA_HEIGHT) * scale + k)) {
            if row >= EFB_ROWS * scale {
                break;
            }
            let at = row * w + x * scale..row * w + (x + 1) * scale;
            if pa & (1 << 22) != 0 {
                self.efb_depth[at].fill(z);
            } else {
                self.efb_color[at].fill(v.rotate_left(8));
            }
        }
    }
}

#[cfg(test)]
mod bench {
    use super::*;

    /// What a 640x480 copy to the TV picture and a clear cost on the CPU (cargo test --release
    /// bench_xfb -- --ignored --nocapture).
    #[test]
    #[ignore]
    fn bench_xfb_copy_and_clear() {
        let mut g = Gx::new();
        for (k, c) in g.efb_color.iter_mut().enumerate() {
            *c = (k as u32).wrapping_mul(0x9E37_79B9);
        }
        g.bp[0x49] = 0;
        g.bp[0x4A] = 639 | (479 << 10);
        g.bp[0x4B] = 0x10_0000 >> 5;
        g.bp[0x4D] = 1280 >> 5;
        g.bp[0x53] = 0x0000_0000;
        g.bp[0x54] = 0x0000_0000 | (0x15 << 0);
        let mut mem1 = vec![0u8; 24 << 20];
        let mut mem2 = Vec::new();
        let mut ram = Ram { mem1: &mut mem1, mem2: &mut mem2 };
        for threads in [0usize, 4] {
            g.set_draw_threads(threads);
            let n = 200;
            let t = std::time::Instant::now();
            for _ in 0..n {
                g.copy_to_xfb(&mut ram, 0, 0, 0, 640, 480, 0x10_0000, 1280);
            }
            let copy = t.elapsed() / n;
            let t = std::time::Instant::now();
            for _ in 0..n {
                g.efb_clear(0, 0, 640, 480);
            }
            let clear = t.elapsed() / n;
            eprintln!("{threads} helpers: copy {:?}, clear {:?}", copy, clear);
        }
    }
}
