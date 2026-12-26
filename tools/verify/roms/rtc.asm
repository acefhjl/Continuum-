; An MBC3 cartridge with a clock. The first start sets the clock to day 0, 01:02:03 and marks its
; save memory; every start then copies the clock to $C010-$C014 (seconds, minutes, hours, day low,
; day high) each frame. $C000: $A5 once running. $C001: 1 the first start, 2 a later one.
SECTION "start", ROM0[$100]
    nop
    jp Main
    ds $150 - @, 0
Main:
    di
    ld sp, $FFFE
    ld a, $0A
    ld [$0000], a
    xor a
    ld [$4000], a
    ld a, [$A000]
    cp $C3
    ld a, 2
    jr z, .marked
    ld a, $C3
    ld [$A000], a
    ; Stop the clock, set it, start it.
    ld a, $0C
    ld [$4000], a
    ld a, $40
    ld [$A000], a
    ld hl, ClockStart
    ld b, $08
.set
    ld a, b
    ld [$4000], a
    ld a, [hl+]
    ld [$A000], a
    inc b
    ld a, b
    cp $0C
    jr nz, .set
    ld a, $0C
    ld [$4000], a
    xor a
    ld [$A000], a
    ld a, 1
.marked
    ld [$C001], a
    ; A picture: stripes.
.off
    ldh a, [$FF44]
    cp 145
    jr nz, .off
    xor a
    ldh [$FF40], a
    ld hl, $8000
    ld b, 16
.tile
    ld a, $F0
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
    xor a
    ld [$6000], a
    inc a
    ld [$6000], a
    ld hl, $C010
    ld b, $08
.read
    ld a, b
    ld [$4000], a
    ld a, [$A000]
    ld [hl+], a
    inc b
    ld a, b
    cp $0D
    jr nz, .read
    ld a, $A5
    ld [$C000], a
.wait
    ldh a, [$FF44]
    cp 144
    jr z, .wait
    jr Loop
ClockStart:
    db 3, 2, 1, 0
