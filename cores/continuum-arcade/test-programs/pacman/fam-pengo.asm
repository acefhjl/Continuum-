; The Pac-Man relatives' test (family.inc) on Pengo (GPL-3.0-only, cArcade's own).
    DEFINE OUTNAME "fam-pengo.bin"
    include "pengohw.inc"
    MACRO BANKLIST
    dw 0x9042, 0x9046, 0x9047
    ENDM
    MACRO OWN
    ENDM
    include "family.inc"
