; The helper chips behind the 06xx (GPL-3.0-only, cArcade's own): each frame starts one job, reading the
; 51xx or writing it or the 54xx at one of the 06xx's speeds the games use, and shows what the last ones
; read. (Faster ones have the Z80 and the chip at the port at the same moment, where MAME hands over what
; was there before.)
    include "hw.inc"
BUF     = 0x8A00
    FIRST 0x8800, 0x8B80
start:
    call clear
    ld hl, BUF
    ld bc, 0x40
    xor a
    call fill
    inc a
    ld (RUN), a
    WAITLOOP
frame:
    ld a, (IOCTRL)
    ld (BUF + 0x20), a
    ld hl, BUF
    ld de, 0x8040
    ld b, 0x21
    call show
    ld a, (FRAMES)
    and 7
    ld l, a
    add a, a
    add a, a
    ld e, a                 ; where this job reads to
    add a, l
    ld l, a
    ld h, high JOBS
    ld a, (hl)              ; the control byte
    push af
    inc l
    ld c, (hl)
    ld b, 0
    push bc
    bit 4, a
    jr z, .writes
    ld d, high BUF
    push de
    ld hl, IODATA
    push hl
    jr .go
.writes:
    ld de, IODATA
    push de
    inc l
    push hl
.go:
    exx
    pop hl
    pop de
    pop bc
    exx
    pop af
    ld (IOCTRL), a
    ret
    MOVER
    FILLER
    CLEARER
    ALIGN 256, 0
JOBS:
    DB 0x71, 3, 0, 0, 0
    DB 0xB1, 4, 0, 0, 0
    DB 0x61, 1, 0x05, 0, 0
    DB 0xF1, 4, 0, 0, 0
    DB 0xA8, 3, 0x17, 0x2A, 0x53
    DB 0xD1, 3, 0, 0, 0
    DB 0x79, 2, 0, 0, 0
    DB 0x91, 4, 0, 0, 0
    IDLERS
    SAVEBIN "gio.bin", 0, 0x3000
