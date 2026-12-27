//! The Pac-Man board's relatives against MAME's recorded runs, everywhere (no MAME needed): Pengo,
//! Jr. Pac-Man, Ali Baba, The Glob and the rest (tests/common/family.rs) run cArcade's own test program,
//! loaded through the set list as the app loads a game, and every frame's picture and sound must be
//! what MAME 0.289 produced, recorded in tests/references/pacman-family by tests/pacman_family_mame.rs.
//! Halfway through each, the machine is saved and carried on by a new one from the save state.

mod common;

use common::family::*;

#[test]
fn every_frame_matches_mames_recorded_run() {
    let mut failures = Vec::new();
    for case in cases() {
        match compare(&case, &summary(&case, &run_ours(&case)), &read_reference(&case)) {
            Ok(()) => eprintln!("{}: all {} frames match MAME's", case.name, case.frames),
            Err(e) => failures.push(e),
        }
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}
