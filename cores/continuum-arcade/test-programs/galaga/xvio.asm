; Xevious's own chips (GPL-3.0-only, cArcade's own): the 51xx, 50xx and 54xx behind the 06xx, the switches,
; and the ground map read at random places.
    include "hw.inc"
BUF     = 0x7A00
    FIRST 0x7800, 0x7F80
start:
    ld hl, 0x7800
    ld bc, 0x600
    xor a
    call fill
    ld a, 0x40
    ld hl, 0xA000
    ld bc, 0x800
    call fill
    ld hl, 0xB000
    ld bc, 0x2000
    xor a
    call fill
    inc a
    ld (RUN), a
    WAITLOOP
frame:
    ld hl, BUF
    ld de, 0xC108
    ld b, 0x20
    call shows
    ld de, 0xC188
    ld b, 0x10
    call shows
    ld hl, SOUND
    ld de, 0xC208
    ld b, 8
    call shows
    ld b, 8
    ld de, BUF + 0x20
.map:
    push bc
    push de
    call rand
    pop de
    pop bc
    ld a, l
    ld (0xF000), a
    ld a, h
    ld (0xF001), a
    ld a, (0xF000)
    ld (de), a
    inc de
    ld a, (0xF001)
    ld (de), a
    inc de
    djnz .map
    ld a, (FRAMES)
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
shows:                      ; as `show`, on this board's letters
    ld a, (hl)
    ld (de), a
    res 6, d
    set 4, d
    set 5, d
    rrca
    rrca
    xor 0x2A
    or 4
    and 0x3F
    ld (de), a
    set 6, d
    res 4, d
    res 5, d
    inc hl
    inc de
    djnz shows
    ret
    MOVER
    FILLER
    ALIGN 256, 0
JOBS:
    DB 0x71, 3, 0, 0, 0
    DB 0x64, 1, 0x80, 0, 0
    DB 0x74, 4, 0, 0, 0
    DB 0x68, 3, 0x1C, 0x23, 0x57
    DB 0xA1, 2, 0x05, 0x02, 0
    DB 0x64, 3, 0x12, 0x34, 0x56
    DB 0xB4, 4, 0, 0, 0
    DB 0x75, 2, 0, 0, 0
    IDLERS
    SAVEBIN "xvio.bin", 0, 0x3000
