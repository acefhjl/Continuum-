; The Pac-Man relatives' test (family.inc) on MTV Rock-N-Roll Trivia: its questions and its protection (GPL-3.0-only, cArcade's own).
    DEFINE OUTNAME "fam-rocktrv.bin"
    DEFINE IRQM 2
    DEFINE VECPAGE 0x3F
SOUND equ 0x5040
    DEFINE HASSOUND
    MACRO BANKLIST
    dw 0x5006
    ENDM
    MACRO OWN
    ld a, (FRAMES)
    and 7
    ld (0x5FF0), a
    ld a, (FRAMES)
    ld (0x5FE0), a
    add a, 0x35
    ld (0x5FE1), a
    add a, 0x35
    ld (0x5FE2), a
    add a, 0x35
    ld (0x5FE3), a
    ld a, (0x5FE0)
    ld (VRAM + 0x180), a
    ld a, (0x5FE4)
    ld (VRAM + 0x181), a
    ld a, (0x5FE8)
    ld (VRAM + 0x182), a
    ld a, (0x5FEC)
    ld (VRAM + 0x183), a
    ld a, (0x5FFF)
    ld (VRAM + 0x184), a
    ld a, (0x7FFE)
    ld (VRAM + 0x185), a
    ld a, (0x7FEE)
    ld (VRAM + 0x186), a
    ld hl, (SWEEPR)
    set 7, h
    ld de, VRAM + 0x1C0
    ld bc, 32
    ldir
    ENDM
    include "famhw.inc"
    include "family.inc"
