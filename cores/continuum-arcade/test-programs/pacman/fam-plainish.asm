; The Pac-Man relatives' test (family.inc) on the plain board's map (Jump Shot's encrypted program, and Super ABC's four games) (GPL-3.0-only, cArcade's own).
    DEFINE OUTNAME "fam-plainish.bin"
    DEFINE IRQM 2
    DEFINE VECPAGE 0x3F
SOUND equ 0x5040
    DEFINE HASSOUND
    MACRO BANKLIST
    dw 0x4900
    ENDM
    MACRO OWN
    ; Super ABC: the game whose program and graphics show, and some of its program
    ld a, (FRAMES)
    add a, a
    ld (0x5002), a
    ld a, (0x3F00)
    ld (VRAM + 0x180), a
    ld a, (0x9F00)
    ld (VRAM + 0x181), a
    ld a, (0xBF00)
    ld (VRAM + 0x182), a
    ld a, (0x4900)
    ld (VRAM + 0x183), a
    ENDM
    include "famhw.inc"
    include "family.inc"
