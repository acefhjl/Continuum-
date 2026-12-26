// Plays a game on SameBoy's own core, for the checks to compare cBoy with. Built against the
// SameBoy that build.sh fetches.
//   sbtool state dmg|cgb boot.bin game out.state out.rgb
//       a real SameBoy save state (which ends in a BESS block other emulators can read) after
//       900 frames, and the picture 60 frames later
//   sbtool blanks dmg|cgb boot.bin game
//       plays 600 frames after the start-up screen, pressing buttons as the checks do, and prints
//       how many frames of one colour came and went (two or fewer in a row)
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "Core/gb.h"

static uint32_t screen[160 * 144];
static int frames = 0;
static uint32_t rgb(GB_gameboy_t *gb, uint8_t r, uint8_t g, uint8_t b) { return (uint32_t)r << 16 | (uint32_t)g << 8 | b; }
static void vblank(GB_gameboy_t *gb, GB_vblank_type_t type) { frames++; }
static void play_to(GB_gameboy_t *gb, int n) { while (frames < n) GB_run(gb); }

static int fail(const char *why) { fprintf(stderr, "%s\n", why); return 1; }

int main(int argc, char **argv) {
    if (argc < 5) return fail("too few arguments");
    int state = !strcmp(argv[1], "state");
    if (state && argc < 7) return fail("too few arguments");
    GB_gameboy_t *gb = GB_init(GB_alloc(), strcmp(argv[2], "cgb") ? GB_MODEL_DMG_B : GB_MODEL_CGB_E);
    if (GB_load_boot_rom(gb, argv[3]) || GB_load_rom(gb, argv[4])) return fail("a file is missing");
    GB_set_pixels_output(gb, screen);
    GB_set_rgb_encode_callback(gb, rgb);
    GB_set_vblank_callback(gb, vblank);
    if (state) {
        play_to(gb, 900);
        if (GB_save_state(gb, argv[5])) return fail("no state");
        play_to(gb, 960);
        FILE *f = fopen(argv[6], "wb");
        if (!f) return fail("no picture");
        for (int i = 0; i < 160 * 144; i++) { fputc(screen[i] >> 16, f); fputc(screen[i] >> 8, f); fputc(screen[i], f); }
        return fclose(f);
    }
    while (!gb->boot_rom_finished) GB_run(gb);
    int run = 0, drawn = 0, flickers = 0;
    int start = frames;
    for (int f = 0; f < 600; f++) {
        if (f % 60 == 20) GB_set_key_state(gb, f / 60 % 2 ? GB_KEY_A : GB_KEY_START, true);
        if (f % 60 == 26) { GB_set_key_state(gb, GB_KEY_A, false); GB_set_key_state(gb, GB_KEY_START, false); }
        play_to(gb, start + f + 1);
        int blank = 1;
        for (int i = 1; i < 160 * 144 && blank; i++) blank = screen[i] == screen[0];
        if (blank) run++;
        else {
            if (drawn && run && run <= 2) flickers += run;
            run = 0;
            drawn = 1;
        }
    }
    printf("%d\n", flickers);
    return 0;
}
