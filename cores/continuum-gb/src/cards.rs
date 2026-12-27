//! e-Reader cards for the libretro frontend: every card file it finds is offered the way discs
//! are, by name, and putting one in slides it through the reader.
//!
//! A card is a `.raw` or `.bin` file next to the game, in a "Cards" folder there, or in
//! `cboy/cards` in the system folder.

use std::ffi::{c_char, c_void, CStr};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::gba::ereader;

/// libretro.h `RETRO_ENVIRONMENT_SET_DISK_CONTROL_EXT_INTERFACE` and the plain one before it.
pub const ENV_SET_DISK_CONTROL_EXT_INTERFACE: u32 = 58;
pub const ENV_SET_DISK_CONTROL_INTERFACE: u32 = 13;

/// `struct retro_disk_control_ext_callback`; the plain table is its first seven.
#[repr(C)]
pub struct DiskControl {
    pub set_eject_state: unsafe extern "C" fn(bool) -> bool,
    pub get_eject_state: unsafe extern "C" fn() -> bool,
    pub get_image_index: unsafe extern "C" fn() -> u32,
    pub set_image_index: unsafe extern "C" fn(u32) -> bool,
    pub get_num_images: unsafe extern "C" fn() -> u32,
    pub replace_image_index: unsafe extern "C" fn(u32, *const c_void) -> bool,
    pub add_image_index: unsafe extern "C" fn() -> bool,
    pub set_initial_image: Option<unsafe extern "C" fn(u32, *const c_char) -> bool>,
    pub get_image_path: unsafe extern "C" fn(u32, *mut c_char, usize) -> bool,
    pub get_image_label: unsafe extern "C" fn(u32, *mut c_char, usize) -> bool,
}

/// One strip of a card file.
#[derive(Clone, PartialEq, Debug)]
pub struct Strip {
    pub path: PathBuf,
    pub label: String,
    pub raw: Vec<u8>,
}

#[derive(Default)]
struct Deck {
    folders: Vec<PathBuf>,
    strips: Vec<Strip>,
    /// The strip last chosen. Past the end: none yet.
    index: u32,
    out: bool,
}

static DECK: Mutex<Option<Deck>> = Mutex::new(None);

/// The strips of every card file in the folders, by name.
pub fn look(folders: &[PathBuf]) -> Vec<Strip> {
    let mut found = Vec::new();
    for folder in folders {
        let Ok(entries) = std::fs::read_dir(folder) else { continue };
        for path in entries.flatten().map(|e| e.path()) {
            let kind = path.extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase();
            // A card is small (twelve long strips are 34,944 bytes); games end in .bin too.
            if !matches!(kind.as_str(), "raw" | "bin") || path.metadata().map_or(true, |m| m.len() > 0x10000) {
                continue;
            }
            let Some(strips) = std::fs::read(&path).ok().and_then(|f| ereader::strips(&f)) else { continue };
            let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            let of = strips.len();
            for (i, raw) in strips.into_iter().enumerate() {
                let label = if of > 1 { format!("{name} ({} of {of})", i + 1) } else { name.clone() };
                found.push(Strip { path: path.clone(), label, raw });
            }
        }
    }
    found.sort_by(|a, b| (a.label.to_lowercase(), &a.path).cmp(&(b.label.to_lowercase(), &b.path)));
    found
}

/// Where a game's cards are looked for.
pub fn folders(game: Option<&Path>, system: Option<&str>) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(beside) = game.and_then(Path::parent) {
        out.push(beside.to_path_buf());
        let named = std::fs::read_dir(beside).into_iter().flatten().flatten().map(|e| e.path());
        out.extend(named.filter(|p| p.is_dir() && p.file_name().is_some_and(|n| n.eq_ignore_ascii_case("cards"))));
    }
    out.extend(system.map(|s| Path::new(s).join("cboy").join("cards")));
    out
}

/// The table for the frontend, once the reader's game is loading.
pub fn offer(folders: Vec<PathBuf>) -> DiskControl {
    let strips = look(&folders);
    let index = strips.len() as u32;
    if let Ok(mut d) = DECK.lock() {
        *d = Some(Deck { folders, strips, index, out: false });
    }
    DiskControl {
        set_eject_state, get_eject_state, get_image_index, set_image_index, get_num_images, replace_image_index,
        add_image_index, set_initial_image: None, get_image_path, get_image_label,
    }
}

pub fn forget() {
    if let Ok(mut d) = DECK.lock() {
        *d = None;
    }
}

fn deck<T: Default>(f: impl FnOnce(&mut Deck) -> T) -> T {
    DECK.lock().ok().and_then(|mut d| d.as_mut().map(f)).unwrap_or_default()
}

unsafe extern "C" fn set_eject_state(out: bool) -> bool {
    let card = deck(|d| {
        let was = std::mem::replace(&mut d.out, out);
        (was && !out).then(|| d.strips.get(d.index as usize).map(|s| s.raw.clone())).flatten()
    });
    card.map_or(true, crate::libretro::swipe_card)
}

unsafe extern "C" fn get_eject_state() -> bool {
    deck(|d| d.out)
}

unsafe extern "C" fn get_image_index() -> u32 {
    deck(|d| d.index)
}

unsafe extern "C" fn set_image_index(i: u32) -> bool {
    deck(|d| {
        if d.out {
            d.index = i.min(d.strips.len() as u32);
        }
        d.out
    })
}

unsafe extern "C" fn get_num_images() -> u32 {
    deck(|d| {
        // Cards added while the game runs show up too.
        let now = look(&d.folders);
        if now != d.strips {
            let chosen = d.strips.get(d.index as usize).map(|s| s.label.clone());
            let at = chosen.and_then(|l| now.iter().position(|s| s.label == l));
            d.index = at.unwrap_or(now.len()) as u32;
            d.strips = now;
        }
        d.strips.len() as u32
    })
}

unsafe extern "C" fn replace_image_index(_: u32, _: *const c_void) -> bool {
    false
}

unsafe extern "C" fn add_image_index() -> bool {
    false
}

unsafe fn give(text: Option<String>, to: *mut c_char, len: usize) -> bool {
    let Some(text) = text.filter(|_| !to.is_null() && len > 0) else { return false };
    // Cut to fit on a character's edge.
    let mut n = text.len().min(len - 1);
    while !text.is_char_boundary(n) {
        n -= 1;
    }
    std::ptr::copy_nonoverlapping(text.as_ptr().cast(), to, n);
    *to.add(n) = 0;
    CStr::from_ptr(to).to_bytes().len() == n
}

unsafe extern "C" fn get_image_path(i: u32, to: *mut c_char, len: usize) -> bool {
    give(deck(|d| d.strips.get(i as usize).map(|s| s.path.to_string_lossy().into_owned())), to, len)
}

unsafe extern "C" fn get_image_label(i: u32, to: *mut c_char, len: usize) -> bool {
    give(deck(|d| d.strips.get(i as usize).map(|s| s.label.clone())), to, len)
}
