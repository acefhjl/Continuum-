//! The JIT against the interpreter: random blocks of PowerPC instructions, compiled to ARM64
//! and run through the same backend the runtime uses (the real processor on ARM64; on the x86
//! test machine Unicorn, an ARM64 emulator), must leave the CPU and memory exactly as the
//! fast interpreter's handlers do (which are proved equal to the plain interpreter by their
//! own tests).

#![cfg(any(target_arch = "aarch64", feature = "unicorn"))]

use super::compile::{compile, Inst, JitCtx, TABLE_EMPTY, TABLE_SIZE};
use super::runtime::Backend;
use crate::cpu::fast_ops::{decode, Op};
use crate::cpu::{Cpu, HID2_LSQE, HID2_PSE, MSR_DR, MSR_FP, MSR_IR};
use crate::hw::Hw;

const WINDOW: usize = 0x10_0000;
const WINDOW_LEN: usize = 0x1_0000;
/// Where block B goes in the code area (instructions).
const B_AT: usize = 0x2000;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 16) as u32
    }
}

fn instruction(rng: &mut Rng) -> u32 {
    let ops = [14u32, 15, 24, 25, 26, 27, 28, 29, 10, 11, 20, 21, 32, 33, 34, 35, 40, 41, 42, 43, 36, 37, 38, 39, 44, 45, 31, 31, 31, 31, 31, 31, 7, 8, 12, 13, 23, 59, 59, 63, 63, 63, 48, 49, 50, 51, 52, 53, 54, 55, 56, 57, 60, 61, 4, 4, 4, 56, 57, 60, 61, 4, 59, 63, 19, 46, 47];
    let op = ops[(rng.next() as usize) % ops.len()];
    let f = rng.next() & 0x03FF_FFFF;
    if op == 4 {
        let regs = f & 0x03FF_F7C0 | (rng.next() & 1);
        if rng.next() % 4 == 0 {
            // The indexed quantised loads and stores.
            return (4 << 26) | (f & 0x03FF_FF81) | ([6u32, 7, 38, 39][(rng.next() % 4) as usize] << 1);
        }
        if rng.next() % 3 == 0 {
            let xo = [72u32, 40, 264, 136, 528, 560, 592, 624, 0, 32, 64, 96][(rng.next() % 12) as usize];
            return (4 << 26) | (regs & 0x03FF_F801) | (xo << 1);
        }
        let xo5 = [10u32, 11, 12, 13, 14, 15, 18, 20, 21, 25, 28, 29, 30, 31, 23, 24, 26][(rng.next() % 17) as usize];
        return (4 << 26) | regs | (xo5 << 1);
    }
    if op == 59 || op == 63 {
        // Arithmetic (A-form), and for op 63 also moves, compares, rounding, conversion.
        let regs = f & 0x03FF_F7C0 | (rng.next() & 1);
        if op == 63 && rng.next() % 3 == 0 {
            let xo = [72u32, 40, 264, 136, 0, 12, 14, 15, 32, 583, 0, 12, 14, 15][(rng.next() % 14) as usize];
            return (63 << 26) | (regs & 0x03FF_F801) | (xo << 1);
        }
        let xo5 = [18u32, 20, 21, 25, 28, 29, 30, 31, 18, 25, 29, 24, 26, 23][(rng.next() % 14) as usize];
        return (op << 26) | regs | (xo5 << 1);
    }
    if op == 31 {
        let xos = [266u32, 40, 28, 60, 444, 412, 316, 124, 476, 284, 0, 32, 26, 922, 954, 339, 467, 10, 104, 235, 23, 151, 824, 8, 138, 136, 202, 234, 200, 232, 75, 11, 491, 459, 24, 536, 792, 19, 144, 83, 86, 55, 87, 119, 279, 311, 343, 375, 183, 215, 247, 407, 439, 535, 567, 599, 631, 663, 695, 727, 759, 983, 1014];
        let xo = xos[(rng.next() as usize) % xos.len()];
        let mut i = (31 << 26) | (f & 0x03FF_F801) | (xo << 1);
        if xo == 339 || xo == 467 {
            let n = [8u32, 9, 1][(rng.next() % 3) as usize];
            i = (i & !0x001F_F800) | ((n & 31) << 16) | ((n >> 5) << 11);
        }
        return i;
    }
    if op == 19 {
        // The condition bits: mcrf and the eight logical ones.
        let xo = [0u32, 33, 129, 193, 225, 257, 289, 417, 449][(rng.next() % 9) as usize];
        return (19 << 26) | (f & 0x03FF_F800) | (xo << 1);
    }
    if op == 46 || op == 47 {
        // Few registers mostly, so that the others are still there to address memory with.
        let first = if rng.next() % 4 == 0 { rng.next() % 32 } else { 26 + rng.next() % 6 };
        return (op << 26) | (f & 0x001F_FFFF) | (first << 21);
    }
    (op << 26) | f
}

fn branch(rng: &mut Rng) -> u32 {
    match rng.next() % 4 {
        0 => (18 << 26) | ((rng.next() & 0x3FFC) | (rng.next() & 1)),
        1 => (16 << 26) | (rng.next() & 0x03FF_FFFD),
        2 => (19 << 26) | (rng.next() & 0x03FF_F800) | (16 << 1) | (rng.next() & 1),
        _ => (19 << 26) | ((rng.next() & 0x03FF_F800) | if rng.next() % 2 == 0 { 0x0280_0000 } else { 0 }) | (528 << 1) | (rng.next() & 1),
    }
}

fn setup(cpu: &mut Cpu, rng: &mut Rng) {
    cpu.ibat[0] = [0x8000_1FFF, 0x0000_0002];
    cpu.dbat[0] = [0x8000_1FFF, 0x0000_0002];
    cpu.msr = MSR_IR | MSR_DR | MSR_FP;
    cpu.hid2 = HID2_PSE | HID2_LSQE;
    for r in 0..32 {
        cpu.gpr[r] = match rng.next() % 6 {
            0 => 0x8010_0000 + (rng.next() & 0xFFFC),
            1 => rng.next() & 0xFF,
            2 => [0u32, 1, 0xFFFF_FFFF, 0x8000_0000, 0x7FFF_FFFF, 0x8000_FFFF][(rng.next() % 6) as usize],
            3 => 0x8010_0000 + (rng.next() & 0xFFFF),
            _ => rng.next(),
        };
    }
    cpu.cr = rng.next();
    cpu.xer = rng.next() & 0xE000_007F;
    cpu.lr = 0x8000_4000 + (rng.next() & 0xFFF);
    cpu.ctr = rng.next() % 3;
    // Floating-point registers: ordinary numbers of every size, and the edge cases.
    for r in 0..32 {
        for half in 0..2 {
            let v = match rng.next() % 12 {
                0 => [0u64, 1 << 63, 0x7FF0_0000_0000_0000, 0xFFF0_0000_0000_0000, 0x7FF8_0000_0000_0000, 0x7FF4_0000_0000_0001, 0x0000_0000_0000_0001, 0x000F_FFFF_FFFF_FFFF, 0x0010_0000_0000_0000, 0x7FEF_FFFF_FFFF_FFFF, 0x47EF_FFFF_E000_0000, 0x3810_0000_0000_0000][(rng.next() % 12) as usize],
                // Around the single-precision denormal range (exponents 873 to 897).
                1 if rng.next() % 2 == 0 => (((873 + rng.next() % 25) as u64) << 52) | ((rng.next() as u64) << 20) | ((rng.next() as u64) << 63 & (1 << 63)),
                1 => (rng.next() as u64) << 32 | rng.next() as u64,
                2 => (1.0f64 + (rng.next() as f64) / 4e9).to_bits() ^ (((rng.next() & 1) as u64) << 63),
                3 => ((rng.next() as f64) * 1e300).to_bits(),
                4 => ((rng.next() as f64) * 1e-310).to_bits(),
                5 => (((rng.next() as i32) as f32) as f64).to_bits(),
                _ => (((rng.next() as i32) as f64) / 1000.0).to_bits(),
            };
            if half == 0 {
                cpu.ps0[r] = v;
            } else {
                cpu.ps1[r] = v;
            }
        }
    }
    // FPSCR: random flags, enables and rounding mode, NI sometimes; FP sometimes off.
    cpu.fpscr = rng.next() & 0xFFFF_F0FF & if rng.next() % 2 == 0 { !0xF8 } else { !0 } & if rng.next() % 3 == 0 { !0 } else { !3 };
    if rng.next() % 16 == 0 {
        cpu.msr &= !MSR_FP;
    }
    // Quantisation registers: plain floats mostly, every other type sometimes.
    for g in cpu.gqr.iter_mut() {
        *g = if rng.next() % 3 == 0 { rng.next() & 0x3F07_3F07 } else { 0 };
    }
    if rng.next() % 16 == 0 {
        cpu.hid2 &= !HID2_PSE;
    }
}

#[test]
fn jit_blocks_match_the_interpreter() {
    let mut backend: Box<dyn Backend> = super::backend(1 << 20).expect("code memory");
    // CGC_JIT_BLOCKS and CGC_JIT_SEED: longer runs on other blocks.
    let mut rng = Rng(std::env::var("CGC_JIT_SEED").ok().and_then(|v| v.parse().ok()).unwrap_or(0x0BAD_C0DE_1234_5678));
    let mut hw_ref = Hw::new(false);
    let mut hw_jit = Hw::new(false);
    for k in (0..WINDOW_LEN).step_by(4) {
        let w = rng.next();
        hw_ref.mem1[WINDOW + k..WINDOW + k + 4].copy_from_slice(&w.to_be_bytes());
    }
    hw_jit.mem1.copy_from_slice(&hw_ref.mem1);
    // One page of "cached code" in the window: stores there must take the slow path.
    hw_jit.mark_code((WINDOW + 0x8000) as u32, 0x1000);
    hw_ref.mark_code((WINDOW + 0x8000) as u32, 0x1000);
    let mut table = vec![[TABLE_EMPTY, 0u64]; TABLE_SIZE];
    let ctx = JitCtx {
        mem1: hw_jit.mem1.as_mut_ptr() as u64,
        code_pages: hw_jit.code_lines.as_ptr() as u64,
        fallback: backend.fallback(),
        mem_limit: (crate::hw::MEM1_SIZE - 7) as u64,
        table: table.as_mut_ptr() as u64,
        steps: crate::cpu::estimate::STEPS.as_ptr() as u64,
    };

    let blocks: usize = std::env::var("CGC_JIT_BLOCKS").ok().and_then(|v| v.parse().ok()).unwrap_or(20_000);
    let mut native_hits = 0usize;
    let mut chained = 0usize;
    let mut via_table = 0usize;
    for case in 0..blocks {
        // Block A, and sometimes a block B straight after it that A's fall-through exit is
        // linked to, as the runtime links blocks, or that A reaches through blr or bctr and
        // the indirect-branch table.
        let with_b = rng.next() % 3 == 0;
        let indirect = with_b && rng.next() % 2 == 0;
        let len = 1 + (rng.next() % 10) as usize;
        let mut words: Vec<u32> = (0..len).map(|_| instruction(&mut rng)).collect();
        if !with_b && rng.next() % 2 == 0 {
            words.push(branch(&mut rng));
        }
        let via_ctr = rng.next() % 2 == 0;
        if indirect {
            words.push(if via_ctr { 0x4E80_0420 } else { 0x4E80_0020 });
        }
        let base = 0x8000_3100u32;
        let b_base = base + 4 * words.len() as u32;
        let mut b_words: Vec<u32> = Vec::new();
        if with_b {
            let n = 1 + (rng.next() % 6) as usize;
            b_words = (0..n).map(|_| instruction(&mut rng)).collect();
            if rng.next() % 2 == 0 {
                b_words.push(branch(&mut rng));
            }
        }
        let ops: Vec<Op> = words.iter().map(|&w| decode(w)).collect();
        let b_ops: Vec<Op> = b_words.iter().map(|&w| decode(w)).collect();
        let insts: Vec<Inst> = ops.iter().enumerate().map(|(k, op)| Inst { ea: base + 4 * k as u32, op }).collect();
        let b_insts: Vec<Inst> = b_ops.iter().enumerate().map(|(k, op)| Inst { ea: b_base + 4 * k as u32, op }).collect();
        let mut cpu_ref = Cpu::default();
        setup(&mut cpu_ref, &mut rng);
        // Compiled for the number types in the quantisation registers now; sometimes they
        // have changed by the time the code runs.
        let mut gqr = cpu_ref.gqr;
        if rng.next() % 8 == 0 {
            gqr[(rng.next() % 8) as usize] = rng.next() & 0x3F07_3F07;
        }
        let compiled = compile(&insts, true, &gqr);
        native_hits += compiled.native;
        let b_compiled = with_b.then(|| compile(&b_insts, true, &gqr));
        // Usually enough budget for everything; sometimes not, to check the budget tests.
        let total = ops.len() + b_ops.len();
        let budget = if rng.next() % 4 == 0 { (rng.next() as usize % (total + 2)) as u64 } else { 1000 };

        cpu_ref.pc = base;
        if indirect {
            // B's address in the register the branch uses (block A may still change it).
            if via_ctr {
                cpu_ref.ctr = b_base;
            } else {
                cpu_ref.lr = b_base;
            }
        }
        let mut cpu_jit = cpu_ref.clone();
        let start = cpu_ref.clone();

        // As the machine does before each block.
        hw_ref.irq_dirty = false;
        hw_jit.irq_dirty = false;
        hw_ref.invalidated.clear();
        hw_jit.invalidated.clear();
        // Reference: the handlers, as the fast interpreter runs blocks, block by block, each
        // only when the budget left covers all of it (the runtime finishes the rest).
        let mut left = budget;
        let mut n_ref = 0u64;
        let mut first = true;
        loop {
            // A is entered by the caller; after that only B, which every exit can reach
            // (its links are patched and it is in the table).
            let (blk, blk_base) = if first {
                first = false;
                (&ops, base)
            } else if !b_ops.is_empty() && cpu_ref.pc == b_base {
                (&b_ops, b_base)
            } else {
                break;
            };
            if (left as usize) < blk.len() {
                break;
            }
            cpu_ref.exit = false;
            cpu_ref.faulted = false;
            let mut ea = blk_base;
            let mut n = 0u64;
            for op in blk.iter() {
                cpu_ref.cur_pc = ea;
                (op.f)(&mut cpu_ref, &mut hw_ref, op);
                n += 1;
                if cpu_ref.exit {
                    break;
                }
                ea = ea.wrapping_add(4);
            }
            if !cpu_ref.exit {
                cpu_ref.pc = ea;
            }
            n_ref += n;
            left -= n;
            // The fast interpreter goes on to the next block (a taken branch also ends a
            // block) unless something the machine must see happened.
            if hw_ref.irq_dirty || !hw_ref.invalidated.is_empty() {
                break;
            }
        }

        // The JIT: A at the start of the code area, B further on, A's link to B patched in.
        let mut code_a = compiled.code.clone();
        if let Some(bc) = &b_compiled {
            let b_inner = B_AT + bc.inner;
            for &(site, target) in &compiled.links {
                if target == b_base {
                    code_a[site] = 0x1400_0000 | ((b_inner as u32).wrapping_sub(site as u32) & 0x03FF_FFFF);
                    chained += 1;
                }
            }
            let mut code_b = bc.code.clone();
            for &(site, target) in &bc.links {
                if target == b_base {
                    code_b[site] = 0x1400_0000 | ((bc.inner as u32).wrapping_sub(site as u32) & 0x03FF_FFFF);
                }
            }
            backend.write(B_AT, &code_b);
            table[(b_base >> 2) as usize & (TABLE_SIZE - 1)] = [b_base as u64, backend.address(b_inner)];
        }
        backend.write(0, &code_a);
        cpu_jit.exit = false;
        cpu_jit.faulted = false;
        // SAFETY: freshly compiled code; the CPU, hardware and context are live locals.
        let n_jit = budget - unsafe { backend.call(0, &mut cpu_jit, &mut hw_jit, &ctx, budget) };
        table[(b_base >> 2) as usize & (TABLE_SIZE - 1)] = [TABLE_EMPTY, 0];
        if indirect && cpu_ref.pc != base && n_ref > ops.len() as u64 {
            via_table += 1;
        }
        if with_b {
            words.extend_from_slice(&b_words);
        }

        let same = cpu_ref.gpr == cpu_jit.gpr && cpu_ref.ps0 == cpu_jit.ps0 && cpu_ref.ps1 == cpu_jit.ps1 && cpu_ref.fpscr == cpu_jit.fpscr && cpu_ref.cr == cpu_jit.cr && cpu_ref.xer == cpu_jit.xer && cpu_ref.lr == cpu_jit.lr && cpu_ref.ctr == cpu_jit.ctr && cpu_ref.pc == cpu_jit.pc && cpu_ref.msr == cpu_jit.msr && cpu_ref.srr0 == cpu_jit.srr0 && cpu_ref.dar == cpu_jit.dar;
        let whole = case % 500 == 499 || case == blocks - 1;
        let mem_same = if whole { hw_ref.mem1 == hw_jit.mem1 } else { hw_ref.mem1[WINDOW..WINDOW + WINDOW_LEN] == hw_jit.mem1[WINDOW..WINDOW + WINDOW_LEN] };
        if !same || n_ref != n_jit || !mem_same {
            let dis: Vec<String> = words.iter().map(|w| format!("{w:08X}")).collect();
            let mut diff = String::new();
            for r in 0..32 {
                if cpu_ref.gpr[r] != cpu_jit.gpr[r] {
                    diff.push_str(&format!(" r{r} {:08X}/{:08X}", cpu_ref.gpr[r], cpu_jit.gpr[r]));
                }
                if cpu_ref.ps0[r] != cpu_jit.ps0[r] || cpu_ref.ps1[r] != cpu_jit.ps1[r] {
                    diff.push_str(&format!(" f{r} {:016X}:{:016X}/{:016X}:{:016X} (was {:016X}:{:016X})", cpu_ref.ps0[r], cpu_ref.ps1[r], cpu_jit.ps0[r], cpu_jit.ps1[r], start.ps0[r], start.ps1[r]));
                }
            }
            if cpu_ref.fpscr != cpu_jit.fpscr {
                diff.push_str(&format!(" fpscr {:08X}/{:08X} (was {:08X})", cpu_ref.fpscr, cpu_jit.fpscr, start.fpscr));
            }
            let regs: Vec<String> = start.gpr.iter().map(|g| format!("{g:08X}")).collect();
            eprintln!("start registers {regs:?} cr {:08X} xer {:08X}", start.cr, start.xer);
            eprintln!("ref dar {:08X} dsisr {:08X} srr0 {:08X} msr {:08X}; jit dar {:08X} msr {:08X}", cpu_ref.dar, cpu_ref.dsisr, cpu_ref.srr0, cpu_ref.msr, cpu_jit.dar, cpu_jit.msr);
            panic!(
                "case {case}: block {dis:?}\n count {n_ref}/{n_jit} pc {:08X}/{:08X} cr {:08X}/{:08X} xer {:08X}/{:08X} lr {:08X}/{:08X} ctr {:08X}/{:08X} memory same {}\n{diff}",
                cpu_ref.pc,
                cpu_jit.pc,
                cpu_ref.cr,
                cpu_jit.cr,
                cpu_ref.xer,
                cpu_jit.xer,
                cpu_ref.lr,
                cpu_jit.lr,
                cpu_ref.ctr,
                cpu_jit.ctr,
                mem_same
            );
        }
    }
    assert!(native_hits > 0 && chained > 0 && via_table > 0, "native {native_hits} chained {chained} via the table {via_table}");
}

/// One instruction at a time on ordinary values: the same results as the handler, and the
/// native code really does the work (the handler's helper leaves its mark in `jit_left`).
#[test]
fn ordinary_values_stay_native() {
    let mut backend: Box<dyn Backend> = super::backend(1 << 16).expect("code memory");
    let mut rng = Rng(0x5EED_0F_6EC0);
    let mut hw_ref = Hw::new(false);
    let mut hw_jit = Hw::new(false);
    for k in 0..WINDOW_LEN / 4 {
        // Memory full of ordinary singles.
        let w = ((rng.next() as i32 as f32) / 65536.0).to_bits();
        hw_ref.mem1[WINDOW + 4 * k..WINDOW + 4 * k + 4].copy_from_slice(&w.to_be_bytes());
    }
    hw_jit.mem1.copy_from_slice(&hw_ref.mem1);
    let mut table = vec![[TABLE_EMPTY, 0u64]; TABLE_SIZE];
    let ctx = JitCtx {
        mem1: hw_jit.mem1.as_mut_ptr() as u64,
        code_pages: hw_jit.code_lines.as_ptr() as u64,
        fallback: backend.fallback(),
        mem_limit: (crate::hw::MEM1_SIZE - 7) as u64,
        table: table.as_mut_ptr() as u64,
        steps: crate::cpu::estimate::STEPS.as_ptr() as u64,
    };
    // Registers: r3 = an address in the window, r4 = a small offset, r5 to r8 numbers; f1 to
    // f3 ordinary numbers; the result goes to r9 or f4.
    let x = |op: u32, d: u32, a: u32, b: u32, xo: u32| (op << 26) | (d << 21) | (a << 16) | (b << 11) | (xo << 1);
    let fp = |op: u32, xo5: u32| x(op, 4, 1, 2, xo5) | (3 << 6);
    let mut list: Vec<(String, u32)> = Vec::new();
    for xo in [18u32, 20, 21, 23, 24, 25, 26, 28, 29, 30, 31] {
        if xo != 23 && xo != 26 {
            list.push((format!("op 59 {xo}"), fp(59, xo)));
        }
        if xo != 24 {
            list.push((format!("op 63 {xo}"), fp(63, xo)));
        }
        list.push((format!("op 4 {xo}"), fp(4, xo)));
    }
    for xo in [10u32, 11, 12, 13, 14, 15] {
        list.push((format!("op 4 {xo}"), fp(4, xo)));
    }
    for xo in [0u32, 32, 12, 14, 15, 40, 72, 136, 264, 583] {
        list.push((format!("op 63 {xo}"), x(63, 4, 1, 2, xo)));
    }
    for xo in [0u32, 32, 64, 96, 40, 72, 136, 264, 528, 560, 592, 624] {
        list.push((format!("op 4 {xo}"), x(4, 4, 1, 2, xo)));
    }
    for xo in [535u32, 599, 663, 727, 983] {
        list.push((format!("op 31 {xo}"), x(31, 4, 3, 4, xo)));
    }
    for q in 0..5u32 {
        for w in 0..2u32 {
            for op in [56u32, 57, 60, 61] {
                list.push((format!("op {op} type {q} one {w}"), (op << 26) | (4 << 21) | (3 << 16) | (w << 15) | (q << 12) | 8));
            }
            for xo in [6u32, 7, 38, 39] {
                list.push((format!("op 4 {xo} type {q} one {w}"), x(4, 4, 3, 4, xo) | (w << 10) | (q << 7)));
            }
        }
    }
    for xo in [8u32, 10, 11, 40, 75, 104, 136, 138, 200, 202, 232, 234, 235, 266, 459, 491] {
        list.push((format!("op 31 {xo}"), x(31, 9, 5, 6, xo) | 1));
    }
    for xo in [23u32, 87, 279, 343, 151, 215, 407, 55, 119, 311, 375, 183, 247, 439, 1014] {
        list.push((format!("op 31 {xo}"), x(31, 9, 3, 4, xo)));
    }
    for xo in [24u32, 536, 792, 824, 26, 28, 19, 83, 86] {
        list.push((format!("op 31 {xo}"), x(31, 5, 9, 6, xo)));
    }
    for op in [7u32, 8, 12, 13, 23, 46, 47] {
        list.push((format!("op {op}"), (op << 26) | (if op >= 46 { 26 } else { 5 } << 21) | (3 << 16) | 0x20));
    }
    let mut poor: Vec<String> = Vec::new();
    for (name, word) in &list {
        let op = decode(*word);
        let mut slow = 0;
        let runs = 200;
        for _ in 0..runs {
            let mut cpu = Cpu::default();
            setup(&mut cpu, &mut rng);
            cpu.msr |= MSR_FP;
            cpu.hid2 |= HID2_PSE;
            cpu.fpscr &= !3;
            cpu.gpr[3] = 0x8010_0100 + (rng.next() & 0x7F00);
            cpu.gpr[4] = 8 * (rng.next() % 16);
            for r in 1..4 {
                cpu.ps0[r] = ((1 + rng.next() % 1_000_000) as f64 / 512.0).to_bits();
                cpu.ps1[r] = ((1 + rng.next() % 1_000_000) as f64 / 512.0).to_bits();
            }
            // One quantisation register of each type.
            for (g, ty) in [0u32, 4, 5, 6, 7].into_iter().enumerate() {
                let (s, t) = (rng.next() % 16, rng.next() % 16);
                cpu.gqr[g] = ty | (s << 8) | (ty << 16) | (t << 24);
            }
            let gqr = cpu.gqr;
            let c = compile(&[Inst { ea: 0x8000_3100, op: &op }], true, &gqr);
            assert!(c.native == 1, "{name} ({word:08X}) is not compiled");
            backend.write(0, &c.code);
            let mut cpu_ref = cpu.clone();
            cpu_ref.cur_pc = 0x8000_3100;
            (op.f)(&mut cpu_ref, &mut hw_ref, &op);
            cpu.jit_left = 12345;
            // SAFETY: freshly compiled code; the CPU, hardware and context are live locals.
            unsafe { backend.call(0, &mut cpu, &mut hw_jit, &ctx, 100) };
            slow += (cpu.jit_left != 12345) as u32;
            assert!(cpu.gpr == cpu_ref.gpr && cpu.ps0 == cpu_ref.ps0 && cpu.ps1 == cpu_ref.ps1 && cpu.fpscr == cpu_ref.fpscr && cpu.cr == cpu_ref.cr && cpu.xer == cpu_ref.xer, "{name} ({word:08X}) differs");
        }
        if slow > runs / 5 {
            poor.push(format!("{name}: {slow} of {runs}"));
        }
    }
    assert!(hw_ref.mem1 == hw_jit.mem1);
    assert!(poor.is_empty(), "handled by the slow path: {poor:?}");
}
