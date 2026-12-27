; Pengo's addresses (GPL-3.0-only).
    DEFINE IRQM 1
    DEFINE HASSOUND
SOUND   equ 0x9000
VRAM    equ 0x8000
CRAM    equ 0x8400
RAM     equ 0x8C00
SPRATTR equ 0x8FF0
SPRXY   equ 0x9020
IRQEN   equ 0x9040
SNDEN   equ 0x9041
FLIP    equ 0x9043
WDOG    equ 0x9070
    MACRO SKIPWORK
    ld a, h
    and 0xFC
    cp 0x8C
    scf
    jr z, .sk
    or a
.sk:
    ENDM
