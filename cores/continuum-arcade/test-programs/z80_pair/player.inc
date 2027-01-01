; The sound boards' test program (GPL-3.0-only, cArcade's own): plays step N (1 to 8) when the main Z80 sends N.
; Define one of KONAMI, TEHKAN and CAPCOM. Each step silences every AY, sets Konami's filter switches, and gives
; one AY, or all, its 14 registers.
    DEVICE NOSLOT64K
    IFDEF KONAMI
SRAM    = 0x3000
CHIPS   = 2
    ELSE
SRAM    = 0x4000
    IFDEF TEHKAN
CHIPS   = 3
    ELSE
CHIPS   = 2
    ENDIF
    ENDIF
STEP    = SRAM
    ORG 0
    di
    ld sp, SRAM + 0x400
    im 1
    jp start
    DS 0x38 - $, 0
    jp command
    DS 0x66 - $, 0
    IFDEF TEHKAN
    push af
    call command
    pop af
    retn
    ENDIF
start:
    xor a
    ld (STEP), a
    call silence
    ei
; While step 8 plays, what the loudness of the first AY's first channel comes from: Konami's counter, 1942's
; second latch.
idle:
    ld a, (STEP)
    cp 8
    jr nz, idle
    IFDEF KONAMI
    ld d, 0
    ld e, 15
    di
    call read
    ei
    rlca
    sbc a, a
    and 15
    ld e, a
    ld a, 8
    di
    call write
    ei
    ENDIF
    IFDEF CAPCOM
    ld a, (0x6001)
    ld e, a
    ld a, 8
    ld d, 0
    di
    call write
    ei
    ENDIF
    jr idle

command:
    push af
    push bc
    push de
    push hl
    IFDEF KONAMI
    ld d, 0
    ld e, 14
    call read
    ENDIF
    IFDEF TEHKAN
    ld a, (0x6000)
    or a
    jr z, .out              ; reading it emptied it
    ENDIF
    IFDEF CAPCOM
    ld a, (0x6000)
    ENDIF
    ld hl, STEP
    cp (hl)
    jr z, .out
    ld (hl), a
    dec a
    cp 8
    jr nc, .out
    push af
    call silence
    pop af
    ld l, a
    ld h, 0
    ld b, h
    ld c, l
    add hl, hl
    add hl, hl
    add hl, hl
    add hl, hl
    add hl, bc
    ld bc, STEPS
    add hl, bc
    ld d, (hl)              ; the AY, or FFh for all
    inc hl
    ld c, (hl)
    inc hl
    ld b, (hl)
    inc hl
    IFDEF KONAMI
    push hl
    ld hl, 0x8000
    add hl, bc
    ld (hl), a
    pop hl
    ENDIF
    ld a, d
    inc a
    jr nz, .one
    ld b, CHIPS
.all:
    ld d, b
    dec d
    push hl
    push bc
    call load
    ld a, d                 ; each AY's notes are its own
    rrca
    rrca
    rrca
    add a, 0x70
    ld e, a
    xor a
    call write
    ld a, 0x1D
    add a, e
    ld e, a
    ld a, 4
    call write
    ld a, 0x2B
    add a, e
    ld e, a
    ld a, 2
    call write
    ld a, d                 ; and its loudness: 15, 12, 9
    add a, a
    add a, d
    cpl
    add a, 16
    ld e, a
    ld a, 8
    call write
    pop bc
    pop hl
    djnz .all
    jr .out
.one:
    IF CHIPS = 2
    res 1, d
    ENDIF
    call load
.out:
    pop hl
    pop de
    pop bc
    pop af
    ei
    ret

; 14 registers from HL to AY D.
load:
    ld b, 14
    xor a
.reg:
    ld e, (hl)
    push af
    call write
    pop af
    inc hl
    inc a
    djnz .reg
    ret

silence:
    ld d, CHIPS
.chip:
    dec d
    ld e, 0
    ld a, 8
    call write
    ld a, 9
    call write
    ld a, 10
    call write
    ld e, 0x3F
    ld a, 7
    call write
    ld a, d
    or a
    jr nz, .chip
    ret

; Register A of AY D becomes E.
write:
    IFDEF KONAMI
    bit 0, d
    jr nz, .second
    ld (0x5000), a
    ld a, e
    ld (0x4000), a
    ret
.second:
    ld (0x7000), a
    ld a, e
    ld (0x6000), a
    ret
    ENDIF
    IFDEF CAPCOM
    bit 0, d
    jr nz, .second
    ld (0x8000), a
    ld a, e
    ld (0x8001), a
    ret
.second:
    ld (0xC000), a
    ld a, e
    ld (0xC001), a
    ret
    ENDIF
    IFDEF TEHKAN
    push bc
    ld b, a
    ld a, d
    rrca                    ; AYs 0, 1 and 2 are at 00h, 10h and 80h
    jr nc, .even
    ld a, 0x20
.even:
    rrca
    ld c, a
    out (c), b
    inc c
    out (c), e
    pop bc
    ret
    ENDIF

    IFDEF KONAMI
; Register E of the first AY, in A.
read:
    ld a, e
    ld (0x5000), a
    ld a, (0x4000)
    ret
    ENDIF

; The AY (2 is the last), Konami's filters, then the 14 registers.
STEPS:
    DB 0, 0, 0,         0x60, 0, 0, 0, 0, 0,          0, 0x3E, 15, 0, 0, 0, 0, 0
    DB 0, 0, 1,         0, 0, 0xE0, 0, 0, 0,          0, 0x3D, 0, 10, 0, 0, 0, 0
    DB 1, 0x30, 0,      0, 0, 0, 0, 0x50, 1,          0, 0x3B, 0, 0, 13, 0, 0, 0
    DB 1, 2, 0,         0, 0, 0, 0, 0, 0,             9, 0x37, 14, 0, 0, 0, 0, 0
    DB 0, 0x80, 0,      0, 0, 0, 0, 0x33, 0,          0, 0x3B, 0, 0, 16, 7, 0, 14
    DB 2, 0, 0,         0x80, 0, 0x35, 1, 0, 0,       0, 0x3C, 12, 15, 0, 0, 0, 0
    DB 0xFF, 0xA5, 6,   0x80, 0, 0x35, 1, 0x47, 0,    3, 0x18, 12, 9, 11, 0, 0, 0
    DB 0, 0, 0,         0x20, 1, 0, 0, 0, 0,          0, 0x3E, 15, 0, 0, 0, 0, 0
    DS 0x1000 - $, 0
