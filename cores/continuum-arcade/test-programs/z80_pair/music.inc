; The sound (GPL-3.0-only, cArcade's own): the main Z80 asks the sound board's test program (player.inc) for
; its next step every 32 frames. In the sixth the sound is off for the first 8 frames: on 1942 the sound Z80
; is held in reset, on Time Pilot and Pooyan the amplifier is mute.
    include "hw.inc"
    VECTORS
start:
    BEGIN
    GO
main:
    jr main
frame:
    ld a, (FRAMES)
    ld b, a
    and 0x1F
    ld c, a
    ld a, b
    rlca
    rlca
    rlca
    and 7
    inc a
    ld b, a                 ; the step, 1 to 8
    cp 6
    jr nz, .loud
    ld a, c
    cp 8
    ld a, 1
    jr c, .set
.loud:
    xor a
.set:
    IFDEF C1942
    rlca
    rlca
    rlca
    rlca
    ld (CONTROL), a
    ENDIF
    IFDEF HAS_MUTE
    ld (MUTE), a
    ENDIF
    IFDEF C1942
    ld a, c
    rrca
    and 15
    ld (SNDCMD + 1), a      ; the second latch is a loudness, for the last step
    ENDIF
    ld a, c
    cp 2
    jr z, .send
    cp 9
    ret nz
    ld a, b
    cp 6
    ret nz
.send:
    ld a, b
    ld (SNDCMD), a
    IFDEF HAS_SNDIRQ
    xor a
    ld (SNDIRQ), a
    inc a
    ld (SNDIRQ), a
    ENDIF
    ret
middle:
    ret
    TOOLS
    DS 0x1000 - $, 0
