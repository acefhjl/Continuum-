; Memory an achievement can watch. $C123 counts frames up to 60; $FF85 turns to $5A at frame 90.
; Built for the Color (-D COLOR), $D040 in work memory banks 2 to 7 turns to $10 + the bank, one
; bank a frame from frame 100. Every 200 frames it all starts again from nothing: an achievement
; only counts once it has been seen not to hold, and the app may get its list well after that.
SECTION "start", ROM0[$100]
    nop
    jp Main
    ds $150 - @, 0
Main:
    di
    ld sp, $FFFE
.off
    ldh a, [$FF44]
    cp 145
    jr nz, .off
    xor a
    ldh [$FF40], a
    ld [$C123], a
    ldh [$FF85], a
    ld [$C000], a
IF DEF(COLOR)
    ld b, 7
.clear
    ld a, b
    ldh [$FF70], a
    xor a
    ld [$D040], a
    dec b
    jr nz, .clear
    ld a, $80
    ldh [$FF68], a
    ld a, $1F
    ldh [$FF69], a
    xor a
    ldh [$FF69], a
ENDC
    ld hl, $8000
    ld b, 16
.tile
    ld a, $CC
    ld [hl+], a
    dec b
    jr nz, .tile
    ld hl, $9800
    ld bc, $400
.map
    xor a
    ld [hl+], a
    dec bc
    ld a, b
    or c
    jr nz, .map
    ld a, $E4
    ldh [$FF47], a
    ld a, $91
    ldh [$FF40], a
Loop:
    ldh a, [$FF44]
    cp 144
    jr nz, Loop
    ld a, [$C000]           ; the frame, up to 200
    cp 200
    jp z, Main
    inc a
    ld [$C000], a
    cp 61
    jr nc, .past
    ld [$C123], a
.past
    cp 90
    jr nz, .banks
    ld a, $5A
    ldh [$FF85], a
.banks
IF DEF(COLOR)
    ld a, [$C000]
    sub 100
    jr c, .wait
    cp 6
    jr nc, .wait
    add 2
    ldh [$FF70], a
    add $10
    ld [$D040], a
    ld a, 1
    ldh [$FF70], a
ENDC
.wait
    ldh a, [$FF44]
    cp 144
    jr z, .wait
    jr Loop
