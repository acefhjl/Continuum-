; The Pac-Man relatives' test (family.inc) on Dream Shopper: its NMI and its AY-3-8910 (GPL-3.0-only, cArcade's own).
    DEFINE OUTNAME "fam-dremshpr.bin"
    DEFINE IRQM 3
AYDATA equ 6
AYADDR equ 7

    MACRO BANKLIST
    dw 0x5007
    ENDM
    MACRO OWN
    call chips
    ENDM

    include "famay.inc"
    include "famhw.inc"
    include "family.inc"
