; Bosconian's board beside the others (hw.inc): its own registers, and what the b*.asm programs share
; (GPL-3.0-only, cArcade's own).
    include "hw.inc"

IODATA2 = 0x9000            ; the second 06xx, whose NMI is the second Z80's
IOCTRL2 = 0x9100
DOTS    = 0x9800
SCROLLX = 0x9810
SCROLLY = 0x9820
STARS   = 0x9830
STARSON = 0x9840
FLIP    = 0x9870            ; 0 turns the picture round
SETA    = 0x9874
SETB    = 0x9875
RUN2    = 0x9877

; Clears the screen's memory (colour 0 is see-through) and its registers, the right way round.
    MACRO BCLEARER
clear:
    ld hl, 0x8000
    ld bc, 0x1000
    xor a
    call fill
    ld hl, DOTS
    ld bc, 0x10
    call fill
    xor a
    ld (SCROLLX), a
    ld (SCROLLY), a
    inc a
    ld (FLIP), a
    ret
    ENDM
