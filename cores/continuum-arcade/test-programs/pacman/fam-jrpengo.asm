; The Pac-Man relatives' test (family.inc) on the Jr. Pac-Man bootleg on Pengo's board (GPL-3.0-only, cArcade's own).
    DEFINE OUTNAME "fam-jrpengo.bin"
    include "pengohw.inc"
    DEFINE HASSCROLL
SCROLL equ 0x9030
    MACRO BANKLIST
    dw 0x9042, 0x9046, 0x9047, 0x9045, 0x9044
    ENDM
    MACRO OWN
    ENDM
    include "family.inc"
