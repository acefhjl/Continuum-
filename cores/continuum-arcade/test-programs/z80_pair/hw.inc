; Time Pilot's, Pooyan's, Bomb Jack's and 1942's boards: where things are, and what every test program here
; starts with (GPL-3.0-only, cArcade's own). Define one of TIMEPLT, POOYAN, BOMBJACK and C1942 first.
;
; The programs write to the picture's memories all the time, whatever the beam is doing, so a frame only matches
; when every instruction before it took the right time.

    DEVICE NOSLOT64K

    IFDEF TIMEPLT
TILES   = 0xA000            ; colours, then tile numbers
WORK    = 0xA800
SPR1    = 0xB000
SPR2    = 0xB400
    DEFINE HAS_SPR2
SNDCMD  = 0xC000
DOG     = 0xC200
NMION   = 0xC300
    DEFINE HAS_NMION
FLIP    = 0xC302
SNDIRQ  = 0xC304
    DEFINE HAS_SNDIRQ
MUTE    = 0xC306
    DEFINE HAS_MUTE
VIDEO   = 0xC308
    DEFINE HAS_VIDEO
    ENDIF
    IFDEF POOYAN
TILES   = 0x8000
WORK    = 0x8800
SPR1    = 0x9000
SPR2    = 0x9400
    DEFINE HAS_SPR2
SNDCMD  = 0xA100
DOG     = 0xA000
NMION   = 0xA180
    DEFINE HAS_NMION
SNDIRQ  = 0xA181
    DEFINE HAS_SNDIRQ
MUTE    = 0xA182
    DEFINE HAS_MUTE
FLIP    = 0xA187
    ENDIF
    IFDEF BOMBJACK
WORK    = 0x8000
TILES   = 0x9000
SPR1    = 0x9800
SIZES   = 0x9A00
PAL     = 0x9C00
    DEFINE HAS_PAL
PICTURE = 0x9E00
NMION   = 0xB000
    DEFINE HAS_NMION
DOG     = 0xB003
FLIP    = 0xB004
SNDCMD  = 0xB800
    ENDIF
    IFDEF C1942
SPR1    = 0xCC00
TILES   = 0xD000
WORK    = 0xE000
SNDCMD  = 0xC800
SCROLL  = 0xC802
CONTROL = 0xC804
COLOURS = 0xC805
BANK    = 0xC806
    ENDIF

FRAMES  = WORK
SEED    = WORK + 2
BOOTS   = WORK + 4          ; kept over a reset, with A5h after it
COUNT   = WORK + 6
USER    = WORK + 0x10
TOP     = WORK + 0x400

; Kicks the watchdog.
    MACRO KICK
    IFDEF BOMBJACK
    ld a, (DOG)
    ELSE
    IFNDEF C1942
    ld (DOG), a
    ENDIF
    ENDIF
    ENDM

; The interrupts: each counts a frame and calls `frame`. 1942's other one, in the middle of the picture, calls
; `middle`.
    MACRO VECTORS
    ORG 0
    di
    ld sp, TOP
    jp start
    DS 0x08 - $, 0
    jp rst8
    DS 0x10 - $, 0
    jp nmi
    DS 0x66 - $, 0
    jp nmi
nmi:
    push af
    push bc
    push de
    push hl
    IFDEF HAS_NMION
    xor a                   ; off and on, or there's no next one
    ld (NMION), a
    inc a
    ld (NMION), a
    ENDIF
    KICK
    ld hl, (FRAMES)
    inc hl
    ld (FRAMES), hl
    call frame
    pop hl
    pop de
    pop bc
    pop af
    IFDEF C1942
    ei
    ret
    ELSE
    retn
    ENDIF
rst8:
    IFDEF C1942
    push af
    push hl
    call middle
    pop hl
    pop af
    ENDIF
    ei
    ret
    ENDM

; Sets things up: counts the boots and switches the picture and the interrupts on.
    MACRO BEGIN
    im 0
    KICK
    ld a, (BOOTS + 1)
    cp 0xA5
    ld a, (BOOTS)
    jr z, .again
    xor a
.again:
    inc a
    ld (BOOTS), a
    ld a, 0xA5
    ld (BOOTS + 1), a
    ld hl, 0xACE1
    ld (SEED), hl
    ld hl, 0
    ld (FRAMES), hl
    ENDM

    MACRO GO
    IFDEF HAS_PAL
    ld hl, PAL
.black:                     ; what a colour never written is, is chance
    ld (hl), 0
    inc l
    jr nz, .black
.pal:
    push hl
    call rand
    pop hl
    ld (hl), a
    inc l
    jr nz, .pal
    ENDIF
    IFDEF TIMEPLT
    ld a, 1
    ld (VIDEO), a
    ld (FLIP), a
    ENDIF
    IFDEF POOYAN
    ld a, 1
    ld (FLIP), a
    ENDIF
    IFDEF C1942
    ei
    ELSE
    ld a, 1
    ld (NMION), a
    ENDIF
    ENDM

; The screen turned round when A is not 0.
    MACRO TURN
turn:
    IFDEF C1942
    or a
    jr z, .set
    ld a, 0x80
.set:
    ld (CONTROL), a
    ELSE
    IFDEF BOMBJACK
    and 1
    ld (FLIP), a
    ELSE
    and 1
    xor 1
    ld (FLIP), a
    ENDIF
    ENDIF
    ret
    ENDM

    MACRO TOOLS
; Fills BC bytes at HL with A.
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
; Waits about 26 x BC cycles.
pause:
    dec bc
    ld a, b
    or c
    jr nz, pause
    ret
    TURN
    ENDM
