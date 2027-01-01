#!/usr/bin/env bash
# mGBA's test suite built the way its author builds it: with devkitPro's own compiler and library,
# taken out of the images they publish on Docker Hub (no Docker needed). About 450 MB to download.
#
# Two ROMs, because the suite's answers were read off a console with the compiler of the day, and
# some of them count that compiler's own instructions ("Flip", "Hblank", "Break", and when "Layer
# toggle 2" switches its background on). A newer compiler gives a ROM that a real console fails too:
#   test-roms/mgba-suite-rom/suite-2026.gba   the May 2026 answers, gcc 15.2
#   test-roms/mgba-suite-rom/suite-2024.gba   "Layer toggle 2" as it was written, gcc 14.2
# tests/mgba_suite.rs runs both. $1 is the working folder (default /tmp/cboy-devkitarm).
set -euo pipefail
crate="$(cd "$(dirname "$0")/../.." && pwd)"
work="${1:-/tmp/cboy-devkitarm}"
out="$crate/test-roms/mgba-suite-rom"
hub=https://registry-1.docker.io/v2/devkitpro/devkitarm
mkdir -p "$work" "$out"

kit() { # tag: the image's /opt/devkitpro into $work/$1
  [ -x "$work/$1/opt/devkitpro/devkitARM/bin/arm-none-eabi-gcc" ] && return 0
  rm -rf "${work:?}/$1" && mkdir -p "$work/$1"
  local token accept digest
  token="$(curl -fsSL 'https://auth.docker.io/token?service=registry.docker.io&scope=repository:devkitpro/devkitarm:pull' \
    | python3 -I -c 'import json,sys; print(json.load(sys.stdin)["token"])')"
  accept='Accept: application/vnd.oci.image.index.v1+json,application/vnd.oci.image.manifest.v1+json,application/vnd.docker.distribution.manifest.list.v2+json,application/vnd.docker.distribution.manifest.v2+json'
  manifest() { curl -fsSL -H "Authorization: Bearer $token" -H "$accept" "$hub/manifests/$1"; }
  manifest "$1" > "$work/manifest.json"
  digest="$(python3 -I -c '
import json, sys
for m in json.load(open(sys.argv[1])).get("manifests", []):
    if m["platform"]["architecture"] == "amd64": print(m["digest"])' "$work/manifest.json")"
  [ -z "$digest" ] || manifest "$digest" > "$work/manifest.json"
  for digest in $(python3 -I -c 'import json,sys; [print(l["digest"]) for l in json.load(open(sys.argv[1]))["layers"]]' "$work/manifest.json"); do
    curl -fsSL -H "Authorization: Bearer $token" "$hub/blobs/$digest" -o "$work/layer"
    echo "${digest#sha256:}  $work/layer" | sha256sum -c --quiet -
    # Counted to the end: a grep that leaves early would make tar, and so the line, fail.
    if [ "$(tar -tzf "$work/layer" | grep -c '^opt/devkitpro/.' || true)" -gt 0 ]; then
      tar -xzf "$work/layer" -C "$work/$1" --wildcards 'opt/devkitpro/*'
    fi
  done
  rm -f "$work/layer"
}

build() { # tag, commit of the suite, name
  kit "$1"
  rm -rf "$work/src" && mkdir "$work/src"
  curl -fsSL "https://codeload.github.com/mgba-emu/suite/tar.gz/$2" | tar -xz -C "$work/src" --strip-components=1
  export DEVKITPRO="$work/$1/opt/devkitpro"
  DEVKITARM="$DEVKITPRO/devkitARM" PATH="$DEVKITPRO/tools/bin:$PATH" make -C "$work/src" > "$work/make.log" 2>&1 \
    || { tail -20 "$work/make.log"; exit 1; }
  cp "$work/src/suite.gba" "$out/$3"
  echo "built $out/$3"
}

build 20260221 e6942030d25ffe3ba76c72b73a86da073ec857cc suite-2026.gba
build 20240918 0293d27 suite-2024.gba
