; The plain board's addresses, for the relatives that keep them (GPL-3.0-only).
VRAM    equ 0x4000
CRAM    equ 0x4400
RAM     equ 0x4C00
SPRATTR equ 0x4FF0
SPRXY   equ 0x5060
IRQEN   equ 0x5000
SNDEN   equ 0x5001
FLIP    equ 0x5003
WDOG    equ 0x50C0
; 4C00h-4FFFh and its copies at 6C00h, CC00h and EC00h.
    MACRO SKIPWORK
    ld a, h
    and 0x5C
    cp 0x4C
    scf
    jr z, .sk
    or a
.sk:
    ENDM
