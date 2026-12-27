//! The MB88 (Namco's 50xx, 51xx, 53xx and 54xx) against MAME's, instruction by instruction. The
//! programs in tests/mb88 are our own, made by tests/mb88/mame_trace.py: random instructions in
//! long runs with jumps, calls, page jumps and the timer's and the external interrupt. Each was run
//! on the two MB8843s of MAME 0.289's Dig Dug board with MAME's debugger tracing every instruction:
//! the address, A, X, Y, the stack's depth, the port enables, the timer, the serial register, the
//! flags and the cycles run so far. The .mame files hold where the IRQ pin changed and a hash of
//! each 1024 trace lines, which ours must match.
//!
//! Between them the programs run every instruction (the test checks). The serial port's own
//! clock isn't covered: none of the Namco chips cArcade runs switches it on.
//!
//! `MB88_TRACE=<dir>` writes our traces there, to compare with the `trace` files the script leaves.

use std::path::PathBuf;

use continuum_arcade::mb88::{Mb88, Pins};

/// Dig Dug's wiring of the chip.
enum Wired {
    /// The 51xx: K is the 06xx's read line and the O port's own low bits, R0-R3 the panel at rest.
    Chip51 { o: u8, r: [u8; 4] },
    /// The 53xx: K is its mode pins, R0-R3 the two banks of DIP switches.
    Chip53 { k: u8, r: [u8; 4] },
}

impl Pins for Wired {
    fn read_k(&mut self) -> u8 {
        match self {
            Wired::Chip51 { o, .. } => 8 | *o & 7,
            Wired::Chip53 { k, .. } => *k,
        }
    }
    fn write_o(&mut self, value: u8, _mask: u8) {
        if let Wired::Chip51 { o, .. } = self {
            *o = value;
        }
    }
    fn write_p(&mut self, _value: u8) {}
    fn read_r(&mut self, port: usize) -> u8 {
        match self {
            Wired::Chip51 { r, .. } | Wired::Chip53 { r, .. } => r[port],
        }
    }
    fn write_r(&mut self, _port: usize, _value: u8) {}
}

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/mb88")
}

fn line(m: &Mb88, cycles: u64) -> String {
    let flags = u8::from(m.st)
        | u8::from(m.zf) << 1
        | u8::from(m.cf) << 2
        | u8::from(m.vf) << 3
        | u8::from(m.sf) << 4
        | u8::from(m.irq_line) << 5;
    format!(
        "{:03X} A={:X} X={:X} Y={:X} SI={:X} PIO={:02X} T={:X}{:X} SB={:X} F={flags:02X} C={cycles}",
        m.address() & 0x3FF,
        m.a,
        m.x,
        m.y,
        m.si,
        m.pio,
        m.th,
        m.tl,
        m.sb
    )
}

fn hash(lines: &[String]) -> u64 {
    let mut h: u64 = 0xCBF2_9CE4_8422_2325;
    for l in lines {
        for &b in l.as_bytes().iter().chain(b"\n") {
            h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01B3);
        }
    }
    h
}

/// Runs a program as MAME ran it; returns the opcodes it met.
fn compare(name: &str, chip: &str, mut pins: Wired) -> Vec<u8> {
    let rom = std::fs::read(dir().join(format!("{name}.bin"))).unwrap();
    let reference = std::fs::read_to_string(dir().join(format!("{name}.{chip}.mame"))).unwrap();
    let mut body = reference.lines().filter(|l| !l.starts_with('#'));
    let mut field = |tag: &str| {
        let l = body.next().unwrap();
        l.strip_prefix(tag).unwrap_or_else(|| panic!("no {tag} in {l}")).to_string()
    };
    let count: usize = field("instructions ").parse().unwrap();
    let irq: Vec<usize> = field("irq ").split_whitespace().map(|n| n.parse().unwrap()).collect();
    let want: Vec<u64> = body.map(|l| u64::from_str_radix(l, 16).unwrap()).collect();

    let mut chip88 = Mb88::new(10, 6);
    let mut next_vblank = 2 * 4224;
    let mut next = irq.iter().peekable();
    let mut lines = Vec::with_capacity(count);
    let mut ops = Vec::with_capacity(count);
    for n in 0..count {
        if next.next_if(|&&at| at == n).is_some() {
            let level = !chip88.irq_line;
            chip88.set_irq(level);
        }
        // The 51xx's TC pin falls at each VBLANK, 4224 of the chip's cycles apart, from the second on (it
        // starts low). The Z80 lets the chip go 6 of its cycles after the first frame starts.
        while chip == "51xx" && chip88.cycles + 6 >= next_vblank {
            next_vblank += 4224;
            chip88.set_tc(true);
            chip88.set_tc(false);
        }
        lines.push(line(&chip88, chip88.cycles));
        ops.push(rom[usize::from(chip88.address()) & 0x3FF]);
        chip88.step(&rom, &mut pins);
    }
    if let Ok(out) = std::env::var("MB88_TRACE") {
        std::fs::write(PathBuf::from(out).join(format!("{name}-{chip}")), lines.join("\n")).unwrap();
    }
    let ours: Vec<u64> = lines.chunks(1024).map(hash).collect();
    assert_eq!(ours.len(), want.len(), "{name}: block count");
    if let Some(b) = (0..ours.len()).find(|&b| ours[b] != want[b]) {
        panic!(
            "{name} on the {chip}: our trace differs from MAME's within instructions {} to {}; ours there starts:\n{}",
            b * 1024,
            (b * 1024 + 1023).min(count - 1),
            lines[b * 1024..(b * 1024 + 8).min(count)].join("\n")
        );
    }
    ops
}

fn chip51() -> Wired {
    Wired::Chip51 { o: 0, r: [0xF; 4] }
}

/// Dig Dug's factory switches: DSWA 99h, DSWB 24h; mode pin Q5 (K1) set.
fn chip53() -> Wired {
    Wired::Chip53 { k: 2, r: [0x9, 0x9, 0x4, 0x2] }
}

#[test]
fn the_mb88_matches_mame_and_every_instruction_runs() {
    let mut seen = [false; 256];
    for name in ["mix", "timer", "flow"] {
        for op in compare(name, "51xx", chip51()).into_iter().chain(compare(name, "53xx", chip53())) {
            seen[usize::from(op)] = true;
        }
    }
    // JMP's 64 forms differ only in where they go; every other opcode must have run.
    let missing: Vec<String> = (0..0xC0).filter(|&o| !seen[o]).map(|o| format!("{o:02X}")).collect();
    assert!(missing.is_empty(), "never run: {}", missing.join(" "));
}
