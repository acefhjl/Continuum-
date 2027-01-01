#!/usr/bin/env python3
"""cArcade's own programs for the helper chips of the Galaga-family test boards (GPL-3.0-only), written for
Fujitsu's MB88 and assembled here into 51xx.bin, 53xx.bin, 50xx.bin, 54xx.bin and 52xx.bin. They share nothing with
Namco's programs but the pins: each does just enough to show that everything wired to its chip works.

    test-programs/galaga/helpers.py        (writes the five files beside itself)

51xx  A write resets the answer. Then the bytes read are: the first two input ports, the other two, and the
      count of VBLANKs its TC pin has seen; then round again.
53xx  Reads: the first bank of switches, the second, then its mode pins; then round again.
50xx  Remembers the last command and how many there have been. Reads: the command, the count, round again.
54xx  1n, 2n and 5n make output 0, 1 or 2 a square wave of height n, each about right for its filter.
52xx  A command n plays the sample ROMs from page n on, round and round: of the first ROM, or from 8 on the second.
      A nibble at each pulse of its TC pin, the low half of a byte first. 0 picks no ROM.
"""
from pathlib import Path


class Asm:
    ONE = {"nop": 0x00, "outo": 0x01, "outp": 0x02, "outr": 0x03, "tay": 0x04, "tath": 0x05, "tatl": 0x06, "icy": 0x08,
           "icm": 0x09, "x": 0x0B, "l": 0x0D, "adc": 0x0E, "ink": 0x12, "inr": 0x13, "tya": 0x14, "ttha": 0x15,
           "ttla": 0x16, "dcy": 0x18, "st": 0x1D, "setc": 0x21, "clrc": 0x23, "rti": 0x3C}
    ARG = {"tbit": 0x38, "tba": 0x4C, "xa": 0x50, "xy": 0x54, "lxi": 0x58, "ai": 0x70, "lyi": 0x80, "li": 0x90,
           "cyi": 0xA0, "ci": 0xB0}

    def __init__(self, size):
        self.rom, self.at, self.labels, self.fixes = bytearray(size), 0, {}, []

    def org(self, at):
        self.at = at

    def put(self, b):
        self.rom[self.at] = b
        self.at += 1

    def code(self, text):
        for line in text.strip().splitlines():
            words = line.split(";")[0].split()
            if not words:
                continue
            if words[0].endswith(":"):
                self.labels[words[0][:-1]] = self.at
                words = words[1:]
                if not words:
                    continue
            op = words[0]
            if op in self.ONE:
                self.put(self.ONE[op])
            elif op in self.ARG:
                self.put(self.ARG[op] + int(words[1], 0))
            elif op == "en":
                self.put(0x3E)
                self.put(int(words[1], 0))
            elif op == "jpl":                # taken when ST is set, like every jump
                self.fixes.append((self.at, words[1]))
                self.put(0x68)
                self.put(0)
            else:
                raise SystemExit(f"{op}?")

    def done(self, name):
        for at, label in self.fixes:
            to = self.labels[label]
            self.rom[at] |= to >> 8
            self.rom[at + 1] = to & 0xFF
        (Path(__file__).parent / name).write_bytes(self.rom)


# What the reading chips share: memory nibble 8 is which byte is next. A and Y are kept in 0 and 4.
START = """
    lxi 0
    lyi 8
    li 0
    st
    en {enables}
idle: jpl idle
"""
PAIR = """
    inr             ; port Y, and the next one, as one byte
    clrc
    outo
    icy
    inr
    setc
    outo
"""

a = Asm(0x400)
a.org(0)
a.code("jpl start")
a.code("jpl irq")
a.org(0x40)
a.code("start: nop" + START.format(enables="0x44"))
a.code("""
irq:
    xa 0
    xy 0
    ink
    tba 3           ; ST: K3 clear, a write
    jpl write
    lyi 8
    l
    ci 2
    jpl ports
    ttla
    clrc
    outo
    ttha
    setc
    outo
    jpl write
ports:
    lyi 8
    l
    icm
    nop
    tay
    cyi 0
    jpl second
    lyi 0
""" + PAIR + """
    jpl out
second:
    lyi 2
""" + PAIR + """
    jpl out
write:
    lyi 8
    li 0
    st
out:
    xy 0
    xa 0
    rti
""")
a.done("51xx.bin")

a = Asm(0x400)
a.code("jpl start")
a.code("jpl irq")
a.org(0x40)
a.code("start: nop" + START.format(enables="0x04"))
a.code("""
irq:
    xa 0
    xy 0
    lyi 8
    l
    ci 2
    jpl ports
    ink
    clrc
    outo
    li 5
    setc
    outo
    lyi 8
    li 0
    st
    jpl out
ports:
    lyi 8
    l
    icm
    nop
    tay
    cyi 0
    jpl second
    lyi 0
""" + PAIR + """
    jpl out
second:
    lyi 2
""" + PAIR + """
out:
    xy 0
    xa 0
    rti
""")
a.done("53xx.bin")

# Nibbles 9 and 10 are the command, 11 and 12 the count.
a = Asm(0x800)
a.code("jpl start")
a.code("jpl irq")
a.org(0x40)
a.code("start: nop" + START.format(enables="0x04"))
a.code("""
irq:
    xa 0
    xy 0
    lyi 2
    inr
    tba 0           ; ST: a write
    jpl write
    lyi 8
    l
    icm
    nop
    ci 0
    jpl count
    lyi 9
    jpl show
count:
    lyi 8
    li 0
    st
    lyi 11
show:
    l
    clrc
    outo
    icy
    nop
    l
    setc
    outo
    jpl out
write:
    lyi 0
    inr
    lyi 9
    st
    ink
    icy
    nop
    st
    lyi 11
    icm             ; ST clear when it goes round
    jpl first
    icy
    nop
    icm
    nop
first:
    lyi 8
    li 0
    st
out:
    xy 0
    xa 0
    rti
""")
a.done("50xx.bin")

# Nibbles 8, 9 and 10 are the outputs' heights, 11 and 12 count the rounds.
a = Asm(0x400)
a.code("jpl start")
a.code("jpl irq")
a.org(0x40)
a.code("""
start:
    lxi 0
    li 0
    lyi 8
    st
    lyi 9
    st
    lyi 10
    st
    lyi 11
    st
    lyi 12
    st
    en 0x04
round:
    lyi 11
    icm
    jpl same
    lyi 12
    icm
    nop
same:
    lyi 11
    tbit 0
    jpl low2
    lyi 10
    l
    jpl put2
low2:
    li 0
put2:
    lyi 1
    outr
    lyi 11
    tbit 2
    jpl low1
    lyi 9
    l
    jpl put1
low1:
    li 0
put1:
    setc
    outo
    lyi 12
    tbit 0
    jpl low0
    lyi 8
    l
    jpl put0
low0:
    li 0
put0:
    clrc
    outo
    jpl round
irq:
    xa 0
    xy 0
    ink
    ci 1
    jpl not1
    lyi 0
    inr
    lyi 8
    st
    jpl out
not1:
    ci 2
    jpl not2
    lyi 0
    inr
    lyi 9
    st
    jpl out
not2:
    ci 5
    jpl out
    lyi 0
    inr
    lyi 10
    st
out:
    xy 0
    xa 0
    rti
""")
a.done("54xx.bin")

# Nibbles 8 to 11 are the address, lowest first, 12 which half of the byte is next.
a = Asm(0x400)
a.code("jpl start")
a.code("jpl irq")
a.org(0x40)
a.code("""
start:
    lxi 0
    li 0
    lyi 8
    st
    lyi 9
    st
    lyi 10
    st
    lyi 12
    st
    li 15
    lyi 11
    st
    tatl
    en 0x44
address:
    lyi 8
    l
    lyi 2
    outr
    lyi 9
    l
    lyi 3
    outr
    lyi 10
    l
    clrc
    outo
    lyi 11
    l
    setc
    outo
wait:
    ttla
    ci 0
    jpl wait
    li 15
    tatl
    lyi 12
    icm
    nop
    tbit 0
    jpl second
    lyi 0
    inr
    outp
    jpl wait
second:
    lyi 1
    inr
    outp
    lyi 8
    icm
    jpl address
    icy
    nop
    icm
    jpl address
    icy
    nop
    icm
    nop
    jpl address
irq:
    xa 0
    xy 0
    lyi 8
    li 0
    st
    lyi 9
    st
    lyi 10
    ink
    st
    ci 0
    jpl some
    li 7
    jpl pick
some:
    ink
    tba 3
    jpl first
    li 13
    jpl pick
first:
    li 14
pick:
    lyi 11
    st
    xy 0
    xa 0
    rti
""")
a.done("52xx.bin")
