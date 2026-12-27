//! The Pac-Man board's relatives (src/pacman_family.rs): one test program, assembled for each
//! machine's map (test-programs/pacman/family.inc), put in each machine's chips the way its set lays
//! them out and encrypted the way its processor or its board undoes, run on cArcade (through the
//! set list and the real loading path) and on MAME.
//!
//! The encrypting here is cArcade's own decoding turned round: MAME decodes the result with its own,
//! so where ours were wrong MAME's machine would run something else and the comparison would fail.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use continuum_arcade::pacman::{Mods, Pacman, Ports, Scramble, Variant};
use continuum_arcade::pacman_family::{self, Family};
use continuum_arcade::sets::{self, Archive, Board, Op, SetSpec};
use continuum_arcade::zip::{write_stored, Zip};

use super::{apply, audio_hash, crate_dir, program_file, run_mame_files, run_mame_raw, video_hash, Event, FrameOut, Port};

#[path = "../measure/mod.rs"]
mod measure;

pub struct FamilyCase {
    /// The case, and its reference file's name.
    pub name: &'static str,
    /// MAME's set.
    pub set: &'static str,
    pub program: &'static str,
    pub frames: u32,
    pub events: Vec<(u32, Event)>,
}

impl FamilyCase {
    pub fn spec(&self) -> &'static SetSpec {
        sets::find(self.set).unwrap_or_else(|| panic!("{} isn't in cArcade's set list", self.set))
    }

    fn board(&self) -> (Variant, Mods) {
        match self.spec().board {
            Board::Pacman(v, m) => (v, m),
            _ => panic!("{} isn't on the Pac-Man board", self.set),
        }
    }

    /// The machine has sound chips of its own (AY-3-8910, SN76496). MAME makes their sound at the
    /// chip's rate, not a multiple of 192 kHz, and filters it down, so it's compared by level and
    /// make-up over stretches of frames, not sample for sample.
    pub fn chips(&self) -> bool {
        matches!(self.board().0, Variant::Other(Family::DreamShopper | Family::VanVan | Family::CrushAy))
    }
}

/// Each program begins with 64 empty frames (test-programs/pacman/family.inc says why).
pub fn cases() -> Vec<FamilyCase> {
    let c = |name, set, program, frames: u32| FamilyCase { name, set, program, frames: 64 + frames, events: vec![] };
    let mut v = vec![
        c("jumpshot", "jumpshot", "fam-plainish", 280),
        c("clubpacma", "clubpacma", "fam-club", 280),
        c("mspactwin", "mspactwin", "fam-twin", 280),
        c("numcrash", "numcrash", "fam-numcrash", 280),
        c("alibaba", "alibaba", "fam-alibaba", 2300),
        c("theglobp", "theglobp", "fam-epos", 280),
        c("acitya", "acitya", "fam-epos", 280),
        c("eeekkp", "eeekkp", "fam-epos", 280),
        c("rocktrv2", "rocktrv2", "fam-rocktrv", 280),
        c("bigbucks", "bigbucks", "fam-bigbucks", 280),
        c("superabc", "superabc", "fam-plainish", 280),
        c("jrpacman", "jrpacman", "fam-jrpac", 540),
        c("jrpacmbl", "jrpacmbl", "fam-jrpengo", 540),
        c("pengo", "pengo", "fam-pengo", 280),
        c("pengoa", "pengoa", "fam-pengo", 280),
        c("pengojb", "pengojb", "fam-pengo", 280),
        c("dremshpr", "dremshpr", "fam-dremshpr", 280),
        c("vanvan", "vanvan", "fam-vanvan", 280),
        c("crushs", "crushs", "fam-crushs", 280),
    ];
    // Pacman Club: each player's stick, alone and together, while the latch lets one, both or neither in.
    let mut club = c("clubpacm", "clubpacm", "fam-club", 280);
    for i in 0..30u32 {
        let (at, bit) = (74 + i * 8, 1 << (i % 4));
        let who = if i % 3 == 0 { Port::P1 } else { Port::P2 };
        club.events.push((at, Event::Press(who, bit)));
        club.events.push((at + 5 + i % 3 * 6, Event::Release(who, bit)));
    }
    v.push(club);
    v
}

/// Bytes that follow no pattern.
fn noise(seed: u32, len: usize) -> Vec<u8> {
    let mut s = seed.wrapping_mul(2_654_435_761) | 1;
    (0..len)
        .map(|_| {
            s ^= s << 13;
            s ^= s >> 17;
            s ^= s << 5;
            (s >> 11) as u8
        })
        .collect()
}

/// Which bytes of the program are opcodes (its first bytes, and the one after a CB or ED prefix):
/// everything before its data is code, one instruction after another.
fn opcodes(program: &[u8]) -> Vec<bool> {
    let end = usize::from(program[0x7FE]) | usize::from(program[0x7FF]) << 8;
    let mut is = vec![false; program.len()];
    let mut at = 0;
    while at < end {
        is[at] = true;
        let op = program[at];
        at += match op {
            0xCB => {
                is[at + 1] = true;
                2
            }
            0xED => {
                is[at + 1] = true;
                if matches!(program[at + 1], 0x43 | 0x4B | 0x53 | 0x5B | 0x63 | 0x6B | 0x73 | 0x7B) { 4 } else { 2 }
            }
            0xDD | 0xFD => panic!("the test program has an IX or IY instruction at {at:04X}h"),
            0x01 | 0x11 | 0x21 | 0x31 | 0x22 | 0x2A | 0x32 | 0x3A | 0xC3 | 0xCD => 3,
            _ if op & 0xC7 == 0xC2 || op & 0xC7 == 0xC4 => 3,
            0x10 | 0x18 | 0x20 | 0x28 | 0x30 | 0x38 | 0xD3 | 0xDB => 2,
            _ if op & 0xC7 == 0x06 || op & 0xC7 == 0xC6 => 2,
            _ => 1,
        };
    }
    is
}

/// The program region as the set's chips hold it: `plain`, encrypted.
fn encrypted(case: &FamilyCase, plain: &[u8]) -> Vec<u8> {
    let (variant, mods) = case.board();
    let mut out = plain.to_vec();
    match (variant, mods.program) {
        (_, Scramble::JumpShot) => {
            for (a, b) in out[..0x4000].iter_mut().enumerate() {
                *b = (0..=255).find(|&v| pacman_family::jump_shot_decode(a, v) == *b).unwrap();
            }
        }
        (_, Scramble::ClubPacman) => {
            for b in &mut out[..0xC000] {
                *b = *b & 0x3F | *b << 1 & 0x80 | *b >> 1 & 0x40;
            }
        }
        (Variant::Other(family @ (Family::Twin | Family::JrPacman | Family::Pengo | Family::Epos(_))), sega) => {
            let sega = if let Scramble::Sega(s) = sega { Some(s) } else { None };
            if family == Family::Pengo && sega.is_none() {
                return out;
            }
            // What every byte decodes to at every address, as an opcode and as data.
            let is_op = opcodes(&plain[..0x4000]);
            // Epos' program is the decoding its counter starts in.
            let (from, len) = match family {
                Family::Epos(_) => (usize::from(pacman_family::Fam::new(family).bank) * 0x4000, 0x4000),
                _ => (0, 0x10000),
            };
            let mut found = vec![false; len];
            for v in 0..=255u8 {
                let (data, ops) = pacman_family::program(family, sega, &[v; 0x10000], &[]);
                for a in 0..len {
                    let view = match &ops {
                        Some(ops) if is_op.get(a) == Some(&true) => ops,
                        _ => &data,
                    };
                    if view[from + a] == plain[a] && !found[a] {
                        found[a] = true;
                        out[a] = v;
                    }
                }
            }
            assert!(found.iter().all(|&f| f), "{}: some bytes can't be encrypted", case.name);
        }
        _ => {}
    }
    out
}

/// The set's chip files.
pub fn files(case: &FamilyCase) -> Vec<(String, Vec<u8>)> {
    let spec = case.spec();
    let size = |tag: &str| spec.regions.iter().find(|r| r.tag == tag).map_or(0, |r| r.size);
    let program = program_file(&format!("{}.bin", case.program));
    let code_end = 0x800;
    let mut cpu = noise(1, size("maincpu"));
    // Each 64 KB (Super ABC's games) has the program; what's past it but the interrupt's address stays noise.
    for (n, bank) in cpu.chunks_mut(0x10000).enumerate() {
        if n > 0 && case.set != "superabc" {
            break;
        }
        bank[..code_end].copy_from_slice(&program[..code_end]);
        for table in [0x37FE, 0x3FFE] {
            if program[table..table + 2] != [0, 0] {
                bank[table..table + 2].copy_from_slice(&program[table..table + 2]);
            }
        }
    }
    let mut proms = noise(2, size("proms"));
    proms[..32].copy_from_slice(&program_file("palette.bin"));
    // Some pens of the colour lookup give colour 0, a sprite's see-through one.
    for (i, b) in proms[32..].iter_mut().enumerate() {
        if noise(7 + i as u32, 1)[0] & 3 == 0 {
            *b &= 0xF0;
        }
    }
    let mut namco = program_file("wave.bin");
    namco.extend(program_file("timing.bin"));
    let mut regions: HashMap<&str, Vec<u8>> = HashMap::new();
    regions.insert("maincpu", encrypted(case, &cpu));
    regions.insert("proms", proms);
    regions.insert("namco", namco);
    let mut chips: Vec<Vec<u8>> = spec.roms.iter().enumerate().map(|(i, r)| noise(40 + i as u32, r.size as usize)).collect();
    for (n, region) in spec.regions.iter().enumerate() {
        let bytes = regions.entry(region.tag).or_insert_with(|| noise(20 + n as u32, region.size));
        for op in region.ops {
            match *op {
                Op::Load { rom, at, from, len } => chips[rom][from..from + len].copy_from_slice(&bytes[at..at + len]),
                Op::Nibble { rom, at, len, high } => {
                    for i in 0..len {
                        let b = bytes[at + i];
                        chips[rom][i] = 0xA0 | if high { b >> 4 } else { b & 0x0F };
                    }
                }
                _ => {}
            }
        }
    }
    spec.roms.iter().zip(chips).map(|(r, d)| (r.name.to_string(), d)).collect()
}

/// The set loaded the way the app loads it.
pub fn board(case: &FamilyCase) -> Pacman {
    let files = files(case);
    let refs: Vec<(&str, &[u8])> = files.iter().map(|(n, d)| (n.as_str(), d.as_slice())).collect();
    let zip = Zip::parse(write_stored(&refs)).unwrap();
    let found = sets::identify(Archive { zip, stem: case.set.into() }, &|_| None)
        .unwrap_or_else(|e| panic!("{}: {}", case.name, e.line()));
    assert_eq!(found.spec.name, case.set);
    let regions = found.regions().unwrap();
    Pacman::new(case.board().0, &found.pacman_roms(&regions)).unwrap()
}

pub fn run_ours(case: &FamilyCase) -> Vec<FrameOut> {
    let mut b = board(case);
    let r = case.spec().rest;
    let mut ports = Ports { in0: r[0], in1: r[1], dsw1: r[2], dsw2: r[3] };
    let mut out = Vec::new();
    for frame in 1..=case.frames {
        for &(f, e) in &case.events {
            if f == frame {
                apply(&mut ports, e);
            }
        }
        b.set_ports(ports);
        b.run_frame();
        out.push(FrameOut { video: b.video().to_vec(), audio: b.raw_audio().to_vec() });
        // Halfway, the machine is put away and taken out again.
        if frame == case.frames / 2 {
            let state = b.save_state();
            b = board(case);
            b.load_state(&state).unwrap();
            assert_eq!(b.save_state(), state, "{}: a state comes back whole", case.name);
        }
    }
    out
}

pub fn run_mame(mame: &Path, case: &FamilyCase) -> Vec<FrameOut> {
    let run = if case.chips() { run_mame_raw } else { run_mame_files };
    run(mame, &format!("family-{}", case.name), case.set, case.frames, &case.events, files(case))
}

pub fn reference_path(case: &FamilyCase) -> PathBuf {
    crate_dir().join("tests/references/pacman-family").join(format!("{}.txt", case.name))
}

/// What MAME produced: each frame's picture (a hash), and its sound: a hash a frame for Namco's
/// chip, or the level and the energy in eight octaves of each stretch for the others.
#[derive(Debug, PartialEq)]
pub struct Reference {
    pub video: Vec<u64>,
    pub audio: Vec<u64>,
    pub stretches: Vec<(f64, Vec<f64>)>,
}

/// Frames in a stretch of sound: one pass through the test's list of the chips' notes.
const STRETCH: usize = 64;

pub fn summary(case: &FamilyCase, frames: &[FrameOut]) -> Reference {
    let video = frames.iter().map(|f| video_hash(&f.video)).collect();
    if !case.chips() {
        return Reference { video, audio: frames.iter().map(|f| audio_hash(&f.audio)).collect(), stretches: Vec::new() };
    }
    // The first of the list's notes play from frame 65.
    let stretches = frames[64..]
        .chunks_exact(STRETCH)
        .map(|c| {
            let raw: Vec<i32> = c.iter().flat_map(|f| f.audio.iter().copied()).collect();
            let v: Vec<i16> = raw.chunks_exact(4).map(|s| (s.iter().sum::<i32>() / 4) as i16).collect();
            let m = measure::measure(&v, 48_000.0);
            (m.rms, m.octaves)
        })
        .collect();
    Reference { video, audio: Vec::new(), stretches }
}

/// How the run differs from MAME's, if it does.
pub fn compare(case: &FamilyCase, ours: &Reference, mame: &Reference) -> Result<(), String> {
    if ours.video.len() != mame.video.len() {
        return Err(format!("{}: {} frames, MAME's run has {}", case.name, ours.video.len(), mame.video.len()));
    }
    for (what, o, m) in [("picture", &ours.video, &mame.video), ("sound", &ours.audio, &mame.audio)] {
        let bad: Vec<usize> = o.iter().zip(m).enumerate().filter(|(_, (a, b))| a != b).map(|(i, _)| i + 1).collect();
        if let Some(first) = bad.first() {
            return Err(format!("{}: {} frames' {what} differs from MAME's, the first {first}", case.name, bad.len()));
        }
    }
    if ours.stretches.len() != mame.stretches.len() || case.chips() && mame.stretches.is_empty() {
        return Err(format!("{}: the sound has another length", case.name));
    }
    for (i, ((level, make_up), (level_m, make_up_m))) in ours.stretches.iter().zip(&mame.stretches).enumerate() {
        let at = format!("{}: frames {}-{}", case.name, 65 + i * STRETCH, 64 + (i + 1) * STRETCH);
        if *level_m < 0.001 {
            if *level >= 0.001 {
                return Err(format!("{at}: should be silent, level {level:.4}"));
            }
            continue;
        }
        // Not closer: where a chip's clock meets a write a tick to the other side of it, a note a few
        // cycles long starts the other way up.
        let alike = measure::likeness(make_up, make_up_m);
        if (level / level_m - 1.0).abs() > 0.08 || alike < 0.98 {
            return Err(format!("{at}: level {level:.4}, MAME {level_m:.4}; the spectrum is {alike:.3} like MAME's"));
        }
    }
    Ok(())
}

pub fn read_reference(case: &FamilyCase) -> Reference {
    let p = reference_path(case);
    let text = std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    let mut r = Reference { video: Vec::new(), audio: Vec::new(), stretches: Vec::new() };
    for line in text.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()) {
        let w: Vec<&str> = line.split_whitespace().collect();
        if w[0] == "sound" {
            let n: Vec<f64> = w[2..].iter().map(|x| x.parse().unwrap()).collect();
            r.stretches.push((n[0], n[1..].to_vec()));
        } else {
            r.video.push(u64::from_str_radix(w[1], 16).unwrap());
            r.audio.extend(w.get(2).map(|a| u64::from_str_radix(a, 16).unwrap()));
        }
    }
    r
}

pub fn write_reference(case: &FamilyCase, r: &Reference, mame_version: &str) {
    let mut s = format!(
        "# {}: MAME {} running set {} with cArcade's test program, {} frames.\n\
         # Per frame: the frame, then FNV-1a 64 hashes of its picture (0x00RRGGBB, little-endian u32s) and,\n\
         # where the machine has Namco's sound chip, of its sound (3168 voice sums at 192 kHz, little-endian\n\
         # i16s). \"sound\" lines: a stretch of 64 frames, its level and its energy in eight octaves from 40 Hz.\n",
        case.name,
        mame_version,
        case.set,
        r.video.len()
    );
    for (i, v) in r.video.iter().enumerate() {
        let a = r.audio.get(i).map_or(String::new(), |a| format!(" {a:016x}"));
        s += &format!("{} {v:016x}{a}\n", i + 1);
    }
    for (i, (level, octaves)) in r.stretches.iter().enumerate() {
        s += &format!("sound {} {level:.6}", 65 + i * STRETCH);
        for o in octaves {
            s += &format!(" {o:.5e}");
        }
        s += "\n";
    }
    let p = reference_path(case);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(&p, s).unwrap();
}
