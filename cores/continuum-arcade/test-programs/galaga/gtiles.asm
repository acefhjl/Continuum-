; Galaga's text layer (GPL-3.0-only, cArcade's own): every tile in every colour over the frames, the
; layer's four odd columns included, on the screen the right way up and flipped (and on Gatsbee's board, from
; both of its banks).
    include "hw.inc"
    FIRST 0x8800, 0x8B80
start:
    ld hl, 0x8000
    ld bc, 0x1000
    xor a
    ld (0x8800), a
    call clear
    WAITLOOP
clear:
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
    jp fill
frame:
    ld a, (FRAMES)
    ld c, a
    ld hl, 0x8000
    ld b, 0
.codes:
    ld a, l
    add a, c
    ld (hl), a
    inc h
    add a, 0x55
    ld (hl), a
    inc h
    add a, c
    ld (hl), a
    inc h
    xor h
    ld (hl), a
    ld h, 0x84
    ld a, l
    rrca
    rrca
    add a, c
    ld (hl), a
    inc h
    add a, l
    ld (hl), a
    inc h
    xor c
    ld (hl), a
    inc h
    add a, 0x31
    ld (hl), a
    ld h, 0x80
    inc l
    djnz .codes
    ld a, c
    rlca
    rlca
    rlca
    ld (LATCH + 7), a
    rlca
    ld (0), a               ; Gatsbee's second bank of letters; on Galaga it's only the program's ROM
    ret
nmi:
    retn
    FILLER
    IDLERS
    SAVEBIN "gtiles.bin", 0, 0x3000
