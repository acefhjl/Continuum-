//! What the tests of the two-Z80 boards share (Time Pilot, Power Surge, Pooyan, Bomb Jack, 1942): cArcade's own
//! test programs (test-programs/z80_pair) laid out as MAME's sets, the inputs each run presses, running a
//! program on cArcade's board and on MAME, and the reference files MAME's runs left in
//! tests/references/z80_pair.
//!
//! No set here holds anything of Konami's, Tehkan's or Capcom's: the tiles, sprites, maps and PROMs are
//! pseudo-random numbers (`junk`).
//!
//! A frame is VBLANK to VBLANK, as `Z80Pair::run_frame` runs it: our frame n is MAME's snapshot at frame
//! notifier n - 1.

#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use continuum_arcade::z80_pair::{self, Ports, Roms, Variant, Z80Pair};

use crate::measure::{self, Measure};

pub const W: usize = z80_pair::WIDTH;
pub const H: usize = z80_pair::HEIGHT;

pub fn crate_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

pub fn program_file(name: &str) -> Vec<u8> {
    let p = crate_dir().join("test-programs/z80_pair").join(name);
    fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

/// Something the test does to the inputs at the start of a frame: bits of a port (its place in `Ports`) change
/// over, as a button pressed or let go does.
#[derive(Clone, Copy, Debug)]
pub enum Event {
    Buttons(usize, u8),
    Dip(usize, u8, u8),
}

pub struct Case {
    pub name: &'static str,
    /// test-programs/z80_pair/<program>.bin and the sound board's.
    pub program: &'static str,
    pub player: &'static str,
    pub set: &'static str,
    pub variant: Variant,
    pub frames: u32,
    pub events: Vec<(u32, Event)>,
    /// MAME's ports at rest (factory switches).
    pub ports: Ports,
    /// The sound is compared too, over these stretches of frames (first, last).
    pub sound: Vec<(u32, u32)>,
}

fn port_tags(v: Variant) -> [&'static str; 5] {
    match v {
        Variant::BombJack => [":P1", ":P2", ":SYSTEM", ":SW1", ":SW2"],
        Variant::C1942 => [":SYSTEM", ":P1", ":P2", ":DSWA", ":DSWB"],
        _ => [":IN0", ":IN1", ":IN2", ":DSW0", ":DSW1"],
    }
}

fn case(name: &'static str, program: &'static str, set: &'static str, frames: u32) -> Case {
    let (variant, player, ports) = match set {
        "timeplt" => (Variant::TimePilot, "tpplayer", [0xFF, 0xFF, 0xFF, 0xFF, 0x4B]),
        "psurge" => (Variant::PowerSurge, "tpplayer", [0xFF, 0xFF, 0xFF, 0xFF, 0x7F]),
        "pooyan" => (Variant::Pooyan, "tpplayer", [0xFF, 0xFF, 0xFF, 0xFF, 0x7B]),
        "bombjack" => (Variant::BombJack, "bjplayer", [0, 0, 0xF0, 0xC0, 0x50]),
        "1942" => (Variant::C1942, "c42player", [0xFF, 0xFF, 0xFF, 0xF7, 0xFF]),
        other => panic!("no board for {other}"),
    };
    Case { name, program, player, set, variant, frames, events: Vec::new(), ports, sound: Vec::new() }
}

pub fn cases() -> Vec<Case> {
    use Event::*;
    let konami = || {
        vec![
            (12, Buttons(0, 0x09)),
            (16, Buttons(1, 0x14)),
            (20, Buttons(1, 0x04)),
            (22, Buttons(2, 0x18)),
            (24, Dip(3, 0x0F, 0x0A)),
            (26, Dip(4, 0x70, 0x20)),
            (28, Dip(4, 0x80, 0x80)),
            (45, Buttons(0, 0x08)),
        ]
    };
    let tehkan = vec![
        (12, Buttons(2, 0x05)),
        (16, Buttons(0, 0x15)),
        (20, Buttons(0, 0x04)),
        (22, Buttons(1, 0x1A)),
        (24, Dip(3, 0x0C, 0x08)),
        (26, Dip(4, 0x60, 0x20)),
        (45, Buttons(2, 0x04)),
    ];
    let capcom = vec![
        (12, Buttons(0, 0x81)),
        (16, Buttons(1, 0x15)),
        (20, Buttons(1, 0x04)),
        (22, Buttons(2, 0x2A)),
        (24, Dip(3, 0x30, 0x20)),
        (26, Dip(4, 0x60, 0x40)),
        (45, Buttons(0, 0x80)),
    ];
    let eight = || (0..8).map(|n| (n * 32 + 13, n * 32 + 31)).collect::<Vec<_>>();
    vec![
        case("tpvideo", "tpvideo", "timeplt", 200),
        Case { events: konami(), ..case("tpio", "tpio", "timeplt", 290) },
        Case { sound: eight(), ..case("tpmusic", "tpmusic", "timeplt", 258) },
        case("psvideo", "tpvideo", "psurge", 80),
        Case { events: konami()[..4].to_vec(), ..case("psio", "tpio", "psurge", 60) },
        case("pyvideo", "pyvideo", "pooyan", 200),
        Case { events: konami(), ..case("pyio", "pyio", "pooyan", 290) },
        Case { sound: eight(), ..case("pymusic", "pymusic", "pooyan", 258) },
        case("bjvideo", "bjvideo", "bombjack", 200),
        Case { events: tehkan, ..case("bjio", "bjio", "bombjack", 120) },
        Case { sound: eight(), ..case("bjmusic", "bjmusic", "bombjack", 258) },
        case("c42video", "c42video", "1942", 200),
        Case { events: capcom, ..case("c42io", "c42io", "1942", 80) },
        Case { sound: eight(), ..case("c42music", "c42music", "1942", 258) },
    ]
}

// ---- The sets' files ------------------------------------------------------------------------

/// Pseudo-random bytes, so any mistake in how a board unpacks them shows in the picture.
pub fn junk(seed: u32, len: usize) -> Vec<u8> {
    let mut s = seed;
    (0..len)
        .map(|_| {
            s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (s >> 24) as u8
        })
        .collect()
}

/// A lookup table of four bits: junk, with a good share of colour 0 and the first colour all of it.
fn table(seed: u32, len: usize) -> Vec<u8> {
    let pick = junk(seed + 1, len);
    junk(seed, len).iter().enumerate().map(|(i, v)| if i < 16 || pick[i] & 3 == 0 { 0 } else { v & 15 }).collect()
}

/// 1942's interrupt PROM: the main Z80's RST 8 on line 109 and on lines 3 and 259 (the PROM has 256), RST 10h at
/// VBLANK, and the sound's four times a frame.
fn irq_prom() -> Vec<u8> {
    let mut p = vec![0; 0x100];
    (p[109], p[3], p[240]) = (0x09, 0x0D, 0x0A);
    (p[60], p[130], p[200]) = (4, 4, 4);
    p
}

/// One region of a set: MAME's file names and sizes, in order, and the bytes they hold together.
struct Region {
    files: &'static [(&'static str, usize)],
    bytes: Vec<u8>,
}

fn grown(mut v: Vec<u8>, len: usize) -> Vec<u8> {
    v.resize(len, 0);
    v
}

/// A set's chips by region: the program, the sound program, then the letters, tiles, sprites, maps, PROMs and
/// interrupt PROM, as `Roms` has them.
fn regions(case: &Case) -> Vec<Region> {
    let main = program_file(&format!("{}.bin", case.program));
    let sound = program_file(&format!("{}.bin", case.player));
    let r = |files: &'static [(&'static str, usize)], bytes: Vec<u8>| {
        assert_eq!(files.iter().map(|f| f.1).sum::<usize>(), bytes.len());
        Region { files, bytes }
    };
    let none = || r(&[], vec![]);
    let konami_proms = || [junk(3, 0x20), junk(13, 0x20), table(4, 0x100), table(6, 0x100)].concat();
    match case.set {
        "timeplt" => vec![
            r(&[("tm1", 0x2000), ("tm2", 0x2000), ("tm3", 0x2000)], grown(main, 0x6000)),
            r(&[("tm7", 0x1000)], sound),
            r(&[("tm6", 0x2000)], junk(1, 0x2000)),
            none(),
            r(&[("tm4", 0x2000), ("tm5", 0x2000)], junk(2, 0x4000)),
            none(),
            r(&[("timeplt.b4", 0x20), ("timeplt.b5", 0x20), ("timeplt.e9", 0x100), ("timeplt.e12", 0x100)], konami_proms()),
            none(),
        ],
        "psurge" => vec![
            r(&[("p1", 0x2000), ("p2", 0x2000), ("p3", 0x2000)], grown(main, 0x6000)),
            r(&[("p6", 0x1000), ("p7", 0x1000)], grown(sound, 0x2000)),
            r(&[("p4", 0x2000)], junk(1, 0x2000)),
            none(),
            r(&[("p5", 0x2000), ("tm5", 0x2000)], junk(2, 0x4000)),
            none(),
            r(&[("timeplt.b4", 0x20), ("timeplt.b5", 0x20), ("timeplt.e9", 0x100), ("timeplt.e12", 0x100)], konami_proms()),
            none(),
        ],
        "pooyan" => vec![
            r(&[("1.4a", 0x2000), ("2.5a", 0x2000), ("3.6a", 0x2000), ("4.7a", 0x2000)], grown(main, 0x8000)),
            r(&[("xx.7a", 0x1000), ("xx.8a", 0x1000)], grown(sound, 0x2000)),
            r(&[("8.10g", 0x1000), ("7.9g", 0x1000)], junk(1, 0x2000)),
            none(),
            r(&[("6.9a", 0x1000), ("5.8a", 0x1000)], junk(2, 0x2000)),
            none(),
            r(
                &[("pooyan.pr1", 0x20), ("pooyan.pr3", 0x100), ("pooyan.pr2", 0x100)],
                [junk(3, 0x20), table(4, 0x100), table(6, 0x100)].concat(),
            ),
            none(),
        ],
        "bombjack" => vec![
            r(
                &[
                    ("09_j01b.bin", 0x2000),
                    ("10_l01b.bin", 0x2000),
                    ("11_m01b.bin", 0x2000),
                    ("12_n01b.bin", 0x2000),
                    ("13.1r", 0x2000),
                ],
                [grown(main, 0x8000), junk(20, 0x2000)].concat(),
            ),
            r(&[("01_h03t.3h", 0x2000)], grown(sound, 0x2000)),
            r(&[("03_e08t.bin", 0x1000), ("04_h08t.bin", 0x1000), ("05_k08t.bin", 0x1000)], junk(1, 0x3000)),
            r(&[("06_l08t.bin", 0x2000), ("07_n08t.bin", 0x2000), ("08_r08t.bin", 0x2000)], junk(8, 0x6000)),
            r(&[("16_m07b.bin", 0x2000), ("15_l07b.bin", 0x2000), ("14_j07b.bin", 0x2000)], junk(2, 0x6000)),
            r(&[("02_p04t.bin", 0x1000)], junk(9, 0x1000)),
            none(),
            none(),
        ],
        "1942" => vec![
            r(
                &[
                    ("srb-03.m3", 0x4000),
                    ("srb-04.m4", 0x4000),
                    ("srb-05.m5", 0x4000),
                    ("srb-06.m6", 0x2000),
                    ("srb-07.m7", 0x4000),
                ],
                [grown(main, 0x8000), junk(20, 0xA000)].concat(),
            ),
            r(&[("sr-01.c11", 0x4000)], grown(sound, 0x4000)),
            r(&[("sr-02.f2", 0x2000)], junk(1, 0x2000)),
            r(
                &[
                    ("sr-08.a1", 0x2000),
                    ("sr-09.a2", 0x2000),
                    ("sr-10.a3", 0x2000),
                    ("sr-11.a4", 0x2000),
                    ("sr-12.a5", 0x2000),
                    ("sr-13.a6", 0x2000),
                ],
                junk(8, 0xC000),
            ),
            r(&[("sr-14.l1", 0x4000), ("sr-15.l2", 0x4000), ("sr-16.n1", 0x4000), ("sr-17.n2", 0x4000)], junk(2, 0x10000)),
            none(),
            r(
                &[
                    ("sb-5.e8", 0x100),
                    ("sb-6.e9", 0x100),
                    ("sb-7.e10", 0x100),
                    ("sb-0.f1", 0x100),
                    ("sb-4.d6", 0x100),
                    ("sb-8.k3", 0x100),
                ],
                junk(3, 0x600).iter().map(|v| v & 15).collect(),
            ),
            r(&[("sb-1.k6", 0x100)], irq_prom()),
        ],
        other => panic!("no layout for {other}"),
    }
}

/// The set's files under MAME's names.
pub fn files(case: &Case) -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    for region in regions(case) {
        let mut at = 0;
        for &(name, len) in region.files {
            out.push((name.to_string(), region.bytes[at..at + len].to_vec()));
            at += len;
        }
    }
    if case.set == "1942" {
        // PROMs nothing in an emulator reads.
        out.extend(["sb-2.d1", "sb-3.d2", "sb-9.m11"].map(|n| (n.to_string(), vec![0; 0x100])));
    }
    out
}

pub fn roms(case: &Case) -> Roms {
    let mut r = regions(case).into_iter().map(|r| r.bytes);
    let mut next = || r.next().unwrap();
    let mut roms = Roms {
        main: next(),
        sound: next(),
        text: next(),
        tiles: next(),
        sprites: next(),
        maps: next(),
        proms: next(),
        irq_prom: next(),
    };
    // The chips as the board has them in its address space.
    match case.set {
        "bombjack" => {
            roms.main.splice(0x8000..0x8000, [0; 0x4000]);
            roms.maps.extend_from_within(..);
        }
        "1942" => {
            roms.main.splice(0x8000..0x8000, [0xFF; 0x8000]);
            roms.main.splice(0x16000..0x16000, [0xFF; 0x2000]);
            roms.main.resize(0x20000, 0xFF);
        }
        _ => {}
    }
    roms
}

fn apply(ports: &mut Ports, e: Event) {
    match e {
        Event::Buttons(p, b) => ports[p] ^= b,
        Event::Dip(p, m, v) => ports[p] = (ports[p] & !m) | (v & m),
    }
}

// ---- Running it -----------------------------------------------------------------------------

#[derive(Default)]
pub struct Run {
    pub video: Vec<Vec<u32>>,
    pub audio: Vec<i16>,
    /// The memory CARCADE_PEEK=<address>,<length> (hex) asks to see, a line a frame, for finding out why
    /// two runs differ.
    pub peeks: Vec<String>,
}

fn peek() -> Option<(u16, u16)> {
    let v = std::env::var("CARCADE_PEEK").ok()?;
    let (at, len) = v.split_once(',')?;
    Some((u16::from_str_radix(at, 16).ok()?, u16::from_str_radix(len, 16).ok()?))
}

pub fn run_ours(case: &Case) -> Run {
    let mut b = Z80Pair::new(case.variant, &roms(case)).expect("the test set loads");
    let mut ports = case.ports;
    let mut out = Run::default();
    for frame in 1..=case.frames {
        for &(f, e) in &case.events {
            if f == frame {
                apply(&mut ports, e);
            }
        }
        b.set_ports(ports);
        b.run_frame();
        out.video.push(b.video().to_vec());
        out.audio.extend_from_slice(b.audio());
        if let Some((at, len)) = peek() {
            out.peeks.push((at..at + len).map(|a| format!("{:02x}", b.peek(a))).collect::<Vec<_>>().join(" "));
        }
    }
    out
}

pub fn fnv64(bytes: impl Iterator<Item = u8>) -> u64 {
    bytes.fold(0xCBF2_9CE4_8422_2325, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01B3))
}

pub fn video_hash(v: &[u32]) -> u64 {
    fnv64(v.iter().flat_map(|p| p.to_le_bytes()))
}

pub fn mame() -> Option<PathBuf> {
    let p = std::env::var("CARCADE_MAME").unwrap_or("/projects/sandbox/.scratch/mame/mame-mame0289/arcaderef".into());
    let p = PathBuf::from(p);
    p.is_file().then_some(p)
}

pub fn mame_version(mame: &Path) -> String {
    let out = Command::new(mame)
        .arg("-version")
        .env("SDL_VIDEODRIVER", "dummy")
        .env("SDL_AUDIODRIVER", "dummy")
        .output()
        .expect("MAME runs");
    String::from_utf8_lossy(&out.stdout).split_whitespace().next().unwrap_or("?").to_string()
}

fn bits(b: u8) -> Vec<u8> {
    (0..8).map(|i| 1 << i).filter(|m| b & m != 0).collect()
}

fn run_dir(case: &Case) -> PathBuf {
    crate_dir().join("target/mame-runs/z80_pair").join(case.name)
}

pub fn run_mame(mame: &Path, case: &Case) -> Run {
    let work = run_dir(case);
    let _ = fs::remove_dir_all(&work);
    let rom_dir = work.join("roms").join(case.set);
    fs::create_dir_all(&rom_dir).unwrap();
    for (name, data) in files(case) {
        fs::write(rom_dir.join(name), data).unwrap();
    }
    // MAME runs the script again after a soft reset (the watchdog's): everything in it happens once,
    // behind a global.
    let mut lua = String::from(
        "if _G.started then return end\n_G.started = true\n\
         local scr = manager.machine.screens[':screen']\nlocal io = manager.machine.ioport.ports\nlocal ev = {}\n",
    );
    let mut held = [0u8; 5];
    for &(f, e) in &case.events {
        assert!(f >= 3, "inputs can only change from frame 3 on");
        let k = f as i64 - 3;
        let (port, fields, act) = match e {
            Event::Buttons(p, b) => (p, bits(b), {
                held[p] ^= b;
                None
            }),
            Event::Dip(p, m, v) => (p, vec![m], Some(format!("f.user_value = {v}"))),
        };
        for mask in fields {
            let act = act.clone().unwrap_or_else(|| format!("f:set_value({})", u8::from(held[port] & mask != 0)));
            lua += &format!(
                "ev[{k}] = ev[{k}] or {{}}\ntable.insert(ev[{k}], function()\n\
                   local f = io['{}']:field({mask})\nassert(f.mask == {mask})\n{act}\nend)\n",
                port_tags(case.variant)[port]
            );
        }
    }
    if let Some((at, len)) = peek() {
        lua += &format!(
            "local mem = manager.machine.devices[':maincpu'].spaces['program']\nlocal file = io_open('peeks.txt', 'w')\n\
             _G.peeks = emu.add_machine_frame_notifier(function()\n\
               local t = {{}}\nfor a = {at}, {at} + {len} - 1 do t[#t + 1] = string.format('%02x', mem:read_u8(a)) end\n\
               file:write(table.concat(t, ' ') .. '\\n')\nfile:flush()\nend)\n"
        );
        lua = "local io_open = io.open\n".to_string() + &lua;
    }
    lua += &format!(
        "_G.sub = emu.add_machine_frame_notifier(function()\n\
           local k = scr:frame_number()\n\
           if k < {n} then scr:snapshot(string.format('f%05d.png', k)) end\n\
           if ev[k] then for _, a in ipairs(ev[k]) do a() end end\n\
           if k >= {n} + 4 then manager.machine:exit() end\n\
         end)\n",
        n = case.frames
    );
    fs::write(work.join("run.lua"), lua).unwrap();
    let out = Command::new(mame)
        .current_dir(&work)
        .env("SDL_VIDEODRIVER", "dummy")
        .env("SDL_AUDIODRIVER", "dummy")
        .args([case.set, "-rompath", "roms", "-video", "none", "-sound", "none", "-nothrottle"])
        .args(["-skip_gameinfo", "-autoboot_script", "run.lua", "-snapshot_directory", "snap"])
        .args(["-cfg_directory", "cfg", "-nvram_directory", "nvram"])
        .args(["-samplerate", "48000", "-wavwrite", "sound.wav", "-seconds_to_run"])
        .arg((case.frames / 60 + 6).to_string())
        .output()
        .expect("MAME runs");
    let log = String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr);
    fs::write(work.join("mame.log"), &log).unwrap();
    assert!(!log.contains("LUA ERROR"), "MAME's Lua script failed:\n{log}");
    let wav = fs::read(work.join("sound.wav")).unwrap_or_else(|_| panic!("MAME wrote no sound:\n{log}"));
    let data = wav.windows(4).position(|w| w == b"data").expect("a WAV data chunk") + 8;
    assert_eq!(wav[22], 1, "the sound is mono");
    let audio = wav[data..].chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect();
    let video =
        (0..case.frames as usize).map(|k| read_png(&work.join("snap").join(format!("f{k:05}.png")))).collect();
    let peeks = fs::read_to_string(work.join("peeks.txt")).unwrap_or_default().lines().map(String::from).collect();
    Run { video, audio, peeks }
}

pub fn read_png(p: &Path) -> Vec<u32> {
    let file = fs::File::open(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    let mut reader = png::Decoder::new(file).read_info().unwrap();
    let mut buf = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf).unwrap();
    assert_eq!((info.width, info.height), (W as u32, H as u32), "{}", p.display());
    let bpp = info.color_type.samples();
    buf[..info.buffer_size()]
        .chunks_exact(bpp)
        .map(|c| u32::from(c[0]) << 16 | u32::from(c[1]) << 8 | u32::from(c[2]))
        .collect()
}

pub fn write_png(p: &Path, v: &[u32]) {
    let mut enc = png::Encoder::new(fs::File::create(p).unwrap(), W as u32, H as u32);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    let data: Vec<u8> = v.iter().flat_map(|&p| [(p >> 16) as u8, (p >> 8) as u8, p as u8]).collect();
    enc.write_header().unwrap().write_image_data(&data).unwrap();
}

/// Where two runs' pictures first differ, in words; the pair is written next to MAME's run.
pub fn first_difference(case: &Case, ours: &Run, theirs: &Run) -> Option<String> {
    let bad: Vec<usize> = (0..ours.video.len()).filter(|&i| ours.video[i] != theirs.video[i]).collect();
    let &i = bad.first()?;
    let (o, t) = (&ours.video[i], &theirs.video[i]);
    let n = o.iter().zip(t).filter(|(a, b)| a != b).count();
    let p = o.iter().zip(t).position(|(a, b)| a != b).unwrap();
    write_png(&run_dir(case).join("ours.png"), o);
    write_png(&run_dir(case).join("mame.png"), t);
    Some(format!(
        "{}: {} of {} pictures differ; the first, frame {}: {n} pixels, the first at ({}, {}): ours {:06x}, MAME {:06x}",
        case.name,
        bad.len(),
        case.frames,
        i + 1,
        p % W,
        p / W,
        o[p],
        t[p]
    ))
}

// ---- The references --------------------------------------------------------------------------

pub fn reference_path(case: &Case) -> PathBuf {
    crate_dir().join("tests/references/z80_pair").join(format!("{}.txt", case.name))
}

/// What a reference file keeps of MAME's run: each frame's picture hash and, where the sound is compared,
/// each stretch's measures (tests/measure).
#[derive(Debug, Default, PartialEq)]
pub struct Reference {
    pub video: Vec<u64>,
    pub sound: Vec<(u32, u32, Measure)>,
}

pub fn stretch<'a>(case: &Case, audio: &'a [i16], (first, last): (u32, u32)) -> &'a [i16] {
    let at = |frame: u32| (f64::from(frame) / case.variant.frames_per_second() * 48_000.0) as usize;
    &audio[at(first - 1)..at(last)]
}

impl Reference {
    pub fn from_run(case: &Case, run: &Run) -> Reference {
        Reference {
            video: run.video.iter().map(|f| video_hash(f)).collect(),
            sound: case.sound.iter().map(|&s| (s.0, s.1, measure::measure(stretch(case, &run.audio, s), 48_000.0))).collect(),
        }
    }

    pub fn render(&self, case: &Case, version: &str) -> String {
        let mut s = format!(
            "# {}: MAME {version} running set {} with cArcade's test program {}, {} frames.\n\
             # video: each frame's picture, FNV-1a 64 of 224 x 256 0x00RRGGBB little-endian u32s.\n\
             # sound: a stretch of frames, then its RMS, its strongest frequency in Hz, and its energy in\n\
             # twelfth-octave and in octave bands from 40 Hz (tests/measure).\n",
            case.name, case.set, case.program, case.frames
        );
        for (i, h) in self.video.iter().enumerate() {
            s += &format!("video {} {h:016x}\n", i + 1);
        }
        let list = |v: &[f64]| v.iter().map(|e| format!("{e:.4e}")).collect::<Vec<_>>().join(",");
        for (a, b, m) in &self.sound {
            s += &format!("sound {a} {b} {:.6} {:.3} {} {}\n", m.rms, m.freq, list(&m.fine), list(&m.octaves));
        }
        s
    }

    pub fn read_text(case: &Case) -> String {
        let p = reference_path(case);
        fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
    }

    pub fn read(case: &Case) -> Reference {
        let mut r = Reference::default();
        let list = |s: &str| s.split(',').map(|v| v.parse().unwrap()).collect::<Vec<f64>>();
        for l in Reference::read_text(case).lines().filter(|l| !l.starts_with('#')) {
            let w: Vec<&str> = l.split_whitespace().collect();
            match w[0] {
                "video" => r.video.push(u64::from_str_radix(w[2], 16).unwrap()),
                "sound" => r.sound.push((
                    w[1].parse().unwrap(),
                    w[2].parse().unwrap(),
                    Measure { rms: w[3].parse().unwrap(), freq: w[4].parse().unwrap(), fine: list(w[5]), octaves: list(w[6]) },
                )),
                other => panic!("{}: unknown line {other}", case.name),
            }
        }
        r
    }
}

/// Our sound against MAME's measures: the level within 5%, the strongest frequency within 0.5%, the spectrum
/// at least 0.98 alike.
pub fn compare_sound(case: &Case, audio: &[i16], want: &Reference) -> Vec<String> {
    let mut bad = Vec::new();
    for (a, b, m) in &want.sound {
        let ours = measure::measure(stretch(case, audio, (*a, *b)), 48_000.0);
        let alike = measure::likeness(&ours.fine, &m.fine);
        let rel = |x: f64, y: f64| (x - y).abs() / y.abs().max(1e-9);
        if rel(ours.rms, m.rms) > 0.05 || rel(ours.freq, m.freq) > 0.005 || alike < 0.98 {
            bad.push(format!(
                "{}: frames {a}-{b}: level {:.4}, strongest at {:.1} Hz; MAME {:.4}, {:.1} Hz; spectrum {alike:.3} alike",
                case.name, ours.rms, ours.freq, m.rms, m.freq
            ));
        }
    }
    bad
}
