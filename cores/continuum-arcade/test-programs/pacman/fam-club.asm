; The Pac-Man relatives' test (family.inc) on Pacman Club: its two sticks through one set of lines, and its latch (GPL-3.0-only, cArcade's own).
    DEFINE OUTNAME "fam-club.bin"
    DEFINE IRQM 2
    DEFINE VECPAGE 0x3F
SOUND equ 0x5040
    DEFINE HASSOUND
    MACRO BANKLIST
    dw 0x5004, 0x5005
    ENDM
    MACRO OWN
    ld a, (FRAMES)
    ld (0x5080), a
    ld a, (0x50C0)
    ld (VRAM + 0x180), a
    ld a, (0x5000)
    ld (VRAM + 0x181), a
    ld a, (0x5040)
    ld (VRAM + 0x182), a
    ENDM
    include "famhw.inc"
    include "family.inc"
