; The Pac-Man board's relatives (src/pacman_family.rs): one program, assembled once for each
; machine's map (the fam-*.asm files), GPL-3.0-only like the core. Every frame it
;   - changes 32 of the video RAM's bytes and 32 of the colour RAM's, moves the eight sprites and now
;     and then changes their codes and colours;
;   - turns each of the machine's bank, priority and flip bits on and off at its own pace, and
;     scrolls the picture if the machine can;
;   - reads 32 addresses from all over the map and shows what each gave as a tile, then writes to 16
;     more (not the work RAM), so that in the end every part of the map has answered;
;   - plays the three voices of Namco's sound chip, or the machine's own chips;
;   - does what's the machine's own: reads its latches and protection, its questions, its other
;     programs.
; The map file gives: VRAM CRAM RAM SPRATTR SPRXY IRQEN SNDEN FLIP WDOG, IRQM (1, 2, or 3 for an
; NMI), VECPAGE for mode 2, OUTNAME, HASSOUND with SOUND (and SOUNDGAP), HASSCROLL with SCROLL, TIMER,
; NOFLIP, HASOWN with the macro OWNCODE, CHIPDATA with CHIPSCRIPT, and the macros BANKLIST, OWN and SKIPWORK (carry set if HL is work RAM). Everything before `data` is code and nothing else, for the machines
; whose processors decode opcodes differently from the rest.

FRAMES  equ RAM
TICKS   equ RAM + 2
SWEEPR  equ RAM + 4
SWEEPW  equ RAM + 6
USER    equ RAM + 8
RAMCODE equ RAM + 0x40

    DEVICE NOSLOT64K
    org 0
    di
    ld sp, SPRATTR
    jp init
    org 0x38
    jp vblank
    org 0x66
    jp vblank

    org 0x80
init:
    ld hl, RAM
    ld bc, SPRATTR + 16 - RAM
.r: ld (hl), 0
    inc hl
    dec bc
    ld a, b
    or c
    jr nz, .r
    ; Sixty-four frames of nothing first. (In its first fifty or so MAME's scheduler rounds the
    ; moment of VBLANK to one Z80 cycle or the next, as it happens, and an interrupt that falls
    ; on the edge of a HALT's NOP then comes a NOP later on some frames.)
    ld e, 0
.o: ld (WDOG), a
    ld bc, 487
.d: dec bc
    ld a, b
    or c
    jr nz, .d
    dec e
    jr nz, .o
    ld hl, VRAM
    ld bc, 0x400
    ld de, 0x0307
    call fill
    ld hl, CRAM
    ld bc, 0x400
    ld de, 0x110D
    call fill
    ld hl, SPRXY
    ld b, 16
.s: ld (hl), 0
    inc hl
    djnz .s
    ld hl, sprites
    ld de, SPRATTR
    ld bc, 16
    ldir
    ld hl, positions
    ld de, USER
    ld bc, 16
    ldir
    IFDEF HASSOUND
    ld c, 0
.z: xor a
    call snd
    inc c
    ld a, c
    cp 0x20
    jr nz, .z
    ld a, 1
    ld (SNDEN), a
    ENDIF
    ld hl, ramcode
    ld de, RAMCODE
    ld bc, ramcode_end - ramcode
    ldir
    IF IRQM == 2
    ld a, VECPAGE
    ld i, a
    im 2
    ld a, 0xFE
    out (0), a
    ELSE
    im 1
    ENDIF
    ld a, 1
    ld (IRQEN), a
    ei
main:
    halt
    ; after each frame's work, at a time that moves: one more byte of the picture
    ld a, (FRAMES)
    ld b, a
    inc b
.w: ex (sp), hl
    ex (sp), hl
    djnz .w
    ld hl, (FRAMES)
    ld a, h
    and 3
    or VRAM >> 8
    ld h, a
    ld a, (hl)
    cpl
    ld (hl), a
    inc hl
    ld a, h
    and 3
    or VRAM >> 8
    ld h, a
    ld (hl), l
    jr main

; BC bytes at HL: D, then D + E, and so on.
fill:
    ld (hl), d
    ld a, d
    add a, e
    ld d, a
    inc hl
    dec bc
    ld a, b
    or c
    jr nz, fill
    ret

vblank:
    push af
    push bc
    push de
    push hl
    xor a
    ld (IRQEN), a
    ld (WDOG), a
    IFDEF TIMER
    ld a, (TICKS)
    inc a
    ld (TICKS), a
    cp TIMER
    jr c, .out
    xor a
    ld (TICKS), a
    ENDIF
    ld hl, (FRAMES)
    inc hl
    ld (FRAMES), hl
    call bands
    call spr
    call reads
    call writes
    IFDEF HASSOUND
    call voices
    ENDIF
    OWN
    call banks
.out:
    ld a, 1
    ld (IRQEN), a
    pop hl
    pop de
    pop bc
    pop af
    IF IRQM == 3
    retn
    ELSE
    ei
    reti
    ENDIF

; 32 bytes of the video RAM's 1 KB, 32 of the colour RAM's.
bands:
    ld a, (FRAMES)
    and 0x1F
    ld l, a
    ld h, 0
    add hl, hl
    add hl, hl
    add hl, hl
    add hl, hl
    add hl, hl
    push hl
    ld de, VRAM
    add hl, de
    ld b, 32
.v: inc (hl)
    inc hl
    djnz .v
    pop hl
    ld de, CRAM
    add hl, de
    ld b, 32
.c: ld a, (hl)
    add a, 5
    ld (hl), a
    inc hl
    djnz .c
    ret

; The sprites: each position moves at its own speed; every 16 frames the next codes and colours.
spr:
    ld hl, USER
    ld de, speeds
    ld b, 16
.p: ld a, (de)
    add a, (hl)
    ld (hl), a
    inc hl
    inc de
    djnz .p
    ld hl, USER
    ld de, SPRXY
    ld bc, 16
    ldir
    ld a, (FRAMES)
    and 15
    ret nz
    ld hl, SPRATTR
    ld b, 8
.a: ld a, (hl)
    add a, 5
    ld (hl), a
    inc hl
    ld a, (hl)
    add a, 3
    ld (hl), a
    inc hl
    djnz .a
    ret

; The next 32 addresses of the sweep, 0A9Bh apart, shown in a corner of the playfield.
reads:
    ld hl, (SWEEPR)
    ld de, VRAM + 0x1A0
    ld b, 32
.l: ld a, (hl)
    ld (de), a
    inc de
    push de
    ld de, 0x0A9B
    add hl, de
    pop de
    djnz .l
    ld (SWEEPR), hl
    ret

; The next 16 to write, 1D31h apart. Never a 0 to an address ending in 0, 1, 8 or 9: on some
; map that's the interrupt or the sound switch.
writes:
    ld hl, (SWEEPW)
    ld b, 16
.l: SKIPWORK
    jr c, .n
    ld a, (FRAMES)
    xor h
    ld c, a
    ld a, l
    and 6
    ld a, c
    jr nz, .w
    or 1
.w: ld (hl), a
.n: ld de, 0x1D31
    add hl, de
    djnz .l
    ld (SWEEPW), hl
    ret

; Each bank bit from the list: on for 2^n frames, then off for as many, n its place in the list plus 3.
banks:
    ld hl, bank_list
    ld a, (FRAMES)
    rrca
    rrca
    rrca
    ld c, a
.l: ld e, (hl)
    inc hl
    ld d, (hl)
    inc hl
    ld a, d
    or e
    jr z, .f
    ld a, c
    ld (de), a
    rrc c
    jr .l
.f:
    IFNDEF NOFLIP
    ld a, (FRAMES)
    and 0x60
    cp 0x40
    ld a, 0
    jr nz, .u
    inc a
.u: ld (FLIP), a
    ENDIF
    IFDEF HASSCROLL
    ld a, (FRAMES)
    ld b, a
    add a, a
    add a, b
    ld (SCROLL), a
    ENDIF
    ret

    IFDEF HASSOUND
; A to sound register C.
snd:
    push hl
    push de
    ld l, c
    ld h, 0
    IFDEF SOUNDGAP
    bit 4, c
    jr z, .low
    ld de, 16
    add hl, de
.low:
    ENDIF
    ld de, SOUND
    add hl, de
    ld (hl), a
    pop de
    pop hl
    ret

voices:
    ld hl, voice_list
    ld b, (voice_end - voice_list) / 3
.l: ld c, (hl)          ; register, what to add to the frame times 2^n, n
    inc hl
    ld e, (hl)
    inc hl
    ld a, (FRAMES)
    ld d, (hl)
    inc hl
    inc d
.s: dec d
    jr z, .g
    rrca
    jr .s
.g: add a, e
    call snd
    djnz .l
    ret
    ENDIF

; Runs from the work RAM: E's port is read, 16 bytes of the program from HL go to BC, and D's port
; is read. (The Epos games' program changes under them when a port is read.)
ramcode:
    push de
    ld a, c
    ld c, e
    in e, (c)
    ld c, a
    ld d, 16
.l: ld a, (hl)
    ld (bc), a
    inc hl
    inc bc
    dec d
    jr nz, .l
    pop de
    ld c, d
    in e, (c)
    ret
ramcode_end:

    IFDEF HASOWN
    OWNCODE
    ENDIF
data:
sprites:
    db 0x00, 0x01, 0x06, 0x0B, 0x10, 0x07, 0x12, 0x09, 0x17, 0xFE, 0x1A, 0x1C, 0x13, 0x08, 0x0F, 0x16
positions:
    db 0x10, 0x20, 0x14, 0x24, 0x50, 0xA0, 0x70, 0xE0, 0x90, 0x00, 0xB0, 0x40, 0xD0, 0x80, 0xF0, 0xC0
speeds:
    db 1, 2, 0xFF, 1, 2, 0xFF, 3, 0xFE, 0xFE, 3, 5, 1, 7, 4, 0xFD, 0xFB
voice_list:
    db 0x05, 2, 4,  0x10, 3, 0,  0x11, 0, 1,  0x12, 5, 2,  0x13, 1, 5,  0x15, 0, 1
    db 0x0A, 5, 4,  0x16, 7, 0,  0x17, 9, 2,  0x18, 2, 3,  0x19, 0, 6,  0x1A, 4, 2
    db 0x0F, 1, 3,  0x1B, 6, 1,  0x1C, 8, 2,  0x1D, 3, 3,  0x1E, 1, 6,  0x1F, 9, 2
voice_end:
bank_list:
    BANKLIST
    dw 0
    IFDEF CHIPDATA
chip_script:
    CHIPSCRIPT
    ENDIF

    ASSERT $ <= 0x800
    ; The start of the data, for the test's own scrambling, and the interrupt's address.
    IF IRQM == 2
    org VECPAGE * 256 + 0xFE
    dw vblank
    ENDIF
    org 0x7FE
    dw data
    SAVEBIN OUTNAME, 0, 0x4000
