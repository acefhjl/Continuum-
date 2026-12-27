//! What the frontend may see of the console's memory: main memory, in the console's own
//! addresses, for achievements, memory search and cheats made from a search
//! (`RETRO_ENVIRONMENT_SET_MEMORY_MAPS`, and `RETRO_MEMORY_SYSTEM_RAM` for frontends that only
//! ask for that), and the parts of a compressed disc that say which game it is.

use crate::disc::Disc;
use std::ffi::{c_char, c_void};

/// libretro.h: `36 | RETRO_ENVIRONMENT_EXPERIMENTAL`.
pub const ENV_SET_MEMORY_MAPS: u32 = 36 | 0x10000;
/// The console stores its numbers most significant byte first, and `mem1` holds them as they are.
const BIG_ENDIAN: u64 = 1 << 1;
const SYSTEM_RAM: u64 = 1 << 2;
/// Main memory is 24 MB in a 32 MB window at 0x80000000.
const MEM1_START: usize = 0x8000_0000;
const MEM1_WINDOW: usize = 0xFE00_0000;

/// libretro.h `struct retro_memory_descriptor`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Descriptor {
    pub flags: u64,
    pub ptr: *mut c_void,
    pub offset: usize,
    pub start: usize,
    pub select: usize,
    pub disconnect: usize,
    pub len: usize,
    pub addrspace: *const c_char,
}

/// libretro.h `struct retro_memory_map`.
#[repr(C)]
pub struct Map {
    pub descriptors: *const Descriptor,
    pub num_descriptors: u32,
}

/// Main memory where games have it. `mem1` stays where it is until the game is unloaded
/// (`Machine::load_state` copies into it).
pub fn game_cube(mem1: &mut [u8]) -> [Descriptor; 1] {
    [Descriptor {
        flags: SYSTEM_RAM | BIG_ENDIAN,
        ptr: mem1.as_mut_ptr() as *mut c_void,
        offset: 0,
        start: MEM1_START,
        select: MEM1_WINDOW,
        disconnect: 0,
        len: mem1.len(),
        addrspace: std::ptr::null(),
    }]
}

/// The most one part of `identity` may take: more than main memory is not a program.
const PART_MAX: u64 = 24 << 20;

/// The parts of the disc RetroAchievements works a game's identity out of (rcheevos'
/// `rc_hash_nintendo_disc_partition`): the header with the start-up program, the main program's
/// own header, and the ranges that header lists. rcheevos reads a plain image itself but no
/// compressed one, so the engine asks for these and lays them out as the plain image has them.
///
/// Each part: its place in the plain image and its length (8 bytes each, little endian), then
/// its bytes. Empty when the disc cannot be read.
pub fn identity(disc: &mut dyn Disc) -> Vec<u8> {
    fn part(disc: &mut dyn Disc, at: u64, len: u64, out: &mut Vec<u8>) -> Option<Vec<u8>> {
        let mut bytes = vec![0u8; usize::try_from(len.min(PART_MAX)).ok()?];
        disc.read(at, &mut bytes).ok()?;
        out.extend_from_slice(&at.to_le_bytes());
        out.extend_from_slice(&(bytes.len() as u64).to_le_bytes());
        out.extend_from_slice(&bytes);
        Some(bytes)
    }
    fn read(disc: &mut dyn Disc, out: &mut Vec<u8>) -> Option<()> {
        let be = |b: &[u8], at: usize| u32::from_be_bytes(b[at..at + 4].try_into().unwrap()) as u64;
        let mut sizes = [0u8; 8];
        disc.read(0x2454, &mut sizes).ok()?;
        let head = part(disc, 0, 0x2460 + be(&sizes, 0) + be(&sizes, 4), out)?;
        let program = part(disc, be(&head, 0x420), 0x100, out)?;
        for k in 0..18 {
            let (at, len) = (be(&program, 4 * k), be(&program, 0x90 + 4 * k));
            if len > 0 {
                part(disc, at, len, out)?;
            }
        }
        Some(())
    }
    let mut out = Vec::new();
    if read(disc, &mut out).is_none() {
        out.clear();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::disc::MemoryImage;

    #[test]
    fn main_memory_is_where_games_have_it() {
        let mut mem1 = vec![0u8; crate::hw::MEM1_SIZE];
        let [d] = game_cube(&mut mem1);
        assert_eq!((d.start, d.len), (0x8000_0000, 24 << 20));
        assert_eq!(d.ptr as *const u8, mem1.as_ptr());
        assert!(d.start & !d.select & 0xFFFF_FFFF == 0 && (d.len - 1) & d.select == 0);
        assert_eq!(std::mem::size_of::<Descriptor>(), 8 + 7 * std::mem::size_of::<usize>());
    }

    #[test]
    fn a_disc_is_known_by_its_header_and_program() {
        let mut img: Vec<u8> = (0..0x8000u32).map(|k| (k * 7 >> 3) as u8).collect();
        let put = |img: &mut Vec<u8>, at: usize, v: u32| img[at..at + 4].copy_from_slice(&v.to_be_bytes());
        put(&mut img, 0x420, 0x3000);
        put(&mut img, 0x2454, 0x200);
        put(&mut img, 0x2458, 0x10);
        img[0x3000..0x3100].fill(0);
        put(&mut img, 0x3000, 0x100);
        put(&mut img, 0x3000 + 0x90, 0x40);
        put(&mut img, 0x3000 + 4 * 17, 0x4000);
        put(&mut img, 0x3000 + 0x90 + 4 * 17, 0x123);
        let bytes = identity(&mut MemoryImage(img.clone()));
        let mut at = 0;
        let mut parts = Vec::new();
        while at < bytes.len() {
            let word = |o: usize| u64::from_le_bytes(bytes[o..o + 8].try_into().unwrap()) as usize;
            let (start, len) = (word(at), word(at + 8));
            assert_eq!(&bytes[at + 16..at + 16 + len], &img[start..start + len]);
            parts.push((start, len));
            at += 16 + len;
        }
        assert_eq!(parts, [(0, 0x2670), (0x3000, 0x100), (0x100, 0x40), (0x4000, 0x123)]);
    }
}
