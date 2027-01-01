; Bosconian's sounds through its own mixer (GPL-3.0-only, cArcade's own): the 52xx's voice from two of its
; sample ROMs, the 54xx's three outputs and the sound chip, one after another and then together, 32 frames
; each.
    include "bosco.inc"
    FIRST 0x7800, 0x7C00
start:
    call clear
    ld hl, SOUND
    ld bc, 0x20
    xor a
    call fill
    ld a, 1
    ld (RUN2), a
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
    push hl
    ld hl, TUNE
    ld b, 5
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
    inc hl
    inc hl
    inc hl
    ld a, 0x42              ; the voice's command: the 06xx gives the 52xx its interrupt some 1,500 cycles on
    ld (IOCTRL2), a
    ld a, (hl)
    ld (IODATA2), a
    ld bc, 250
.pause:
    dec bc
    ld a, b
    or c
    jr nz, .pause
    ld a, 0x10
    ld (IOCTRL2), a
    ret
TUNE:
    DB 0x05, 0, 0x11, 0, 0x12, 9, 0x13, 0, 0x14, 0
STEPS:                      ; the sound chip's loudness, the 54xx's three outputs, the 52xx's command
    DB 0, 0x10, 0x20, 0x50, 1, 0, 0, 0
    DB 0, 0x10, 0x20, 0x50, 5, 0, 0, 0
    DB 0, 0x10, 0x20, 0x50, 9, 0, 0, 0
    DB 0, 0x1F, 0x20, 0x50, 0, 0, 0, 0
    DB 0, 0x10, 0x2F, 0x50, 0, 0, 0, 0
    DB 0, 0x10, 0x20, 0x5F, 0, 0, 0, 0
    DB 15, 0x10, 0x20, 0x50, 0, 0, 0, 0
    DB 15, 0x17, 0x2A, 0x55, 13, 0, 0, 0
    MOVER
    FILLER
    BCLEARER
    DS 0x1000 - $, 0
    DISP 0
    di
    ld sp, 0x7E00
.idle:
    halt
    jr .idle
    DS 0x66 - $, 0
    retn
    ENT
    DS 0x2000 - $, 0
    DISP 0
    di
    halt
    ENT
    DS 0x3000 - $, 0
    SAVEBIN "bsound.bin", 0, 0x3000
