; Dig Dug's picture (GPL-3.0-only, cArcade's own): its letters over its pictures in every colour setting,
; the ground switched off, 64 sprites of both sizes everywhere, the right way up and flipped.
    include "hw.inc"
    FIRST 0x8800, 0x8B80
start:
    call clear
    ld a, 0xFF              ; no sprite reaches the screen at first
    ld hl, 0x9380
    ld bc, 0x80
    call fill
    WAITLOOP
frame:
    ld hl, (FRAMES)         ; a quarter of the letters a frame, one after another
    ld a, l
    and 3
    add a, 0x80
    ld h, a
    ld c, l
    ld l, 0
.letters:
    ld a, l
    rlca
    xor c
    add a, h
    ld (hl), a
    inc l
    jr nz, .letters
    ld a, c
    rrca
    rrca
    ld hl, LATCH
    ld b, 6
.bits:
    ld (hl), a
    inc l
    rrca
    djnz .bits
    ld a, c
    rlca
    rlca
    ld (LATCH + 7), a
    ld a, c
    cp 24
    ret c
    ld b, 0x20              ; half the sprites a frame, wherever the numbers fall
    and 1
    rrca
    rrca
    add a, 0x80
    ld l, a
.sprites:
    push hl
    call rand
    ld d, h
    ld e, l
    pop hl
    ld h, 0x8B
    ld (hl), d
    ld h, 0x9B
    ld (hl), e
    inc l
    ld (hl), d
    ld h, 0x8B
    ld (hl), e
    push hl
    call rand
    ld d, h
    ld e, l
    pop hl
    ld h, 0x93
    ld (hl), d
    dec l
    ld (hl), e
    inc l
    inc l
    djnz .sprites
    ret
nmi:
    retn
    FILLER
    CLEARER
    IDLERS
    SAVEBIN "ddvideo.bin", 0, 0x3000
