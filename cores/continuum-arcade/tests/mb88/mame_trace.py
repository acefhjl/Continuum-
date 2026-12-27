#!/usr/bin/env python3
"""Makes the programs and references for tests/mb88_mame.rs: MB88 programs of our own, run on the
two MB8843s of MAME's Dig Dug board (the 51xx and the 53xx), traced instruction by instruction.

Each program is 1 KB of made-up code from a fixed seed: interrupt vectors, handlers, subroutines and
long runs of random instructions with forward jumps, calls and page jumps, so every opcode runs
against ever-changing registers, flags and memory. The serial port is never switched on: none of the
Namco chips cArcade runs uses it, and MAME clocks it from its scheduler, not from the instructions.

A "digdug" set is built out of our own files only (a tiny Z80 program that lets the chips out of
reset and pokes them through the 06xx, zeros for the rest). <program>.<chip>.mame holds how many
instructions are compared, where the chip's IRQ pin changed, and an FNV-1a hash of each 1024 trace
lines. Nothing MAME made is committed but those.

    MAME=.../arcaderef python3 mame_trace.py [work dir]
"""

import os
import random
import re
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
BLOCK, COUNT = 1024, 65536
CHIPS = {"51xx": ":51xx:mcu", "53xx": ":53xx:mcu"}
PROGRAMS = {"mix": 1, "timer": 2, "flow": 3}
LINE = re.compile(r"\s*A=(.) X=(.) Y=(.) SI=(.) PIO=(..) T=(.)(.) SB=(.) F=(..) C=(\d+) ([0-9A-F]+): (.*)")


def program(kind, seed):
    rng = random.Random(seed)
    rom = bytearray(0x400)
    # Reset at 0, the external interrupt at 2, the timer's at 4, the serial port's at 6.
    rom[0:8] = bytes([0x68, 0x80, 0x68, 0x08, 0x68, 0x20, 0x68, 0x38])
    # The last three sit in the way of the main run, which jumps over them. Bit 2 of a far jump's or
    # call's opcode is an address line this chip doesn't have, so it's set at random.
    inline = [0x180, 0x280, 0x380]
    subs = [0x40, 0x4C, 0x58, 0x64] + [a + 2 for a in inline]

    def plain(n):
        out = bytearray()
        while len(out) < n:
            r = rng.random()
            if r < 0.40:
                # Any one-byte instruction that isn't a jump, a return or a two-byte one.
                b = rng.randrange(0x60)
                if b in (0x2C, 0x3C, 0x3D, 0x3E, 0x3F):
                    continue
                out.append(b)
            elif r < 0.72:
                out.append(0x70 + rng.randrange(0x50))
            elif r < 0.80:
                out.append(0x58 + rng.randrange(8))
            elif r < 0.86 and n - len(out) >= 2:
                # The timer, the TC pin and the interrupts on and off; never the serial port.
                out += bytes([0x3E, rng.choice([0x80, 0x82, 0x04, 0x86, 0x02, 0xC7, 0x84])])
            elif r < 0.88 and n - len(out) >= 2:
                out += bytes([0x3F, rng.choice([0x80, 0x02, 0x04, 0x86, 0x40])])
            else:
                out.append(rng.randrange(0x30))
                if out[-1] == 0x2C:
                    out[-1] = 0x10
        return out[:n]

    def put(at, code):
        rom[at:at + len(code)] = code

    for at, n in ((0x08, 23), (0x20, 23), (0x38, 7)):
        put(at, plain(n))
        # An instruction cut off by the end must not swallow the RTI.
        rom[at + n - 1] = 0x00
        rom[at + n] = 0x3C
    for at in subs:
        put(at, plain(11))
        rom[at + 10] = 0x00
        rom[at + 11] = 0x2C
    put(0x70, bytes(16))
    pc = 0x80
    jumpy = {"mix": 0.25, "timer": 0.15, "flow": 0.6}[kind]
    while pc < 0x3E0:
        if pc in inline:
            to = pc + 14
            put(pc, bytes([0x68 | to >> 8 | rng.choice([0, 4]), to & 0xFF]))
            pc = to
            continue
        left = 0x40 - (pc & 0x3F)
        r = rng.random()
        if r < jumpy and left > 14:
            how = rng.randrange(4)
            hop = rng.randrange(2, 9)
            if how == 0:
                rom[pc] = 0xC0 | (pc + 1 + hop) & 0x3F
                put(pc + 1, plain(hop))
                rom[pc + hop] = 0x00
                pc += 1 + hop
            elif how == 1:
                to = pc + 2 + hop
                put(pc, bytes([0x68 | to >> 8 | rng.choice([0, 4]), to & 0xFF]))
                put(pc + 2, plain(hop))
                rom[pc + 1 + hop] = 0x00
                pc = to
            else:
                to = rng.choice(subs)
                put(pc, bytes([0x60 | to >> 8 | rng.choice([0, 4]), to & 0xFF]))
                pc += 2
        elif kind == "timer" and r < jumpy + 0.08 and left > 6:
            # A short wait, so the timer runs on: AI 1 until it carries.
            put(pc, bytes([0x90, 0x71, 0xC0 | (pc + 1) & 0x3F]))
            pc += 3
        elif r > 0.97 and left < 40:
            # JPA to the start of the next page (A = 0), over the rest of this one.
            page = (pc >> 6) + 1
            if page > 0x0E:
                pc += 1
                continue
            put(pc, bytes([0x90, 0x3D, page]))
            pc = page << 6
        else:
            n = min(rng.randrange(1, 6), left)
            put(pc, plain(n))
            if rom[pc + n - 1] in (0x3E, 0x3F):
                rom[pc + n - 1] = 0x00
            pc += n
    while pc < 0x3FE:
        rom[pc] = 0x00
        pc += 1
    put(0x3FE, bytes([0x68, 0x80]))
    return bytes(rom)


# The Z80: interrupts off, let the custom chips out of reset, then for ever: select the 51xx and
# the 53xx through the 06xx (which pulses their IRQ pins) and wait, longer each time. The 06xx stays
# in read mode throughout, since the 51xx's K port shows it.
Z80 = bytearray(0x68)
Z80[0:] = bytes([
    0xF3, 0x31, 0x00, 0x8C,             # DI; LD SP,8C00h
    0x3E, 0x10, 0x32, 0x00, 0x71,       # 06xx: read, no chip, no clock
    0x3E, 0x01, 0x32, 0x25, 0x68,       # LD (6825h),1: a mode pin of the 53xx
    0x32, 0x23, 0x68,                   # LD (6823h),A: out of reset
    0x06, 0x01,                         # LD B,1
    0x32, 0x30, 0x68,                   # loop (0013h): the watchdog
    0x3E, 0xD3, 0x32, 0x00, 0x71,       # 06xx: read from chips 0 and 1
    0x78, 0x07, 0x07, 0x4F,             # LD A,B; RLCA; RLCA; LD C,A
    0x0D, 0x20, 0xFD,                   # DEC C; JR NZ
    0x3E, 0x10, 0x32, 0x00, 0x71,       # 06xx: off
    0x05, 0x18, 0xE9,                   # DEC B; JR loop
])
Z80 = bytes(Z80) + bytes(0x66 - len(Z80)) + bytes([0xED, 0x45])   # RETN at the NMI's address


def run(name, rom, chip, work):
    d = os.path.join(work, f"{name}-{chip}")
    for s in ("digdug", "namco51", "namco53"):
        os.makedirs(os.path.join(d, "roms", s), exist_ok=True)
    sizes = {"dd1a.1": 0x1000, "dd1a.2": 0x1000, "dd1a.3": 0x1000, "dd1a.4": 0x1000,
             "dd1a.5": 0x1000, "dd1a.6": 0x1000, "dd1.7": 0x1000, "dd1.9": 0x800,
             "dd1.15": 0x1000, "dd1.14": 0x1000, "dd1.13": 0x1000, "dd1.12": 0x1000,
             "dd1.11": 0x1000, "dd1.10b": 0x1000, "136007.113": 0x20, "136007.111": 0x100,
             "136007.112": 0x100, "136007.110": 0x100, "136007.109": 0x100}
    files = {k: bytes(v) for k, v in sizes.items()}
    files["dd1a.1"] = Z80 + bytes(0x1000 - len(Z80))
    for f, data in files.items():
        open(os.path.join(d, "roms/digdug", f), "wb").write(data)
    for c in ("51", "53"):
        open(os.path.join(d, f"roms/namco{c}/{c}xx.bin"), "wb").write(rom if chip == c + "xx" else bytes(1024))
    log, lua = os.path.join(d, "trace.log"), os.path.join(d, "trace.lua")
    with open(lua, "w") as f:
        f.write(
            "local dbg = manager.machine.debugger\n"
            f"dbg:command('focus {CHIPS[chip]}')\n"
            f'dbg.visible_cpu = manager.machine.devices["{CHIPS[chip]}"]\n'
            f"dbg:command('trace {log},{CHIPS[chip]},noloop,{{tracelog \"A=%X X=%X Y=%X SI=%X PIO=%02X "
            "T=%X%X SB=%X F=%02X C=%d \",a,x,y,si,pio,th,tl,sb,curflags,totalcycles}')\n")
    env = dict(os.environ, SDL_VIDEODRIVER="dummy", SDL_AUDIODRIVER="dummy")
    r = subprocess.run(
        [os.environ["MAME"], "digdug", "-rompath", os.path.join(d, "roms"), "-video", "none", "-sound",
         "none", "-nothrottle", "-skip_gameinfo", "-seconds_to_run", "1", "-debug", "-debugger",
         "none", "-autoboot_script", lua],
        cwd=d, env=env, capture_output=True, text=True)
    assert os.path.exists(log), r.stdout + r.stderr
    lines, events, last, ops = [], [], 0, set()
    with open(log) as f:
        for raw in f:
            if not raw.strip() or raw.strip().startswith("(interrupted"):
                continue
            m = LINE.match(raw)
            assert m, f"{name}: no state on {raw!r}"
            a, x, y, si, pio, th, tl, sb, flags, cycles, pc, _ = m.groups()
            level = int(flags, 16) >> 5 & 1
            if level != last:
                events.append(len(lines))
                last = level
            at = int(pc, 16) & 0x3FF
            ops.add(rom[at])
            lines.append(f"{at:03X} A={a} X={x} Y={y} SI={si} PIO={pio} T={th}{tl} SB={sb} F={flags} C={cycles}")
            if len(lines) == COUNT:
                break
    open(os.path.join(d, "trace"), "w").write("\n".join(lines))
    with open(os.path.join(HERE, f"{name}.{chip}.mame"), "w") as f:
        f.write(f"# MAME 0.289's trace of {name}.bin on Dig Dug's {chip} (an MB8843), made by mame_trace.py:\n"
                "# the instructions compared, where the IRQ pin changed (before which instruction), then an\n"
                f"# FNV-1a 64 hash of each {BLOCK} trace lines. First and last line:\n"
                f"# {lines[0]}\n# {lines[-1]}\n"
                f"instructions {len(lines)}\nirq {' '.join(map(str, events))}\n")
        for s in range(0, len(lines), BLOCK):
            h = 0xCBF29CE484222325
            for byte in ("\n".join(lines[s:s + BLOCK]) + "\n").encode():
                h = ((h ^ byte) * 0x100000001B3) & 0xFFFFFFFFFFFFFFFF
            f.write(f"{h:016x}\n")
    os.remove(log)
    print(f"{name} on the {chip}: {len(lines)} instructions, {len(events)} IRQ changes, {len(ops)} opcodes, last {lines[-1]}")
    return ops


if __name__ == "__main__":
    work = os.path.abspath(sys.argv[1] if len(sys.argv) > 1 else "mb88-trace")
    seen = set()
    for name, seed in PROGRAMS.items():
        rom = program(name, seed)
        open(os.path.join(HERE, name + ".bin"), "wb").write(rom)
        if "MAME" in os.environ:
            for chip in CHIPS:
                seen |= run(name, rom, chip, work)
    print("never run:", " ".join(f"{b:02X}" for b in range(256) if b not in seen))
