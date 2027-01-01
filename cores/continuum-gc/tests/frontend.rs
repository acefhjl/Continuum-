//! The libretro entry points driven the way the app's engine drives them: load our own test
//! DOL from a path, ask about JIT, run frames, get pictures, save and load a state.

use continuum_gc::libretro::*;
use std::ffi::{c_void, CString};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};

static FRAMES: AtomicU32 = AtomicU32::new(0);
static LAST_W: AtomicU32 = AtomicU32::new(0);
static JIT_ASKED: AtomicBool = AtomicBool::new(false);
static READOUT_DECLARED: AtomicBool = AtomicBool::new(false);
static READOUT_ON: AtomicBool = AtomicBool::new(false);
static READOUT_CHANGED: AtomicBool = AtomicBool::new(false);
static CONTROLLERS_DECLARED: AtomicBool = AtomicBool::new(false);
static INPUTS_DECLARED: AtomicBool = AtomicBool::new(false);
static INPUT_PORTS: AtomicU32 = AtomicU32::new(0);
static RUMBLE_PORTS: AtomicU32 = AtomicU32::new(0);
/// Memory-card choices returned to the core: 0 means an empty slot.
static CARD_A_BLOCKS: AtomicU32 = AtomicU32::new(251);
static CARD_B_BLOCKS: AtomicU32 = AtomicU32::new(0);
/// Where the core said main memory is.
static MEM1: AtomicUsize = AtomicUsize::new(0);
/// The picture's pixel at (6, 4): white where the read-out's first letter is.
static CORNER: AtomicU32 = AtomicU32::new(0);

#[repr(C)]
struct Definition {
    key: *const std::ffi::c_char,
    rest: [*const std::ffi::c_char; 5],
    values: [[*const std::ffi::c_char; 2]; 128],
    default: *const std::ffi::c_char,
}

#[repr(C)]
struct RumbleInterface {
    set_rumble_state: Option<unsafe extern "C" fn(u32, u32, u16) -> bool>,
}

unsafe extern "C" fn rumble(port: u32, _effect: u32, strength: u16) -> bool {
    if port >= 4 {
        return false;
    }
    let bit = 1 << port;
    if strength == 0 {
        RUMBLE_PORTS.fetch_and(!bit, Ordering::SeqCst);
    } else {
        RUMBLE_PORTS.fetch_or(bit, Ordering::SeqCst);
    }
    true
}

unsafe extern "C" fn env(cmd: u32, data: *mut c_void) -> bool {
    match cmd {
        10 => true,
        11 => {
            INPUTS_DECLARED.store(true, Ordering::SeqCst);
            true
        }
        23 => {
            (*(data as *mut RumbleInterface)).set_rumble_state = Some(rumble);
            true
        }
        35 => {
            CONTROLLERS_DECLARED.store(true, Ordering::SeqCst);
            true
        }
        // SET_CORE_OPTIONS_V2: look for the speed read-out among the definitions.
        67 => {
            let mut d = *(data as *const *const Definition).add(1);
            while !(*d).key.is_null() {
                if std::ffi::CStr::from_ptr((*d).key).to_str() == Ok("cgc_speed_readout") {
                    READOUT_DECLARED.store(true, Ordering::SeqCst);
                }
                d = d.add(1);
            }
            true
        }
        // GET_VARIABLE.
        15 => {
            let var = data as *mut [*const std::ffi::c_char; 2];
            let key = std::ffi::CStr::from_ptr((*var)[0]).to_str().unwrap_or_default();
            if key == "cgc_speed_readout" {
                (*var)[1] = if READOUT_ON.load(Ordering::SeqCst) { c"on".as_ptr() } else { c"off".as_ptr() };
                return true;
            }
            let blocks = match key {
                "cgc_memory_card_a" => CARD_A_BLOCKS.load(Ordering::SeqCst),
                "cgc_memory_card_b" => CARD_B_BLOCKS.load(Ordering::SeqCst),
                _ => return false,
            };
            (*var)[1] = match blocks {
                59 => c"59".as_ptr(),
                251 => c"251".as_ptr(),
                1019 => c"1019".as_ptr(),
                _ => c"empty".as_ptr(),
            };
            true
        }
        // GET_VARIABLE_UPDATE.
        17 => {
            *(data as *mut bool) = READOUT_CHANGED.swap(false, Ordering::SeqCst);
            true
        }
        // SET_MEMORY_MAPS: main memory, whole, at the console's own address.
        0x10024 => {
            let map = &*(data as *const continuum_gc::memory_map::Map);
            assert_eq!(map.num_descriptors, 1);
            let d = &*map.descriptors;
            assert_eq!((d.start, d.len), (0x8000_0000, 24 << 20));
            MEM1.store(d.ptr as usize, Ordering::SeqCst);
            true
        }
        74 => {
            JIT_ASKED.store(true, Ordering::SeqCst);
            *(data as *mut bool) = false;
            true
        }
        _ => false,
    }
}
unsafe extern "C" fn video(d: *const c_void, w: u32, _h: u32, _p: usize) {
    FRAMES.fetch_add(1, Ordering::SeqCst);
    // Null is libretro's "same picture as last time" (the core sends it when the TV picture
    // did not change); the corner is then whatever it was.
    if d.is_null() {
        return;
    }
    CORNER.store(*(d as *const u32).add(4 * w as usize + 6), Ordering::SeqCst);
    LAST_W.store(w, Ordering::SeqCst);
}
unsafe extern "C" fn audio(_d: *const i16, n: usize) -> usize {
    n
}
unsafe extern "C" fn poll() {}
unsafe extern "C" fn input(p: u32, _d: u32, _i: u32, _id: u32) -> i16 {
    if p < 4 {
        INPUT_PORTS.fetch_or(1 << p, Ordering::SeqCst);
    }
    0
}

#[test]
fn loads_runs_and_saves_through_the_libretro_calls() {
    // The smallest program: turn the display on (640 wide) and hang.
    let words: Vec<u32> = vec![
        0x3C60_CC00, // lis r3, 0xCC00
        0x6063_2000, // ori r3, r3, 0x2000
        0x3880_0F06, // li r4, (240 << 4) | 6
        0xB083_0000, // sth r4, 0(r3)
        0x3880_2850, // li r4, (40 << 8) | 80
        0xB083_0048, // sth r4, 0x48(r3)
        0x3880_0005, // li r4, 5
        0xB083_0002, // sth r4, 2(r3)
        0x3CA0_CC00, // lis r5, 0xCC00
        0x60A5_6400, // ori r5, r5, 0x6400 (controller registers)
        0x38C0_0001, // li r6, 1 (motor on)
        0x90C5_0000, // stw r6, 0(r5), player 1
        0x90C5_000C, // stw r6, 12(r5), player 2
        0x90C5_0018, // stw r6, 24(r5), player 3
        0x90C5_0024, // stw r6, 36(r5), player 4
        0x4800_0000, // b .
    ];
    let mut dol = vec![0u8; 0x100];
    dol[0..4].copy_from_slice(&0x100u32.to_be_bytes());
    dol[0x48..0x4C].copy_from_slice(&0x8000_3100u32.to_be_bytes());
    dol[0x90..0x94].copy_from_slice(&((words.len() * 4) as u32).to_be_bytes());
    dol[0xE0..0xE4].copy_from_slice(&0x8000_3100u32.to_be_bytes());
    dol.extend(words.iter().flat_map(|w| w.to_be_bytes()));
    let path = std::env::temp_dir().join("continuum_gc_frontend_test.dol");
    std::fs::write(&path, dol).unwrap();
    let cpath = CString::new(path.to_str().unwrap()).unwrap();

    retro_set_environment(env);
    retro_set_video_refresh(video);
    retro_set_audio_sample_batch(audio);
    retro_set_input_poll(poll);
    retro_set_input_state(input);
    retro_init();
    let info = RetroGameInfo { path: cpath.as_ptr(), data: std::ptr::null(), size: 0, meta: std::ptr::null() };
    assert!(unsafe { retro_load_game(&info) });
    assert_eq!(retro_get_memory_size(0), 2 << 20, "old .srm files still fit slot A by default");
    assert!(!retro_get_memory_data(0).is_null());
    assert_eq!(retro_get_memory_size(0x5C01), 0, "slot B stays empty by default");
    assert!(retro_get_memory_data(0x5C01).is_null());
    // The game's memory: the same bytes through the map and as system RAM, as the console has
    // them (the program's first instruction, most significant byte first).
    let mem1 = MEM1.load(Ordering::SeqCst);
    assert!(mem1 != 0, "the memory map was published");
    assert_eq!((retro_get_memory_data(2) as usize, retro_get_memory_size(2)), (mem1, 24 << 20));
    let word = |at: usize| unsafe { std::ptr::read((mem1 + at) as *const [u8; 4]) };
    assert_eq!(word(0x3100), 0x3C60_CC00u32.to_be_bytes());
    assert_eq!(retro_get_memory_size(0x5C03), 0, "a program has no disc to be known by");
    assert!(JIT_ASKED.load(Ordering::SeqCst), "the core asks the engine about JIT");
    assert!(!JIT_ALLOWED.load(Ordering::SeqCst));
    for _ in 0..3 {
        retro_run();
    }
    assert_eq!(FRAMES.load(Ordering::SeqCst), 3);
    assert_eq!(LAST_W.load(Ordering::SeqCst), 640);
    assert!(CONTROLLERS_DECLARED.load(Ordering::SeqCst), "four controller ports were declared");
    assert!(INPUTS_DECLARED.load(Ordering::SeqCst), "controller inputs were named");
    assert_eq!(INPUT_PORTS.load(Ordering::SeqCst) & 0xF, 0xF, "all four players are read");
    assert_eq!(RUMBLE_PORTS.load(Ordering::SeqCst) & 0xF, 0xF, "all four motors reach the frontend");
    retro_set_controller_port_device(2, 0);
    assert_eq!(RUMBLE_PORTS.load(Ordering::SeqCst) & 4, 0, "unplugging player 3 stops its motor");
    retro_set_controller_port_device(2, 1);
    // The speed read-out: declared, off by default, drawn in the corner once switched on.
    assert!(READOUT_DECLARED.load(Ordering::SeqCst), "the speed read-out option is declared");
    assert_ne!(CORNER.load(Ordering::SeqCst), 0x00FF_FFFF);
    READOUT_ON.store(true, Ordering::SeqCst);
    READOUT_CHANGED.store(true, Ordering::SeqCst);
    retro_run();
    assert_eq!(CORNER.load(Ordering::SeqCst), 0x00FF_FFFF, "the read-out's first letter");
    READOUT_ON.store(false, Ordering::SeqCst);
    READOUT_CHANGED.store(true, Ordering::SeqCst);
    retro_run();
    assert_ne!(CORNER.load(Ordering::SeqCst), 0x00FF_FFFF, "gone again");
    // Typed codes: one that is on holds its byte, one that is off or switched off does nothing.
    let code = |index, on, text: &str| unsafe { retro_cheat_set(index, on, CString::new(text).unwrap().as_ptr()) };
    code(0, true, "80123456:63");
    code(1, false, "80123457:63");
    retro_run();
    assert_eq!(word(0x12_3454), [0, 0, 0x63, 0]);
    unsafe { std::ptr::write((mem1 + 0x12_3454) as *mut [u8; 4], [0; 4]) };
    retro_run();
    assert_eq!(word(0x12_3454), [0, 0, 0x63, 0], "held");
    retro_cheat_reset();
    unsafe { std::ptr::write((mem1 + 0x12_3454) as *mut [u8; 4], [0; 4]) };
    retro_run();
    assert_eq!(word(0x12_3454), [0; 4], "switched off");
    let size = retro_serialize_size();
    // A GameCube's states leave out the Wii's 64 MB of MEM2.
    assert!(size < 64 << 20, "GameCube state room {size}");
    let mut buf = vec![0u8; size];
    assert!(unsafe { retro_serialize(buf.as_mut_ptr() as *mut c_void, size) });
    retro_run();
    // Loading a state puts memory back in the same place.
    unsafe { std::ptr::write((mem1 + 0x3100) as *mut [u8; 4], [0; 4]) };
    assert!(unsafe { retro_unserialize(buf.as_ptr() as *const c_void, size) });
    assert_eq!(retro_get_memory_data(2) as usize, mem1);
    assert_eq!(word(0x3100), 0x3C60_CC00u32.to_be_bytes());
    retro_unload_game();
    assert_eq!(RUMBLE_PORTS.load(Ordering::SeqCst) & 0xF, 0, "unloading stops every motor");

    // Capacity choices apply on the next start, independently for both slots.
    CARD_A_BLOCKS.store(59, Ordering::SeqCst);
    CARD_B_BLOCKS.store(1019, Ordering::SeqCst);
    assert!(unsafe { retro_load_game(&info) });
    assert_eq!(retro_get_memory_size(0), 512 << 10);
    assert_eq!(retro_get_memory_size(0x5C01), 8 << 20);
    assert!(!retro_get_memory_data(0x5C01).is_null());
    retro_unload_game();
    CARD_A_BLOCKS.store(1019, Ordering::SeqCst);
    CARD_B_BLOCKS.store(251, Ordering::SeqCst);
    assert!(unsafe { retro_load_game(&info) });
    assert_eq!(retro_get_memory_size(0), 8 << 20);
    assert_eq!(retro_get_memory_size(0x5C01), 2 << 20);
    retro_unload_game();
    retro_deinit();
    let missing = CString::new("/nonexistent/game.iso").unwrap();
    let bad = RetroGameInfo { path: missing.as_ptr(), data: std::ptr::null(), size: 0, meta: std::ptr::null() };
    assert!(!unsafe { retro_load_game(&bad) });
}
