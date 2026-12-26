# A GameCube program of our own. It asks both memory card slots what is in them, over EXI, and
# draws the answers: four bands of 60 lines, each a 32-bit word as 32 columns of 20 dots, the top
# bit at the left, white for 1. Slot B's status register (bit 12: something is plugged in) and
# its card's ID, then the same for slot A. With RUMBLE set, every controller's motor is on.
        .equ FB, 0x00400000
        .globl _start
_start:
        lis     3, 0xCC00
        ori     3, 3, 0x2000            # video
        lis     4, FB@h
        stw     4, 0x1C(3)
        stw     4, 0x24(3)
        li      4, 0x0F06               # 240 lines
        sth     4, 0(3)
        li      4, 0x2828               # 640 wide
        sth     4, 0x48(3)
        li      4, 5                    # on, not interlaced
        sth     4, 2(3)
.if RUMBLE
        lis     5, 0xCC00
        ori     5, 5, 0x6400            # controllers: the motor on
        li      6, 1
        stw     6, 0x00(5)
        stw     6, 0x0C(5)
        stw     6, 0x18(5)
        stw     6, 0x24(5)
.endif
        lis     31, (0xC0000000 + FB)@h # the picture, uncached
forever:
        lis     30, 0xCC00
        ori     30, 30, 0x6814          # EXI channel 1: slot B
        mr      29, 31
        bl      slot
        lis     30, 0xCC00
        ori     30, 30, 0x6800          # channel 0: slot A
        bl      slot
        b       forever

# Asks the slot at r30 and draws two bands at r29 on.
slot:
        mflr    28
        lwz     27, 0(30)               # status
        li      4, 0xC0                 # device 0, 16 MHz
        stw     4, 0(30)
        li      4, 0                    # "what are you": two bytes of 0
        stw     4, 0x10(30)
        li      4, 0x15                 # write, 2 bytes, go
        stw     4, 0x0C(30)
1:      lwz     4, 0x0C(30)
        andi.   4, 4, 1
        bne     1b
        li      4, 0x31                 # read, 4 bytes, go
        stw     4, 0x0C(30)
2:      lwz     4, 0x0C(30)
        andi.   4, 4, 1
        bne     2b
        lwz     26, 0x10(30)
        li      4, 0
        stw     4, 0(30)
        mr      3, 27
        bl      band
        mr      3, 26
        bl      band
        mtlr    28
        blr

# Draws r3 in the 60 lines at r29.
band:
        li      10, 60
3:      li      9, 32
        mr      8, 3
4:      lis     7, 0x1080
        ori     7, 7, 0x1080
        cmpwi   8, 0
        bge     5f
        lis     7, 0xEB80
        ori     7, 7, 0xEB80
5:      li      6, 10
6:      stw     7, 0(29)
        addi    29, 29, 4
        subic.  6, 6, 1
        bne     6b
        slwi    8, 8, 1
        subic.  9, 9, 1
        bne     4b
        subic.  10, 10, 1
        bne     3b
        blr
