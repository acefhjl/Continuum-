; Bosconian's two 06xxs (GPL-3.0-only, cArcade's own). Each frame the first Z80 starts a job with the 51xx or
; the first 50xx, the second Z80 one with the second 50xx or the 52xx; a byte moves at each NMI. The first shows
; what both have read, and holds the second pair of chips for a while.
    include "bosco.inc"
BUF     = 0x7A00
BUF2    = 0x7A40
; Takes job (A mod 8) from JOBS: five bytes each, the 06xx's control, a count, and up to three to write.
    MACRO JOB buffer, data, control
    and 7
    ld l, a
    add a, a
    add a, a
    ld e, a
    add a, l
    ld l, a
    ld h, high jobs
    ld a, (hl)
    push af
    inc l
    ld c, (hl)
    ld b, 0
    push bc
    bit 4, a
    jr z, .writes
    ld d, 0
    ld hl, buffer
    add hl, de
    push hl
    ld hl, data
    push hl
    jr .go
.writes:
    ld de, data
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
    ld (control), a
    ENDM
; The mover (hw.inc), for either 06xx.
    MACRO MOVES control
    ex af, af'
    exx
    ldi
    jp pe, .more
    ld a, 0x10
    ld (control), a
.more:
    exx
    ex af, af'
    retn
    ENDM
    FIRST 0x7800, 0x7C00
start:
    call clear
    ld hl, BUF
    ld bc, 0x80
    xor a
    call fill
    inc a
    ld (RUN2), a
    ld (IRQ2), a
    ld (RUN), a
    WAITLOOP
frame:
    ld a, (IOCTRL)
    ld (BUF + 0x3E), a
    ld a, (IOCTRL2)
    ld (BUF + 0x3F), a
    ld hl, BUF
    ld de, 0x8448
    ld b, 0x80
.show:
    ld a, (hl)
    ld (de), a
    set 3, d
    rrca
    rrca
    xor 0x2A
    ld (de), a
    res 3, d
    inc hl
    inc de
    djnz .show
    ld a, (FRAMES)          ; frames 64 to 79: the second 06xx's chips are held
    sub 64
    cp 16
    ld a, 1
    jr nc, .run
    dec a
.run:
    ld (RUN2), a
    ld a, (FRAMES)
    JOB BUF, IODATA, IOCTRL
    ret
nmi:
    MOVES IOCTRL
    FILLER
    BCLEARER
    ALIGN 256, 0
jobs:
    DB 0x71, 3, 0, 0, 0
    DB 0xA4, 3, 0x17, 0x2A, 0x53
    DB 0x74, 2, 0, 0, 0
    DB 0xB1, 4, 0, 0, 0
    DB 0x64, 1, 0x95, 0, 0
    DB 0x94, 4, 0, 0, 0
    DB 0x61, 1, 0x05, 0, 0
    DB 0xD5, 3, 0, 0, 0
    DS 0x1000 - $, 0
    DISP 0
    di
    ld sp, 0x7E00
    im 1
    jp wait2
    DS 0x38 - $, 0
    push af
    push bc
    push de
    push hl
    xor a
    ld (IRQ2), a
    inc a
    ld (IRQ2), a
    ld hl, 0x7E80
    inc (hl)
    ld a, (hl)
    call job2
    pop hl
    pop de
    pop bc
    pop af
    ei
    ret
    DS 0x66 - $, 0
nmi2:
    MOVES IOCTRL2
wait2:
    xor a
    ld (0x7E80), a
.wait:
    ei
    halt
    jr .wait
job2:
    JOB BUF2, IODATA2, IOCTRL2
    ret
    ALIGN 256, 0
.jobs:
    DB 0x21, 3, 0x11, 0x22, 0x33
    DB 0x31, 4, 0, 0, 0
    DB 0x42, 2, 0x01, 0x02, 0
    DB 0x51, 2, 0, 0, 0
    DB 0x41, 1, 0x84, 0, 0
    DB 0x32, 3, 0, 0, 0
    DB 0x71, 3, 0, 0, 0
    DB 0x33, 2, 0, 0, 0
    ENT
    DS 0x2000 - $, 0
    DISP 0
    di
    halt
    ENT
    DS 0x3000 - $, 0
    SAVEBIN "bio.bin", 0, 0x3000
