#!/usr/bin/env bash
# Every cMini test, PokeMini set up first (downloaded and built once), since most of cMini's proof
# is running next to it. Without PokeMini those tests fail and say so; they never pass unrun.
set -euo pipefail
cd "$(dirname "$0")/.."
bash ../../.kiro/notes/wip/tools/pokemini/build.sh
cargo test --release --no-fail-fast "$@"
