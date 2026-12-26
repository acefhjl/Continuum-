#!/usr/bin/env bash
# Builds the checks' own test programs. Needs arm-none-eabi-gcc, z80asm, rgbds and
# powerpc-linux-gnu-as.
# Usage: build.sh OUTPUT-FOLDER
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/../../.." && pwd)"
out="${1:?output folder}"
mkdir -p "$out"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
base="$root/cores/continuum-gb/scripts/mgba-suite-build"
cpu="-mthumb -mthumb-interwork -march=armv4t -mcpu=arm7tdmi"
arm-none-eabi-gcc -mthumb-interwork -march=armv4t -mcpu=arm7tdmi -c "$base/crt0.s" -o "$tmp/crt0.o"
arm-none-eabi-gcc $cpu -O2 -c "$root/cores/continuum-gb/scripts/p8-bench-build/irq.c" -o "$tmp/irq.o"

gba() { # name, -D, game code
    arm-none-eabi-gcc $cpu -O2 -Wall -Werror -ffreestanding -fno-tree-loop-distribute-patterns \
        -DROM_"$2" -c "$here/gba.c" -o "$tmp/$1.o"
    arm-none-eabi-gcc $cpu -nostartfiles -specs=nosys.specs -Wl,--no-warn-rwx-segments \
        -T "$base/gba.ld" "$tmp/crt0.o" "$tmp/$1.o" "$tmp/irq.o" -o "$tmp/$1.elf" -lgcc
    arm-none-eabi-objcopy -O binary "$tmp/$1.elf" "$out/$1.gba"
    # Title, game code, the fixed byte and the header's check byte. Nintendo's logo is left out.
    python3 -I - "$out/$1.gba" "$1" "$3" <<'PY'
import sys
path, title, code = sys.argv[1:]
b = bytearray(open(path, "rb").read())
b += bytes(-len(b) % 0x10000)
b[0xA0:0xAC] = title.upper().encode()[:12].ljust(12, b"\0")
b[0xAC:0xB0] = code.encode()
b[0xB0:0xB2] = b"00"
b[0xB2] = 0x96
b[0xBD] = -(0x19 + sum(b[0xA0:0xBD])) & 0xFF
open(path, "wb").write(b)
PY
}
gba save_sram SRAM VSRE
gba save_flash64 FLASH64 VF6E
gba save_flash128 FLASH128 VF1E
gba save_eeprom EEPROM VEEE
gba loud LOUD VLDE
gba sprites SPRITES VSPE
gba solar SOLAR U3IE # the code the core knows a Boktai cartridge by
gba ra_gba RA VRAE
gba soak SOAK VSKE

gb() { # output, source, title, rgbasm flags, rgbfix flags
    rgbasm $4 -o "$tmp/gb.o" "$here/$2.asm"
    rgblink -o "$out/$1" "$tmp/gb.o"
    rgbfix -p 0 -t "$3" $5 "$out/$1" 2>/dev/null || rgbfix -p 0 -t "$3" $5 "$out/$1"
}
gb rtc.gbc rtc VRFYRTC "" "-v -c -m 0x10 -r 2"
gb ra.gb ra VRFYRA "" "-v"
gb ra.gbc ra VRFYRAC "-DCOLOR" "-v -C"
z80asm -o "$out/eeprom.bin" "$here/eeprom.z80"

dol() { # name, RUMBLE
    powerpc-linux-gnu-as -mregnames --defsym RUMBLE="$2" -o "$tmp/gc.o" "$here/gc.s"
    powerpc-linux-gnu-ld -Ttext 0x80003100 -e _start -o "$tmp/gc.elf" "$tmp/gc.o"
    powerpc-linux-gnu-objcopy -O binary -j .text "$tmp/gc.elf" "$tmp/gc.bin"
    # The header: one piece of code, where it goes and where it starts.
    python3 -I - "$tmp/gc.bin" "$out/$1.dol" <<'PY'
import struct, sys
code = open(sys.argv[1], "rb").read()
code += bytes(-len(code) % 32)
h = bytearray(0x100)
struct.pack_into(">I", h, 0x00, 0x100)
struct.pack_into(">I", h, 0x48, 0x80003100)
struct.pack_into(">I", h, 0x90, len(code))
struct.pack_into(">I", h, 0xE0, 0x80003100)
open(sys.argv[2], "wb").write(h + code)
PY
}
dol cards 0
dol rumble 1
ls -la "$out"
