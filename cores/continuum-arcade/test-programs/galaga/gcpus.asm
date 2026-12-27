; The three Z80s together (GPL-3.0-only, cArcade's own): the second and third count how far they got
; between their interrupts, while the first shows their counts and the switches, holds them in reset for a
; while, turns their interrupts off and on, and once hangs until the watchdog starts the board again.
; From then on the counts' low bytes aren't shown: they hang on the very cycle the watchdog bit.
    include "hw.inc"
BOOTS   = 0x8A00
SHARE   = 0x8A10
    FIRST 0x8800, 0x8B80
start:
    call clear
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
    ld hl, SHARE
    ld bc, 0x20
    xor a
    call fill
    ld (NMION), a
    inc a
    ld (IRQ2), a
    ld (RUN), a
    WAITLOOP
frame:
    ld bc, 100              ; the other two are done with their interrupts by then
    call pause
    ld a, (BOOTS)
    dec a
    jr z, .exact
    xor a
    ld (SHARE), a
    ld (SHARE + 0x10), a
    ld (SHARE + 0x12), a
.exact:
    ld hl, SHARE
    ld de, 0x8040
    ld b, 0x20
    call show
    ld hl, BOOTS
    ld b, 1
    call show
    ld hl, SOUND
    ld de, 0x8080
    ld b, 8
    call show
    ld a, (FRAMES)
    and 0x3F
    cp 0x10
    jr z, .hold
    cp 0x18
    jr z, .hold
    ld hl, NMION
    ld b, 1
    cp 0x20
    jr z, .set
    dec b
    cp 0x28
    jr z, .set
    ld hl, IRQ2
    cp 0x30
    jr z, .set
    inc b
    cp 0x34
    jr z, .set
    ld a, (FRAMES)
    cp 0x96
    ret nz
    ld a, (BOOTS)
    dec a
    ret nz
.hang:
    jr .hang
.set:
    ld (hl), b
    ret
.hold:
    xor a
    ld (RUN), a
    ld bc, (FRAMES)
    call pause
    ld a, 1
    ld (RUN), a
    ret
nmi:
    retn
    FILLER
    CLEARER
    DS 0x1000 - $, 0
    DISP 0
    ld sp, 0x8AA0
    im 1
    ld hl, SHARE + 8
    inc (hl)
    ld hl, 0
    ei
.count:
    inc hl
    jr .count
    DS 0x38 - $, 0
    ld (SHARE), hl
    ld hl, SHARE + 2
    inc (hl)
    xor a
    ld (IRQ2), a
    inc a
    ld (IRQ2), a
    ld hl, 0
    ei
    ret
    ENT
    DS 0x2000 - $, 0
    DISP 0
    ld sp, 0x8AC0
    ld ix, SHARE + 0x10
    inc (ix + 0x0F)
    ld hl, 0
.count2:
    inc hl
    jr .count2
    DS 0x66 - $, 0
    ld (ix + 0), l
    ld (ix + 1), h
    inc (ix + 0x0E)
    ld a, ixl
    xor 2
    ld ixl, a
    ld hl, 0
    retn
    ENT
    DS 0x3000 - $, 0
    SAVEBIN "gcpus.bin", 0, 0x3000
