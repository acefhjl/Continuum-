// MARIA, SALLY and the RIOT of MiSTer's Atari 7800 on one bus, for tests/maria_circuit.rs. The
// memory, the TIA's inputs and the cartridge are outside (bench.cpp).
module bench(
	input  logic        clk, reset, pal,
	input  logic [7:0]  mem_q,          // what is outside answers, and whether anything does
	input  logic        mem_oe,
	output logic [15:0] AB,
	output logic        RW,
	output logic [7:0]  DB, WD,         // the bus, and the byte the processor writes
	output logic        phi1, phi2,     // its half cycles begin
	output logic        released, rdy,  // MARIA has the bus; the processor needn't wait
	output logic [7:0]  YC,
	output logic        mclk1o,
	output logic [8:0]  col, row
);
	logic mclk0, mclk1, pclk0, pclk1, halt_n, nmi_n;
	logic cs0, cs1, cs_riot, cs_tia, cs_maria, maria_drives, addr_oe, rw_oe, data_oe, cpu_rw;
	logic [15:0] maria_ab, cpu_ab, last_ab;
	logic [7:0] maria_db, maria_oe, riot_db, rd, hold;
	assign mclk1o = mclk1;

	// Nothing pulls the bus anywhere: a line no chip drives keeps its last level.
	always_comb begin
		case ({addr_oe, maria_drives})
			2'b00: AB = last_ab;
			2'b01: AB = maria_ab;
			2'b10: AB = cpu_ab;
			2'b11: AB = cpu_ab & maria_ab;
		endcase
		RW = rw_oe ? cpu_rw : 1'b1;
		rd = hold;
		if (RW) begin
			if (mem_oe && ~cs_maria && ~cs_riot) rd = mem_q;
			if (cs_riot) rd = riot_db;
			// The TIA: the collision registers drive bits 7 and 6 (CXBLPF 7 alone), the inputs 7.
			if (cs_tia) rd = AB[3:0] < 8 && AB[3:0] != 6 ? hold & 8'h3f
				: AB[3:0] >= 14 ? hold : (hold & 8'h7f) | (mem_q & 8'h80);
			if (cs_maria) rd = (maria_db & maria_oe) | (hold & ~maria_oe);
		end
	end
	assign DB = data_oe ? WD : rd;
	always_ff @(posedge clk) begin
		hold <= DB;
		last_ab <= AB;
	end

	maria maria(.ce(1'b1), .mclk0, .mclk1, .tia_clk_x2(), .AB_in(AB), .AB_out(maria_ab), .drive_AB(maria_drives),
		.hide_border(1'b0), .bypass_bios(1'b1), .PAL(pal), .d_in(DB), .DB_out(maria_db), .DB_out_oe(maria_oe),
		.reset, .clk_sys(clk), .pclk0, .pclk1, .pclk2(phi2), .RW, .maria_en(1'b1), .YC,
		.cs_ram0(cs0), .cs_ram1(cs1), .cs_riot, .cs_tia, .cs_maria, .NMI_n(nmi_n), .halt_n,
		.ready(rdy), .vsync(), .vblank(), .vblank_ex(), .hsync(), .hblank());
	assign col = maria.sync_inst.col;
	assign row = maria.sync_inst.row;

	// Its registers move once a cycle, as the cycle ends.
	M6532 riot(.clk, .ce(phi1), .res_n(~reset), .ram_init(reset), .ram_init_7800(1'b0), .addr(AB[6:0]), .RW_n(RW),
		.d_in(WD), .d_out(riot_db), .RS_n(AB[9]), .IRQ_n(), .IRQ_n_oe(), .CS1(AB[7]), .CS2_n(~cs_riot),
		.PA_in(8'hFF), .PA_out(), .PB_in(8'hFF), .PB_out(), .oe(), .PA_read());

	logic second = 0;
	assign phi1 = pclk1 & ~second;
	assign phi2 = pclk0 & second;
	always_ff @(posedge clk) if (phi1) second <= 1; else if (phi2) second <= 0;

	sally sally(.clk_sys(clk), .phi1_en(phi1), .phi2_en(phi2), .res_n(~reset), .rdy, .irq_n(1'b1), .nmi_n, .so_n(1'b1),
		.data_in(cpu_rw ? rd : WD), .data_out(WD), .data_oe, .addr_out(cpu_ab), .rw_n(cpu_rw), .sync(), .phi1_out(), .phi2_out(),
		.halt_n, .addr_oe, .rw_oe, .is_halted(released), .jammed(),
		.dbg_a(), .dbg_x(), .dbg_y(), .dbg_s(), .dbg_p(), .dbg_ir(), .dbg_pc());
endmodule
