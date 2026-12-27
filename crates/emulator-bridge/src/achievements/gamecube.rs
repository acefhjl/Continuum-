//! Compressed GameCube discs (RVZ, WIA, GCZ, CISO, TGC) for RetroAchievements' hashing.
//!
//! rcheevos knows a GameCube game by its disc's header, start-up program and main program
//! (`rc_hash_gamecube`), read from a plain image. It opens no compressed one. Continuum GC does,
//! and hands over those parts (`memory::MEMORY_GAMECUBE_DISC_IDENTITY`); here they become a file
//! with each part where the plain image has it and nothing in between. The gaps are never written,
//! so the file takes only the parts' few megabytes.

use std::fs::File;
use std::io::{Seek, SeekFrom, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

/// The file, removed again when this goes.
pub struct LaidOut(PathBuf);

impl LaidOut {
    pub fn path(&self) -> &str {
        self.0.to_str().unwrap_or("")
    }
}

impl Drop for LaidOut {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// The parts of `bytes` (place and length, eight bytes each, little endian, then the bytes).
fn parts(bytes: &[u8]) -> Result<Vec<(u64, &[u8])>, String> {
    let mut out = Vec::new();
    let mut rest = bytes;
    while !rest.is_empty() {
        let word = |at: usize| rest.get(at..at + 8).map(|b| u64::from_le_bytes(b.try_into().expect("eight bytes")));
        let (Some(at), Some(len)) = (word(0), word(8)) else {
            return Err("a part's heading is cut short".into());
        };
        let end = usize::try_from(len).ok().and_then(|n| n.checked_add(16)).ok_or("a part is too long")?;
        out.push((at, rest.get(16..end).ok_or("a part is cut short")?));
        rest = &rest[end..];
    }
    Ok(out)
}

/// Lays `bytes` out in a file of their own.
pub fn lay_out(bytes: &[u8]) -> Result<LaidOut, String> {
    static NUMBER: AtomicU32 = AtomicU32::new(0);
    let parts = parts(bytes)?;
    let name = format!("continuum-disc-{}-{}.iso", std::process::id(), NUMBER.fetch_add(1, Ordering::Relaxed));
    let file = LaidOut(std::env::temp_dir().join(name));
    let mut out = File::create(&file.0).map_err(|e| e.to_string())?;
    for (at, part) in parts {
        out.seek(SeekFrom::Start(at)).and_then(|_| out.write_all(part)).map_err(|e| e.to_string())?;
    }
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(at: u64, bytes: &[u8]) -> Vec<u8> {
        [&at.to_le_bytes()[..], &(bytes.len() as u64).to_le_bytes(), bytes].concat()
    }

    #[test]
    fn parts_land_where_the_plain_image_has_them() {
        let file = lay_out(&[part(0, b"head"), part(100, b"program")].concat()).unwrap();
        let path = file.path().to_string();
        let image = std::fs::read(&path).unwrap();
        assert_eq!((&image[..4], &image[100..]), (&b"head"[..], &b"program"[..]));
        assert!(image[4..100].iter().all(|&b| b == 0));
        drop(file);
        assert!(!std::path::Path::new(&path).exists());
    }

    #[test]
    fn a_cut_short_part_is_refused() {
        let whole = part(0, b"head");
        assert!(lay_out(&whole[..18]).is_err());
        assert!(lay_out(&whole[..9]).is_err());
        assert!(lay_out(&[&u64::MAX.to_le_bytes()[..], &u64::MAX.to_le_bytes()].concat()).is_err());
    }
}
