; Galaga's star field (GPL-3.0-only, cArcade's own): each of its eight speeds with each of its four sets of
; stars for four frames, then off for two (which starts it over), behind an empty screen.
    include "hw.inc"
    FIRST 0x8800, 0x8B80
start:
    ld hl, 0x8000
    ld bc, 0x800
    xor a
    call fill
    ld hl, 0x8800
    ld bc, 0x300
    xor a
    call fill
    ld hl, 0x8B80
    ld bc, 0x80
    xor a
    call fill
    ld hl, 0x9000
    ld bc, 0x400
    xor a
    call fill
    ld hl, 0x9800
    ld bc, 0x400
    xor a
    call fill
    WAITLOOP
frame:
    ld a, (FRAMES)
    rrca
    rrca
    ld hl, LATCH
    ld b, 5
.bits:
    ld (hl), a
    inc l
    rrca
    djnz .bits
    ld a, (FRAMES)
    and 0x3F
    cp 0x3E
    ld a, 1
    jr c, .on
    xor a
.on:
    ld (hl), a
    ret
nmi:
    retn
    FILLER
    IDLERS
    SAVEBIN "gstars.bin", 0, 0x3000
