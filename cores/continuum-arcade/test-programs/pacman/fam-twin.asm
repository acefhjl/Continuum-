; The Pac-Man relatives' test (family.inc) on Ms Pac Man Twin: its encrypted program, its latch, and tiles changed under the beam (GPL-3.0-only, cArcade's own).
    DEFINE OUTNAME "fam-twin.bin"
    DEFINE IRQM 2
    DEFINE VECPAGE 0x3F
SOUND equ 0x5040
    DEFINE HASSOUND
    MACRO BANKLIST
    dw 0x5006
    ENDM
    MACRO OWN
    ld a, (FRAMES)
    ld (0x5080), a
    ld a, (0x50C0)
    ld (VRAM + 0x180), a
    ENDM
    include "famhw.inc"
    include "family.inc"
