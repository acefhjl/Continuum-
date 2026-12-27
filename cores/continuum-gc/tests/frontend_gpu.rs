//! The libretro calls with the graphics chip, driven the way the app's engine drives them
//! (crates/emulator-bridge/src/gfx/vulkan_hw.rs): the core asks for Vulkan during
//! retro_load_game, the frontend calls context_reset inside that request, the core fetches the
//! interface, starts the GPU drawer after its picture check, and pictures still come back as
//! ordinary frames. The device is this machine's (SwiftShader here); without Vulkan the test says
//! so and passes. Its own file: libretro's state is per process.

#[path = "../src/gx/gpu/test_vulkan.rs"]
mod test_vulkan;

use ash::vk::Handle;
use continuum_gc::libretro::*;
use std::ffi::{c_char, c_void, CStr, CString};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Mutex;

#[repr(C)]
struct HwRenderCallback {
    context_type: u32,
    context_reset: Option<unsafe extern "C" fn()>,
    get_current_framebuffer: *const c_void,
    get_proc_address: *const c_void,
    depth: bool,
    stencil: bool,
    bottom_left_origin: bool,
    version_major: u32,
    version_minor: u32,
    cache_context: bool,
    context_destroy: Option<unsafe extern "C" fn()>,
    debug_context: bool,
}

#[repr(C)]
struct Interface {
    interface_type: u32,
    interface_version: u32,
    handle: *mut c_void,
    instance: *mut c_void,
    gpu: *mut c_void,
    device: *mut c_void,
    get_device_proc_addr: *const c_void,
    get_instance_proc_addr: *const c_void,
    queue: *mut c_void,
    queue_index: u32,
    set_image: *const c_void,
    get_sync_index: *const c_void,
    get_sync_index_mask: *const c_void,
    set_command_buffers: *const c_void,
    wait_sync_index: *const c_void,
    lock_queue: Option<unsafe extern "C" fn(*mut c_void)>,
    unlock_queue: Option<unsafe extern "C" fn(*mut c_void)>,
    set_signal_semaphore: *const c_void,
}

struct Shared(Interface);
// SAFETY: plain handles, only read.
unsafe impl Send for Shared {}

static IFACE: Mutex<Option<Box<Shared>>> = Mutex::new(None);
/// The picture settings: (key, value), and the last picture sent.
static SETTINGS: Mutex<Vec<(&str, &CStr)>> = Mutex::new(Vec::new());
static CHANGED: AtomicBool = AtomicBool::new(false);
static LAST: Mutex<(u32, u32, Vec<u32>)> = Mutex::new((0, 0, Vec::new()));
static HW_ASKED: AtomicBool = AtomicBool::new(false);
static RESETS: AtomicU32 = AtomicU32::new(0);
static LOCKS: AtomicU32 = AtomicU32::new(0);
static UNLOCKS: AtomicU32 = AtomicU32::new(0);
static DRAWING_CPU: AtomicBool = AtomicBool::new(false);
static FRAMES: AtomicU32 = AtomicU32::new(0);
static LOG: Mutex<Vec<String>> = Mutex::new(Vec::new());

unsafe extern "C" fn lock(_h: *mut c_void) {
    LOCKS.fetch_add(1, Ordering::SeqCst);
}
unsafe extern "C" fn unlock(_h: *mut c_void) {
    UNLOCKS.fetch_add(1, Ordering::SeqCst);
}

/// The core's log calls are printf-style with one string; on this machine (x86-64) a plain
/// three-argument function receives them the same way.
unsafe extern "C" fn log(_level: u32, _fmt: *const c_char, text: *const c_char) {
    LOG.lock().unwrap().push(CStr::from_ptr(text).to_string_lossy().into_owned());
}

unsafe extern "C" fn env(cmd: u32, data: *mut c_void) -> bool {
    match cmd {
        10 => true,
        // GET_LOG_INTERFACE.
        27 => {
            *(data as *mut *const c_void) = log as *const c_void;
            true
        }
        // GET_VARIABLE: the Drawing setting.
        15 => {
            let var = data as *mut [*const c_char; 2];
            let key = CStr::from_ptr((*var)[0]).to_str().unwrap();
            if let Some((_, value)) = SETTINGS.lock().unwrap().iter().find(|(k, _)| *k == key) {
                (*var)[1] = value.as_ptr();
                return true;
            }
            if CStr::from_ptr((*var)[0]).to_str() == Ok("cgc_drawing") {
                (*var)[1] = if DRAWING_CPU.load(Ordering::SeqCst) { c"cpu".as_ptr() } else { c"gpu".as_ptr() };
                return true;
            }
            false
        }
        // GET_VARIABLE_UPDATE.
        17 => {
            *(data as *mut bool) = CHANGED.swap(false, Ordering::SeqCst);
            true
        }
        // SET_HW_RENDER: Vulkan accepted, context_reset called inside the request (the app does
        // that when its device is ready, which it always is by the time a game starts).
        14 => {
            let cb = &mut *(data as *mut HwRenderCallback);
            assert_eq!(cb.context_type, 6, "Vulkan");
            HW_ASKED.store(true, Ordering::SeqCst);
            if IFACE.lock().unwrap().is_none() {
                return false;
            }
            RESETS.fetch_add(1, Ordering::SeqCst);
            (cb.context_reset.expect("a context_reset"))();
            true
        }
        // GET_HW_RENDER_INTERFACE.
        0x10029 => match IFACE.lock().unwrap().as_ref() {
            Some(i) => {
                *(data as *mut *const Interface) = &i.0;
                true
            }
            None => false,
        },
        _ => false,
    }
}
unsafe extern "C" fn video(d: *const c_void, w: u32, h: u32, _p: usize) {
    assert!(d as usize != usize::MAX, "pictures are ordinary frames, never the hardware frame marker");
    if !d.is_null() {
        *LAST.lock().unwrap() = (w, h, std::slice::from_raw_parts(d as *const u32, (w * h) as usize).to_vec());
    }
    FRAMES.fetch_add(1, Ordering::SeqCst);
}
unsafe extern "C" fn audio(_d: *const i16, n: usize) -> usize {
    n
}
unsafe extern "C" fn poll() {}
unsafe extern "C" fn input(_p: u32, _d: u32, _i: u32, _id: u32) -> i16 {
    0
}

/// What the program sends the graphics engine: a white triangle with a slanted edge over a black
/// screen (`gx::tests`' screen in pixels), copied to the TV picture at `TV`.
fn drawing() -> Vec<u8> {
    let mut b: Vec<u8> = Vec::new();
    let mut put = |op: u8, reg: u8, v: u32| {
        b.push(op);
        if op == 0x61 {
            b.extend((((reg as u32) << 24) | v).to_be_bytes());
        } else {
            b.push(reg);
            b.extend(v.to_be_bytes());
        }
    };
    for (r, v) in [(0x50, (1 << 9) | (1 << 13)), (0x60, 0), (0x70, 1 | (4 << 1) | (1 << 13) | (5 << 14)), (0x30, 0)] {
        put(0x08, r, v);
    }
    for (r, v) in [
        (0x20, (342 << 12) | 342), (0x21, ((342 + 639) << 12) | (342 + 527)), (0x59, 171 | (171 << 10)),
        (0x00, 1 << 4), (0x28, 0), (0xC0, (1 << 19) | 0xFFFA), (0xC1, (1 << 19) | (7 << 13) | (7 << 10) | (7 << 7) | (5 << 4)),
        (0xF6, 1 << 2), (0xF7, 2 | (3 << 2)), (0xF3, (7 << 16) | (7 << 19)), (0x40, 0), (0x41, 0x18), (0x43, 0),
        (0x53, 0x59_5000), (0x54, 0x15),
    ] {
        put(0x61, r, v);
    }
    let xf = |b: &mut Vec<u8>, addr: u32, v: &[u32]| {
        b.push(0x10);
        b.extend((((v.len() as u32 - 1) << 16) | addr).to_be_bytes());
        v.iter().for_each(|x| b.extend(x.to_be_bytes()));
    };
    let f = f32::to_bits;
    xf(&mut b, 0, &[1f32, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0].map(f));
    xf(&mut b, 0x1020, &[f(1.0 / 320.0), f(-1.0), f(-1.0 / 264.0), f(1.0), f(1.0), 0, 1]);
    xf(&mut b, 0x101A, &[320f32, -264.0, 16_777_215.0, 662.0, 606.0, 16_777_215.0].map(f));
    xf(&mut b, 0x1009, &[1]);
    xf(&mut b, 0x100E, &[1, 0, 1, 0]);
    xf(&mut b, 0x1018, &[0]);
    b.extend([0x90, 0, 3]);
    for (x, y) in [(0f32, 0f32), (400.0, 0.0), (0.0, 400.0)] {
        [x, y, -0.5].iter().for_each(|v| b.extend(v.to_be_bytes()));
        b.extend([255; 4]);
    }
    for (r, v) in [(0x49u32, 0u32), (0x4A, 639 | (479 << 10)), (0x4B, TV >> 5), (0x4D, 1280 >> 5), (0x52, (1 << 14) | 3)] {
        b.push(0x61);
        b.extend(((r << 24) | v).to_be_bytes());
    }
    b.resize(b.len().next_multiple_of(32), 0);
    b
}

const TV: u32 = 0x0040_0000;

/// Sets up the display (640x480, interlaced, at `TV`) and the drawing FIFO from a table of
/// addresses and values, sends `drawing()`, and stops.
fn program() -> std::path::PathBuf {
    let drawing = drawing();
    let table: Vec<u32> = [
        (0xCC00_2000, 0x0F06_0001), (0xCC00_2048, 0x2850_0000), (0xCC00_201C, 0x1000_0000 | (TV >> 5)), (0xCC00_2024, 0x1000_0000 | ((TV + 1280) >> 5)),
        // The processor's FIFO, and the command processor's (low half first): base, end, write and
        // read pointers; then reading and the link between the two.
        (0xCC00_300C, 0x0050_0000), (0xCC00_3010, 0x0053_FFE0), (0xCC00_3014, 0x0050_0000),
        (0xCC00_0020, 0x0000_0050), (0xCC00_0024, 0xFFE0_0053), (0xCC00_0030, 0), (0xCC00_0034, 0x0000_0050), (0xCC00_0038, 0x0000_0050),
        (0xCC00_0002, 0x0011_0000), (0, 0),
    ]
    .into_iter()
    .flat_map(|(a, v): (u32, u32)| [a, v])
    .collect();
    let code = 19u32;
    let (table_at, data_at) = (0x3100 + code * 4, 0x3100 + (code + table.len() as u32) * 4);
    let mut words: Vec<u32> = vec![
        0x3C80_8000, 0x6084_0000 | table_at, // r4: the table
        0x80A4_0000, 0x2C05_0000, 0x4182_0014, // each address, until 0,
        0x80C4_0004, 0x90C5_0000, 0x3884_0008, 0x4BFF_FFE8, // gets its value
        0x3C80_8000, 0x6084_0000 | data_at, 0x3CA0_CC01, // r4: the drawing; r5 - 0x8000: the write-gather pipe
        0x38C0_0000 | (drawing.len() as u32 / 4), 0x7CC9_03A6,
        0x80C4_0000, 0x90C5_8000, 0x3884_0004, 0x4200_FFF4, // sent a word at a time
        0x4800_0000,
    ];
    assert_eq!(words.len() as u32, code);
    words.extend(&table);
    words.extend(drawing.chunks_exact(4).map(|w| u32::from_be_bytes(w.try_into().unwrap())));
    let mut dol = vec![0u8; 0x100];
    dol[0..4].copy_from_slice(&0x100u32.to_be_bytes());
    dol[0x48..0x4C].copy_from_slice(&0x8000_3100u32.to_be_bytes());
    dol[0x90..0x94].copy_from_slice(&((words.len() * 4) as u32).to_be_bytes());
    dol[0xE0..0xE4].copy_from_slice(&0x8000_3100u32.to_be_bytes());
    dol.extend(words.iter().flat_map(|w| w.to_be_bytes()));
    let path = std::env::temp_dir().join(format!("continuum_gc_gpu_frontend_{}.dol", std::process::id()));
    std::fs::write(&path, dol).unwrap();
    path
}

fn logged(what: &str) -> bool {
    LOG.lock().unwrap().iter().any(|l| l.contains(what))
}

#[test]
fn the_graphics_chip_through_the_libretro_calls() {
    let Some(vk) = test_vulkan::vulkan() else {
        eprintln!("no Vulkan on this machine: the GPU drawer through libretro not tested");
        return;
    };
    let h = vk.handles;
    *IFACE.lock().unwrap() = Some(Box::new(Shared(Interface {
        interface_type: 0,
        interface_version: 5,
        handle: 0x1234 as *mut c_void,
        instance: h.instance.as_raw() as *mut c_void,
        gpu: h.physical.as_raw() as *mut c_void,
        device: h.device.as_raw() as *mut c_void,
        get_device_proc_addr: std::ptr::null(),
        get_instance_proc_addr: h.get_instance_proc_addr as *const c_void,
        queue: h.queue.as_raw() as *mut c_void,
        queue_index: h.queue_family,
        set_image: std::ptr::null(),
        get_sync_index: std::ptr::null(),
        get_sync_index_mask: std::ptr::null(),
        set_command_buffers: std::ptr::null(),
        wait_sync_index: std::ptr::null(),
        lock_queue: Some(lock),
        unlock_queue: Some(unlock),
        set_signal_semaphore: std::ptr::null(),
    })));
    let path = program();
    let cpath = CString::new(path.to_str().unwrap()).unwrap();
    retro_set_environment(env);
    retro_set_video_refresh(video);
    retro_set_audio_sample_batch(audio);
    retro_set_input_poll(poll);
    retro_set_input_state(input);
    retro_init();
    let info = RetroGameInfo { path: cpath.as_ptr(), data: std::ptr::null(), size: 0, meta: std::ptr::null() };
    assert!(unsafe { retro_load_game(&info) });
    assert!(HW_ASKED.load(Ordering::SeqCst), "the core asks for the graphics chip");
    for l in LOG.lock().unwrap().iter() {
        eprintln!("log: {l}");
    }
    assert!(logged("drawing on the graphics chip"), "the GPU drawer started after its picture check");
    assert!(LOCKS.load(Ordering::SeqCst) > 0 && LOCKS.load(Ordering::SeqCst) == UNLOCKS.load(Ordering::SeqCst), "submits hold the app's queue lock");
    for _ in 0..3 {
        retro_run();
    }
    assert_eq!(FRAMES.load(Ordering::SeqCst), 3);
    let size = retro_serialize_size();
    let mut buf = vec![0u8; size];
    assert!(unsafe { retro_serialize(buf.as_mut_ptr() as *mut c_void, size) });
    assert!(unsafe { retro_unserialize(buf.as_ptr() as *const c_void, size) });
    retro_run();
    assert!(!logged("stopped drawing"), "the graphics chip kept drawing");
    retro_unload_game();

    // Sharper and wide, drawn by either: the app is told the shape and the size, pictures come at
    // that size with finer edges, a state goes from one size to the other.
    let finer = |scale: u32| {
        let (w, h, px) = LAST.lock().unwrap().clone();
        assert_eq!((w, h), (640 * scale, 480 * scale));
        let at = |x: u32, y: u32| px[(y * w + x) as usize] & 0xFF_FFFF;
        assert!(at(100 * scale, 100 * scale) > 0xF0_F0F0 && at(500 * scale, 300 * scale) == 0, "{:06X} {:06X}", at(100 * scale, 100 * scale), at(500 * scale, 300 * scale));
        // Where the edge is on two neighbouring rows of one console line.
        let edge = |y: u32| (0..w).find(|x| at(*x, y) < 0x80_8080).unwrap();
        (edge(100 * scale), edge(100 * scale + scale - 1))
    };
    let geometry = || {
        let mut av = std::mem::MaybeUninit::<RetroSystemAvInfo>::zeroed();
        unsafe { retro_get_system_av_info(av.as_mut_ptr()) };
        let g = unsafe { av.assume_init() }.geometry;
        (g.base_width, g.base_height, g.max_width, g.max_height, g.aspect_ratio)
    };
    for drawing in [c"gpu", c"cpu"] {
        LOG.lock().unwrap().clear();
        *SETTINGS.lock().unwrap() = vec![("cgc_drawing", drawing), ("cgc_soft_picture", c"off")];
        assert!(unsafe { retro_load_game(&info) });
        assert_eq!(geometry(), (640, 480, 720, 576, 4.0 / 3.0));
        for _ in 0..3 {
            retro_run();
        }
        finer(1);
        retro_unload_game();

        LOG.lock().unwrap().clear();
        SETTINGS.lock().unwrap().extend([("cgc_sharpness", c"3"), ("cgc_screen_shape", c"16:9")]);
        assert!(unsafe { retro_load_game(&info) });
        assert_eq!(geometry(), (1920, 1440, 2160, 1728, 16.0 / 9.0));
        assert_eq!(logged("drawing on the graphics chip"), drawing == c"gpu");
        assert!(logged("sharpness 3x, 16:9"));
        for _ in 0..3 {
            retro_run();
        }
        let (a, b) = finer(3);
        assert_eq!(a - b, 2, "one step of the edge on each finer row");
        assert!(unsafe { retro_unserialize(buf.as_ptr() as *const c_void, size) });
        retro_run();
        SETTINGS.lock().unwrap().push(("cgc_colors", c"full"));
        CHANGED.store(true, Ordering::SeqCst);
        retro_run();
        assert!(!logged("stopped drawing"));
        retro_unload_game();
        SETTINGS.lock().unwrap().clear();
    }

    // The Drawing setting on the processor: no graphics chip asked for.
    LOG.lock().unwrap().clear();
    HW_ASKED.store(false, Ordering::SeqCst);
    DRAWING_CPU.store(true, Ordering::SeqCst);
    assert!(unsafe { retro_load_game(&info) });
    assert!(!HW_ASKED.load(Ordering::SeqCst));
    assert!(logged("drawing on the processor (the Drawing setting)"));
    retro_run();
    retro_unload_game();

    // An app without a graphics chip for the core: the processor draws.
    LOG.lock().unwrap().clear();
    DRAWING_CPU.store(false, Ordering::SeqCst);
    *IFACE.lock().unwrap() = None;
    assert!(unsafe { retro_load_game(&info) });
    assert!(logged("drawing on the processor: the app has no graphics chip"));
    retro_run();
    retro_unload_game();
    retro_deinit();
    drop(vk);
    let _ = std::fs::remove_file(path);
}
