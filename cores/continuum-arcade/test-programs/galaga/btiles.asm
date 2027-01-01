; Bosconian's playfield, radar strip, sprites and radar dots (GPL-3.0-only, cArcade's own): all of them
; pseudo-random, moved about every frame, and the picture turned round every 16.
    include "bosco.inc"
    FIRST 0x7800, 0x7C00
start:
    ld hl, 0xACE1
    ld (SEED), hl
    call clear
    ld de, 0x8000
.all:
    push de
    call rand
    pop de
    ld (de), a
    inc de
    ld (DOG), a
    bit 4, d
    jr z, .all
    WAITLOOP
frame:
    ld b, 48                ; some tiles change
.some:
    push bc
    call rand
    ld a, h
    and 0x0F
    or 0x80
    ld d, a
    ld e, l
    push de
    call rand
    pop de
    ld (de), a
    pop bc
    djnz .some
    ld de, 0x83D4
    ld b, 12
    call both
    ld de, 0x83F4
    ld b, 12
    call both
    ld de, DOTS
    ld b, 16
.dots:
    push bc
    push de
    call rand
    pop de
    ld (de), a
    inc de
    pop bc
    djnz .dots
    call rand
    ld (SCROLLX), a
    call rand
    ld (SCROLLY), a
    ld a, (FRAMES)
    rrca
    rrca
    rrca
    rrca
    cpl
    ld (FLIP), a
    ret
; B bytes from DE on, and as many 800h further.
both:
    push bc
    push de
    call rand
    pop de
    ld (de), a
    set 3, d
    push de
    call rand
    pop de
    ld (de), a
    res 3, d
    inc de
    pop bc
    djnz both
    ret
nmi:
    retn
    FILLER
    BCLEARER
    IDLERS
    SAVEBIN "btiles.bin", 0, 0x3000
