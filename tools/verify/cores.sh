#!/usr/bin/env bash
# Builds this project's own cores of the source tree ROOT for this machine into OUT.
# Usage: cores.sh ROOT OUT core...
set -euo pipefail
root="$(cd "$1" && pwd)"
mkdir -p "$2"
out="$(cd "$2" && pwd)"
shift 2
for core in "$@"; do
    (cd "$root/cores/continuum-$core" && cargo build --release)
    cp "$root/cores/continuum-$core/target/release/libcontinuum_$core".* "$out/"
done
ls -la "$out"
