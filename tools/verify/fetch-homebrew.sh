#!/usr/bin/env bash
# Fetches the public homebrew games the checks play. Free games only, none kept in this
# repository, each pinned to a commit or a release and to its SHA-256.
# Usage: fetch-homebrew.sh OUTPUT-FOLDER
set -euo pipefail
out="${1:?output folder}"
mkdir -p "$out"
raw=https://raw.githubusercontent.com
while read -r file sum address; do
    curl -fsSL --retry 5 --retry-all-errors -o "$out/$file" "${address/RAW/$raw}" </dev/null
    now="$(sha256sum "$out/$file" | cut -d' ' -f1)"
    [ "$now" = "$sum" ] || { echo "$file is not the file it was ($now): $address" >&2; exit 1; }
done <<'LIST'
libbet.gb 3607412031c8287cf878299ce96e581e85b852dde703806343b95576fa3ff1a9 https://github.com/pinobatch/libbet/releases/download/v0.08/libbet.gb
adjustris.gb b6c8affe6d906419cfc99ff459718f33a1868af03254a2f65cea2a9430394712 https://github.com/tbsp/Adjustris/releases/download/v1.1/adjustris.gb
ucity.gbc 9422ee2ca7b7ea1d46b58b2a429fff3f354dfd3e732dee1e7ae6220f148ce6e0 https://github.com/AntonioND/ucity/releases/download/v1.3/ucity.gbc
petris.gbc cd4c653434f4e5d8eed4e622e34c7847f59323d4137bed4d48df8735da7c8dcf RAW/bbbbbr/Petris/eb7b0c85012edb08f6814ab061878bdd800ff065/rom/Petris_1.2.gbc
petris.gg 2de507b5708cc66020a700e3f4674216cb3374fc5d39369da86221bb34a07ba9 RAW/bbbbbr/Petris/eb7b0c85012edb08f6814ab061878bdd800ff065/rom/Petris-beta-2021-10-10.gg
tunnel.gg becd29c22054b670f78aaed8e7c168c2388bea01d719e041ee77e0f2ff09cb73 https://github.com/liamhays/tunnel/releases/download/v1.0/tunnel.gg
astroforce.sms bda7559983e6369c23e92cce15278ab3a9fb831781896fb0eb482dda563be22d RAW/retrobrews/sms-games/81fb3d1b9d435eb5af930e3ac2bc39de1fdcb730/astroforce.sms
chase.a78 ef1712c861380bfddfc075275f317c84c1fe9fb246340d14d0661673611220e8 RAW/00-Lonewolf-Programmer-00/Chase-Atari7800/d2c3bb6d82f18cb47d8f1f5f759dbf00e83b0d2d/bin/chase%202021-02-06.bas.a78
deathtrap.min 2fb473ff049068008465272f5c5b3e2d58175b07ce92c7bd6cf715537cbadd9c RAW/gameblabla/deathtrap-pm/13c6c326b37da52d52771a8d29944403086d6335/deathtrap.min
skyland.gba 516f185f206366f9d44ed2df0d8afb2bc0e2f7d3adc2a2ed6e686c6c3eb4ac90 https://github.com/evanbowman/skyland-gba/releases/download/2022.1.7.0/Skyland.gba
pong.gba 3c850319ddef6d237756dd64b85ddf3b75bf7c096feb2408ed1b2dd0a05a0158 RAW/ZeroDayArcade/Pong-Homebrew-GBA/c784b6036a4f188c50932b411e98126bfcbd07d6/Pong-Homebrew-GBA.gba
LIST
ls -la "$out"
