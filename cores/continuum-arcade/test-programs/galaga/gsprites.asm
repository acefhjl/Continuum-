; Galaga's sprites (GPL-3.0-only, cArcade's own): all 64 in new random places, shapes, sizes and turns on
; each frame, over see-through letters, the screen flipped every other 32 frames.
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
    WAITLOOP
frame:
    ld ix, 0x8B80
    ld b, 64
.one:
    call rand
    ld (ix), l
    ld (ix + 1), h
    call rand
    push hl
    pop de
    push ix
    pop hl
    ld a, h
    add a, 8
    ld h, a
    ld (hl), e
    inc l
    ld (hl), d
    ld a, h
    add a, 8
    ld h, a
    push hl
    call rand
    pop hl
    ld (hl), a
    dec l
    rrca
    rrca
    rrca
    ld (hl), a
    inc ix
    inc ix
    djnz .one
    ld a, (FRAMES)
    rlca
    rlca
    rlca
    ld (LATCH + 7), a
    ret
nmi:
    retn
    FILLER
    IDLERS
    SAVEBIN "gsprites.bin", 0, 0x3000
