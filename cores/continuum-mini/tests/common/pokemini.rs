//! Where PokeMini is, for the tests that compare cMini with it. A comparison with nothing to
//! compare with is a failure, not a pass.
#![allow(dead_code)]

use std::path::{Path, PathBuf};

/// Where `.kiro/notes/wip/tools/pokemini/build.sh` puts it.
const BUILT: &str = "/projects/sandbox/.scratch/pokemini";

/// The path the variable `name` gives, or `built` inside what the script made (`*` in it stands
/// for PokeMini's own folder). Fails the test when there is nothing there.
fn find(name: &str, built: &str) -> PathBuf {
    let path = match std::env::var(name) {
        Ok(p) => PathBuf::from(p),
        Err(_) => match built.strip_prefix("*/") {
            Some(inside) => source().join(inside),
            None => Path::new(BUILT).join(built),
        },
    };
    assert!(
        path.exists(),
        "PokeMini is missing, so this comparison did not run: no {} ({name}). \
         Run cores/continuum-mini/scripts/test-all.sh, which sets it up.",
        path.display()
    );
    path
}

fn source() -> PathBuf {
    let folders = std::fs::read_dir(BUILT).into_iter().flatten().flatten().map(|e| e.path());
    folders
        .into_iter()
        .find(|p| p.is_dir() && p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("PokeMini-")))
        .unwrap_or_else(|| Path::new(BUILT).join("PokeMini"))
}

pub fn cpu_harness() -> PathBuf {
    find("POKEMINI_CPU_HARNESS", "cpuharness")
}

pub fn harness() -> PathBuf {
    find("POKEMINI_HARNESS", "pmharness")
}

/// PokeMini's free start-up program.
pub fn bios() -> PathBuf {
    find("POKEMINI_BIOS", "*/freebios/freebios.min")
}

/// A folder of `.min` programs.
pub fn programs() -> PathBuf {
    find("POKEMINI_PROGRAMS", "*/dev-misc/examples")
}
