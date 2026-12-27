; The Pac-Man relatives' test (family.inc) on Big Bucks: its questions through the I/O ports, and its timer (GPL-3.0-only, cArcade's own).
    DEFINE OUTNAME "fam-bigbucks.bin"
    DEFINE IRQM 1
    DEFINE TIMER 20
SOUND equ 0x5040
    DEFINE HASSOUND
    MACRO BANKLIST
    dw 0x5007
    ENDM
    MACRO OWN
    call questions
    ENDM
    DEFINE HASOWN
    MACRO OWNCODE
questions:
    ld hl, (FRAMES)
    ld a, l
    and 7
    cp 6
    jr c, .b
    xor a
.b: ld (0x6000), a
    ld bc, (SWEEPR)
    ld hl, VRAM + 0x180
    ld e, 32
.q: in a, (c)
    ld (hl), a
    inc hl
    ld a, c
    add a, 0x47
    ld c, a
    ld a, b
    adc a, 0x13
    ld b, a
    dec e
    jr nz, .q
    ret
    ENDM
    include "famhw.inc"
    include "family.inc"
