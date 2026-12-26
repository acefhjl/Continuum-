// Small Game Boy Advance programs of our own for the automatic checks (tools/verify), one per
// -DROM_... name. Each leaves what it found at $02000000 for the checker to read, and draws
// something, so a blank picture is a failure. Built by build.sh with a stock arm-none-eabi-gcc.
typedef unsigned char u8;
typedef unsigned short u16;
typedef unsigned int u32;
typedef volatile u8 vu8;
typedef volatile u16 vu16;
typedef volatile u32 vu32;

#define R16(a) (*(vu16 *)(0x04000000 + (a)))
#define R32(a) (*(vu32 *)(0x04000000 + (a)))
#define DISPCNT R16(0)
#define VCOUNT R16(6)
#define PAL ((vu16 *)0x05000000)
#define VRAM ((vu16 *)0x06000000)
#define OAM ((vu16 *)0x07000000)
// $02030000: well clear of what the linker puts at the start of that memory.
#define OUT ((vu32 *)0x02030000)
#define MAGIC 0x59465256u // "VRFY"

__attribute__((unused)) static void vblank(void) {
    while (VCOUNT >= 160) {}
    while (VCOUNT < 160) {}
}

/// A picture in mode 3: bars whose colour says how it went, over a gradient.
__attribute__((unused)) static void picture(u16 colour) {
    DISPCNT = 0x0403;
    for (int y = 0; y < 160; y++)
        for (int x = 0; x < 240; x++)
            VRAM[y * 240 + x] = (y >> 4) & 1 ? colour : (u16)((x >> 3) | (y >> 3) << 5);
}

#if defined(ROM_SRAM) || defined(ROM_FLASH64) || defined(ROM_FLASH128) || defined(ROM_EEPROM)
// Writes a pattern to the cartridge's own save memory the first time, and on a later start reads
// it back. OUT[1]: 1 wrote it, 2 found it whole, 3 found something else. OUT[2]: a sum of what is
// there now. OUT[3]: the first byte that differs.
#define SAVE ((vu8 *)0x0E000000)

static u8 want(u32 i) { return (u8)(i * 167 + (i >> 8) * 59 + 0x3B); }

#if defined(ROM_SRAM)
__attribute__((used, aligned(4))) const char kind[] = "SRAM_V113";
#define SIZE 0x8000u
static u8 get(u32 i) { return SAVE[i]; }
static void put_all(void) { for (u32 i = 0; i < SIZE; i++) SAVE[i] = want(i); }
#elif defined(ROM_FLASH64) || defined(ROM_FLASH128)
#if defined(ROM_FLASH64)
__attribute__((used, aligned(4))) const char kind[] = "FLASH512_V131";
#define SIZE 0x10000u
#else
__attribute__((used, aligned(4))) const char kind[] = "FLASH1M_V103";
#define SIZE 0x20000u
#endif
static void command(u8 c) { SAVE[0x5555] = 0xAA; SAVE[0x2AAA] = 0x55; SAVE[0x5555] = c; }
static void bank(u32 b) {
#if defined(ROM_FLASH128)
    static u32 now = 99;
    if (b != now) { command(0xB0); SAVE[0] = (u8)b; now = b; }
#else
    (void)b;
#endif
}
static u8 get(u32 i) { bank(i >> 16); return SAVE[i & 0xFFFF]; }
static void put_all(void) {
    // The chip's name, as games ask it, then a sector at a time: erased, then byte by byte.
    command(0x90); OUT[4] = SAVE[0] | (u32)SAVE[1] << 8; command(0xF0);
    for (u32 s = 0; s < SIZE; s += 0x1000) {
        bank(s >> 16);
        command(0x80); SAVE[0x5555] = 0xAA; SAVE[0x2AAA] = 0x55; SAVE[s & 0xFFFF] = 0x30;
        while (SAVE[s & 0xFFFF] != 0xFF) {}
        for (u32 i = s; i < s + 0x1000; i++) {
            command(0xA0);
            SAVE[i & 0xFFFF] = want(i);
            while (SAVE[i & 0xFFFF] != want(i)) {}
        }
    }
}
#else
__attribute__((used, aligned(4))) const char kind[] = "EEPROM_V124";
#define SIZE 0x2000u
#define EEPROM 0x0D000000u
static u16 bits[100];
static void dma(u32 from, u32 to, u32 n) {
    R32(0xD4) = from; R32(0xD8) = to; R32(0xDC) = 0x80000000u | n;
    while (R16(0xDE) & 0x8000) {}
}
static u8 block[8];
static u32 have = ~0u;
static u8 get(u32 i) {
    u32 a = i >> 3;
    if (a != have) {
        bits[0] = 1; bits[1] = 1;
        for (int k = 0; k < 14; k++) bits[2 + k] = (a >> (13 - k)) & 1;
        bits[16] = 0;
        dma((u32)bits, EEPROM, 17);
        dma(EEPROM, (u32)bits, 68);
        for (int b = 0; b < 8; b++) {
            u8 v = 0;
            for (int k = 0; k < 8; k++) v = (u8)(v << 1 | (bits[4 + b * 8 + k] & 1));
            block[b] = v;
        }
        have = a;
    }
    return block[i & 7];
}
static void put_all(void) {
    for (u32 a = 0; a < SIZE / 8; a++) {
        bits[0] = 1; bits[1] = 0;
        for (int k = 0; k < 14; k++) bits[2 + k] = (a >> (13 - k)) & 1;
        for (int k = 0; k < 64; k++) bits[16 + k] = (want(a * 8 + (k >> 3)) >> (7 - (k & 7))) & 1;
        bits[80] = 0;
        dma((u32)bits, EEPROM, 81);
        while (!(*(vu16 *)EEPROM & 1)) {}
    }
    have = ~0u;
}
#endif

int main(void) {
    R16(0x204) = 0x0303; // slow save memory and EEPROM, as games set it
    OUT[0] = 0;
    picture(0x03FF);
    u32 bad = SIZE, blank = 1, sum = 0;
    for (u32 i = 0; i < SIZE; i++) {
        u8 v = get(i);
        if (v != 0xFF) blank = 0;
        if (v != want(i) && bad == SIZE) bad = i;
    }
    u32 found = bad == SIZE ? 2 : blank ? 1 : 3;
    if (found == 1) put_all();
    for (u32 i = 0; i < SIZE; i++) sum = (sum ^ get(i)) * 16777619u;
    OUT[1] = found; OUT[2] = sum; OUT[3] = bad;
    picture(found == 2 ? 0x03E0 : found == 1 ? 0x7C00 : 0x001F);
    OUT[0] = MAGIC;
    for (;;) vblank();
}
#endif

#if defined(ROM_LOUD) || defined(ROM_SOAK)
// Recorded sound on both channels at 32,768 Hz, fed by timer 0 and DMA 1 and 2.
static signed char wave[2048] __attribute__((aligned(4)));
static void sound_start(void) {
    R16(0x84) = 0x80;
    R16(0x88) = (u16)((R16(0x88) & 0x3FF) | 0x4000); // eight bits at 65 KHz, as many games set
#if defined(ROM_LOUD)
    R16(0x80) = 0xFF77;
    R16(0x82) = 0xBB0E; // both channels full, left and right, tones full
    // Two square tones as loud as they go, on top.
    R16(0x62) = 0xF080; R16(0x64) = 0x8600;
    R16(0x68) = 0xF080; R16(0x6C) = 0x8500;
#else
    R16(0x80) = 0x1133;
    R16(0x82) = 0xBB01;
    R16(0x62) = 0x7080; R16(0x64) = 0x8600;
#endif
    R32(0xBC) = (u32)wave; R32(0xC0) = 0x040000A0; R32(0xC4) = 0xB6400004;
    R32(0xC8) = (u32)wave; R32(0xCC) = 0x040000A4; R32(0xD0) = 0xB6400004;
    R16(0x100) = (u16)(65536 - 512);
    R16(0x102) = 0x80;
}
/// The wave is 2048 samples at 32,768 a second: starts it over, 16 times a second, in step with
/// the clock (timer 1 counts samples).
static void sound_again(void) {
    static u32 last;
    u32 now = R16(0x104) >> 11;
    if (now != last) {
        last = now;
        R16(0xC6) = 0; R16(0xC6) = 0xB640;
        R16(0xD2) = 0; R16(0xD2) = 0xB640;
    }
}
#endif

#if defined(ROM_LOUD)
int main(void) {
    // A slow ramp over the whole range, 128 samples a turn: with both channels and the tones it
    // goes well past what the console can put out.
    for (int i = 0; i < 2048; i++) wave[i] = (signed char)((i & 127) * 2 - 128);
    picture(0x7FFF);
    R16(0x104) = 0; R16(0x106) = 0x84;
    sound_start();
    OUT[0] = MAGIC;
    for (;;) { sound_again(); OUT[1]++; }
}
#endif

#if defined(ROM_SPRITES)
// Twenty-four 64-wide sprites on the same lines, each its own colour, each seven dots right of
// the one before and under it: 24 x 64 = 1,536 cycles where the console has 1,210 a line.
int main(void) {
    PAL[0] = 0;
    for (int i = 0; i < 128; i++) { OAM[i * 4] = 0x0200; OAM[i * 4 + 1] = 0; OAM[i * 4 + 2] = 0; }
    // One solid sheet and a palette each: colour 1 of palette p.
    for (int i = 0; i < 1024; i++) ((vu16 *)0x06010000)[i] = 0x1111;
    for (int p = 0; p < 16; p++) PAL[256 + p * 16 + 1] = (u16)((p + 8) | (31 - p) << 5);
    // Colours for the eight past the sixteen palettes: colour 2, from a second sheet.
    for (int i = 0; i < 1024; i++) ((vu16 *)0x06012000)[i] = 0x2222;
    for (int p = 0; p < 16; p++) PAL[256 + p * 16 + 2] = (u16)((p + 8) << 10 | (31 - p));
    for (int i = 0; i < 24; i++) {
        OAM[i * 4] = 48;                                   // y 48, 16 colours, square
        OAM[i * 4 + 1] = (u16)(0xC000 | (i * 7));          // x, 64 by 64
        OAM[i * 4 + 2] = (u16)((i < 16 ? 0 : 256) | (i & 15) << 12);
    }
    DISPCNT = 0x1040; // mode 0, sprites, one-dimensional tiles
    OUT[0] = MAGIC;
    for (;;) { vblank(); OUT[1]++; }
}
#endif

#if defined(ROM_SOLAR)
// What a Boktai cartridge's program does every frame: the time from the clock and the light from
// the sensor, both over the same four pins. OUT[1]: readings so far. OUT[2]: h, m, s in BCD.
// OUT[3]: the light count (fewer is brighter). OUT[4]: the clock's status byte.
#define PIN (*(vu16 *)0x080000C4)
#define DIR (*(vu16 *)0x080000C6)
#define CTL (*(vu16 *)0x080000C8)

static void pause(void) { for (volatile int i = 0; i < 4; i++) {} }
static void send(u8 v) {
    for (int i = 7; i >= 0; i--) {
        u16 d = (u16)(((v >> i) & 1) << 1);
        PIN = 4 | d; pause(); PIN = 5 | d; pause();
    }
}
static u8 receive(void) {
    u8 v = 0;
    for (int i = 0; i < 8; i++) {
        PIN = 4; pause(); PIN = 5; pause();
        v |= (u8)(((PIN >> 1) & 1) << i);
    }
    return v;
}
static void clock_open(void) { DIR = 7; PIN = 1; PIN = 5; }
static void clock_close(void) { DIR = 7; PIN = 1; PIN = 0; }

int main(void) {
    CTL = 1;
    clock_open(); send(0x62); { // status: 24-hour
        for (int i = 0; i < 8; i++) { u16 d = (u16)(((0x40 >> i) & 1) << 1); PIN = 4 | d; pause(); PIN = 5 | d; pause(); }
    } clock_close();
    DISPCNT = 0x0403;
    PAL[0] = 0;
    for (int i = 0; i < 240 * 160; i++) VRAM[i] = 0x2104;
    for (;;) {
        vblank();
        clock_open(); send(0x63); DIR = 5; OUT[4] = receive(); clock_close();
        clock_open(); send(0x67); DIR = 5;
        u32 h = receive() & 0x3F, m = receive(), s = receive();
        clock_close();
        // The sensor: reset, then count clocks until the flag rises.
        DIR = 7;
        PIN = 2; pause(); PIN = 0; pause();
        u32 n = 0;
        while (n < 255 && !(PIN & 8)) { PIN = 1; pause(); PIN = 0; pause(); n++; }
        OUT[2] = h << 16 | m << 8 | s;
        OUT[3] = n;
        // The light as a bar, the second as another.
        u32 light = 240 - n, sec = ((s >> 4) * 10 + (s & 15)) * 4;
        for (u32 x = 0; x < 240; x++) {
            u16 a = x < light ? 0x03FF : 0x0010, b = x < sec ? 0x7FE0 : 0x4000;
            for (int y = 40; y < 48; y++) VRAM[y * 240 + x] = a;
            for (int y = 100; y < 108; y++) VRAM[y * 240 + x] = b;
        }
        OUT[0] = MAGIC;
        OUT[1]++;
    }
}
#endif

#if defined(ROM_RA)
// Memory an achievement can watch: $03000120 counts frames, $02000240 turns to $77 at frame 90.
// Every 200 frames both start again from nothing, as in ra.asm.
int main(void) {
    vu8 *iwram = (vu8 *)0x03006120, *ewram = (vu8 *)0x02031240;
    *iwram = 0; *ewram = 0;
    picture(0x7C1F);
    OUT[0] = MAGIC;
    for (u32 f = 1;; f++) {
        vblank();
        if (f <= 60) *iwram = (u8)f;
        if (f == 90) *ewram = 0x77;
        if (f == 200) { *iwram = 0; *ewram = 0; f = 0; }
        VRAM[f % (240 * 160)] = 0x7FFF;
    }
}
#endif

#if defined(ROM_SOAK)
// The heaviest picture the console can be asked for (the same as p8-bench-build's: two turning
// backgrounds, blended, under 128 large sprites) with recorded sound and a tone over it.
static signed char quarter(int i) { // a sine near enough, from a parabola
    i &= 127;
    int x = (i & 63) - 32, y = 1024 - x * x;
    return (signed char)((i < 64 ? y : -y) * 100 / 1024);
}
int main(void) {
    for (int i = 0; i < 2048; i++) wave[i] = quarter(i * 2);
    for (int i = 0; i < 256; i++) {
        PAL[i] = (u16)((i & 31) | ((i >> 2) & 31) << 5 | ((i >> 4) & 31) << 10);
        PAL[256 + i] = (u16)((31 - (i & 31)) | ((i >> 1) & 31) << 5 | (31 - ((i >> 3) & 31)) << 10);
    }
    for (int i = 0; i < 0x4000; i += 2)
        VRAM[i / 2] = (u16)((((i >> 6) + (i & 7) * 3 + ((i >> 3) & 7) * 5) & 0xFF) * 0x0101 + 0x0300);
    for (int i = 0; i < 0x8000; i += 2)
        ((vu16 *)0x06010000)[i / 2] = (u16)(((((i >> 6) & 255) * 2 + (i & 7) * 5 + ((i >> 3) & 7) * 3) & 0xFF) * 0x0101 + 0x0500);
    for (int i = 0; i < 0x1000; i += 2) VRAM[0x2000 + i / 2] = (u16)(i * 7 + (i >> 5) * 0x0D0D);
    for (int i = 0; i < 128; i++) {
        int affine = i & 1, g = (i / 2) & 31;
        OAM[i * 4] = (u16)(((i * 53) % 120) | 0x2000 | (affine ? 0x0100 : 0));
        OAM[i * 4 + 1] = (u16)(((i * 37) % 200) | 0xC000 | (affine ? g << 9 : 0));
        OAM[i * 4 + 2] = (u16)((i * 3) & 0xFF);
        if (affine) {
            OAM[g * 16 + 3] = (u16)(256 + ((g * 7) & 0xFF) - 128);
            OAM[g * 16 + 7] = (u16)(((g * 13) & 0x7F) - 64);
            OAM[g * 16 + 11] = (u16)(((g * 11) & 0x7F) - 64);
            OAM[g * 16 + 15] = (u16)(256 + ((g * 5) & 0xFF) - 128);
        }
    }
    R16(0x0C) = 0x0880; R16(0x0E) = 0x0980;
    R16(0x50) = 0x1844; R16(0x52) = 0x0808;
    DISPCNT = 0x0002 | 0x0400 | 0x0800 | 0x1000;
    R16(0x104) = 0; R16(0x106) = 0x84;
    sound_start();
    OUT[0] = MAGIC;
    for (u32 f = 1;; f++) {
        // The game's own work: as much sorting-like sums as fit before the next frame.
        u32 s = f;
        while (VCOUNT < 160) { sound_again(); for (int k = 0; k < 50; k++) s = s * 33 + (u32)wave[k]; }
        OUT[2] = s; OUT[1] = f;
        R16(0x20) = (u16)(256 + ((f * 3) & 127) - 64); R16(0x22) = (u16)(((f * 5) & 63) - 32);
        R16(0x24) = (u16)(((f * 7) & 63) - 32); R16(0x26) = (u16)(256 + ((f * 11) & 127) - 64);
        R32(0x28) = f * 64; R32(0x2C) = f * 32;
        R16(0x30) = (u16)(256 - ((f * 2) & 63)); R16(0x32) = (u16)(((f * 3) & 31) - 16);
        R16(0x34) = (u16)(((f * 9) & 31) - 16); R16(0x36) = (u16)(256 - ((f * 4) & 63));
        R32(0x38) = 0u - f * 48; R32(0x3C) = f * 16;
        while (VCOUNT >= 160) sound_again();
    }
}
#endif
