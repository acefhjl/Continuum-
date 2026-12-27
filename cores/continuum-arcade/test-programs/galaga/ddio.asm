; Dig Dug's own chips (GPL-3.0-only, cArcade's own): the 51xx and 53xx behind the 06xx, the lines to the 53xx's
; mode pins, and the 64 bytes that keep without power, worked with every kind of control byte. Once it hangs
; until the watchdog, three seconds on this board, starts it again.
    include "hw.inc"
BUF     = 0x8A00
BOOTS   = 0x8A70
KEEP    = 0xB800
KEEPC   = 0xB840
    FIRST 0x8800, 0x8B80
start:
    call clear
    ld a, 0xFF
    ld hl, 0x9380
    ld bc, 0x80
    call fill
    ld a, 1
    ld (LATCH + 3), a       ; no ground
    ld hl, BUF
    ld bc, 0x40
    xor a
    call fill
    ld a, (BOOTS + 1)
    cp 0xA5
    ld a, (BOOTS)
    jr z, .again
    xor a
.again:
    inc a
    ld (BOOTS), a
    ld a, 0xA5
    ld (BOOTS + 1), a
    ld a, 1
    ld (RUN), a
    WAITLOOP
frame:
    ld hl, BUF
    ld de, 0x8040
    ld b, 0x30
    call show
    ld hl, BOOTS
    ld b, 1
    call show
    ld a, (FRAMES)
    cp 100
    jr nz, .on
    ld a, (BOOTS)
    dec a
.hang:
    jr z, .hang
.on:
    ld b, 12                ; the kept bytes: any address of eight, any control byte
.keep:
    push bc
    call rand
    pop bc
    ld a, l
    and 7
    ld e, a
    ld d, high KEEP
    ld a, h
    ld (de), a
    ld a, l
    rrca
    rrca
    rrca
    ld (KEEPC), a
    ld a, l
    rlca
    ld (KEEPC), a
    xor 1
    ld (KEEPC), a
    ld a, (KEEP)
    ld c, a
    ld a, b
    add a, low BUF + 0x20
    ld e, a
    ld d, high BUF
    ld a, c
    ld (de), a
    djnz .keep
    ld a, (FRAMES)
    ld c, a
    rrca
    rrca
    ld (MODE), a
    rrca
    ld (MODE + 1), a
    rrca
    ld (MODE + 2), a
    ld a, c
    and 7
    ld l, a
    add a, a
    add a, a
    ld e, a
    add a, l
    ld l, a
    ld h, high JOBS
    ld a, (hl)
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
    DB 0xD2, 2, 0, 0, 0
    DB 0xA1, 2, 0x05, 0x02, 0
    DB 0xB2, 4, 0, 0, 0
    DB 0xF1, 4, 0, 0, 0
    DB 0x72, 3, 0, 0, 0
    DB 0xB3, 2, 0, 0, 0
    DB 0xD2, 2, 0, 0, 0
    IDLERS
    SAVEBIN "ddio.bin", 0, 0x3000
