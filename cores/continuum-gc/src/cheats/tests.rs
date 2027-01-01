use super::*;
use crate::disc::Console;
use crate::machine::Machine;

/// A console with translation on, as the boot leaves it, doing nothing (`b .` at 0x80004000).
fn console() -> Machine {
    let mut m = Machine::new(Console::GameCube);
    m.cpu.ibat[0] = [0x8000_1FFF, 0x0000_0002];
    m.cpu.dbat[0] = [0x8000_1FFF, 0x0000_0002];
    m.cpu.dbat[1] = [0xC000_1FFF, 0x0000_002A];
    m.cpu.msr = crate::cpu::MSR_IR | crate::cpu::MSR_DR | crate::cpu::MSR_FP;
    m.cpu.gpr[1] = 0x8170_0000;
    m.cpu.pc = 0x8000_4000;
    m.hw.write32(0x4000, 0x4800_0000);
    m
}

fn on(m: &mut Machine, codes: &[&str]) {
    m.cheats.set(codes.iter().copied());
    run(m);
}

fn run(m: &mut Machine) {
    m.cheats.run(&mut m.cpu, &mut m.hw);
}

/// The words at 0x80100000 after the code ran once over `before`.
fn after(code: &str, before: &[u32]) -> Vec<u32> {
    let mut m = console();
    for (k, w) in before.iter().enumerate() {
        m.hw.write32(0x10_0000 + 4 * k as u32, *w);
    }
    on(&mut m, &[code]);
    assert!(m.cheats.log.is_empty(), "{:?}", m.cheats.log);
    (0..before.len()).map(|k| m.hw.read32(0x10_0000 + 4 * k as u32)).collect()
}

// ---------------------------------------------------------------------- reading

#[test]
fn plain_codes_are_read_and_anything_half_understood_is_not() {
    let p = |addr, size, value, compare| Some(Code::Plain(vec![Plain { addr, size, value, compare }]));
    assert_eq!(parse("80123456:63"), p(0x8012_3456, 1, 0x63, None));
    assert_eq!(parse(" 80123456 = 63 ").or(parse("80123456=63")), p(0x8012_3456, 1, 0x63, None));
    assert_eq!(parse("123456:0063"), p(0x8012_3456, 2, 0x63, None));
    assert_eq!(parse("0x80123456:0x00000063"), p(0x8012_3456, 4, 0x63, None));
    assert_eq!(parse("80123456?05:63"), p(0x8012_3456, 1, 0x63, Some(5)));
    assert!(matches!(parse("80123456:63+80123457:01"), Some(Code::Plain(v)) if v.len() == 2));
    for bad in ["", "80123456", "80123456:", "81800000:01", "817FFFFF:0001", "90000000:01", "hello", "80123456:63 hello", "04123456 00000063 04123456",
        "04123456 0000006G", "ABCD-EFGH-JKLM", "ABCD-EFGH-JKLMN"] {
        assert_eq!(parse(bad), None, "{bad:?}");
    }
}

#[test]
fn lines_may_be_joined_in_any_way() {
    let two = Some(Code::Gecko(vec![(0x0412_3456 & !3, 0x63), (0x0212_3460, 0x64)]));
    for text in ["04123454 00000063\n02123460 00000064", "04123454 00000063 02123460 00000064", "04123454+00000063+02123460+00000064", "0412345400000063+0212346000000064"] {
        assert_eq!(parse(text), two, "{text:?}");
    }
}

#[test]
fn action_replay_lines_are_told_from_gecko_ones() {
    let ar = |t: &str| matches!(parse(t), Some(Code::ActionReplay(_)));
    // A button condition, a pointer, adding, filling, a command, a master code.
    for t in ["0A123456 00000100 04123454 00000001", "3A123456 00000100 04123454 00000001", "42123456 00120063", "80123456 00000001", "00123456 00000F63",
        "00000000 80123456 00000001 01100001", "C4123454 0000FF00", "AR: 04123454 00000063"] {
        assert!(ar(t), "{t}");
    }
    for t in ["04123454 00000063", "28123456 00000100 04123454 00000001 E0000000 80008000", "48000000 80123454 DE000000 80008180 14000010 00000001 E0000000 80008000",
        "C2123454 00000001 60000000 00000000", "Gecko: 80123456 00000001"] {
        assert!(!ar(t), "{t}");
    }
}

/// Printed codes, as their makers published them. The checksum in the first line covers all the
/// others, so it only comes out right when every bit does; then that line is gone.
#[test]
fn printed_action_replay_codes_are_deciphered() {
    for (code, lines) in [
        ("ZFVY-V6QH-WDK53 1Y7V-Q40K-0JAVX 9HD2-H7BE-YK0JV", 2),
        ("KUNW-0DJU-5DXHD FYMV-W1XM-GQQ2R", 1),
        ("V1KG-NGP8-D224P XCV7-0RNZ-8ZPV6 0T0F-RWWB-R8K2D", 2),
        ("gz5t-hadh-ngpbm+baf8-qt5k-5n9wc", 1),
    ] {
        let Some(Code::ActionReplay(got)) = parse(code) else { panic!("{code}") };
        assert_eq!(got.len(), lines, "{code}: {got:08X?}");
    }
    // A wrong letter.
    assert_eq!(parse("KUNW-0DJU-5DXHD FYMV-W1XM-GQQ2T"), None);
}

// ---------------------------------------------------------------------- plain and Action Replay

#[test]
fn plain_codes_write_their_bytes() {
    assert_eq!(after("80100001:63", &[0]), [0x0063_0000]);
    assert_eq!(after("80100002:1234+80100004:12345678", &[0, 0]), [0x1234, 0x1234_5678]);
    assert_eq!(after("80100000?01:63", &[0x0100_0000]), [0x6300_0000]);
    assert_eq!(after("80100000?02:63", &[0x0100_0000]), [0x0100_0000]);
}

#[test]
fn action_replay_writes() {
    assert_eq!(after("AR: 00100001 00000263", &[0, 9]), [0x0063_6363, 9]);
    assert_eq!(after("AR: 02100000 00021234", &[0, 9]), [0x1234_1234, 0x1234_0009]);
    assert_eq!(after("AR: 04100000 12345678", &[0]), [0x1234_5678]);
    // Through a pointer: bytes and halfwords have an offset.
    assert_eq!(after("AR: 40100000 00000563", &[0x8010_0000, 0]), [0x8010_0000, 0x0063_0000]);
    assert_eq!(after("AR: 42100000 00031234", &[0x8010_0000, 0]), [0x8010_0000, 0x1234]);
    assert_eq!(after("AR: 44100000 12345678", &[0x8010_0004, 0]), [0x8010_0004, 0x1234_5678]);
    // Adding, whole numbers and floats.
    assert_eq!(after("AR: 82100002 0000FFFF", &[5]), [4]);
    assert_eq!(after("AR: 86100000 00000002", &[1.5f32.to_bits()]), [3.5f32.to_bits()]);
    // Fill and slide: three halfwords from 10, one halfword apart each, going up by 1.
    assert_eq!(after("AR: 00000000 82100000 00000010 01030001", &[0, 0]), [0x0010_0011, 0x0012_0000]);
    // Copying.
    assert_eq!(after("AR: 00000000 86100004 00100000 00000003", &[0x1122_3344, 0]), [0x1122_3344, 0x1122_3300]);
}

#[test]
fn action_replay_conditions() {
    let write = |k: u32| format!("041000{:02X} 00000063", 4 * k);
    let three = |c: &str, here: u32| after(&format!("AR: {c} {} {} 00000000 40000000 {}", write(1), write(2), write(3)), &[here, 0, 0, 0])[1..].to_vec();
    // One line, two lines, to the end line, everything.
    assert_eq!(three("0C100000 00000005", 5), [0x63, 0x63, 0x63]);
    assert_eq!(three("0C100000 00000005", 6), [0, 0x63, 0x63]);
    assert_eq!(three("4C100000 00000005", 6), [0, 0, 0x63]);
    assert_eq!(three("8C100000 00000005", 6), [0, 0, 0x63]);
    assert_eq!(three("CC100000 00000005", 6), [0, 0, 0]);
    // Each condition: not, below and above with and without a sign, any bit.
    for (c, here, yes) in [("14100000", 5, false), ("1C100000", u32::MAX, true), ("24100000", u32::MAX, false), ("2C100000", u32::MAX, false), ("34100000", u32::MAX, true),
        ("3C100000", 4, true), ("3C100000", 2, false)] {
        assert_eq!(three(&format!("{c} 00000005"), here)[0] != 0, yes, "{c} {here:X}");
    }
}

// ---------------------------------------------------------------------- Gecko

#[test]
fn gecko_writes() {
    assert_eq!(after("00100001 00020063", &[0, 9]), [0x0063_6363, 9]);
    assert_eq!(after("02100000 00011234", &[0, 9]), [0x1234_1234, 9]);
    assert_eq!(after("06100001 00000005 11223344 55000000 04100008 00000001", &[0, 0, 0]), [0x0011_2233, 0x4455_0000, 1]);
    assert_eq!(after("08100000 00000010 10020004 00000001", &[0, 0, 0, 0]), [0x0010_0000, 0x0011_0000, 0x0012_0000, 0]);
}

#[test]
fn gecko_conditions_nest_and_turn_round() {
    let code = "20100000 00000005 22100004 00000007 04100008 00000001 E2100001 00000000 0410000C 00000001 E0000000 80008000 04100010 00000001";
    assert_eq!(after(code, &[5, 6, 0, 0, 0])[2..], [1, 0, 1]);
    assert_eq!(after(code, &[5, 7, 0, 0, 0])[2..], [0, 0, 1]);
    assert_eq!(after(code, &[4, 7, 0, 0, 0])[2..], [0, 1, 1]);
}

#[test]
fn gecko_pointers_registers_and_loops() {
    // The pointer from memory, when it is one, and a write through it.
    let pointer = "48000000 80100000 DE000000 80008180 14000004 00000063 E0000000 80008000";
    assert_eq!(after(pointer, &[0x8010_0000, 0]), [0x8010_0000, 0x63]);
    assert_eq!(after(pointer, &[0, 0]), [0, 0]);
    // A register counts to five in a loop.
    assert_eq!(after("80000001 00000000 60000005 00000000 86000001 00000002 62000000 00000000 84200001 80100000", &[0]), [12]);
}

/// A hook runs in the game, goes when it is switched off, and survives a save state.
#[test]
fn gecko_hooks_run_in_the_game_and_come_out_again() {
    let code = "C2004008 00000002 38630005 60000000 60000000 00000000";
    for fast in [true, false] {
        let mut m = console();
        if !fast {
            m.fast = None;
        }
        // li r3, 1; nop; addi r3, r3, 1 (hooked); stw r3, 0(r4); b . - 12
        for (k, w) in [0x3860_0001u32, 0x6000_0000, 0x3863_0001, 0x9064_0000, 0x4BFF_FFF0].into_iter().enumerate() {
            m.hw.write32(0x4000 + 4 * k as u32, w);
        }
        m.cpu.gpr[4] = 0x8010_0000;
        m.run_one_field();
        assert_eq!(m.hw.read32(0x10_0000), 2);
        m.cheats.set([code]);
        m.run_one_field();
        assert_eq!(m.hw.read32(0x10_0000), 6, "the hook's addi in place of the game's");
        let with_hook = m.save_state();
        // The game may just be inside the code: it comes out at a picture soon after.
        m.cheats.set([]);
        for _ in 0..50 {
            m.run_one_field();
        }
        assert_eq!((m.hw.read32(0x10_0000), m.hw.read32(0x4008)), (2, 0x3863_0001));
        // A state from with it, loaded where no code is on.
        m.load_state(&with_hook).unwrap();
        assert_ne!(m.hw.read32(0x4008), 0x3863_0001);
        for _ in 0..50 {
            m.run_one_field();
        }
        assert_eq!((m.hw.read32(0x10_0000), m.hw.read32(0x4008)), (2, 0x3863_0001));
    }
}

#[test]
fn gecko_programs_run_and_leave_the_game_alone() {
    // lis r4, 0x8010; li r3, 99; stw r3, 0(r4); blr
    let program = "C0000000 00000003 3C808010 38600063 90640000 4E800020 60000000 00000000";
    let mut m = console();
    m.cpu.gpr[3] = 7;
    m.cpu.lr = 0x8000_5000;
    on(&mut m, &[program]);
    assert_eq!(m.hw.read32(0x10_0000), 99);
    assert_eq!((m.cpu.gpr[3], m.cpu.lr, m.cpu.pc), (7, 0x8000_5000, 0x8000_4000));
    // One that never ends, and one that crashes: off, and the game goes on.
    for bad in ["C0000000 00000001 48000000 00000000", "C0000000 00000001 00000000 00000000"] {
        on(&mut m, &[bad, "04100004 00000001"]);
        assert_eq!(m.cheats.log.len(), 1, "{:?}", m.cheats.log);
        m.cheats.log.clear();
        m.hw.write32(0x10_0004, 0);
        run(&mut m);
        assert_eq!((m.hw.read32(0x10_0004), m.cpu.pc, m.cheats.log.len()), (1, 0x8000_4000, 0));
    }
}

#[test]
fn a_loop_that_never_ends_and_a_code_too_long_do_no_harm() {
    let mut m = console();
    on(&mut m, &["66200000 00000000 6620FFFF 00000000"]);
    assert_eq!(m.cheats.log.len(), 1);
    let long = "04100000 00000001 ".repeat(800);
    m.cheats.log.clear();
    on(&mut m, &[&long, "04100004 00000002"]);
    assert_eq!((m.hw.read32(0x10_0000), m.hw.read32(0x10_0004), m.cheats.log.len()), (0, 2, 1));
}

// ---------------------------------------------------------------------- switching off

#[test]
fn a_changed_instruction_comes_back_and_changed_data_stays() {
    let mut m = console();
    m.hw.write32(0x4000, 0x6000_0000);
    m.hw.write32(0x4004, 0x4BFF_FFFC);
    m.hw.write32(0x10_0000, 3);
    m.cheats.set(["04004000 60000001 04100000 00000063"]);
    m.run_one_field();
    assert_eq!((m.hw.read32(0x4000), m.hw.read32(0x10_0000)), (0x6000_0001, 0x63));
    m.cheats.set([]);
    m.run_one_field();
    assert_eq!((m.hw.read32(0x4000), m.hw.read32(0x10_0000)), (0x6000_0000, 0x63));
}

#[test]
fn states_from_before_and_without_codes_still_load() {
    let mut m = console();
    let plain = m.save_state();
    on(&mut m, &["04100000 00000063"]);
    let with = m.save_state();
    assert!(with.len() > plain.len());
    m.load_state(&plain).unwrap();
    assert_eq!(m.hw.read32(0x10_0000), 0);
    run(&mut m);
    assert_eq!(m.hw.read32(0x10_0000), 0x63, "the code is still on");
    // The frontend hands over more than the state, all zeros after it.
    m.load_state(&[plain, vec![0; 4096]].concat()).unwrap();
}

#[test]
fn a_list_the_game_wrote_over_is_written_again() {
    let mut m = console();
    on(&mut m, &["04100000 00000063"]);
    m.hw.dma_write(0x1800, &[0; 0x1800]);
    m.hw.write32(0x10_0000, 0);
    run(&mut m);
    assert_eq!(m.hw.read32(0x10_0000), 0x63);
}

// ---------------------------------------------------------------------- against the real handler

/// Random codes through this handler and through the console's own, running on our processor:
/// the same memory, registers and repeat blocks after. CGC_CODEHANDLER is the path of its
/// `codehandler.bin` (made for 0x80001800, entry at 0xA8, 24 MB console).
#[test]
#[ignore = "needs the console's own code handler (CGC_CODEHANDLER)"]
fn gecko_codes_do_what_the_consoles_handler_does() {
    let bin = std::fs::read(std::env::var("CGC_CODEHANDLER").expect("CGC_CODEHANDLER")).unwrap();
    let list = 0x1800 + bin.len() as u32 - 8;
    let mut seed = 0x1234_5678_9ABC_DEF1u64;
    let mut next = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 16) as u32
    };
    let (mut ours, mut theirs) = (console(), console());
    let mut did = [0; 64];
    let mut crashed = 0;
    'case: for case in 0..20_000 {
        // Sixty-four words of small numbers, pointers and floats.
        for k in 0..64 {
            let w = match next() % 4 {
                0 => 0x8010_0000 + 4 * (next() % 24),
                1 => ((next() % 64) as f32 / 4.0).to_bits(),
                2 => next(),
                _ => next() % 4,
            };
            for m in [&mut ours, &mut theirs] {
                m.hw.write32(0x10_0000 + 4 * k, w);
            }
        }
        let regs: Vec<u32> = (0..16).map(|_| if next() % 2 == 0 { 0x8010_0000 + 4 * (next() % 24) } else { next() % 8 }).collect();
        let mut lines: Vec<Line> = vec![(0x4A00_0000, 0x8010_0000)];
        let total = 1 + next() % 12;
        for left in (0..total).rev() {
            let ptr = if next() % 2 == 0 { 0x1000_0000 } else { 0 };
            let place = if ptr != 0 { next() % 0x60 } else { 0x10_0000 + next() % 0x60 };
            let n = next() % 16;
            let yz = next() & 0x0011_1000;
            let small = next() % 8;
            // An address, or an offset when something else is added to it.
            let at = |r: u32| if r & 1 != 0 { r % 0x60 & !3 } else { 0x8010_0000 + (r % 0x60 & !3) };
            let end = next() % 3 / 2;
            let (a, b) = (next(), next());
            let kind = next() % 30;
            did[kind as usize] += 1;
            let line = match kind {
                0 => (ptr | place, (a % 5) << 16 | (b & 0xFF)),
                1 => (0x0200_0000 | ptr | place & !1, (a % 5) << 16 | (b & 0xFFFF)),
                2 => (0x0400_0000 | ptr | place & !3, b),
                3 => {
                    lines.push((0x0600_0000 | ptr | place, 1 + a % 8));
                    // (A harmless line itself, for a jump that lands on it.)
                    (0x0010_0000 | b % 0x60, a & 0xFF)
                }
                4 => {
                    lines.push((0x0800_0000 | ptr | place & !3, b % 99));
                    ((a % 3) << 28 | (b % 5) << 16 | 4, next() % 9)
                }
                5..=8 => (0x2000_0000 | ptr | (kind - 5) << 25 | place & !3 | end, if a % 2 == 0 { small } else { b }),
                9..=12 => (0x2800_0000 | ptr | (kind - 9) << 25 | place & !1 | end, if a % 2 == 0 { small } else { b & 0xFF0F_000F }),
                // The pointer and the base address, always somewhere known.
                13 => (0x4800_0000 | ptr | (a & 1) << 16, at(a)),
                14 => (0x4A00_0000, 0x8010_0000 + (b % 8) * 4),
                15 => (0x4C00_0000, 0x0010_0000 + (b % 24) * 4),
                16 => (0x6000_0000 | a % 4, b % 11),
                17 => (0x6200_0000, b % 11),
                18 => (0x6600_0000 | (a % 3) << 20 | b % (left + 1).min(3), 0),
                19 => (0x8000_0000 | ptr | yz & 0x0011_0000 | n, small),
                20 => (0x8200_0000 | (a % 3) << 20 | n, 0x8010_0000 + (b % 0x60 & !3)),
                21 => (0x8400_0000 | (a % 3) << 20 | (b % 4) << 4 | n, 0x8010_0000 + (next() % 0x50 & !3)),
                22 => (0x8600_0000 | (a % 11) << 20 | n, if b % 2 == 0 { small } else { b }),
                23 => (0x8800_0000 | (a % 11) << 20 | n, b % 16),
                24 => (0x8A00_0000 | ptr | (a % 9) << 8 | 0xF0 | n, 0),
                25 => (0xA000_0000 | ptr | (a % 4) << 25 | place & !1 | end, n << 28 | (b % 16) << 24 | if a % 3 == 0 { 0xFF00 } else { 0 }),
                26 => (0xA800_0000 | (a % 4) << 25 | (b % 2) << 3 | end, next() % 4),
                27 => (0xCC00_0000, b % 4),
                28 => (0xCE00_0000 | ptr | end, 0x8000_8180 - (a % 2) * 0x40),
                _ => (0xE200_0000 | (a % 2) << 20 | b % 3, 0),
            };
            lines.push(line);
        }
        lines.push((0xF000_0000, 0));
        let bytes: Vec<u8> = lines.iter().flat_map(|(a, v)| [a.to_be_bytes(), v.to_be_bytes()]).flatten().collect();

        ours.cheats.fresh = true;
        ours.cheats.changes.0.clear();
        ours.cheats.codes = vec![Code::Gecko(lines.clone())];
        // The list first, so that the registers can be set.
        ours.cheats.gecko = gecko::List::write(&mut ours.hw, [lines.as_slice()].into_iter(), &mut ours.cheats.log);
        ours.cheats.fresh = false;
        theirs.hw.dma_write(0x1800, &bin);
        theirs.hw.dma_write(list, &[0x00, 0xD0, 0xC0, 0xDE, 0x00, 0xD0, 0xC0, 0xDE]);
        theirs.hw.dma_write(list + 8, &bytes);
        theirs.hw.write32(0x1808 - 8, 0);
        for m in [&mut ours, &mut theirs] {
            m.hw.dma_write(0x1808, &[0; 0xA0]);
            for (k, r) in regs.iter().enumerate() {
                m.hw.write32(0x1808 + 4 * k as u32, *r);
            }
        }
        // Three pictures, for the codes that count.
        for picture in 0..3 {
            run(&mut ours);
            assert!(ours.cheats.log.is_empty(), "{:?}", ours.cheats.log);
            theirs.cpu.lr = 0x8000_4000;
            theirs.cpu.pc = 0x8000_18A8;
            let taken: u64 = theirs.cpu.exceptions.iter().sum();
            let msr = theirs.cpu.msr;
            let mut steps = 0;
            while theirs.cpu.pc != 0x8000_4000 {
                theirs.cpu.step(&mut theirs.hw);
                steps += 1;
                assert!(steps < 1_000_000, "case {case}: {lines:08X?}");
                if theirs.cpu.exceptions.iter().sum::<u64>() != taken {
                    // A wild pointer, which stops a real console. Here it does nothing.
                    crashed += 1;
                    theirs.cpu.msr = msr;
                    theirs.cpu.gpr[1] = 0x8170_0000;
                    continue 'case;
                }
            }
            let look = |m: &mut Machine, list: u32| -> Vec<Vec<u32>> {
                let words = |m: &mut Machine, from: u32, n: u32| (0..n).map(|k| m.hw.read32(from + 4 * k)).collect();
                vec![words(m, 0x10_0000, 64), words(m, 0x1808, 16), words(m, list + 8, 2 * lines.len() as u32)]
            };
            // Repeat blocks hold addresses in the list, which is elsewhere: what they do shows.
            let (a, b) = (look(&mut ours, 0x18C8), look(&mut theirs, list));
            assert!(a == b, "case {case} picture {picture}: {lines:08X?}\nregisters {regs:08X?}\nours   {a:08X?}\ntheirs {b:08X?}");
        }
    }
    eprintln!("kinds tried: {did:?}; {crashed} codes crash a console");
    assert!(crashed < 10_000);
}

/// Plain numbers that fit both kinds of device: what real Gecko codes never do decides.
#[test]
fn action_replay_codes_that_also_fit_gecko_are_told_apart() {
    for ar in [
        // "If equal" and a write, which Gecko would take for one write repeated across all of memory.
        "08224AF4 00000042 0022A075 000002FF",
        "0847E864 00000040 0047E864 00000000 0047E858 0000001A",
        // "If less than" for one line, which Gecko would take for a condition that never ends.
        "28416F2C 00000005 00416F2C 00000005",
    ] {
        assert!(matches!(parse(ar), Some(Code::ActionReplay(_))), "{ar}");
    }
    for gecko in [
        "08224AF4 00000042 00100100 00000001",
        "28416F2C 00000005 00416F2C 00000005 E0000000 80008000",
        "20265B80 00000300 04265B80 00000100",
    ] {
        assert!(matches!(parse(gecko), Some(Code::Gecko(_))), "{gecko}");
    }
}
