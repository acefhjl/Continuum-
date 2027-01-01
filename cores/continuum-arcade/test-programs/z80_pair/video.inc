; The picture (GPL-3.0-only, cArcade's own): without a stop, new random tiles, sprites, colours and registers,
; each as soon as the last is done, so most frames catch the memories half changed. See hw.inc.
    include "hw.inc"
    VECTORS
start:
    BEGIN
    IFDEF BOMBJACK
    ld hl, 0x9300
    ld (SIZES), hl
    ENDIF
    GO
    ld hl, TILES
    ld (USER), hl
main:
    ld b, 64
    ld de, (USER)
.tile:
    call rand
    ld (de), a
    inc de
    djnz .tile
    ld a, d
    IFDEF C1942
    cp high (TILES + 0xC00)
    ELSE
    cp high (TILES + 0x800)
    ENDIF
    jr nz, .keep
    ld de, TILES
.keep:
    ld (USER), de
    ld b, 24
.sprite:
    call rand
    ld a, h
    IFDEF BOMBJACK
    and 0x7F
    ELSE
    IFDEF C1942
    and 0x7F
    ELSE
    and 0x3F
    ENDIF
    ENDIF
    ld e, a
    ld d, high SPR1
    ld a, l
    IFDEF C1942
    push af
    ld a, e
    and 3
    dec a
    jr nz, .plain
    pop af                  ; few of the very tall ones
    bit 6, a
    jr z, .tall
    bit 4, a
    jr z, .tall
    and 0x3F
.tall:
    push af
.plain:
    pop af
    ENDIF
    ld (de), a
    IFDEF HAS_SPR2
    ld d, high SPR2
    call rand
    ld (de), a
    ENDIF
    djnz .sprite
    IFDEF HAS_PAL
    ld b, 16
    ld d, high PAL
.colour:
    call rand
    ld e, h
    ld (de), a
    djnz .colour
    ENDIF
    jp main
frame:
    ld a, (FRAMES)
    IFDEF C1942
    ld hl, (FRAMES)
    add hl, hl
    add hl, hl
    add hl, hl
    ld d, h
    ld e, l
    ld (SCROLL), hl
    rrca
    rrca
    rrca
    ld (COLOURS), a
    rrca
    rrca
    and 1
    jp turn
middle:
    ld hl, COUNT
    inc (hl)
    ld a, (hl)
    ld (SPR1 + 4 * 16 + 2), a   ; changed once the beam has passed it
    ret
    ELSE
    IFDEF BOMBJACK
    rrca
    rrca
    ld (PICTURE), a
    call rand
    ld a, (FRAMES)
    and 3
    jr nz, .same
    ld (SIZES), hl
.same:
    ENDIF
    ld a, (FRAMES)
    rlca
    rlca
    rlca
    jp turn
    ENDIF
    TOOLS
    DS 0x1000 - $, 0
