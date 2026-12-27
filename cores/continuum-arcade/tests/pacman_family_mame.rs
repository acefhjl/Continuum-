//! The Pac-Man board's relatives against MAME, live: each case of tests/common/family.rs runs on the
//! local reference MAME and on cArcade, and every frame's picture must match pixel for pixel, and its
//! sound sample for sample where the machine has Namco's sound chip (by level and spectrum where it
//! has others). Then the committed reference files
//! must be what MAME produced, for tests/pacman_family_board.rs, which runs everywhere.
//!
//! Without MAME it says SKIPPED and passes. CARCADE_WRITE_REFERENCES=1 rewrites the references,
//! CARCADE_ONLY=<case> runs one.

mod common;

use common::family::*;
use common::{first_difference, mame, mame_version};

#[test]
fn the_pacman_boards_relatives_match_mame() {
    let Some(mame) = mame() else {
        eprintln!("SKIPPED: no reference MAME here (set CARCADE_MAME to its binary)");
        return;
    };
    let version = mame_version(&mame);
    let write = std::env::var("CARCADE_WRITE_REFERENCES").is_ok_and(|v| v == "1");
    let only = std::env::var("CARCADE_ONLY").ok();
    let mut failures = Vec::new();
    for case in cases() {
        if only.as_deref().is_some_and(|o| !o.split(',').any(|n| n == case.name)) {
            continue;
        }
        let theirs = run_mame(&mame, &case);
        let ours = run_ours(&case);
        let recorded = summary(&case, &theirs);
        if let Err(e) = compare(&case, &summary(&case, &ours), &recorded) {
            // Said more closely where it can be.
            failures.push(if case.chips() { e } else { first_difference(case.name, &ours, &theirs).unwrap_or(e) });
        } else {
            eprintln!("{}: {} frames match MAME {version}", case.name, case.frames);
        }
        if write {
            write_reference(&case, &recorded, &version);
        } else if let Err(e) = compare(&case, &read_reference(&case), &recorded) {
            failures.push(format!("the reference file isn't what MAME produces: {e}"));
        }
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}
