#!/usr/bin/env bash
# Fetches SameBoy (MIT) at a pinned release, builds its core and free boot ROMs, and has it
# make real save states and say which frames the games leave empty. Needs rgbds on the PATH.
# Usage: build.sh WORK-FOLDER HOMEBREW-FOLDER OUTPUT-FOLDER
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
work="$1" games="$2" out="$3"
tag=v1.0.2
mkdir -p "$work" "$out"
if [ ! -d "$work/sameboy" ]; then
    mkdir "$work/sameboy"
    curl -fsSL --retry 5 --retry-all-errors "https://codeload.github.com/LIJI32/SameBoy/tar.gz/refs/tags/$tag" \
        | tar xz -C "$work/sameboy" --strip-components=1
fi
make -C "$work/sameboy" -j"$(nproc)" bootroms lib CONF=release >"$work/make.log" 2>&1 || { tail -30 "$work/make.log"; exit 1; }
gcc -O2 -std=gnu11 -DGB_INTERNAL -D_GNU_SOURCE -w -o "$work/sbtool" "$here/tool.c" \
    -I"$work/sameboy" "$work/sameboy/build/lib/libsameboy.a" -lm
boot="$work/sameboy/build/bin/BootROMs"
"$work/sbtool" state dmg "$boot/dmg_boot.bin" "$games/adjustris.gb" "$out/adjustris.gb.s0" "$out/adjustris.gb.rgb"
"$work/sbtool" state cgb "$boot/cgb_boot.bin" "$games/ucity.gbc" "$out/ucity.gbc.s0" "$out/ucity.gbc.rgb"
# The frames each game itself leaves empty, so that cBoy is only blamed for ones of its own.
for game in libbet.gb adjustris.gb ucity.gbc petris.gbc; do
    model=cgb
    [ "$game" = adjustris.gb ] && model=dmg # the one with no Color side
    "$work/sbtool" blanks $model "$boot/${model}_boot.bin" "$games/$game" | tail -1 >"$out/$game.blanks"
    echo "$game: $(cat "$out/$game.blanks") empty frames of its own"
done
echo "SameBoy $tag"
ls -la "$out"
