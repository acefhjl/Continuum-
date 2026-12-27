; Xevious's picture (GPL-3.0-only, cArcade's own): its two layers full of every tile in every colour, sliding
; at their own speeds every way, the right way up and flipped; then 64 sprites of every shape between them.
    include "hw.inc"
    FIRST 0x7800, 0x7F80
start:
    ld hl, 0x7800
    ld bc, 0x600
    xor a
    call fill
    ld hl, 0x9000
    ld bc, 0x800
    xor a
    call fill
    ld a, 0x40              ; every sprite off
    ld hl, 0xA000
    ld bc, 0x800
    call fill
    ld hl, 0x8000
    ld bc, 0x800
    xor a
    call fill
    ld hl, 0xB000
.layers:
    ld a, h
    rlca
    rlca
    rlca
    add a, l
    rrca
    xor h
    ld (hl), a
    ld (DOG), a
    inc hl
    ld a, h
    cp 0xD0
    jr nz, .layers
    WAITLOOP
frame:
    ld hl, (FRAMES)
    ld a, l
    ld (0xD000), a          ; the ground across
    ld a, l
    add a, a
    ld (0xD021), a          ; and down
    add a, l
    ld (0xD011), a          ; the letters across
    cpl
    ld (0xD030), a
    ld a, l
    rlca
    rlca
    ld (0xD070), a
    ld a, l
    cp 60
    ret c
    ld b, 0x20              ; half the sprites a frame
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
    ld h, 0xA7
    ld (hl), d              ; which one
    ld h, 0x97
    ld (hl), e              ; its shape
    inc l
    ld a, d
    rlca
    rlca
    ld (hl), a              ; its place's ninth bit
    ld h, 0xA7
    rlca
    xor e
    ld (hl), a              ; its colour
    push hl
    call rand
    ld d, h
    ld e, l
    pop hl
    ld h, 0x87
    ld (hl), d
    dec l
    ld (hl), e
    inc l
    inc l
    djnz .sprites
    ld a, (FRAMES)          ; and a stretch where the letters let them all show
    cp 100
    ret c
    cp 108
    ret nc
    and 7
    add a, 0xC0
    ld h, a
    ld l, 0
    ld b, l
    xor a
.blank:
    ld (hl), a
    inc l
    djnz .blank
    ret
nmi:
    retn
    FILLER
    IDLERS
    SAVEBIN "xvideo.bin", 0, 0x3000
