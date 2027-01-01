; The registers (GPL-3.0-only, cArcade's own): each frame shows every input port and its mirrors, what reads
; where nothing is, how far the main loop counted between interrupts (so an interrupt a cycle out of place
; shows), Time Pilot's beam counter all down the picture, and 1942's four banks. The interrupt goes off and on,
; Time Pilot's picture too, and once the program hangs: the watchdog starts the board again (1942 has none).
    include "hw.inc"
    VECTORS
start:
    BEGIN
    ld hl, TILES
    ld bc, 0x800
    xor a
    call fill
    IFDEF BOMBJACK
    ld a, 0x12
    ld (PICTURE), a
    ENDIF
    GO
    IFDEF POOYAN
    nop                     ; so that no interrupt comes at the very cycle an instruction ends
    ENDIF
    ld hl, 0
main:
    inc hl
    ld (COUNT), hl
    jr main

; Shows A as a tile at DE and moves on: its number and its colours both depend on it.
put:
    push hl
    ld l, a
    ld (de), a
    set 2, d
    rrca
    rrca
    xor l
    ld (de), a
    res 2, d
    inc de
    pop hl
    ret

frame:
    IFDEF HAS_VIDEO
    ld a, (FRAMES)          ; the same picture for a few frames, switched off for some of them
    sub 33
    cp 8
    jr nc, .draw
    cp 7
    ld hl, VIDEO
    jr z, .light
    cp 3
    ret nz
    ld (hl), 0
    ret
.light:
    ld (hl), 1
    ret
.draw:
    ENDIF
    ld de, TILES + 0x40
    ld hl, READS
.read:
    ld c, (hl)
    inc hl
    ld b, (hl)
    inc hl
    ld a, b
    or c
    jr z, .done
    ld a, (bc)
    call put
    jr .read
.done:
    ld hl, FRAMES
    ld b, 2
.show:
    ld a, (hl)
    call put
    inc hl
    djnz .show
    ld a, (BOOTS)
    call put
    ld hl, COUNT
    ld a, (hl)
    call put
    inc hl
    ld a, (hl)
    call put
    IFDEF C1942
    ld hl, USER
    ld a, (hl)
    call put
    inc hl
    ld a, (hl)
    call put
    ld b, 4
.bank:
    ld a, b
    ld (BANK), a
    ld a, (0x8000)
    call put
    ld a, (0xBFFF)
    call put
    djnz .bank
    ENDIF
    IFDEF TIMEPLT
    ld b, 64
.beam:
    ld a, (0xC000)
    call put
    ld a, (0xC4A5)
    call put
    push bc
    ld bc, (FRAMES)
    ld b, 0
    srl c
    srl c
    inc c
    call pause
    pop bc
    djnz .beam
    ENDIF
    ld a, (BOOTS)
    dec a
    ret nz                  ; the rest only the first time round
    ld a, (FRAMES)
    IFNDEF C1942
    cp 30
    jr z, .rest
    ENDIF
    IFNDEF C1942
    cp 60
    jr z, .hang
    ENDIF
    ret
    IFNDEF C1942
.rest:
    xor a
    ld (NMION), a
    IFDEF BOMBJACK
    ld (DOG), a             ; without a watchdog, nothing happens in 12 frames
    ld bc, 31000
    call pause
    ld a, 1
    ld (DOG), a
    ELSE
    ld bc, 7000
    call pause
    KICK
    ENDIF
    ld a, 1
    ld (NMION), a
    ret
.hang:
    xor a
    ld (NMION), a
.ever:
    jr .ever
    ENDIF
    IFDEF C1942
middle:
    ld hl, (USER)
    inc hl
    ld (USER), hl
    ret
    ENDIF

READS:
    IFDEF TIMEPLT
    DW 0xC300, 0xC320, 0xC340, 0xC360, 0xC200, 0xC39F, 0xCF3F, 0xCF40, 0xC6FF, 0xC100
    DW 0x6000, 0x6004, 0x6005, 0x9FFF, 0xD000, 0xFFFF, 0xB110, 0xBB11, 0xBC10
    ENDIF
    IFDEF POOYAN
    DW 0xA000, 0xA080, 0xA0A0, 0xA0C0, 0xA0E0, 0xA07F, 0xFEFF, 0xE09F, 0xA0BF, 0xB0A5
    DW 0xA100, 0xA180, 0x9110, 0x9B11, 0x9C10
    ENDIF
    IFDEF BOMBJACK
    DW 0xB000, 0xB001, 0xB002, 0xB004, 0xB005, 0xB006, 0xB7F8, 0xB7FC, 0xB800, 0xA000
    DW 0x9800, 0x9A00, 0x9E00, 0x9D05, 0xC000, 0xDFFF, 0xE000, 0xFFFF
    ENDIF
    IFDEF C1942
    DW 0xC000, 0xC001, 0xC002, 0xC003, 0xC004, 0xC005, 0xC100, 0xC800, 0xCC00, 0xCD00
    DW 0xDC00, 0xF000, 0xFFFF
    ENDIF
    DW 0
    TOOLS
    DS 0x1000 - $, 0
