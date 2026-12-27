// Runs a cartridge on the circuit (bench.sv) and writes what `tests/maria_circuit.rs` compares.
//
//   Vbench cart.bin frames out.cycles out.dots [pal]
//
// out.cycles: for every cycle the processor finishes, the MARIA clock it began on (8 bytes, any
// zero), its address (2), 1 for a read, and the byte. out.dots: the 320 dots of each row with a
// picture, a colour a byte, for every frame but the first, which begins part-way.

#include "Vbench.h"
#include "verilated.h"
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <vector>

static bool slow(uint16_t a) { return (a < 0x400 && !(a & 0xE0)) || (a >= 0x280 && a < 0x300); }

int main(int argc, char **argv) {
    std::vector<uint8_t> rom(0xC000);
    FILE *f = fopen(argv[1], "rb");
    if (fread(rom.data(), 1, rom.size(), f) != rom.size()) return 1;
    fclose(f);
    int frames = atoi(argv[2]);
    FILE *cycles = fopen(argv[3], "wb"), *dots = fopen(argv[4], "wb");
    bool pal = argc > 5;
    static uint8_t ram[0x1000]; // $1800-$1FFF, then $2000-$27FF

    Vbench *b = new Vbench;
    b->pal = pal;
    b->reset = 1;
    // Everything outside the chips answers at once; a few rounds settle the bus.
    auto settle = [&] {
        b->eval();
        for (int i = 0; i < 3; i++) {
            uint16_t a = b->AB;
            uint8_t q = 0;
            bool drives = true;
            if (a >= 0x1800 && a < 0x2800) q = ram[a - 0x1800];
            else if ((a >= 0x40 && a < 0x100) || (a >= 0x140 && a < 0x200)) q = ram[0x800 + a];
            else if (a < 0x400 && !(a & 0xE0)) q = (a & 15) == 12 || (a & 15) == 13 ? 0x80 : 0; // the TIA
            else if (a >= 0x4000) q = rom[a - 0x4000];
            else drives = false;
            b->mem_q = q;
            b->mem_oe = drives;
            b->eval();
        }
    };

    uint64_t clock = 0, at = 0;
    uint16_t address = 0;
    uint8_t byte = 0;
    bool read = true, was_away = false, finished = true;
    int row = -1, frame = 0;
    for (uint64_t i = 0; frame < frames; i++) {
        if (i == 400) b->reset = 0;
        b->clk = 0;
        settle();
        if (i > 400) {
            if (b->mclk1o) clock++;
            if (b->phi2 && !b->released) {
                at = clock - 2;
                address = b->AB;
                read = b->RW;
                finished = false;
            }
            // The byte as the processor's latch closes.
            if (b->AB == address && !b->released && !b->phi1) byte = b->DB;
            if (b->phi1) {
                // A cycle MARIA cut in two counts as the one it ends in.
                if (!b->released && was_away) at = clock - (slow(address) ? 6 : 4);
                was_away = b->released;
                if (!finished && !b->released && (!read || b->rdy)) {
                    finished = true;
                    uint8_t v = read ? byte : b->WD;
                    fwrite(&at, 8, 1, cycles);
                    fwrite(&address, 2, 1, cycles);
                    fputc(read, cycles);
                    fputc(v, cycles);
                }
            }
            if (b->phi2 && !b->RW && !b->released) {
                uint16_t a = b->AB;
                if (a >= 0x1800 && a < 0x2800) ram[a - 0x1800] = b->WD;
                else if ((a >= 0x40 && a < 0x100) || (a >= 0x140 && a < 0x200)) ram[0x800 + a] = b->WD;
            }
            if (frame > 0 && b->mclk1o && b->row >= 17 && b->row < (pal ? 313 : 263) - 5 && b->col >= 93 && b->col < 413)
                fputc(b->YC, dots);
            if (b->row != row) {
                if (b->row == 0 && row > 0) frame++;
                row = b->row;
            }
        }
        b->clk = 1;
        settle();
    }
    fclose(cycles);
    fclose(dots);
}
