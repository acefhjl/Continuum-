//! The sharper copies: when the picture is drawn at more pixels than the console did
//! (`Gx::set_scale`), what a program copies out of the EFB is kept here at that size too, beside
//! the console-sized copy that goes to main memory.
//!
//! Main memory always holds what the program expects. A sharper copy only stands in for those very
//! bytes: before it is used (as the TV picture, or as a texture) main memory is compared with what
//! the copy wrote there, and if the program has written over it the console-sized bytes are used,
//! row by row for the TV picture. None of this is in a save state; the next copies fill it again.

use super::texture::TexMap;
use super::{Gx, Ram};

/// A copy to the TV picture.
pub struct Picture {
    pub dest: u32,
    pub stride: u32,
    pub width: usize,
    pub lines: usize,
    pub scale: usize,
    /// `lines * scale` rows of `width * scale` pixels, 0RGB.
    pub rgb: Vec<u32>,
    /// What main memory got: `lines` rows of `width * 2` bytes.
    pub yuv: Vec<u8>,
    /// Moves on when the picture changes (the screen is only sent new pictures).
    pub serial: u64,
}

/// A copy to a texture: each texel as its format stores it.
pub(super) struct Texture {
    addr: u32,
    size: (u32, u32),
    bits: u32,
    scale: usize,
    texels: Vec<u32>,
    /// What main memory got.
    bytes: Vec<u8>,
    serial: u64,
}

#[derive(Default)]
pub struct Sharp {
    pictures: Vec<Picture>,
    textures: Vec<Texture>,
    serial: u64,
}

impl Clone for Sharp {
    fn clone(&self) -> Self {
        Sharp::default()
    }
}

/// TV pictures kept (games show one while they draw the next; some use three).
const PICTURES: usize = 6;
/// Texels of sharper textures kept, at 4 bytes each.
const TEXELS: usize = 24 << 20;

impl Sharp {
    pub(super) fn keep_picture(&mut self, mut p: Picture) {
        self.serial += 1;
        p.serial = self.serial;
        let end = |p: &Picture| p.dest + p.stride * p.lines as u32;
        if let Some(old) = self.pictures.iter().find(|o| o.dest == p.dest) {
            if old.rgb == p.rgb && old.yuv == p.yuv && old.stride == p.stride {
                p.serial = old.serial;
            }
        }
        // A picture that this one covers is gone. (Two fields' pictures lie between each other's
        // lines, so only the same starting place or lying wholly inside counts.)
        self.pictures.retain(|o| o.dest != p.dest && !(o.dest > p.dest && end(o) <= end(&p) && (o.dest - p.dest) % p.stride.max(1) == 0));
        self.pictures.push(p);
        if self.pictures.len() > PICTURES {
            self.pictures.remove(0);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn keep_texture(&mut self, ram: &Ram, addr: u32, whole: bool, len: usize, size: (u32, u32), bits: u32, scale: usize, texels: Vec<u32>) {
        let addr = addr & 0x1FFF_FFFF;
        self.textures.retain(|t| t.addr as usize + t.bytes.len() <= addr as usize || t.addr as usize >= addr as usize + len);
        // Only copies whose rows follow each other can be read back as a texture of that size.
        if !whole {
            return;
        }
        let mut bytes = vec![0; len];
        ram.read_into(addr, &mut bytes);
        self.serial += 1;
        self.textures.push(Texture { addr, size, bits, scale, texels, bytes, serial: self.serial });
        while self.textures.len() > 1 && self.textures.iter().map(|t| t.texels.len()).sum::<usize>() > TEXELS {
            self.textures.remove(0);
        }
    }

    pub(super) fn clear(&mut self) {
        self.pictures.clear();
        self.textures.clear();
    }

    /// The sharper texture that may stand in for texture map `t` (its bytes still to be checked).
    fn candidate(&self, t: &TexMap) -> Option<&Texture> {
        let bits = match t.fmt {
            0 | 8 => 4,
            1 | 2 | 9 => 8,
            3 | 4 | 5 | 10 => 16,
            6 => 32,
            _ => return None,
        };
        if t.preloaded || t.mip != 0 {
            return None;
        }
        self.textures.iter().rev().find(|c| c.addr == t.addr & 0x1FFF_FFFF && c.size == (t.width, t.height) && c.bits == bits)
    }

    pub(super) fn texture_serial(&self, t: &TexMap) -> Option<u64> {
        self.candidate(t).map(|c| c.serial)
    }

    pub fn is_empty(&self) -> bool {
        self.pictures.is_empty()
    }

    /// The picture whose line begins at `pa`, if main memory still holds that line (`bytes`, as
    /// many pixels as the screen shows).
    pub fn picture_line(&self, pa: u32, bytes: &[u8]) -> Option<PictureLine<'_>> {
        let pa = pa & 0x1FFF_FFFF;
        self.pictures.iter().rev().find_map(|p| {
            let off = pa.checked_sub(p.dest & 0x1FFF_FFFF)?;
            if p.stride == 0 || off % p.stride != 0 {
                return None;
            }
            let line = (off / p.stride) as usize;
            let n = bytes.len().min(p.width * 2);
            if line >= p.lines || p.yuv[line * p.width * 2..][..n] != bytes[..n] {
                return None;
            }
            let row = p.width * p.scale;
            Some(PictureLine { rows: &p.rgb[line * p.scale * row..(line + 1) * p.scale * row], width: row, scale: p.scale, serial: p.serial })
        })
    }
}

/// One line of the TV picture at the sharper size: `scale` rows of `width` pixels.
pub struct PictureLine<'a> {
    pub rows: &'a [u32],
    pub width: usize,
    pub scale: usize,
    pub serial: u64,
}

impl Gx {
    /// Texture map `t` at the sharper size, when it is a copy from the EFB that main memory still
    /// holds: (width, height, texels, scale).
    pub(super) fn sharp_texture(&self, ram: &Ram, t: &TexMap) -> Option<(u32, u32, Vec<[u8; 4]>, u32)> {
        let c = self.sharp.candidate(t)?;
        let same = match ram.slice(t.addr, c.bytes.len()) {
            Some(b) => b == c.bytes,
            None => false,
        };
        if !same {
            return None;
        }
        let px = c.texels.iter().map(|v| self.stored_texel(t, *v)).collect();
        Some((c.size.0 * c.scale as u32, c.size.1 * c.scale as u32, px, c.scale as u32))
    }
}
