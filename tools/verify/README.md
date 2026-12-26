# Checks on a test build

The test checklist for build 261 (`.kiro/notes/TESTING.md`), as far as it can be done without a
phone. `.github/workflows/verify.yml` runs it; nothing here goes into the app.

Nothing of the project is replaced by a stand-in: the cores are the shipped ones, the Linux and Mac
checks load them through the app's own `emulator-bridge`, and the simulator checks run inside the
real app. Two things outside the project are: RetroAchievements' server (a set made for our own
test games) and the phone's motors, which a simulator does not have.

| Part | What it is |
|---|---|
| `fetch-homebrew.sh` | free homebrew games, each pinned by its SHA-256 |
| `roms/` | our own test games, built from source |
| `sameboy/` | SameBoy, built from source, for real states of its own |
| `harness/` | the engine checks (`verify run LIBS FIXTURES OUT.json`) |
| `arcade.sh` | Radar Scope's tests in `cores/continuum-arcade` |
| `sim/` | the app in the iOS Simulator with `AppChecks.swift` inside it |
| `report.py` | the table |

Every check runs on build 261's code and on the commit being checked, so the table shows which
faults were in 261 and which are gone.

For the cartridge clock the saved time is moved two hours back, which is what two hours shut looks
like to a game: the clock then has to be two hours on.

A new check goes into `CHECKS` in `harness/src/main.rs` (engine) or `sim/AppChecks.swift` (app), and
into `ROWS` in `report.py`.
