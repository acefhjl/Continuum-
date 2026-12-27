; Namco's three-Z80 boards (Galaga, Dig Dug, Xevious): where things are, and what every test program here
; starts with (GPL-3.0-only, cArcade's own).
;
; Each program is 12 KB: the first Z80's 4 KB, the second's, the third's. The first clears the memories,
; then at each VBLANK interrupt counts a frame, kicks the watchdog and calls `frame`, which draws; nothing is
; written outside that, so a frame's picture never depends on how the Z80s take turns.

    DEVICE NOSLOT64K

SOUND   = 0x6800
IRQ1    = 0x6820
IRQ2    = 0x6821
NMION   = 0x6822
RUN     = 0x6823
MODE    = 0x6825
DOG     = 0x6830
IODATA  = 0x7000
IOCTRL  = 0x7100
LATCH   = 0xA000

    MACRO FIRST workram, stacktop
FRAMES  = workram
SEED    = workram + 2
USER    = workram + 8
    ORG 0
    di
    ld sp, stacktop
    im 1
    jp start
    DS 0x38 - $, 0
    jp irq
    DS 0x66 - $, 0
    jp nmi
irq:
    push af
    push bc
    push de
    push hl
    push ix
    xor a
    ld (IRQ1), a
    inc a
    ld (IRQ1), a
    ld (DOG), a
    ld hl, (FRAMES)
    inc hl
    ld (FRAMES), hl
    call frame
    pop ix
    pop hl
    pop de
    pop bc
    pop af
    ei
    ret
    ENDM

; Fills BC bytes at HL with A.
    MACRO FILLER
fill:
    ld (hl), a
    ld d, h
    ld e, l
    inc de
    dec bc
    ldir
    ret
; The next number of a 16-bit sequence, in HL (and A its low half).
rand:
    ld hl, (SEED)
    ld a, h
    rra
    ld a, l
    rra
    xor h
    ld h, a
    ld a, l
    rra
    ld a, h
    rra
    xor l
    ld l, a
    xor h
    ld h, a
    ld (SEED), hl
    ld a, l
    ret
    ENDM

; Clears the memories a picture is made of, on Galaga's and Dig Dug's boards (call it `clear`), but
; for what the programs keep: 8A00h-8B7Fh.
    MACRO CLEARER
clear:
    ld hl, 0x8000
    ld bc, 0x800
    xor a
    call fill
    ld hl, 0x8800
    ld bc, 0x200
    xor a
    call fill
    ld hl, 0x8B80
    ld bc, 0x80
    xor a
    call fill
    ld hl, 0x9000
    ld bc, 0x400
    xor a
    call fill
    ld hl, 0x9800
    ld bc, 0x400
    xor a
    jp fill
; Shows B bytes from HL as letters from DE on: a byte's low bits pick the letter, all of it the colour.
show:
    ld a, (hl)
    ld (de), a
    set 2, d
    rrca
    rrca
    xor 0x2A
    ld (de), a
    res 2, d
    inc hl
    inc de
    djnz show
    ret
; Waits about 26 x BC cycles.
pause:
    dec bc
    ld a, b
    or c
    jr nz, pause
    ret
    ENDM

; The 06xx's NMI, as the games have it: a byte moves from the other HL to the other DE, and the last of
; the other BC stops it.
    MACRO MOVER
nmi:
    ex af, af'
    exx
    ldi
    jp pe, .more
    ld a, 0x10
    ld (IOCTRL), a
.more:
    exx
    ex af, af'
    retn
    ENDM

; The first Z80 waits for its interrupts, which do the work.
    MACRO WAITLOOP
    ld hl, 0xACE1
    ld (SEED), hl
    ld a, 1
    ld (IRQ1), a
.wait:
    ei
    halt
    jr .wait
    ENDM

; The second and third Z80s' programs, when they have nothing to do.
    MACRO IDLERS
    DS 0x1000 - $, 0
    DISP 0
    di
    halt
    ENT
    DS 0x2000 - $, 0
    DISP 0
    di
    halt
    ENT
    DS 0x3000 - $, 0
    ENDM
