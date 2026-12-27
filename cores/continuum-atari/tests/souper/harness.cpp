// Asks the Souper board's own logic where every address goes, for tests/souper.rs.
//
// The board's designer, Osman Celimli, published it as Verilog (souper.v, "Memory Bastard for Atari
// 7800", zlib licence); the MiSTer project's Atari 7800 carries it. This runs that file through
// Verilator, writes 4,096 pseudo-random bytes to $8000-$FFFF, and after every eighth one hashes
// where each 128 bytes of $4000-$FFFF go, for the processor and for MARIA.
//
//   curl -O https://raw.githubusercontent.com/MiSTer-devel/Atari7800_MiSTer/7bd1fde/rtl/souper.v
//     (sha256 09ad550c0a76f0d0543758228fbdc75aea0c6121ffc6c953928845016f492c42)
//   verilator --cc --exe --build -Wno-fatal souper.v harness.cpp && obj_dir/Vsouper > ../references/souper.txt

#include "Vsouper.h"
#include "verilated.h"
#include <cstdint>
#include <cstdio>

static Vsouper *b;

static void tick() {
    b->pclk1 = 1;
    b->clk = 0;
    b->eval();
    b->clk = 1;
    b->eval();
    b->pclk1 = 0;
}

static void address(uint16_t a) {
    b->addr_15 = a >> 15 & 1;
    b->addr_14 = a >> 14 & 1;
    b->addr_13 = a >> 13 & 1;
    b->addr_12 = a >> 12 & 1;
    b->addr_11 = a >> 11 & 1;
    b->addr_10 = a >> 10 & 1;
    b->addr_9 = a >> 9 & 1;
    b->addr_8 = a >> 8 & 1;
    b->addr_7 = a >> 7 & 1;
    b->addr_2 = a >> 2 & 1;
    b->addr_1 = a >> 1 & 1;
    b->addr_0 = a & 1;
}

int main() {
    b = new Vsouper;
    b->reset = 1;
    b->halt_n = 1;
    b->rw = 1;
    tick();
    tick();
    b->reset = 0;
    uint32_t r = 1;
    auto next = [&] {
        r = r * 1103515245u + 12345u;
        return r >> 16 & 0x7FFF;
    };
    printf("# for each of 512 rounds: the hash of the processor's map and MARIA's\n");
    for (int round = 0; round < 512; round++) {
        for (int i = 0; i < 8; i++) {
            address(0x8000 | next());
            b->data = next() & 0xFF;
            b->rw = 0;
            tick();
            b->rw = 1;
        }
        uint64_t hash[2];
        for (int maria = 0; maria < 2; maria++) {
            // MARIA has the bus two processor cycles after /HALT goes low.
            b->halt_n = !maria;
            tick();
            tick();
            uint64_t h = 0xCBF29CE484222325u;
            for (uint32_t a = 0x4000; a < 0x10000; a += 0x80) {
                address(a);
                b->eval();
                uint16_t block = b->mapAddr_7p;
                if (b->romSel_n == b->ramSel_n)
                    return fprintf(stderr, "%04x: both or neither\n", a), 1;
                for (uint8_t v : {uint8_t(block), uint8_t(block >> 8 | (b->ramSel_n ? 0x80 : 0))})
                    h = (h ^ v) * 0x100000001B3u;
            }
            hash[maria] = h;
        }
        b->halt_n = 1;
        tick();
        printf("%016lx %016lx\n", hash[0], hash[1]);
    }
}
