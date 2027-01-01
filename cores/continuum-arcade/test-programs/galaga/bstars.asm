; Bosconian's stars at each of their 64 speeds (GPL-3.0-only, cArcade's own), in each pair of sets, both ways
; round, and not before the game lights them.
    include "bosco.inc"
    FIRST 0x7800, 0x7C00
start:
    call clear
    WAITLOOP
frame:
    ld a, (FRAMES)
    cp 5
    jr nz, .lit
    ld (STARSON), a
.lit:
    ld a, (FRAMES)
    rrca
    rrca
    ld (STARS), a
    ld a, (FRAMES)
    rrca
    rrca
    rrca
    ld (SETA), a
    rrca
    ld (SETB), a
    rrca
    cpl
    ld (FLIP), a
    ret
nmi:
    retn
    FILLER
    BCLEARER
    IDLERS
    SAVEBIN "bstars.bin", 0, 0x3000
