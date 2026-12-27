; The Pac-Man relatives' test (family.inc) on Epos' daughterboard: its four decodings, one at a time (GPL-3.0-only, cArcade's own).
    DEFINE OUTNAME "fam-epos.bin"
    DEFINE IRQM 2
    DEFINE VECPAGE 0x3F
SOUND equ 0x5040
    DEFINE HASSOUND
    MACRO BANKLIST
    dw 0x4900
    ENDM
    MACRO OWN
    call epos
    ENDM
    DEFINE HASOWN
    MACRO OWNCODE
; From the program's own decoding: one up and back, one down and back.
epos:
    ld hl, (FRAMES)
    add hl, hl
    add hl, hl
    add hl, hl
    add hl, hl
    ld a, h
    and 0x3F
    ld h, a
    push hl
    ld bc, VRAM + 0x180
    ld de, 0x0564
    call RAMCODE
    pop hl
    ld bc, VRAM + 0x200
    ld de, 0x206B
    jp RAMCODE
    ENDM
    include "famhw.inc"
    include "family.inc"
