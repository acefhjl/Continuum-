; The sound chip's three voices and the 54xx's three outputs through their filters (GPL-3.0-only, cArcade's
; own), one after another and then together, 32 frames each.
    include "hw.inc"
    FIRST 0x8800, 0x8B80
start:
    call clear
    ld hl, SOUND
    ld bc, 0x20
    xor a
    call fill
    ld a, 1
    ld (RUN), a
    WAITLOOP
frame:
    ld a, (FRAMES)
    ld c, a
    and 0x1F
    cp 1
    ret nz
    ld a, c
    rrca
    rrca
    and 0x38
    ld hl, STEPS
    ld e, a
    ld d, 0
    add hl, de
    ld a, (hl)
    ld (SOUND + 0x15), a
    inc hl
    ld a, (hl)
    ld (SOUND + 0x1A), a
    inc hl
    ld a, (hl)
    ld (SOUND + 0x1F), a
    inc hl
    push hl
    ld hl, TUNES
    ld b, 13
.tune:
    ld e, (hl)
    inc hl
    ld a, (hl)
    inc hl
    ld d, high SOUND
    ld (de), a
    djnz .tune
    pop hl
    push hl
    exx
    pop hl
    ld de, IODATA
    ld bc, 3
    exx
    ld a, 0xA8
    ld (IOCTRL), a
    ret
TUNES:                      ; each voice's waveform and its 20-bit (the others' 16-bit) pitch
    DB 0x05, 0, 0x0A, 1, 0x0F, 2
    DB 0x11, 0, 0x12, 9, 0x13, 0, 0x14, 0
    DB 0x17, 7, 0x18, 1, 0x19, 0
    DB 0x1C, 4, 0x1D, 3, 0x1E, 0
STEPS:                      ; the voices' loudness, then the 54xx's three outputs
    DB 15, 0, 0, 0x10, 0x20, 0x50, 0, 0
    DB 0, 12, 0, 0x10, 0x20, 0x50, 0, 0
    DB 0, 0, 9, 0x10, 0x20, 0x50, 0, 0
    DB 0, 0, 0, 0x1F, 0x20, 0x50, 0, 0
    DB 0, 0, 0, 0x10, 0x2F, 0x50, 0, 0
    DB 0, 0, 0, 0x10, 0x20, 0x5F, 0, 0
    DB 0, 0, 0, 0x17, 0x2A, 0x55, 0, 0
    DB 15, 15, 15, 0x1F, 0x2F, 0x5F, 0, 0
    MOVER
    FILLER
    CLEARER
    IDLERS
    SAVEBIN "gsound.bin", 0, 0x3000
