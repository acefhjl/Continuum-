#!/bin/bash
# Runs the cartridges tests/maria_circuit.rs wrote on the 7800's own circuit:
#
#   git clone https://github.com/MiSTer-devel/Atari7800_MiSTer && git -C Atari7800_MiSTer checkout 7bd1fde
#   tests/maria/make.sh Atari7800_MiSTer /tmp/m
#
# Needs Verilator (5.020). The circuit is MiSTer's (Jamie Blanks, MIT licence), changed in copies in
# two places where it says itself that it is fitted and not measured, both about the cycle MARIA cuts
# in two (she takes the bus as its second half begins, by her own circuit, so the processor's access
# comes after her work):
#   - the processor's data latch closes at the end of the cycle's second half, as a 6502's does; it
#     closed as the half began, before MARIA's work and not after it;
#   - a colour written in that cycle is written: the strobe looked for the half's beginning.
# The others only please Verilator.
set -e
here=$(cd "$(dirname "$0")" && pwd)
rtl=$(cd "$1" && pwd)/rtl
carts=$(cd "$2" && pwd)
work=$(mktemp -d)
cd "$work"
cp "$rtl"/6502/*.sv "$rtl"/Maria/*.sv "$rtl"/RIOT/M6532.sv "$rtl"/cache_ram.v "$rtl"/bram.v .
sed -i 's/^wire \[7:0\] init_image \[128\] = /logic [7:0] init_image [128]; assign init_image = /' M6532.sv
sed -i 's/wire \[4:0\] color_ram_index \[32\] = /logic [4:0] color_ram_index [32]; assign color_ram_index = /
        s/(pclkp && ~old_phase)/pclkp/' control.sv
sed -i '/PROCASSINIT/d' mos6502_ctl.sv
sed -i 's/^\tinput  logic       phi2_en,/&\n\tinput  logic       follow,/
        s/^\talways_ff @(posedge clk_sys) begin/&\n\t\tif (follow \&\& !phi1_en) dl <= data_in;/' mos6502_dp.sv
sed -i 's/^\tinput  logic        phi2_en,/\tinput  logic        follow,\n&/
        s/^\tmos6502_dp .*/&\n\t\t.follow(follow),/' mos6502.sv
sed -i 's/^\t\t\.phi2_en  (core_phi2_en),/&\n\t\t.follow   (phase2 \& ~bus_off),/' sally.sv
verilator --cc --exe --build -O3 -Wno-fatal -Wno-lint --top-module bench "$here"/bench.sv mos6502_pkg.sv \
    mos6502_alu.sv mos6502_decode.sv mos6502_dp.sv mos6502_ctl.sv mos6502.sv sally.sv DMA.sv control.sv \
    line_ram.sv maria.sv video_sync.sv M6532.sv cache_ram.v bram.v "$here"/bench.cpp > build.log 2>&1 ||
    { tail -20 build.log; exit 1; }
for cart in "$carts"/*.bin; do
    n=$(basename "$cart" .bin)
    echo "$carts/$n.bin 5 $carts/$n.cycles $carts/$n.dots$([[ $n == pal* ]] && echo ' pal')"
done | xargs -P "$(nproc)" -L1 ./obj_dir/Vbench
rm -r "$work"
