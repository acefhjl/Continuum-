//! The two-Z80 boards (Time Pilot, Power Surge, Pooyan, Bomb Jack, 1942) against MAME's recorded runs, everywhere
//! (no MAME needed): each of cArcade's test programs (test-programs/z80_pair) runs on cArcade's board, and every
//! frame's picture must hash to what MAME 0.289 drew for the same program, and the sound measure as MAME's did,
//! recorded in tests/references/z80_pair by tests/z80_pair_mame.rs.
//!
//! On each board one program changes the whole picture without a stop (video), one shows the ports, registers,
//! interrupts, banks and watchdog (io), and one plays notes, noise and envelopes through the filters (music).
//!
//! Also: save states round-trip mid-run, and the committed programs are what their sources assemble to.

mod measure;
mod z80_pair;

use std::path::PathBuf;
use std::process::Command;

use continuum_arcade::z80_pair::Z80Pair;
use z80_pair::*;

#[test]
fn every_frame_matches_mames_recorded_run() {
    let mut failures = Vec::new();
    for case in cases() {
        let want = Reference::read(&case);
        assert_eq!(want.video.len(), case.frames as usize, "{}: the reference has the wrong length", case.name);
        let ours = run_ours(&case);
        let bad: Vec<usize> = (0..want.video.len()).filter(|&i| video_hash(&ours.video[i]) != want.video[i]).collect();
        match bad.first() {
            None => eprintln!("{}: all {} frames match MAME's", case.name, case.frames),
            Some(i) => failures.push(format!(
                "{}: {} of {} pictures differ from MAME's, the first frame {}",
                case.name,
                bad.len(),
                case.frames,
                i + 1
            )),
        }
        failures.extend(compare_sound(&case, &ours.audio, &want));
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

#[test]
fn save_states_round_trip_mid_run() {
    for case in cases() {
        let mut b = Z80Pair::new(case.variant, &roms(&case)).unwrap();
        b.set_ports(case.ports);
        for _ in 0..45 {
            b.run_frame();
        }
        let state = b.save_state();
        let run = |b: &mut Z80Pair| -> Vec<(Vec<u32>, Vec<i16>)> {
            (0..30)
                .map(|_| {
                    b.run_frame();
                    (b.video().to_vec(), b.audio().to_vec())
                })
                .collect()
        };
        let straight = run(&mut b);
        let end_state = b.save_state();
        b.load_state(&state).unwrap();
        assert!(b.save_state() == state, "{}: the state reads back byte for byte", case.name);
        assert!(straight == run(&mut b), "{}: the frames after a restore differ", case.name);
        assert!(b.save_state() == end_state, "{}: the state after the same frames differs", case.name);
        // A fresh board takes it too; another kind of board doesn't.
        let mut fresh = Z80Pair::new(case.variant, &roms(&case)).unwrap();
        fresh.set_ports(case.ports);
        fresh.load_state(&state).unwrap();
        assert!(straight == run(&mut fresh), "{}: a fresh board goes on as this one did", case.name);
        let all = cases();
        let other = all.iter().find(|c| c.variant != case.variant).unwrap();
        assert!(Z80Pair::new(other.variant, &roms(other)).unwrap().load_state(&state).is_err(), "{}", case.name);
        assert!(fresh.load_state(&state[..state.len() / 2]).is_err(), "{}: half a state", case.name);
    }
}

/// The assembler: $SJASMPLUS, or the one scripts/build-test-programs.sh builds.
fn assembler() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("SJASMPLUS") {
        return Some(PathBuf::from(p));
    }
    let p = crate_dir().join("test-suites/tools/sjasmplus-1.24.0/sjasmplus");
    p.is_file().then_some(p)
}

#[test]
fn the_committed_programs_are_what_their_sources_assemble_to() {
    let Some(sj) = assembler() else {
        eprintln!("SKIPPED: no sjasmplus here (scripts/build-test-programs.sh builds one)");
        return;
    };
    let src = crate_dir().join("test-programs/z80_pair");
    let tmp = crate_dir().join("target/assemble-check-z80_pair");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let files: Vec<PathBuf> = std::fs::read_dir(&src).unwrap().map(|e| e.unwrap().path()).collect();
    let kind = |p: &PathBuf, x: &str| p.extension().and_then(|e| e.to_str()) == Some(x);
    for p in files.iter().filter(|p| !kind(p, "bin")) {
        std::fs::copy(p, tmp.join(p.file_name().unwrap())).unwrap();
    }
    for p in files.iter().filter(|p| kind(p, "asm")) {
        let out = Command::new(&sj).current_dir(&tmp).arg("--nologo").arg(p.file_name().unwrap()).output().unwrap();
        assert!(out.status.success(), "{}: {}", p.display(), String::from_utf8_lossy(&out.stderr));
    }
    let mut checked = 0;
    for e in std::fs::read_dir(&tmp).unwrap() {
        let p = e.unwrap().path();
        if kind(&p, "bin") {
            assert!(std::fs::read(&p).unwrap() == std::fs::read(src.join(p.file_name().unwrap())).unwrap(), "{}", p.display());
            checked += 1;
        }
    }
    assert!(checked >= 10, "only {checked} programs were checked");
}
