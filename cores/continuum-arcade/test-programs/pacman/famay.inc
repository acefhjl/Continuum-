; An AY-3-8910 played from a list: a register and its value, three pairs a frame, 32 frames long
; (GPL-3.0-only).
    DEFINE HASOWN
    MACRO OWNCODE
chips:
    ld a, (FRAMES)
    and 0x3F
    ld e, a
    add a, a
    add a, e
    add a, a
    ld e, a
    ld a, 0
    adc a, a
    ld d, a
    ld hl, chip_script
    add hl, de
    ld b, 3
.l: ld a, (hl)
    out (AYADDR), a
    inc hl
    ld a, (hl)
    out (AYDATA), a
    inc hl
    djnz .l
    IFDEF AYREADS
    ld a, 14
    out (AYADDR), a
    in a, (1)
    ld (VRAM + 0x180), a
    ld a, 6
    out (AYADDR), a
    in a, (1)
    ld (VRAM + 0x181), a
    in a, (2)
    ld (VRAM + 0x182), a
    ENDIF
    ret
    ENDM
    DEFINE CHIPDATA
    MACRO CHIPSCRIPT
    db 7, 0x3E, 0, 0x80, 1, 1,  8, 15, 9, 0, 10, 0,  8, 12, 0, 0x40, 1, 1,  8, 9, 0, 0x20, 1, 1
    db 8, 6, 0, 0xF0, 1, 0,  8, 3, 0, 0x10, 1, 3,  8, 1, 0, 0, 1, 1,  8, 0, 7, 0x3D, 2, 0x55
    db 3, 0, 9, 14, 6, 0,  9, 11, 2, 0x99, 3, 2,  9, 8, 2, 0x33, 3, 1,  9, 0, 7, 0x3B, 4, 0x77
    db 5, 1, 10, 13, 6, 9,  10, 10, 4, 0x11, 5, 0,  10, 5, 4, 0xEE, 5, 0,  10, 0, 7, 0x37, 6, 4
    db 8, 15, 6, 1, 6, 1,  8, 12, 6, 16, 6, 16,  8, 9, 6, 31, 6, 31,  8, 0, 7, 0x38, 6, 7
    db 0, 0x60, 1, 1, 2, 0x90,  3, 1, 4, 0xD0, 5, 1,  8, 13, 9, 11, 10, 9,  7, 0x28, 8, 10, 9, 12
    db 7, 0x38, 8, 16, 9, 0,  10, 0, 11, 0x40, 12, 2,  13, 0, 13, 4, 13, 8,  13, 10, 11, 0x80, 12, 1
    db 13, 12, 8, 16, 9, 16,  13, 14, 12, 0, 11, 0x60,  13, 11, 8, 16, 9, 13,  13, 13, 10, 16, 9, 0
    db 7, 0x3F, 8, 5, 9, 0,  8, 7, 10, 3, 9, 1,  8, 0, 9, 0, 10, 0,  7, 0x3E, 0, 0xFF, 1, 15
    ds 192, 0
    ENDM
