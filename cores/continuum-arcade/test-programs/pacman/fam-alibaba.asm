; The Pac-Man relatives' test (family.inc) on Ali Baba and 40 Thieves (GPL-3.0-only, cArcade's own).
    DEFINE OUTNAME "fam-alibaba.bin"
    DEFINE IRQM 2
    DEFINE VECPAGE 0x3F
    DEFINE HASSOUND
    DEFINE SOUNDGAP
SOUND   equ 0x5040
VRAM    equ 0x4000
CRAM    equ 0x4400
RAM     equ 0x4C00
SPRATTR equ 0x4EF0
SPRXY   equ 0x5050
IRQEN   equ 0x50C2
SNDEN   equ 0x50C0
FLIP    equ 0x50C1
WDOG    equ 0x5000
    MACRO BANKLIST
    dw 0x5006, 0x5007
    ENDM
    ; Not 5080h-50BFh either (the clock, which only the program sets), nor the interrupt's switch at 50C2h.
    MACRO SKIPWORK
    ld a, h
    and 0x5C
    cp 0x4C
    scf
    jr z, .sk
    ld a, h
    and 0x50
    cp 0x50
    jr nz, .ok
    ld a, l
    cp 0x80
    ccf
    jr c, .sk
.ok:
    or a
.sk:
    ENDM
    MACRO OWN
    ; its clock runs from frame 8 to 2199, shows all the time but frames 256-319, and turns over again from 2208
    ld hl, (FRAMES)
    ld a, h
    cp 1
    ld c, 3
    jr nz, .c
    ld a, l
    cp 64
    jr nc, .c
    ld c, 1
.c: ld a, h
    or a
    jr nz, .d
    ld a, l
    cp 8
    jr nc, .d
    ld c, 2
.d: ld a, h
    cp 8
    jr nz, .e
    ld a, l
    cp 0x98
    jr c, .e
    cp 0xA0
    jr nc, .e
    ld c, 2
.e: ld a, c
    ld (0x5080), a
    ld a, (0x50C1)
    ld (VRAM + 0x180), a
    ld a, (FRAMES)
    ld (0x9000), a
    ld a, (0x9400)
    ld (VRAM + 0x181), a
    ENDM
    include "family.inc"
