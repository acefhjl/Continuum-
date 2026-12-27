; The Pac-Man relatives' test (family.inc) on Sidam's Crush Roller: its AY-3-8912 (GPL-3.0-only, cArcade's own).
    DEFINE OUTNAME "fam-crushs.bin"
    DEFINE IRQM 1
    DEFINE AYREADS
AYDATA equ 0
AYADDR equ 1

    MACRO BANKLIST
    dw 0x5007
    ENDM
    MACRO OWN
    call chips
    ENDM

    include "famay.inc"
    include "famhw.inc"
    include "family.inc"
