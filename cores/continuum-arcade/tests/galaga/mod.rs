//! What the tests of Namco's three-Z80 boards share: cArcade's own test programs (test-programs/galaga)
//! laid out as MAME's galaga, bosco, digdug and xevious sets, the inputs each run presses, running a program on
//! cArcade's board and on MAME, and the reference files MAME's runs left in tests/references/galaga.
//!
//! No set here holds anything of Namco's: the tiles, sprites, maps and PROMs are pseudo-random numbers
//! (`junk`), and the helper chips run programs of our own (test-programs/galaga/helpers.py) in place of the
//! 51xx's, 53xx's, 50xx's, 54xx's and 52xx's.
//!
//! A frame is VBLANK to VBLANK, as `Galaga::run_frame` runs it: our frame n is MAME's snapshot at frame
//! notifier n - 1.

#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use continuum_arcade::galaga::{self, Galaga, Ports, Roms, Variant};
use continuum_arcade::namco_io::Kind;

use crate::measure::{self, Measure};

pub const SAMPLES: usize = galaga::SAMPLES_PER_FRAME;

pub fn crate_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

pub fn program_file(name: &str) -> Vec<u8> {
    let p = crate_dir().join("test-programs/galaga").join(name);
    fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Port {
    In0,
    In1,
    DswA,
    DswB,
}

impl Port {
    fn tag(self) -> &'static str {
        match self {
            Port::In0 => ":IN0",
            Port::In1 => ":IN1",
            Port::DswA => ":DSWA",
            Port::DswB => ":DSWB",
        }
    }
}

/// Something the test does to the inputs at the start of a frame. The panel is active low.
#[derive(Clone, Copy, Debug)]
pub enum Event {
    Press(Port, u8),
    Release(Port, u8),
    Dip(Port, u8, u8),
}

pub struct Case {
    pub name: &'static str,
    /// test-programs/galaga/<program>.bin.
    pub program: &'static str,
    pub set: &'static str,
    pub variant: Variant,
    pub frames: u32,
    pub events: Vec<(u32, Event)>,
    /// MAME's ports at rest (factory switches).
    pub ports: Ports,
    /// The sound is compared too, over these stretches of frames (first, last).
    pub sound: Vec<(u32, u32)>,
}

fn case(name: &'static str, set: &'static str, frames: u32) -> Case {
    let (variant, ports) = match set {
        "galaga" => (Variant::Galaga, Ports { in0: 0xFF, in1: 0xFF, dsw_a: 0xF7, dsw_b: 0x97 }),
        "gatsbee" => (Variant::Gatsbee, Ports { in0: 0xFF, in1: 0xFF, dsw_a: 0xF7, dsw_b: 0x97 }),
        "digdug" => (Variant::DigDug, Ports { in0: 0xFF, in1: 0xFF, dsw_a: 0x99, dsw_b: 0x24 }),
        "xevious" => (Variant::Xevious, Ports { in0: 0xFF, in1: 0xFF, dsw_a: 0xFF, dsw_b: 0xFF }),
        "bosco" => (Variant::Bosco, Ports { in0: 0xFF, in1: 0xFF, dsw_a: 0xF7, dsw_b: 0xA7 }),
        other => panic!("no board for {other}"),
    };
    Case { name, program: name, set, variant, frames, events: Vec::new(), ports, sound: Vec::new() }
}

pub fn cases() -> Vec<Case> {
    use Event::*;
    use Port::*;
    let presses = vec![
        (20, Press(In0, 0x01)),
        (31, Press(In0, 0x82)),
        (43, Release(In0, 0x01)),
        (52, Press(In1, 0x5A)),
        (66, Release(In1, 0x12)),
        (75, Release(In0, 0xFF)),
        (90, Press(In1, 0x20)),
    ];
    let switches = vec![(20, Dip(DswA, 0x03, 0x02)), (33, Dip(DswB, 0x38, 0x08)), (47, Dip(DswA, 0x08, 0x08))];
    let dug = vec![
        (21, Press(In0, 0x24)),
        (30, Dip(DswA, 0x07, 0x06)),
        (39, Dip(DswB, 0x03, 0x02)),
        (48, Press(In1, 0x15)),
        (57, Release(In0, 0x04)),
        (66, Dip(DswB, 0xC0, 0x80)),
        (75, Dip(DswA, 0xC0, 0x40)),
    ];
    let xevious = vec![
        (21, Press(In0, 0x81)),
        (30, Press(In1, 0x33)),
        (39, Dip(DswA, 0x60, 0x20)),
        (48, Press(DswB, 0x11)),
        (57, Dip(DswB, 0x0C, 0x04)),
        (66, Release(In0, 0x01)),
    ];
    let bosco = vec![
        (21, Press(In0, 0x24)),
        (30, Press(In1, 0x15)),
        (39, Release(In0, 0x04)),
        (48, Press(In0, 0x81)),
    ];
    let eight: Vec<(u32, u32)> = (0..8).map(|n| (n * 32 + 10, n * 32 + 30)).collect();
    vec![
        case("gtiles", "galaga", 90),
        Case { program: "gtiles", ..case("gbank", "gatsbee", 130) },
        case("gsprites", "galaga", 130),
        case("gstars", "galaga", 260),
        Case { events: switches, ..case("gcpus", "galaga", 330) },
        Case { events: presses, ..case("gio", "galaga", 120) },
        Case { sound: eight.clone(), ..case("gsound", "galaga", 256) },
        case("ddvideo", "digdug", 200),
        Case { events: dug, ..case("ddio", "digdug", 420) },
        case("xvideo", "xevious", 300),
        Case { events: xevious, ..case("xvio", "xevious", 130) },
        case("btiles", "bosco", 200),
        case("bstars", "bosco", 270),
        Case { events: bosco, ..case("bio", "bosco", 160) },
        Case { sound: eight, ..case("bsound", "bosco", 256) },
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

/// A colour table: junk, with a good share of the see-through value and the first colour all of it.
fn table(seed: u32, len: usize, clear: u8, first: usize) -> Vec<u8> {
    let mut t = junk(seed, len);
    let pick = junk(seed + 1, len);
    for (i, v) in t.iter_mut().enumerate() {
        if i < first || pick[i] & 3 == 0 {
            *v = *v & 0xF0 | clear;
        }
    }
    t
}

/// The sound PROM: eight waveforms of 32 steps, a sine, a square, two saws and four of junk.
pub fn waves() -> Vec<u8> {
    let mut w = junk(77, 256);
    for i in 0..32 {
        w[i] = (7.5 + 7.5 * (i as f64 / 32.0 * std::f64::consts::TAU).sin()).round() as u8;
        w[32 + i] = if i < 16 { 0 } else { 15 };
        w[64 + i] = (i / 2) as u8;
        w[96 + i] = (15 - i / 2) as u8;
    }
    w
}

/// Bosconian's palette PROM, its last colour black.
fn bosco_palette() -> Vec<u8> {
    let mut p = junk(3, 0x20);
    p[31] = 0;
    p
}

/// Bosconian's sample ROMs: a sine a kilobyte, each lower than the last.
fn speech() -> Vec<u8> {
    let level = |i: usize| (7.5 + 7.5 * (i as f64 / (8 + 3 * (i >> 11)) as f64 * std::f64::consts::TAU).sin()).round() as u8;
    (0..0x3000).map(|at| level(2 * at) | level(2 * at + 1) << 4).collect()
}

/// One region of a set: MAME's file names and sizes, in order, and the bytes they hold together.
struct Region {
    files: &'static [(&'static str, usize)],
    bytes: Vec<u8>,
}

/// A set's chips by region: the three programs, gfx1-4, the PROMs and the sound PROMs.
fn regions(case: &Case) -> Vec<Region> {
    let p = program_file(&format!("{}.bin", case.program));
    let part = |n: usize, len: usize| {
        let mut v = p[n * 0x1000..(n + 1) * 0x1000].to_vec();
        v.resize(len, 0);
        v
    };
    let sound = || {
        let mut v = waves();
        v.resize(0x200, 0);
        v
    };
    let r = |files: &'static [(&'static str, usize)], bytes: Vec<u8>| {
        assert_eq!(files.iter().map(|f| f.1).sum::<usize>(), bytes.len());
        Region { files, bytes }
    };
    match case.set {
        "galaga" => vec![
            r(&[("gg1_1b.3p", 0x1000), ("gg1_2b.3m", 0x1000), ("gg1_3.2m", 0x1000), ("gg1_4b.2l", 0x1000)], part(0, 0x4000)),
            r(&[("gg1_5b.3f", 0x1000)], part(1, 0x1000)),
            r(&[("gg1_7b.2c", 0x1000)], part(2, 0x1000)),
            r(&[("gg1_9.4l", 0x1000)], junk(1, 0x1000)),
            r(&[("gg1_11.4d", 0x1000), ("gg1_10.4f", 0x1000)], junk(2, 0x2000)),
            r(&[], vec![]),
            r(&[], vec![]),
            r(
                &[("prom-5.5n", 0x20), ("prom-4.2n", 0x100), ("prom-3.1c", 0x100)],
                [junk(3, 0x20), table(4, 0x100, 15, 4), table(6, 0x100, 15, 4)].concat(),
            ),
            r(&[("prom-1.1d", 0x100), ("prom-2.5c", 0x100)], sound()),
        ],
        "gatsbee" => vec![
            r(&[("1.4b", 0x1000), ("2.4c", 0x1000), ("3.4d", 0x1000), ("4.4e", 0x1000)], part(0, 0x4000)),
            r(&[("gg1-5.3f", 0x1000)], part(1, 0x1000)),
            r(&[("gg1-7.2c", 0x1000)], part(2, 0x1000)),
            r(&[("8.5r", 0x2000)], junk(1, 0x2000)),
            r(&[("9.6a", 0x1000), ("10.7a", 0x1000)], junk(2, 0x2000)),
            r(&[], vec![]),
            r(&[("gallag.6", 0x1000)], vec![0; 0x1000]),
            r(
                &[("prom-5.5n", 0x20), ("prom-4.2n", 0x100), ("prom-3.1c", 0x100)],
                [junk(3, 0x20), table(4, 0x100, 15, 4), table(6, 0x100, 15, 4)].concat(),
            ),
            r(&[("prom-1.1d", 0x100), ("prom-2.5c", 0x100)], sound()),
        ],
        "bosco" => vec![
            r(&[("bos5_1.3p", 0x1000), ("bos5_2.3m", 0x1000), ("bos5_3.2m", 0x1000), ("bos5_4.2l", 0x1000)], part(0, 0x4000)),
            r(&[("bos5_5.3f", 0x1000), ("bos5_6.3j", 0x1000)], part(1, 0x2000)),
            r(&[("bos1_7.2c", 0x1000)], part(2, 0x1000)),
            r(&[("bos1_14.5d", 0x1000)], junk(1, 0x1000)),
            r(&[("bos1_13.5e", 0x1000)], junk(2, 0x1000)),
            r(&[("bos1-4.2r", 0x100)], junk(8, 0x100)),
            r(&[("bos1_9.5n", 0x1000), ("bos1_10.5m", 0x1000), ("bos1_11.5k", 0x1000)], speech()),
            r(
                &[("bos1-6.6b", 0x20), ("bos1-5.4m", 0x100), ("bos1-3.2d", 0x20), ("bos1-7.7h", 0x20)],
                [bosco_palette(), table(4, 0x100, 15, 4), vec![0; 0x40]].concat(),
            ),
            r(&[("bos1-1.1d", 0x100), ("bos1-2.5c", 0x100)], sound()),
        ],
        "digdug" => vec![
            r(&[("dd1a.1", 0x1000), ("dd1a.2", 0x1000), ("dd1a.3", 0x1000), ("dd1a.4", 0x1000)], part(0, 0x4000)),
            r(&[("dd1a.5", 0x1000), ("dd1a.6", 0x1000)], part(1, 0x2000)),
            r(&[("dd1.7", 0x1000)], part(2, 0x1000)),
            r(&[("dd1.9", 0x800)], junk(1, 0x800)),
            r(&[("dd1.15", 0x1000), ("dd1.14", 0x1000), ("dd1.13", 0x1000), ("dd1.12", 0x1000)], junk(2, 0x4000)),
            r(&[("dd1.11", 0x1000)], junk(8, 0x1000)),
            r(&[("dd1.10b", 0x1000)], junk(9, 0x1000)),
            r(
                &[("136007.113", 0x20), ("136007.111", 0x100), ("136007.112", 0x100)],
                [junk(3, 0x20), table(4, 0x100, 15, 4), junk(6, 0x100)].concat(),
            ),
            r(&[("136007.110", 0x100), ("136007.109", 0x100)], sound()),
        ],
        "xevious" => vec![
            r(&[("xvi_1.3p", 0x1000), ("xvi_2.3m", 0x1000), ("xvi_3.2m", 0x1000), ("xvi_4.2l", 0x1000)], part(0, 0x4000)),
            r(&[("xvi_5.3f", 0x1000), ("xvi_6.3j", 0x1000)], part(1, 0x2000)),
            r(&[("xvi_7.2c", 0x1000)], part(2, 0x1000)),
            r(&[("xvi_12.3b", 0x1000)], junk(1, 0x1000)),
            r(&[("xvi_13.3c", 0x1000), ("xvi_14.3d", 0x1000)], junk(8, 0x2000)),
            r(
                &[("xvi_15.4m", 0x2000), ("xvi_17.4p", 0x2000), ("xvi_16.4n", 0x1000), ("xvi_18.4r", 0x2000)],
                junk(2, 0x7000),
            ),
            r(&[("xvi_9.2a", 0x1000), ("xvi_10.2b", 0x2000), ("xvi_11.2c", 0x1000)], junk(9, 0x4000)),
            r(
                &[
                    ("xvi-8.6a", 0x100),
                    ("xvi-9.6d", 0x100),
                    ("xvi-10.6e", 0x100),
                    ("xvi-7.4h", 0x200),
                    ("xvi-6.4f", 0x200),
                    ("xvi-4.3l", 0x200),
                    ("xvi-5.3m", 0x200),
                ],
                {
                    let mut v = junk(3, 0xB00);
                    // The ground's high bits are three (its colours are 128); the first sprite colour is all
                    // see-through.
                    v[0x500..0x700].iter_mut().for_each(|b| *b &= 0xF7);
                    v[0x900..0x908].fill(0);
                    v
                },
            ),
            r(&[("xvi-2.7n", 0x100), ("xvi-1.5n", 0x100)], sound()),
        ],
        other => panic!("no layout for {other}"),
    }
}

/// Our own programs for the helper chips.
pub fn helpers(variant: Variant) -> Vec<(Kind, Vec<u8>)> {
    variant
        .helper_kinds()
        .into_iter()
        .map(|kind| {
            let name = kind.file().0;
            (kind, program_file(name))
        })
        .collect()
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
    if case.set == "xevious" {
        // A logic chip's dump on the video board, which nothing reads.
        out.push(("xvi-3.1f".into(), vec![0; 0x117]));
    }
    out
}

pub fn roms(case: &Case) -> Roms {
    let mut r = regions(case).into_iter().map(|r| r.bytes);
    let mut next = || r.next().unwrap();
    let mut roms = Roms {
        main: next(),
        sub: next(),
        sound: next(),
        gfx: [next(), next(), next(), next()],
        proms: next(),
        wave: next(),
        speech: Vec::new(),
        helpers: helpers(case.variant),
    };
    if case.set == "gatsbee" {
        roms.gfx[3].clear();
    }
    if case.set == "bosco" {
        roms.speech = std::mem::take(&mut roms.gfx[3]);
    }
    roms
}

fn apply(ports: &mut Ports, e: Event) {
    let p = match e {
        Event::Press(p, _) | Event::Release(p, _) | Event::Dip(p, _, _) => p,
    };
    let r = match p {
        Port::In0 => &mut ports.in0,
        Port::In1 => &mut ports.in1,
        Port::DswA => &mut ports.dsw_a,
        Port::DswB => &mut ports.dsw_b,
    };
    match e {
        Event::Press(_, b) => *r &= !b,
        Event::Release(_, b) => *r |= b,
        Event::Dip(_, m, v) => *r = (*r & !m) | (v & m),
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

/// A picture of ours as MAME has it. On Bosconian's board MAME takes the stars' colours four places too early in
/// its palette (src/galaga.rs says why), so bstars, which shows nothing but stars, is compared with that done to
/// ours as well.
pub fn as_mame(case: &Case, v: &[u32]) -> Vec<u32> {
    if case.name != "bstars" {
        return v.to_vec();
    }
    let (stars, colours) = (galaga::star_pens(), galaga::palette(&bosco_palette()));
    let shown = |p: u32| match stars.iter().position(|&s| s == p).expect("a star's colour") {
        i @ 0..=3 => colours[31 - i],
        i => stars[i - 4],
    };
    // A star of colour 0 is as black as the sky, and `bosco_palette` has the colour MAME gives it black too.
    v.iter().map(|&p| if p == 0 { 0 } else { shown(p) }).collect()
}

pub fn run_ours(case: &Case) -> Run {
    let mut b = Galaga::new(case.variant, &roms(case)).expect("the test set loads");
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
        out.video.push(as_mame(case, b.video()));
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
    crate_dir().join("target/mame-runs/galaga").join(case.name)
}

pub fn run_mame(mame: &Path, case: &Case) -> Run {
    let work = run_dir(case);
    let _ = fs::remove_dir_all(&work);
    let rom_dir = work.join("roms").join(case.set);
    fs::create_dir_all(&rom_dir).unwrap();
    for (name, data) in files(case) {
        fs::write(rom_dir.join(name), data).unwrap();
    }
    for (kind, data) in helpers(case.variant) {
        let (name, _, set) = kind.file();
        let dir = work.join("roms").join(set);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(name), data).unwrap();
    }
    // MAME runs the script again after a soft reset (the watchdog's): everything in it happens once,
    // behind a global.
    let mut lua = String::from(
        "if _G.started then return end\n_G.started = true\n\
         local scr = manager.machine.screens[':screen']\nlocal io = manager.machine.ioport.ports\nlocal ev = {}\n",
    );
    for &(f, e) in &case.events {
        assert!(f >= 3, "inputs can only change from frame 3 on");
        let k = f as i64 - 3;
        let (port, fields, act) = match e {
            Event::Press(p, b) => (p, bits(b), "f:set_value(1)".to_string()),
            Event::Release(p, b) => (p, bits(b), "f:set_value(0)".to_string()),
            Event::Dip(p, m, v) => (p, vec![m], format!("f.user_value = {v}")),
        };
        for mask in fields {
            lua += &format!(
                "ev[{k}] = ev[{k}] or {{}}\ntable.insert(ev[{k}], function()\n\
                   local f = io['{}']:field({mask})\nassert(f.mask == {mask})\n{act}\nend)\n",
                port.tag()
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
        (0..case.frames as usize).map(|k| read_png(&work.join("snap").join(format!("f{k:05}.png")), case)).collect();
    let peeks = fs::read_to_string(work.join("peeks.txt")).unwrap_or_default().lines().map(String::from).collect();
    Run { video, audio, peeks }
}

pub fn read_png(p: &Path, case: &Case) -> Vec<u32> {
    let file = fs::File::open(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    let mut reader = png::Decoder::new(file).read_info().unwrap();
    let mut buf = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf).unwrap();
    assert_eq!((info.width as usize, info.height as usize), case.variant.size(), "{}", p.display());
    let bpp = info.color_type.samples();
    buf[..info.buffer_size()]
        .chunks_exact(bpp)
        .map(|c| u32::from(c[0]) << 16 | u32::from(c[1]) << 8 | u32::from(c[2]))
        .collect()
}

pub fn write_png(p: &Path, v: &[u32], case: &Case) {
    let (w, h) = case.variant.size();
    let mut enc = png::Encoder::new(fs::File::create(p).unwrap(), w as u32, h as u32);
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
    write_png(&run_dir(case).join("ours.png"), o, case);
    write_png(&run_dir(case).join("mame.png"), t, case);
    Some(format!(
        "{}: {} of {} pictures differ; the first, frame {}: {n} pixels, the first at ({}, {}): ours {:06x}, MAME {:06x}",
        case.name,
        bad.len(),
        case.frames,
        i + 1,
        p % case.variant.size().0,
        p / case.variant.size().0,
        o[p],
        t[p]
    ))
}

// ---- The references --------------------------------------------------------------------------

pub fn reference_path(case: &Case) -> PathBuf {
    crate_dir().join("tests/references/galaga").join(format!("{}.txt", case.name))
}

/// What a reference file keeps of MAME's run: each frame's picture hash and, where the sound is compared,
/// each stretch's measures (tests/measure).
#[derive(Debug, Default, PartialEq)]
pub struct Reference {
    pub video: Vec<u64>,
    pub sound: Vec<(u32, u32, Measure)>,
}

pub fn stretch(audio: &[i16], (first, last): (u32, u32)) -> &[i16] {
    &audio[(first as usize - 1) * SAMPLES..last as usize * SAMPLES]
}

impl Reference {
    pub fn from_run(case: &Case, run: &Run) -> Reference {
        Reference {
            video: run.video.iter().map(|f| video_hash(f)).collect(),
            sound: case.sound.iter().map(|&s| (s.0, s.1, measure::measure(stretch(&run.audio, s), 48_000.0))).collect(),
        }
    }

    pub fn render(&self, case: &Case, version: &str) -> String {
        let mut s = format!(
            "# {}: MAME {version} running set {} with cArcade's test program {}, {} frames.\n\
             # video: each frame's picture, FNV-1a 64 of {} x {} 0x00RRGGBB little-endian u32s.\n\
             # sound: a stretch of frames, then its RMS, its strongest frequency in Hz, and its energy in\n\
             # twelfth-octave and in octave bands from 40 Hz (tests/measure).\n",
            case.name, case.set, case.program, case.frames, case.variant.size().0, case.variant.size().1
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
        let ours = measure::measure(stretch(audio, (*a, *b)), 48_000.0);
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
