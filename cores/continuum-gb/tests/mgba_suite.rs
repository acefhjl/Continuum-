//! mGBA's own test suite (https://github.com/mgba-emu/suite), built as its author builds it
//! (`scripts/mgba-suite-build/as-published.sh`, which `scripts/fetch-test-roms.sh` runs). Drives
//! its menu with key presses, reads each part's own `passes` and `totalResults`, and takes the
//! failing lines from the log it keeps in the cartridge's save memory.
//!
//! Not just any build: the expected values were measured on a console, and they count the cycles
//! of the ROM's own loops, interrupt handler and library code. One built with another compiler
//! misses some on a real console too, and one with a stand-in library hundreds.
//!
//! `MGBA_SUITE=<part of a name>` runs some of it and prints every failing line.

mod common;

use continuum_gb::gba::Gba;
use std::path::PathBuf;

const KEY_A: u16 = 0x0001;
const KEY_START: u16 = 0x0008;
const KEY_RIGHT: u16 = 0x0010;
const KEY_DOWN: u16 = 0x0080;

/// The parts in menu order, and how many of each have to pass: everything, on a ROM built with the
/// compiler its answers were measured with (`scripts/mgba-suite-build/as-published.sh`).
const PARTS: [(&str, u32); 13] = [
    ("Memory tests", 1552),
    ("I/O read tests", 130),
    ("Timing tests", 2020),
    ("Timer count-up tests", 936),
    ("Timer IRQ tests", 90),
    ("Shifter tests", 140),
    ("Carry tests", 93),
    ("Multiply long tests", 72),
    ("BIOS math tests", 615),
    ("DMA tests", 1244),
    ("SIO register R/W tests", 90),
    ("SIO timing tests", 8),
    ("Misc. edge case tests", 12),
];
/// The last part on the ROM the author's site had: a later compiler than its answers', whose
/// "Hblank" and "Flip" loops take other cycles, on a console as well.
const MISC_PUBLISHED: u32 = 6;

/// The suite built as its author builds it, or else the published ROM. Says whether it is the first.
fn rom() -> Option<(Vec<u8>, bool)> {
    let read = |name: &str| std::fs::read(roms().join(name)).ok();
    read("suite-2026.gba").map(|r| (r, true)).or_else(|| read("suite.gba").map(|r| (r, false)))
}

fn roms() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("test-roms/mgba-suite-rom")
}

/// Where a part keeps its two counters: `struct TestSuite` in ROM starts with a pointer to the
/// part's name and has pointers to `passes` and `totalResults` at $14 and $18.
fn counters(rom: &[u8], name: &str) -> (u32, u32) {
    let text: Vec<u8> = name.bytes().chain([0]).collect();
    let word = |o: usize| u32::from_le_bytes(rom[o..o + 4].try_into().unwrap());
    for at in rom.windows(text.len()).enumerate().filter(|(_, w)| *w == &text[..]).map(|(i, _)| i) {
        let ptr = 0x0800_0000 + at as u32;
        for o in (0..rom.len() - 0x1C).step_by(4) {
            let (passes, total) = (word(o + 0x14), word(o + 0x18));
            if word(o) == ptr && [passes, total].iter().all(|a| (0x0200_0000..0x0400_0000).contains(a)) {
                return (passes, total);
            }
        }
    }
    panic!("{name}: not in the ROM");
}

fn frames(gba: &mut Gba, n: usize) {
    for _ in 0..n {
        gba.run_frame();
    }
}

fn press(gba: &mut Gba, key: u16) {
    gba.set_keys(key);
    frames(gba, 3);
    gba.set_keys(0);
    frames(gba, 3);
}

/// The failing lines of the log, each with the test it belongs to.
fn failures(gba: &Gba) -> Vec<String> {
    let mut header = String::new();
    let mut out = Vec::new();
    for l in gba.bus.save.data.split(|b| *b == b'\n' || *b == 0) {
        if l.is_empty() || !l.iter().all(|c| (0x20..0x7F).contains(c)) {
            continue;
        }
        let l = String::from_utf8_lossy(l).into_owned();
        if l.contains("FAIL") {
            out.push(format!("{l} [{header}]"));
        } else if l.contains(" test: ") {
            header = l;
        }
    }
    out
}

fn run_part(rom: &[u8], i: usize, exact: bool) -> (u32, u32, Vec<String>) {
    let (passes, total) = counters(rom, PARTS[i].0);
    let mut gba = Gba::new(rom.to_vec());
    gba.bus.set_exact(exact);
    frames(&mut gba, 60);
    for _ in 0..i {
        press(&mut gba, KEY_DOWN);
    }
    press(&mut gba, KEY_A);
    // Done once the counters have stood still for half a second.
    let (mut last, mut still) = ((0, 0), 0);
    for _ in 0..1800 {
        frames(&mut gba, 10);
        let now = (gba.bus.peek32(passes), gba.bus.peek32(total));
        still = if now.1 > 0 && now == last { still + 1 } else { 0 };
        last = now;
        if still == 3 {
            break;
        }
    }
    (last.0, last.1, failures(&gba))
}

#[test]
fn mgba_suite() {
    suite(false);
}

#[test]
fn mgba_suite_exact() {
    suite(true);
}

fn suite(exact: bool) {
    let Some((rom, as_built)) = rom() else {
        common::skipped("no ROM in test-roms/mgba-suite-rom (scripts/mgba-suite-build/as-published.sh builds it)");
        return;
    };
    let only = std::env::var("MGBA_SUITE").ok();
    let rom = &rom;
    let only_ref = &only;
    let results: Vec<_> = std::thread::scope(|s| {
        let runs: Vec<_> = (0..PARTS.len())
            .filter(|i| only_ref.as_ref().is_none_or(|o| PARTS[*i].0.contains(o.as_str())))
            .map(|i| (i, s.spawn(move || run_part(rom, i, exact))))
            .collect();
        runs.into_iter().map(|(i, r)| (i, r.join().unwrap())).collect()
    });
    let (mut p, mut t, mut low) = (0, 0, Vec::new());
    for (i, (passes, total, fails)) in &results {
        let (name, all) = PARTS[*i];
        let floor = if !as_built && *i == PARTS.len() - 1 { MISC_PUBLISHED } else { all };
        println!("MGBA {name}{}: {passes}/{total}", if exact { " (exact)" } else { "" });
        for f in fails {
            println!("  FAIL {f}");
        }
        p += passes;
        t += total;
        if *passes < floor {
            low.push(format!("{name}: {passes}, was {floor}"));
        }
    }
    println!("MGBA total{}: {p}/{t}", if exact { " (exact)" } else { "" });
    assert!(low.is_empty(), "fewer pass than before: {low:?}");
}

/// The Video part has no counters: each test draws a picture and, one press to the right, the
/// same picture as a console shows it. The second number is how many of its 38,400 dots may
/// differ.
///
/// "Layer toggle 2" switches a background on as a line starts, after the map's first read, and the
/// tile it read lines ago comes out once more. Exact draws that; Standard, which has no such
/// tile, is off by its 14 dots. When the switch comes is down to the compiler: it takes the ROM
/// of the day the test was written, and the published one asks 20 cycles later.
const PICTURES: [(&str, usize); 7] = [
    ("Basic Mode 3", 0),
    ("Basic Mode 4", 0),
    ("Degenerate OBJ transforms", 0),
    ("Layer toggle", 0),
    ("Layer toggle 2", 14),
    ("OAM Update Delay", 0),
    ("Window offscreen reset", 0),
];

fn picture_differs(rom: &[u8], i: usize, exact: bool) -> usize {
    let mut gba = Gba::new(rom.to_vec());
    gba.bus.ppu.obj_limit = true;
    gba.bus.set_exact(exact);
    frames(&mut gba, 60);
    for _ in 0..PARTS.len() {
        press(&mut gba, KEY_DOWN);
    }
    press(&mut gba, KEY_A);
    for _ in 0..i {
        press(&mut gba, KEY_DOWN);
    }
    press(&mut gba, KEY_A);
    press(&mut gba, KEY_START); // hides the label that says which of the two this is
    frames(&mut gba, 10);
    let ours = gba.bus.ppu.frame.clone();
    assert!(ours.iter().any(|p| *p != ours[0]), "{}: nothing drawn", PICTURES[i].0);
    press(&mut gba, KEY_RIGHT);
    frames(&mut gba, 10);
    ours.iter().zip(&gba.bus.ppu.frame).filter(|(a, b)| a != b).count()
}

#[test]
fn mgba_suite_pictures() {
    let of_the_day = std::fs::read(roms().join("suite-2024.gba")).ok();
    let as_written = of_the_day.is_some();
    let Some(rom) = of_the_day.or_else(|| rom().map(|(r, _)| r)) else {
        common::skipped("no ROM in test-roms/mgba-suite-rom (scripts/mgba-suite-build/as-published.sh builds it)");
        return;
    };
    let mut worse = Vec::new();
    for (i, (name, standard)) in PICTURES.iter().enumerate() {
        for exact in [false, true] {
            let allowed = match (*standard, exact, as_written) {
                (0, ..) | (_, true, true) => 0,
                (n, false, _) => n,
                (_, true, false) => 6,
            };
            let n = picture_differs(&rom, i, exact);
            let which = if exact { "exact" } else { "standard" };
            println!("MGBA Video {name} ({which}): {}", if n == 0 { "PASS".into() } else { format!("FAIL {n} dots differ") });
            if n > allowed {
                worse.push(format!("{name} ({which}): {n} dots, was {allowed}"));
            }
        }
    }
    assert!(worse.is_empty(), "{worse:?}");
}
