; The Pac-Man relatives' test (family.inc) on Number Crash (GPL-3.0-only, cArcade's own).
    DEFINE OUTNAME "fam-numcrash.bin"
    DEFINE IRQM 2
    DEFINE VECPAGE 0x37
SOUND equ 0x5040
    DEFINE HASSOUND
    MACRO BANKLIST
    dw 0x5007, 0x5006
    ENDM
    MACRO OWN
    ENDM
    include "famhw.inc"
    include "family.inc"
