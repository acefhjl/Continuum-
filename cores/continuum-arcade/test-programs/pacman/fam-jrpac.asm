; The Pac-Man relatives' test (family.inc) on Jr. Pac-Man (GPL-3.0-only, cArcade's own).
    DEFINE OUTNAME "fam-jrpac.bin"
    DEFINE IRQM 2
    DEFINE VECPAGE 0x3F
SOUND equ 0x5040
    DEFINE HASSOUND
    DEFINE HASSCROLL
SCROLL equ 0x5080
    MACRO BANKLIST
    dw 0x5070, 0x5071, 0x5074, 0x5075, 0x5073
    ENDM
    MACRO OWN
    ENDM
    include "famhw.inc"
    include "family.inc"
