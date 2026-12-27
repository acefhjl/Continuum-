//! cAtari through its libretro entry points, as the app calls them: the settings it declares, the
//! picture and sound a frame gives, the controls, save states, reset, and the memory it publishes.
//! The game is our own test program (test-programs/zones.asm) in an .a78 header.

use continuum_atari::libretro::*;
use std::ffi::{c_char, c_void, CStr, CString};
use std::sync::Mutex;

struct Seen {
    keys: Vec<String>,
    values: Vec<(String, String)>,
    changed: bool,
    picture: Vec<u32>,
    size: (u32, u32),
    audio: usize,
    buttons: [[bool; 16]; 2],
    /// Where the finger is on the picture, in libretro's units, and whether it is down.
    touch: Option<(i16, i16)>,
    /// The left stick, across.
    stick_x: i16,
    maps: usize,
}

static SEEN: Mutex<Seen> = Mutex::new(Seen {
    keys: Vec::new(),
    values: Vec::new(),
    changed: false,
    picture: Vec::new(),
    size: (0, 0),
    audio: 0,
    buttons: [[false; 16]; 2],
    touch: None,
    stick_x: 0,
    maps: 0,
});
/// The tests share the core (it is one per process), so they run one at a time.
static ONE: Mutex<()> = Mutex::new(());

#[repr(C)]
struct OptValue {
    value: *const c_char,
    label: *const c_char,
}
#[repr(C)]
struct OptDefinition {
    key: *const c_char,
    desc: *const c_char,
    desc_categorized: *const c_char,
    info: *const c_char,
    info_categorized: *const c_char,
    category_key: *const c_char,
    values: [OptValue; 128],
    default_value: *const c_char,
}
#[repr(C)]
struct OptionsV2 {
    categories: *const c_void,
    definitions: *const OptDefinition,
}
#[repr(C)]
struct Variable {
    key: *const c_char,
    value: *const c_char,
}

static VALUE_STORE: Mutex<Vec<CString>> = Mutex::new(Vec::new());

unsafe extern "C" fn env(cmd: u32, data: *mut c_void) -> bool {
    match cmd {
        67 => {
            let o = &*(data as *const OptionsV2);
            let mut d = o.definitions;
            let mut seen = SEEN.lock().unwrap();
            while !(*d).key.is_null() {
                seen.keys.push(CStr::from_ptr((*d).key).to_string_lossy().into_owned());
                d = d.add(1);
            }
            true
        }
        15 => {
            let v = &mut *(data as *mut Variable);
            let key = CStr::from_ptr(v.key).to_string_lossy().into_owned();
            let seen = SEEN.lock().unwrap();
            if let Some((_, val)) = seen.values.iter().find(|(k, _)| *k == key) {
                let c = CString::new(val.as_str()).unwrap();
                v.value = c.as_ptr();
                VALUE_STORE.lock().unwrap().push(c);
                return true;
            }
            false
        }
        17 => {
            let mut seen = SEEN.lock().unwrap();
            *(data as *mut bool) = seen.changed;
            seen.changed = false;
            true
        }
        36 => {
            #[repr(C)]
            struct Map {
                d: *const c_void,
                n: u32,
            }
            SEEN.lock().unwrap().maps = (*(data as *const Map)).n as usize;
            true
        }
        10 | 11 => true,
        9 => {
            *(data as *mut *const c_char) = c"/nonexistent".as_ptr();
            true
        }
        _ => false,
    }
}

unsafe extern "C" fn video(data: *const c_void, w: u32, h: u32, pitch: usize) {
    let mut seen = SEEN.lock().unwrap();
    seen.size = (w, h);
    seen.picture.clear();
    for y in 0..h as usize {
        let row = (data as *const u8).add(y * pitch) as *const u32;
        for x in 0..w as usize {
            seen.picture.push(*row.add(x));
        }
    }
}

unsafe extern "C" fn audio(_data: *const i16, frames: usize) -> usize {
    SEEN.lock().unwrap().audio += frames;
    frames
}

unsafe extern "C" fn poll() {}

unsafe extern "C" fn input(port: u32, device: u32, index: u32, id: u32) -> i16 {
    let seen = SEEN.lock().unwrap();
    match (port, device, index, id) {
        (0, 6, 0, 0) => return seen.touch.map_or(0, |t| t.0),
        (0, 6, 0, 1) => return seen.touch.map_or(0, |t| t.1),
        (0, 6, 0, 2) => return seen.touch.is_some() as i16,
        (0, 5, 0, 0) => return seen.stick_x,
        _ => {}
    }
    drop(seen);
    if device != 1 || port > 1 || id > 15 {
        return 0;
    }
    SEEN.lock().unwrap().buttons[port as usize][id as usize] as i16
}

fn cart() -> Vec<u8> {
    let rom = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/test-programs/zones.bin")).unwrap();
    let mut h = vec![0u8; 128];
    h[0] = 3;
    h[1..10].copy_from_slice(b"ATARI7800");
    h[49..53].copy_from_slice(&(rom.len() as u32).to_be_bytes());
    h[55] = 1;
    h[56] = 1;
    h[100..128].copy_from_slice(b"ACTUAL CART DATA STARTS HERE");
    h.extend(rom);
    h
}

fn start(values: &[(&str, &str)]) -> Vec<u8> {
    start_with(values, cart())
}

fn start_with(values: &[(&str, &str)], data: Vec<u8>) -> Vec<u8> {
    {
        let mut seen = SEEN.lock().unwrap();
        seen.keys.clear();
        seen.values = values.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        seen.audio = 0;
        seen.buttons = [[false; 16]; 2];
        seen.touch = None;
        seen.stick_x = 0;
    }
    retro_set_environment(env);
    retro_set_video_refresh(video);
    retro_set_audio_sample_batch(audio);
    retro_set_input_poll(poll);
    retro_set_input_state(input);
    retro_init();
    let info = RetroGameInfo { path: c"zones.a78".as_ptr(), data: data.as_ptr() as *const c_void, size: data.len(), meta: std::ptr::null() };
    assert!(unsafe { retro_load_game(&info) });
    data
}

fn run(frames: usize) {
    for _ in 0..frames {
        unsafe { retro_run() };
    }
}

#[test]
fn a_game_plays_with_its_picture_and_sound() {
    let _one = ONE.lock().unwrap();
    let _data = start(&[]);
    run(60);
    let seen = SEEN.lock().unwrap();
    assert_eq!(seen.size, (320, 224));
    // 60 frames at 59.958 a second: 48,034 samples at 48 kHz, give or take one.
    assert!((48_033..=48_035).contains(&seen.audio), "{} samples", seen.audio);
    // The test program's objects are on the picture: more than the background's colour.
    let mut colours: Vec<u32> = seen.picture.clone();
    colours.sort_unstable();
    colours.dedup();
    assert!(colours.len() >= 5, "{} colours", colours.len());
    assert!(seen.keys.iter().all(|k| k.starts_with("catari_")));
    assert_eq!(seen.keys.len(), continuum_atari::options::keys().len());
    assert!(seen.maps >= 7, "the memory map was published");
    drop(seen);
    retro_unload_game();
}

#[test]
fn whole_picture_shows_every_line_maria_draws() {
    let _one = ONE.lock().unwrap();
    let _data = start(&[("catari_overscan", "on")]);
    run(3);
    assert_eq!(SEEN.lock().unwrap().size, (320, 242));
    retro_unload_game();
}

#[test]
fn a_save_state_comes_back_exactly() {
    let _one = ONE.lock().unwrap();
    let _data = start(&[]);
    run(30);
    let size = retro_serialize_size();
    let mut state = vec![0u8; size];
    assert!(unsafe { retro_serialize(state.as_mut_ptr() as *mut c_void, size) });
    run(10);
    let after = SEEN.lock().unwrap().picture.clone();
    run(25);
    assert!(unsafe { retro_unserialize(state.as_ptr() as *const c_void, size) });
    run(10);
    assert_eq!(SEEN.lock().unwrap().picture, after, "the same ten frames after loading the state");
    retro_unload_game();
}

#[test]
fn reset_starts_the_game_again() {
    let _one = ONE.lock().unwrap();
    let _data = start(&[]);
    run(20);
    let first = SEEN.lock().unwrap().picture.clone();
    run(20);
    retro_reset();
    run(20);
    assert_eq!(SEEN.lock().unwrap().picture, first, "frame 20 after a reset is frame 20 of a fresh start");
    retro_unload_game();
}

#[test]
fn colours_change_without_a_restart() {
    let _one = ONE.lock().unwrap();
    let _data = start(&[]);
    run(5);
    let before = SEEN.lock().unwrap().picture.clone();
    {
        let mut seen = SEEN.lock().unwrap();
        seen.values = vec![("catari_palette".into(), "grey".into())];
        seen.changed = true;
    }
    run(1);
    let seen = SEEN.lock().unwrap();
    assert_ne!(seen.picture, before);
    assert!(seen.picture.iter().all(|&p| (p & 0xFF) * 0x010101 == p & 0xFFFFFF), "black and white");
    drop(seen);
    retro_unload_game();
}

/// A cartridge whose program shows a byte as the background colour, for ever: `code` leaves the
/// byte in A.
fn shows(code: &[u8]) -> Vec<u8> {
    let mut rom = vec![0u8; 0x8000];
    // sei / ldx #$FF / txs, then: code / sta $20 / jmp back.
    let mut p = vec![0x78, 0xA2, 0xFF, 0x9A];
    let back = 0x8000 + p.len() as u16;
    p.extend(code);
    p.extend([0x85, 0x20, 0x4C, back as u8, (back >> 8) as u8]);
    rom[..p.len()].copy_from_slice(&p);
    rom[0x7FFA..].copy_from_slice(&[0, 0x80, 0, 0x80, 0, 0x80]);
    rom
}

fn cheat(index: u32, on: bool, code: &str) {
    let c = CString::new(code).unwrap();
    unsafe { retro_cheat_set(index, on, c.as_ptr()) };
}

/// The colour in the middle of the picture.
fn middle() -> u32 {
    SEEN.lock().unwrap().picture[112 * 320 + 160]
}

#[test]
fn a_memory_code_holds_its_byte_until_it_is_switched_off() {
    let _one = ONE.lock().unwrap();
    let _data = start_with(&[], shows(&[0xAD, 0x85, 0x20]));
    run(3);
    let plain = middle();
    cheat(0, true, "2085:46");
    run(2);
    let cheated = middle();
    assert_ne!(cheated, plain);
    // The memory is really changed, and a code survives the console's reset.
    assert_eq!(unsafe { *(retro_get_memory_data(2) as *const u8).add(0x885) }, 0x46);
    retro_reset();
    run(3);
    assert_eq!(middle(), cheated);
    retro_cheat_reset();
    retro_reset();
    run(3);
    assert_eq!(middle(), plain);
    retro_unload_game();
}

#[test]
fn a_cartridge_code_changes_what_the_program_reads() {
    let _one = ONE.lock().unwrap();
    let _data = start_with(&[], shows(&[0xAD, 0x00, 0x90]));
    run(3);
    let plain = middle();
    cheat(0, true, "9000:46:01");
    run(2);
    assert_eq!(middle(), plain, "the byte there is 0, not 1");
    cheat(0, true, "9000:46:00");
    run(2);
    assert_ne!(middle(), plain);
    cheat(0, false, "9000:46:00");
    run(2);
    assert_eq!(middle(), plain);
    retro_cheat_reset();
    retro_unload_game();
}

/// The four direction lines of the first port, as the program sees them, as a colour.
fn port_a() -> Vec<u8> {
    shows(&[0xAD, 0x80, 0x02])
}

#[test]
fn dragging_on_the_picture_and_the_stick_roll_the_trak_ball() {
    let _one = ONE.lock().unwrap();
    let _data = start_with(&[("catari_port1", "trakball")], port_a());
    run(3);
    let still = SEEN.lock().unwrap().picture.clone();
    let bands = |p: &[u32]| (1..224).filter(|y| p[y * 320 + 160] != p[(y - 1) * 320 + 160]).count();
    assert_eq!(bands(&still), 0, "nothing moves by itself");
    // A finger put down moves nothing; dragged, it does.
    SEEN.lock().unwrap().touch = Some((0, 0));
    run(1);
    assert_eq!(bands(&SEEN.lock().unwrap().picture), 0);
    SEEN.lock().unwrap().touch = Some((4000, 0));
    run(1);
    assert!(bands(&SEEN.lock().unwrap().picture) >= 10, "{}", bands(&SEEN.lock().unwrap().picture));
    SEEN.lock().unwrap().touch = None;
    run(2);
    assert_eq!(bands(&SEEN.lock().unwrap().picture), 0);
    SEEN.lock().unwrap().stick_x = -0x7FFF;
    run(2);
    assert!(bands(&SEEN.lock().unwrap().picture) >= 3);
    retro_unload_game();
}

#[test]
fn a_tap_on_the_keypad_drawn_on_the_picture_presses_that_key() {
    let _one = ONE.lock().unwrap();
    // The first row picked (SWCHA $E0, its lines driven), then the first column read.
    let pick = [0xA9, 0xF0, 0x8D, 0x81, 0x02, 0xA9, 0xE0, 0x8D, 0x80, 0x02, 0xA5, 0x08];
    let _data = start_with(&[("catari_port1", "keypad")], shows(&pick));
    run(3);
    let up = SEEN.lock().unwrap().picture[320 * 10 + 300];
    let (x, y) = key_centre(0, 0);
    SEEN.lock().unwrap().touch = Some((x, y));
    run(2);
    assert_ne!(SEEN.lock().unwrap().picture[320 * 10 + 300], up, "key 1");
    let (x, y) = key_centre(0, 1);
    SEEN.lock().unwrap().touch = Some((x, y));
    run(2);
    assert_eq!(SEEN.lock().unwrap().picture[320 * 10 + 300], up, "key 2 is another column");
    // On the pad: up and left together are 1.
    {
        let mut seen = SEEN.lock().unwrap();
        seen.touch = None;
        seen.buttons[0][4] = true;
        seen.buttons[0][6] = true;
    }
    run(2);
    assert_ne!(SEEN.lock().unwrap().picture[320 * 10 + 300], up);
    retro_unload_game();
}

/// Where the first port's key is on the picture, in libretro's units.
fn key_centre(row: i32, col: i32) -> (i16, i16) {
    let (x, y) = continuum_atari::libretro::key_rect(0, row, col, 224);
    let to = |at: i32, size: i32| ((2 * at + 1) * 0x7FFF / size - 0x7FFF) as i16;
    (to(x + 14, 320), to(y + 12, 224))
}

#[test]
fn a_state_from_before_the_new_controllers_still_loads() {
    let _one = ONE.lock().unwrap();
    let _data = start(&[("catari_port1", "trakball")]);
    run(10);
    let mut state = vec![0u8; retro_serialize_size()];
    assert!(unsafe { retro_serialize(state.as_mut_ptr() as *mut c_void, state.len()) });
    run(10);
    let after = SEEN.lock().unwrap().picture.clone();
    // An older state ends where the machine does: cut the controllers' part off its length.
    let len = u64::from_le_bytes(state[..8].try_into().unwrap());
    let extra = continuum_atari::libretro::controllers_part(&state).expect("the controllers' part");
    state[..8].copy_from_slice(&(len - extra as u64).to_le_bytes());
    assert!(unsafe { retro_unserialize(state.as_ptr() as *const c_void, state.len()) });
    run(10);
    assert_eq!(SEEN.lock().unwrap().picture, after);
    // A damaged one is refused, and nothing changes.
    state[16..200].fill(0xFF);
    assert!(!unsafe { retro_unserialize(state.as_ptr() as *const c_void, state.len()) });
    run(1);
    retro_unload_game();
}

#[test]
fn a_tv_runs_fine_stripes_together_in_the_games_drawn_for_it() {
    let _one = ONE.lock().unwrap();
    let shown = |setting: &str, drawn_for_it: bool| {
        let mut data = cart();
        data[57] = if drawn_for_it { 0x02 } else { 0x00 };
        let _data = start_with(&[("catari_composite", setting)], data);
        run(20);
        let picture = SEEN.lock().unwrap().picture.clone();
        retro_unload_game();
        picture
    };
    let sharp = shown("off", true);
    let mixed: Vec<u32> = sharp
        .chunks_exact(320)
        .flat_map(|row| {
            (0..320usize).map(|x| {
                let (l, r) = (row[x.saturating_sub(1)], row[(x + 1).min(319)]);
                [16, 8, 0].map(|s| ((l >> s & 0xFF) + 2 * (row[x] >> s & 0xFF) + (r >> s & 0xFF) + 2) / 4 << s).iter().sum()
            })
        })
        .collect();
    assert_ne!(sharp, mixed);
    assert_eq!(shown("on", false), mixed);
    assert_eq!(shown("auto", true), mixed, "the header asks for it");
    assert_eq!(shown("auto", false), sharp);
}
