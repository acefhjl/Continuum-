//! The game's working memory as the core shares it (libretro's system RAM): what achievements read
//! and the app's memory search looks through.
//!
//! RetroAchievements numbers an arcade game's memory by where FinalBurn Neo's libretro core keeps
//! it, not by the board's own addresses, so cArcade has to lay its memory out the same way or every
//! achievement would watch the wrong byte. The layouts below were measured, not read from its
//! source: a small Z80 program of ours fills each of the board's memories with its own addresses
//! (the low bytes in one run, the high bytes in another), and the nightly fbneo_libretro of
//! 27 December 2026 was run on it and its system RAM read back. The same program runs here.

use std::ffi::{c_void, CString};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;

use continuum_arcade::libretro::*;
use continuum_arcade::pacman_family::{jump_shot_decode, program as program_of, Family};
use continuum_arcade::sets::{self, Op};

static SERIAL: Mutex<()> = Mutex::new(());

const SYSTEM_RAM: u32 = 2;

/// (offset in the shared memory, the board's address, length).
type Piece = (usize, u16, usize);

struct Layout {
    sets: &'static [&'static str],
    size: usize,
    pieces: &'static [Piece],
    /// The board's column scrolls, kept a second time at 1800h (each column's even byte of the
    /// objects' memory): the address of the first.
    scrolls: Option<u16>,
    /// The watchdog's address, and whether a read (not a write) kicks it.
    watchdog: Option<(u16, bool)>,
}

const LAYOUTS: &[Layout] = &[
    Layout {
        sets: &["pacman", "mspacman", "mspacmab", "ponpoko", "crush", "maketrax", "lizwiz", "mschamp"],
        size: 0x1815,
        pieces: &[(0x0400, 0x4C00, 0x400), (0x1000, 0x5060, 0x10), (0x1010, 0x4400, 0x400), (0x1410, 0x4000, 0x400)],
        scrolls: None,
        watchdog: Some((0x50C0, false)),
    },
    // The Pac-Man board's relatives, from the list of memories in FinalBurn Neo's source,
    // which the measured layouts above follow too.
    Layout {
        sets: &["numcrash", "rocktrv2", "bigbucks", "crushs"],
        size: 0x1815,
        pieces: &[(0x0400, 0x4C00, 0x400), (0x1000, 0x5060, 0x10), (0x1010, 0x4400, 0x400), (0x1410, 0x4000, 0x400)],
        scrolls: None,
        watchdog: Some((0x50C0, false)),
    },
    Layout {
        sets: &["dremshpr", "vanvan", "superabc"],
        size: 0x1815,
        pieces: &[(0, 0x4800, 0x800), (0x1000, 0x5060, 0x10), (0x1010, 0x4400, 0x400), (0x1410, 0x4000, 0x400)],
        scrolls: None,
        watchdog: Some((0x50C0, false)),
    },
    Layout {
        sets: &["alibaba"],
        size: 0x1815,
        pieces: &[(0x0400, 0x4C00, 0x400), (0, 0x9000, 0x400), (0x1000, 0x5050, 0x10), (0x1010, 0x4400, 0x400), (0x1410, 0x4000, 0x400)],
        scrolls: None,
        watchdog: Some((0x5000, false)),
    },
    Layout {
        sets: &["pengo", "pengoj"],
        size: 0x1815,
        pieces: &[(0, 0x8800, 0x800), (0x1000, 0x9020, 0x10), (0x1010, 0x8400, 0x400), (0x1410, 0x8000, 0x400)],
        scrolls: None,
        watchdog: Some((0x9070, false)),
    },
    Layout {
        sets: &["jrpacman"],
        size: 0x1010,
        pieces: &[(0x0810, 0x4800, 0x800), (0, 0x5060, 0x10), (0x0010, 0x4000, 0x800)],
        scrolls: None,
        watchdog: Some((0x50C0, false)),
    },
    Layout {
        sets: &["galaxian", "pisces"],
        size: 0x1840,
        pieces: &[(0, 0x4000, 0x400), (0x1000, 0x5000, 0x400), (0x1400, 0x5800, 0x100)],
        scrolls: Some(0x5800),
        watchdog: Some((0x7800, true)),
    },
    Layout {
        sets: &["mooncrstuku"],
        size: 0x1840,
        pieces: &[(0, 0x8000, 0x400), (0x1000, 0x9000, 0x400), (0x1400, 0x9800, 0x100)],
        scrolls: Some(0x9800),
        watchdog: Some((0xB800, true)),
    },
    Layout {
        sets: &["kingball"],
        size: 0x1C40,
        pieces: &[(0, 0x8000, 0x400), (0x1000, 0x9000, 0x400), (0x1400, 0x9800, 0x100)],
        scrolls: Some(0x9800),
        watchdog: Some((0xB800, true)),
    },
    Layout {
        sets: &["jumpbug"],
        size: 0x1840,
        pieces: &[(0, 0x4000, 0x800), (0x1000, 0x4800, 0x400), (0x1400, 0x5000, 0x100)],
        scrolls: Some(0x5000),
        watchdog: None,
    },
    Layout {
        sets: &["scramble", "theend"],
        size: 0x1C40,
        pieces: &[(0, 0x4000, 0x800), (0x1000, 0x4800, 0x400), (0x1400, 0x5000, 0x100)],
        scrolls: Some(0x5000),
        watchdog: Some((0x7000, true)),
    },
    Layout {
        sets: &["scobra"],
        size: 0x1C40,
        pieces: &[(0, 0x8000, 0x800), (0x1000, 0x8800, 0x400), (0x1400, 0x9000, 0x100)],
        scrolls: Some(0x9000),
        watchdog: Some((0xB000, true)),
    },
    Layout {
        sets: &["amidar", "turtles"],
        size: 0x1C40,
        pieces: &[(0, 0x8000, 0x800), (0x1000, 0x9000, 0x400), (0x1400, 0x9800, 0x100)],
        scrolls: Some(0x9800),
        watchdog: Some((0xA800, true)),
    },
    Layout {
        // Its scrolls' two halves are crossed on the way (checked on their own below).
        sets: &["frogger"],
        size: 0x1C40,
        pieces: &[(0, 0x8000, 0x800), (0x1000, 0xA800, 0x400), (0x1400, 0xB000, 0x100)],
        scrolls: Some(0xB000),
        watchdog: Some((0x8800, true)),
    },
    Layout {
        sets: &["dkong", "radarscp"],
        size: 0x2314,
        pieces: &[(0, 0x6000, 0xC00), (0x1000, 0x7000, 0x400), (0x1B00, 0x7400, 0x400)],
        scrolls: None,
        watchdog: None,
    },
    Layout {
        // Measured on a build of FinalBurn Neo's libretro core made on 27 December 2026.
        sets: &["galaga", "gatsbee", "digdug"],
        size: 0x1400,
        pieces: &[(0, 0x8000, 0xC00), (0xC00, 0x9000, 0x400), (0x1000, 0x9800, 0x400)],
        scrolls: None,
        watchdog: Some((0x6830, false)),
    },
    Layout {
        // FinalBurn Neo shares no memory for this one (asked on 1 January 2027), so there is nothing to follow: its
        // memory as the Z80s see it.
        sets: &["bosco"],
        size: 0x1800,
        pieces: &[(0, 0x7800, 0x1800)],
        scrolls: None,
        watchdog: Some((0x6830, false)),
    },
    Layout {
        sets: &["xevious"],
        size: 0x5800,
        pieces: &[(0, 0x7800, 0x1000), (0x1800, 0x9000, 0x800), (0x2800, 0xA000, 0x800), (0x3800, 0xB000, 0x2000)],
        scrolls: None,
        watchdog: Some((0x6830, false)),
    },
    // The boards of two Z80s, measured on the nightly fbneo_libretro of 31 December 2026 (Power Surge's is Time
    // Pilot's too; its interrupt can't be switched off, so these programs don't run on it).
    Layout {
        sets: &["timeplt"],
        size: 0x1E00,
        pieces: &[(0, 0xA800, 0x800), (0x1400, 0xA400, 0x400), (0x1800, 0xA000, 0x400), (0x1C00, 0xB000, 0x100), (0x1D00, 0xB400, 0x100)],
        scrolls: None,
        watchdog: Some((0xC200, false)),
    },
    Layout {
        sets: &["pooyan"],
        size: 0x1600,
        pieces: &[(0x200, 0x8800, 0x800), (0, 0x9000, 0x100), (0x100, 0x9400, 0x100), (0xE00, 0x8000, 0x800)],
        scrolls: None,
        watchdog: Some((0xA000, false)),
    },
    Layout {
        sets: &["bombjack"],
        size: 0x1E00,
        pieces: &[(0, 0x8000, 0x1000), (0x1400, 0x9000, 0x800), (0x1C00, 0x9C00, 0x100), (0x1D20, 0x9820, 0x60)],
        scrolls: None,
        watchdog: Some((0xB003, true)),
    },
    Layout {
        sets: &["1942"],
        size: 0x2480,
        pieces: &[(0, 0xE000, 0x1000), (0x1800, 0xCC00, 0x80), (0x1880, 0xD000, 0xC00)],
        scrolls: None,
        watchdog: None,
    },
    Layout {
        sets: &["dkongjr"],
        size: 0x2314,
        pieces: &[(0, 0x6000, 0x1000), (0x1000, 0x7000, 0x400), (0x1B00, 0x7400, 0x400)],
        scrolls: None,
        watchdog: None,
    },
];

/// Fills each piece with its own addresses (the high bytes, or the low), then idles.
fn filler(l: &Layout, high: bool) -> Vec<u8> {
    let kick = |p: &mut Vec<u8>| {
        if let Some((a, read)) = l.watchdog {
            p.extend([if read { 0x3A } else { 0x32 }, a as u8, (a >> 8) as u8]);
        }
    };
    let mut p = vec![0xF3]; // di
    for &(_, at, len) in l.pieces {
        p.extend([0x21, at as u8, (at >> 8) as u8, 0x01, len as u8, (len >> 8) as u8]); // ld hl,at / ld bc,len
        let top = p.len();
        p.extend([if high { 0x7C } else { 0x7D }, 0x77, 0x23]); // ld a,h or l / ld (hl),a / inc hl
        kick(&mut p);
        p.extend([0x0B, 0x78, 0xB1]); // dec bc / ld a,b / or c
        let back = top as i32 - (p.len() as i32 + 2);
        p.extend([0x20, back as u8]); // jr nz,top
    }
    let top = p.len();
    kick(&mut p);
    let back = top as i32 - (p.len() as i32 + 2);
    p.extend([0x18, back as u8]); // jr top
    p
}

unsafe extern "C" fn env(cmd: u32, _d: *mut c_void) -> bool {
    cmd == 10
}
unsafe extern "C" fn video(_d: *const c_void, _w: u32, _h: u32, _p: usize) {}
unsafe extern "C" fn audio(_d: *const i16, n: usize) -> usize {
    n
}
unsafe extern "C" fn poll() {}
/// Player 1's buttons, by libretro's numbers.
static PAD: AtomicU32 = AtomicU32::new(0);

unsafe extern "C" fn input(port: u32, device: u32, _i: u32, id: u32) -> i16 {
    i16::from(port == 0 && device == 1 && id < 16 && PAD.load(Ordering::Relaxed) >> id & 1 != 0)
}

/// Loads `set` with `program` in its main processor's chips and everything else blank.
fn load(set: &str, program: &[u8]) {
    let spec = sets::find(set).unwrap();
    let mut chips: Vec<Vec<u8>> = spec.roms.iter().map(|r| vec![0u8; r.size as usize]).collect();
    for region in spec.regions.iter().filter(|r| r.tag == "maincpu") {
        let mut bytes = program.to_vec();
        bytes.resize(region.size, 0);
        if set == "mschamp" {
            // Champion Edition's second game: the same program.
            bytes.copy_within(..program.len(), 0x8000);
        }
        if set == "jrpacman" {
            // Its program's lines are crossed by turns; crossing them again undoes it.
            bytes = program_of(Family::JrPacman, None, &bytes, &[]).0;
            bytes.truncate(region.size);
        }
        if set == "shootbul" {
            for (a, b) in bytes[..0x4000].iter_mut().enumerate() {
                *b = (0..=255).find(|&v| jump_shot_decode(a, v) == *b).unwrap();
            }
        }
        for op in region.ops {
            if let Op::Load { rom, at, from, len } = *op {
                chips[rom][from..from + len].copy_from_slice(&bytes[at..at + len]);
            }
        }
    }
    let files: Vec<(String, Vec<u8>)> = spec.roms.iter().zip(chips).map(|(r, d)| (r.name.to_string(), d)).collect();
    let dir: PathBuf = std::env::temp_dir().join(format!("carcade-shared-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("{set}.zip"));
    let refs: Vec<(&str, &[u8])> = files.iter().map(|(n, d)| (n.as_str(), d.as_slice())).collect();
    let bytes = continuum_arcade::zip::write_stored(&refs);
    let cpath = CString::new(path.to_str().unwrap()).unwrap();
    let game = RetroGameInfo {
        path: cpath.as_ptr(),
        data: bytes.as_ptr().cast(),
        size: bytes.len(),
        meta: std::ptr::null(),
    };
    unsafe {
        retro_set_environment(env);
        retro_set_video_refresh(video);
        retro_set_audio_sample_batch(audio);
        retro_set_input_poll(poll);
        retro_set_input_state(input);
        assert!(retro_load_game(&game), "{set}: {}", last_log_line());
    }
}

fn run(frames: usize) {
    for _ in 0..frames {
        unsafe { retro_run() };
    }
}

fn shared() -> &'static mut [u8] {
    let (p, n) = (retro_get_memory_data(SYSTEM_RAM), retro_get_memory_size(SYSTEM_RAM));
    assert!(!p.is_null() && n > 0, "no working memory is shared");
    unsafe { std::slice::from_raw_parts_mut(p.cast(), n) }
}

#[test]
fn every_board_shares_its_memory_where_achievements_look_for_it() {
    let _turn = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    for l in LAYOUTS {
        for set in l.sets {
            for high in [false, true] {
                load(set, &filler(l, high));
                assert_eq!(retro_get_memory_size(SYSTEM_RAM), l.size, "{set}: there before the first frame");
                run(30);
                let m = shared();
                let of = |a: u16| if high { (a >> 8) as u8 } else { a as u8 };
                for &(offset, at, len) in l.pieces {
                    for i in 0..len {
                        assert_eq!(m[offset + i], of(at + i as u16), "{set}: {:04X}h at {:04X}h", at as usize + i, offset + i);
                    }
                }
                if let Some(first) = l.scrolls {
                    for i in 0..0x20u16 {
                        let mut want = of(first + 2 * i);
                        if *set == "frogger" {
                            want = want.rotate_left(4);
                        }
                        assert_eq!(m[0x1800 + usize::from(i)], want, "{set}: column {i}'s scroll");
                    }
                }
            }
        }
    }
    retro_unload_game();
    assert_eq!(retro_get_memory_size(SYSTEM_RAM), 0, "nothing is shared with no game");
}

/// What the app writes there (a memory search's result held at a value) reaches the board, stays
/// in a save state, and the memory stays where it is for as long as the game is open.
#[test]
fn a_byte_written_there_reaches_the_game() {
    let _turn = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // ld a,(4C00h) / ld (4C01h),a / ld (50C0h),a / jr back: copies one byte to the next, for ever.
    load("pacman", &[0x3A, 0x00, 0x4C, 0x32, 0x01, 0x4C, 0x32, 0xC0, 0x50, 0x18, 0xF5]);
    run(2);
    let at = shared().as_ptr();
    assert_eq!(shared()[0x400..0x402], [0, 0]);
    shared()[0x400] = 0x5A;
    run(1);
    assert_eq!(shared()[0x400..0x402], [0x5A, 0x5A]);

    // Written just before a save state is taken: it's in the state.
    shared()[0x400] = 0x33;
    let mut state = vec![0u8; retro_serialize_size()];
    assert!(unsafe { retro_serialize(state.as_mut_ptr().cast(), state.len()) });
    shared()[0x400] = 0x44;
    run(1);
    assert_eq!(shared()[0x401], 0x44);
    assert!(unsafe { retro_unserialize(state.as_ptr().cast(), state.len()) });
    assert_eq!(shared()[0x400..0x402], [0x33, 0x5A], "the state's memory shows at once");
    run(1);
    assert_eq!(shared()[0x400..0x402], [0x33, 0x33]);

    // Restart: the cabinet's memory is empty again, in the same place.
    retro_reset();
    assert_eq!(shared()[0x400..0x402], [0, 0]);
    assert_eq!(shared().as_ptr(), at);
    retro_unload_game();
}

fn cheat(index: u32, on: bool, code: &str) {
    let c = CString::new(code).unwrap();
    unsafe { retro_cheat_set(index, on, c.as_ptr()) };
}

/// Cheat codes (cheats.rs) on every board: one in memory is written before every frame, one in the
/// program is what the game reads there, both go when switched off, and both survive Restart.
#[test]
fn cheat_codes_reach_every_board() {
    let _turn = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    const AT: u16 = 0x0210;
    for l in LAYOUTS {
        for set in l.sets {
            // For ever: the program's byte at AT to the memory's second byte, and its first to its
            // third.
            let (offset, ram, _) = l.pieces[0];
            let ld = |op: u8, a: u16| [op, a as u8, (a >> 8) as u8];
            let mut p = vec![0xF3];
            p.extend(ld(0x3A, AT));
            p.extend(ld(0x32, ram + 1));
            p.extend(ld(0x3A, ram));
            p.extend(ld(0x32, ram + 2));
            if let Some((a, read)) = l.watchdog {
                p.extend(ld(if read { 0x3A } else { 0x32 }, a));
            }
            p.extend([0x18, (-(p.len() as i32) - 1) as u8]); // jr to the first ld
            p.resize(usize::from(AT), 0);
            p.push(0x77);
            load(set, &p);
            let see = |frames| {
                run(frames);
                [shared()[offset + 1], shared()[offset + 2]]
            };
            assert_eq!(see(3), [0x77, 0], "{set}: no codes");
            cheat(0, true, &format!("{ram:04X}:5A+{AT:X}:22"));
            assert_eq!(see(1), [0x22, 0x5A], "{set}: a code in each");
            shared()[offset] = 0x01;
            assert_eq!(see(1), [0x22, 0x5A], "{set}: held");
            retro_reset();
            assert_eq!(see(3), [0x22, 0x5A], "{set}: kept across Restart");

            // Off: the program is its own again, and the memory is the game's to change.
            cheat(0, false, "");
            shared()[offset] = 0x01;
            assert_eq!(see(1), [0x77, 0x01], "{set}: off");

            // The compare byte, right and wrong, and two codes at one address.
            cheat(1, true, &format!("{AT:X}?76:22+{ram:X}?02:22"));
            assert_eq!(see(1), [0x77, 0x01], "{set}: another byte is there");
            cheat(1, true, &format!("maincpu.mb@{AT:X}=22"));
            cheat(3, true, &format!("{AT:X}?22:33 + {ram:X}?01:44"));
            assert_eq!(see(1), [0x33, 0x44], "{set}: the byte is there");
            // Neither memory nor program, or no code at all: nothing.
            cheat(4, true, "not a code");
            if let Some((a, _)) = l.watchdog {
                cheat(5, true, &format!("{a:X}:00"));
            }
            assert_eq!(see(1), [0x33, 0x44], "{set}");
            retro_cheat_reset();
            shared()[offset] = 0x02;
            assert_eq!(see(1), [0x77, 0x02], "{set}: all off");
        }
    }

    // A code doesn't follow into the next game.
    load("pacman", &[0x3A, 0x00, 0x4C, 0x32, 0x01, 0x4C, 0x32, 0xC0, 0x50, 0x18, 0xF5]);
    cheat(0, true, "4C00:5A");
    run(1);
    assert_eq!(shared()[0x401], 0x5A);
    load("pacman", &[0x3A, 0x00, 0x4C, 0x32, 0x01, 0x4C, 0x32, 0xC0, 0x50, 0x18, 0xF5]);
    run(1);
    assert_eq!(shared()[0x401], 0);
    retro_unload_game();
    cheat(0, true, "4C00:5A");
    retro_cheat_reset();
}

/// Two cabinets whose controls the board makes from the buttons: Pengo's coin switch, which closes
/// for a moment however long the button is held, and Shoot the Bull's trackball, which the
/// direction pad rolls.
#[test]
fn pengos_coin_and_shoot_the_bulls_ball() {
    let _turn = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (select, up, down, left, right) = (1u32 << 2, 1 << 4, 1 << 5, 1 << 6, 1 << 7);
    let press = |b: u32| PAD.store(b, Ordering::Relaxed);
    // For ever: IN0 to the memory's first byte, IN1 to its second.
    let copier = |in0: u16, in1: u16, ram: u16, watchdog: u16| {
        let ld = |op: u8, a: u16| [op, a as u8, (a >> 8) as u8];
        let mut p = vec![0xF3];
        for (op, a) in [(0x3A, in0), (0x32, ram), (0x3A, in1), (0x32, ram + 1), (0x32, watchdog)] {
            p.extend(ld(op, a));
        }
        p.extend([0x18, (-(p.len() as i32) - 1) as u8]);
        p
    };

    press(0);
    load("pengo", &copier(0x90C0, 0x9080, 0x8800, 0x9070));
    run(2);
    let rest = shared()[0];
    press(select);
    let held: Vec<bool> = (0..6).map(|_| { run(1); shared()[0] != rest }).collect();
    assert_eq!(held, [true, true, false, false, false, false], "one short coin");
    press(0);
    run(1);
    press(select);
    run(1);
    assert_ne!(shared()[0], rest, "and another when it's pressed again");

    press(0);
    load("shootbul", &copier(0x5000, 0x5040, 0x4C00, 0x50C0));
    run(2);
    let at = || (shared()[0x400] & 0x0F, shared()[0x401] & 0x0F);
    let start = at();
    let rolled = |buttons: u32| {
        let from = at();
        press(buttons);
        run(1);
        press(0);
        run(1);
        ((at().0.wrapping_sub(from.0)) & 0x0F, (at().1.wrapping_sub(from.1)) & 0x0F)
    };
    assert_eq!(rolled(right), (3, 0));
    assert_eq!(rolled(up), (0, 3));
    assert_eq!(rolled(left), (13, 0));
    assert_eq!(rolled(down), (0, 13));
    assert_eq!(at(), start, "back where it began");
    retro_unload_game();
}
