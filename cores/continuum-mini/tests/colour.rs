//! Unofficial colour through cMini's libretro interface, as the app drives it: a game's colour
//! file found beside it, the setting, saved states with and without colours, and the LCD off.
//! (That each colour is PokeMini's is `console_pokemini.rs`'s to prove.)

use std::ffi::{c_char, c_void, CStr, CString};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

#[path = "common/coloured.rs"]
mod coloured;

use coloured::{colours, game, BLUE, RED};
use continuum_mini::libretro::*;

static SETTINGS: Mutex<Vec<(&str, &CStr)>> = Mutex::new(Vec::new());
static CHANGED: Mutex<bool> = Mutex::new(false);
static PICTURE: Mutex<Vec<u32>> = Mutex::new(Vec::new());

unsafe extern "C" fn env(cmd: u32, data: *mut c_void) -> bool {
    match cmd {
        10 | 11 | 67 => true,
        15 => {
            #[repr(C)]
            struct Var {
                key: *const c_char,
                value: *const c_char,
            }
            let v = &mut *(data as *mut Var);
            let key = CStr::from_ptr(v.key).to_str().unwrap();
            let set = SETTINGS.lock().unwrap().iter().find(|s| s.0 == key).map(|s| s.1);
            if let Some(value) = set {
                v.value = value.as_ptr();
            }
            set.is_some()
        }
        17 => {
            *(data as *mut bool) = std::mem::take(&mut *CHANGED.lock().unwrap());
            true
        }
        _ => false,
    }
}
unsafe extern "C" fn video(data: *const c_void, w: u32, h: u32, pitch: usize) {
    assert_eq!(pitch, w as usize * 4);
    *PICTURE.lock().unwrap() = std::slice::from_raw_parts(data as *const u32, (w * h) as usize).to_vec();
}
unsafe extern "C" fn audio(_: *const i16, frames: usize) -> usize {
    frames
}
unsafe extern "C" fn poll() {}
unsafe extern "C" fn input(_: u32, _: u32, _: u32, _: u32) -> i16 {
    0
}

fn set(settings: &[(&'static str, &'static CStr)]) {
    *SETTINGS.lock().unwrap() = settings.to_vec();
    *CHANGED.lock().unwrap() = true;
}

struct Folder(PathBuf);
impl Drop for Folder {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

fn load(game_file: &Path) {
    retro_set_environment(env);
    retro_set_video_refresh(video);
    retro_set_audio_sample_batch(audio);
    retro_set_input_poll(poll);
    retro_set_input_state(input);
    retro_init();
    let rom = std::fs::read(game_file).unwrap();
    let path = CString::new(game_file.to_str().unwrap()).unwrap();
    let info = RetroGameInfo { path: path.as_ptr(), data: rom.as_ptr() as *const c_void, size: rom.len(), meta: std::ptr::null() };
    assert!(unsafe { retro_load_game(&info) });
}

/// The picture after `n` more frames.
fn run(n: usize) -> Vec<u32> {
    for _ in 0..n {
        retro_run();
    }
    PICTURE.lock().unwrap().iter().map(|c| c & 0xFF_FFFF).collect()
}

fn close() {
    retro_unload_game();
    retro_deinit();
}

fn state() -> Vec<u8> {
    let mut s = vec![0u8; retro_serialize_size()];
    assert!(unsafe { retro_serialize(s.as_mut_ptr() as *mut c_void, s.len()) });
    s
}

fn back_to(s: &[u8]) {
    assert!(unsafe { retro_unserialize(s.as_ptr() as *const c_void, s.len()) });
}

fn count(p: &[u32], colour: u32) -> usize {
    p.iter().filter(|&&c| c == colour).count()
}

const PLAIN: (&str, &CStr) = ("cmini_lcd_filter", c"none");
const SHARP: (&str, &CStr) = ("cmini_colour", c"sharp");
const OFF: (&str, &CStr) = ("cmini_colour", c"off");

#[test]
fn a_game_with_a_colour_file_beside_it_plays_in_colour() {
    let dir = Folder(std::env::temp_dir().join(format!("cmini-colour-files-{}", std::process::id())));
    std::fs::create_dir_all(&dir.0).unwrap();
    let file = dir.0.join("Game.min");
    std::fs::write(&file, game()).unwrap();

    // No colour file: the console's own picture, the setting's place making no difference.
    set(&[PLAIN]);
    load(&file);
    let grey = run(30);
    assert_eq!((count(&grey, BLUE), count(&grey, RED)), (0, 0));
    let grey_state = state();
    let grey_later = run(4);
    close();
    // One that isn't a colour file is as good as none.
    std::fs::write(dir.0.join("Game.minc"), b"MINc not really, but long enough to be a header").unwrap();
    load(&file);
    assert_eq!(run(30), grey);
    close();

    std::fs::write(dir.0.join("Game.minc"), colours()).unwrap();
    set(&[PLAIN, SHARP]);
    load(&file);
    let sharp = run(30);
    assert_eq!((count(&sharp, RED), count(&sharp, BLUE)), (256, 96 * 64 - 256), "a 16×16 sprite on its background");
    // The console itself is the same with colours as without: its memory, and so its saved state's
    // first part, hold nothing of them.
    let sharp_state = state();
    let size = |s: &[u8]| u32::from_le_bytes(s[..4].try_into().unwrap()) as usize;
    let console = size(&grey_state);
    assert!(size(&sharp_state) > console && size(&sharp_state) < sharp_state.len() - 4);
    let sharp_later = run(4);
    assert_ne!(sharp_later, sharp, "the sprite moved");
    back_to(&sharp_state);
    assert_eq!(run(4), sharp_later, "a state plays back in the same colours");
    // A state saved without colours opens, and is in colour once the chip has drawn again.
    back_to(&grey_state);
    assert_eq!(run(4), sharp_later);

    // By default each picture is mixed with the one before, so the moving sprite's edges are
    // neither red nor blue.
    set(&[PLAIN]);
    let soft = run(1);
    let edges = soft.iter().filter(|&&c| c >> 16 > 0x60 && c & 0xFF > 0x60).count();
    assert_eq!(edges, 32, "a column each side");
    // Off while the game runs, and on again.
    back_to(&sharp_state);
    set(&[PLAIN, OFF]);
    assert_eq!(run(4), grey_later);
    set(&[PLAIN, SHARP]);
    run(2);
    assert_eq!(count(&run(1), RED), 256);
    // A colour state with the colours off.
    set(&[PLAIN, OFF]);
    back_to(&sharp_state);
    assert_eq!(run(4), grey_later);

    // The dot filter shows the cells' edges lighter, at any size.
    set(&[SHARP, ("cmini_video_scale", c"3")]);
    let big = run(3);
    assert_eq!(big.len(), 96 * 64 * 9);
    assert_eq!(count(&big, RED), 256 * 4);
    assert_eq!(count(&big, 0xFF4848), 256 * 5);

    // The game switches the LCD off: nothing on the screen, as on the console.
    set(&[PLAIN, SHARP]);
    let blank = run(200);
    assert_eq!(count(&blank, 0xFFFFFF), 96 * 64);
    close();

    // Its name's ending in capitals.
    std::fs::remove_file(dir.0.join("Game.minc")).unwrap();
    std::fs::write(dir.0.join("Game.MINC"), colours()).unwrap();
    load(&file);
    assert_eq!(count(&run(30), RED), 256);
    close();
}
