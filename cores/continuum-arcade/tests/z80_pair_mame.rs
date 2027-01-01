//! The two-Z80 boards (Time Pilot, Power Surge, Pooyan, Bomb Jack, 1942) against MAME, live: each of cArcade's test programs
//! runs on the local reference MAME (built from source, never shipped) and on cArcade's board. Every
//! frame's picture must match pixel for pixel, and the sound must follow MAME's where a case compares it.
//! Then the committed reference files must be what MAME produced, so tests/z80_pair_board.rs, which runs
//! everywhere, checks cArcade against MAME's real output.
//!
//! Without MAME it says SKIPPED and passes. CARCADE_WRITE_REFERENCES=1 rewrites the reference files from
//! MAME's runs; CARCADE_CASE=<name> runs one case; CARCADE_PEEK=<address>,<length> prints that memory of both.

mod measure;
mod z80_pair;

use z80_pair::*;

#[test]
fn z80_pair_boards_match_mame() {
    let Some(mame) = mame() else {
        eprintln!("SKIPPED: no reference MAME here (set CARCADE_MAME to its binary)");
        return;
    };
    let version = mame_version(&mame);
    let write = std::env::var("CARCADE_WRITE_REFERENCES").is_ok_and(|v| v == "1");
    let only = std::env::var("CARCADE_CASE").ok();
    let mut failures = Vec::new();
    for case in cases().iter().filter(|c| only.as_deref().is_none_or(|o| o == c.name)) {
        let (theirs, ours) = (run_mame(&mame, case), run_ours(case));
        match first_difference(case, &ours, &theirs) {
            Some(d) => failures.push(d),
            None => eprintln!("{}: {} frames match MAME {version}", case.name, case.frames),
        }
        for (i, (o, t)) in ours.peeks.iter().zip(&theirs.peeks).enumerate() {
            eprintln!("{} {:3}\n  ours {o}\n  MAME {t}", if o == t { "same" } else { "DIFF" }, i + 1);
        }
        // A program that shows nothing proves nothing.
        let pictures: std::collections::HashSet<_> = theirs.video.iter().collect();
        if pictures.len() < 8 && case.sound.is_empty() {
            failures.push(format!("{}: MAME drew only {} different pictures", case.name, pictures.len()));
        }
        let r = Reference::from_run(case, &theirs);
        failures.extend(compare_sound(case, &ours.audio, &r));
        if write {
            let p = reference_path(case);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, r.render(case, &version)).unwrap();
        } else if Reference::read_text(case) != r.render(case, &version) {
            failures.push(format!("{}: the reference file isn't what MAME produces", case.name));
        }
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}
