//! The graphics chip against its own circuit: every step the processor makes and every dot MARIA
//! draws, for random cartridges.
//!
//! MARIA's schematics survive, and the MiSTer project's Atari 7800 is MARIA drawn from them, with the
//! processor and the RIOT drawn from theirs. `tests/maria/make.sh` runs those (Verilator) round the
//! 48 KB cartridges made here: display lists of every kind at random (4 and 5-byte headers, both
//! write modes, characters of one and two bytes, holes, interrupts, lines far too full), and a
//! program that never stops touching the TIA, the RIOT, WSYNC, the colours and the vertical blank's
//! bit. For each, the clock, address, direction and byte of every bus cycle, and the picture, must be
//! the circuit's. `references/maria.txt` holds a hash of each.
//!
//!     CARTS=/tmp/m cargo test --release --test maria_circuit
//!     tests/maria/make.sh Atari7800_MiSTer /tmp/m
//!     TRACES=/tmp/m WRITE_REF=1 cargo test --release --test maria_circuit
//!
//! With TRACES alone, the first difference is shown.

use continuum_atari::cart::Cart;
use continuum_atari::machine::{Atari7800, Region};
use std::fmt::Write as _;

const NTSC: u64 = 32;
const PAL: u64 = 8;
const FRAMES: usize = 5;
const WIDTH: usize = 320;

struct Dice(u64);

impl Dice {
    fn next(&mut self) -> u64 {
        // splitmix64
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let z = (self.0 ^ self.0 >> 30).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        let z = (z ^ z >> 27).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ z >> 31
    }
    /// `from` up to one before `to`.
    fn pick(&mut self, from: u64, to: u64) -> u64 {
        from + (self.next() >> 32) * (to - from) / (1 << 32)
    }
    fn byte(&mut self) -> u8 {
        self.pick(0, 256) as u8
    }
    fn of<T: Copy>(&mut self, all: &[T]) -> T {
        all[self.pick(0, all.len() as u64) as usize]
    }
    fn chance(&mut self, percent: u64) -> bool {
        self.pick(0, 100) < percent
    }
}

/// A 48 KB cartridge at $4000: a display list list there, its lists from $5000, the program at $F000
/// and graphics of random bytes.
fn cartridge(seed: u64) -> Vec<u8> {
    let mut d = Dice(seed);
    let mut rom: Vec<u8> = (0..0xC000).map(|_| d.byte()).collect();
    let mut put = |at: u16, bytes: &[u8]| rom[at as usize - 0x4000..][..bytes.len()].copy_from_slice(bytes);
    let most = d.of(&[1, 3, 6, 10]);
    let (mut zones, mut list, mut lines) = (Vec::new(), 0x5000u16, 0);
    while lines < 293 {
        let more = d.pick(0, 16);
        let offset = d.of(&[0, 1, 3, 7, 7, 15, more]) as u8;
        let holes = d.of(&[0, 0, 0, 1, 2, 3]) << 5;
        let interrupt = (d.chance(25) as u8) << 7;
        zones.extend([interrupt | holes as u8 | offset, (list >> 8) as u8, list as u8]);
        lines += offset as u32 + 1;
        for _ in 0..d.pick(0, most + 1) {
            let (gfx, palette, x) = (d.pick(0x8000, 0xF000) as u16, (d.pick(0, 8) << 5) as u8, d.byte());
            let narrow = d.chance(30);
            let header = if d.chance(35) {
                let mode = 0x40 | (d.chance(50) as u8) << 5 | (d.chance(40) as u8) << 7;
                let width = d.pick(if narrow { 0 } else { 20 }, 32) as u8;
                vec![gfx as u8, mode, (gfx >> 8) as u8, palette | width, x]
            } else {
                let width = d.pick(if narrow { 1 } else { 20 }, 32) as u8;
                vec![gfx as u8, palette | width, (gfx >> 8) as u8, x]
            };
            put(list, &header);
            list += header.len() as u16;
        }
        put(list, &[d.byte(), d.of(&[0, 0x80, 0x20, 0xA0])]);
        list += 2;
        if list > 0x7E00 {
            list = 0x5000 + d.pick(0, 16) as u16;
        }
    }
    zones.extend([0x0F, 0x7F, 0xF0].repeat(8));
    put(0x7FF0, &[0, 0]);
    put(0x4000, &zones);

    // sei cld ldx #$FF txs, a timer, DMA off, the colours, the lists.
    let mut code = vec![0x78, 0xD8, 0xA2, 0xFF, 0x9A];
    code.extend([0xA9, d.byte(), 0x8D, d.of(&[0x95, 0x96, 0x97]), 0x02, 0xA9, 0x60, 0x85, 0x3C]);
    for reg in (0x20..0x40).filter(|r| r & 3 != 0 || *r == 0x20) {
        code.extend([0xA9, d.byte(), 0x85, reg]);
    }
    code.extend([0xA9, 0x40, 0x85, 0x2C, 0xA9, 0x00, 0x85, 0x30, 0xA9, d.pick(0x80, 0xE0) as u8, 0x85, 0x34]);
    code.extend([0x24, 0x28, 0x10, 0xFC]); // wait for the vertical blank
    let ctrl = 0x40 | d.of(&[0, 0x10]) | d.of(&[0, 0x04]) | d.of(&[0, 0, 2, 3]) | d.of(&[0, 0, 0, 0x80]);
    code.extend([0xA9, ctrl, 0x85, 0x3C]);
    let again = 0xF000 + code.len() as u16;
    for _ in 0..420 {
        let (a, b) = (d.byte(), d.byte());
        code.extend(match d.pick(0, 100) {
            0..=11 => vec![0xA5, d.of(&[0x0C, 0x08, 0x0D, 0x00])], // lda a TIA register
            12..=19 => vec![0xAD, d.of(&[0x80, 0x82, 0x84]), 0x02], // lda a RIOT register
            20..=33 => {
                // sta a colour
                let to = [0x20, 0x21, 0x22, 0x23, 0x25, 0x26, 0x27, 0x29, 0x2D, 0x31, 0x35, 0x39, 0x3D, 0x3F];
                vec![0x85, d.of(&to)]
            }
            34..=37 => vec![0x85, 0x24],                       // sta WSYNC
            38 => vec![0xE6, 0x24],                            // inc WSYNC
            39..=40 => vec![0xE6, 0x18 + (a & 1)],             // inc a TIA register
            41..=45 => vec![0xE6, 0x50 + (a & 0x3F)],          // inc zero page
            46..=50 => vec![0xA5, 0x28],                       // lda MSTAT
            51..=53 => vec![0x24, 0x28, 0x10, 0x00],           // bit MSTAT, bpl onward
            54..=60 => vec![0xBD, a, 0x40 + (b as u16 * 0xA0 / 0x100) as u8], // lda the cartridge,x
            61..=65 => vec![0x48, 0x68],                       // pha pla
            66..=70 => vec![0x9D, a, d.of(&[0x18, 0x19, 0x22])], // sta RAM,x
            71..=80 => vec![0xE8],                             // inx
            81..=90 => vec![0x69, a],                          // adc #
            _ => vec![0xEA],                                   // nop
        });
    }
    code.extend([0x4C, again as u8, (again >> 8) as u8]);
    put(0xF000, &code);
    let nmi: &[u8] = if d.chance(60) {
        // Colours the lines it comes in, waiting in between.
        &[0x48, 0xA5, 0x28, 0x85, 0x20, 0xE6, 0x45, 0x85, 0x24, 0x85, 0x21, 0x68, 0x40]
    } else {
        &[0xE6, 0x45, 0x40]
    };
    put(0xFF00, nmi);
    put(0xFFFA, &[0x00, 0xFF, 0x00, 0xF0, 0x00, 0xFF]);
    rom
}

/// A bus cycle: the clocks since the reset vector was read, the address, whether it is a read, and
/// the byte.
type Cycle = (u64, u16, bool, u8);

struct Run {
    cycles: Vec<Cycle>,
    /// The picture's lines of each frame but the first.
    pictures: Vec<Vec<u8>>,
}

/// Only what comes after the reset.
fn from_reset(mut c: Vec<Cycle>) -> Vec<Cycle> {
    let k = c.iter().position(|t| t.1 == 0xFFFD).unwrap() + 1;
    let start = c[k].0;
    c.drain(..k);
    c.iter_mut().for_each(|t| t.0 -= start);
    c
}

fn ours(rom: &[u8], region: Region) -> Run {
    let mut h = vec![0u8; 128];
    h[1..10].copy_from_slice(b"ATARI7800");
    h[49..53].copy_from_slice(&(rom.len() as u32).to_be_bytes());
    h.extend(rom);
    let mut m = Atari7800::new(Cart::load(&h).unwrap(), region, None);
    m.sys.slow_io = true;
    // The circuit is let go with its beam here.
    m.sys.set_beam(238, 436);
    m.sys.bus_log = Some(Vec::new());
    m.cpu = Default::default();
    m.reset();
    let mut pictures = Vec::new();
    for frame in 0..FRAMES {
        m.run_frame();
        while m.sys.line != 0 {
            m.cpu.step(&mut m.sys);
        }
        if frame > 0 {
            pictures.push(m.picture(16, region.lines() - 22).to_vec());
        }
    }
    let log = m.sys.bus_log.take().unwrap();
    Run { cycles: from_reset(log.iter().map(|t| (t.0, t.3, t.4, t.5)).collect()), pictures }
}

/// What `tests/maria/bench.cpp` wrote.
fn circuit(dir: &str, name: &str, region: Region) -> Run {
    let read = |what: &str| std::fs::read(format!("{dir}/{name}.{what}")).unwrap();
    let cycles = read("cycles")
        .chunks_exact(12)
        .map(|r| (u64::from_le_bytes(r[..8].try_into().unwrap()), u16::from_le_bytes([r[8], r[9]]), r[10] != 0, r[11]))
        .collect();
    let lines = region.lines() as usize - 22;
    let pictures = read("dots").chunks_exact(lines * WIDTH).map(<[u8]>::to_vec).collect();
    Run { cycles: from_reset(cycles), pictures }
}

fn fnv(bytes: impl IntoIterator<Item = u8>) -> u64 {
    bytes.into_iter().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3))
}

fn hash_cycles(c: &[Cycle]) -> u64 {
    fnv(c.iter().flat_map(|&(at, addr, read, v)| {
        let [t0, t1, t2, t3, ..] = at.to_le_bytes();
        let [lo, hi] = addr.to_le_bytes();
        [t0, t1, t2, t3, lo, hi, read as u8, v]
    }))
}

#[test]
fn every_step_and_every_dot_is_the_circuits() {
    let dir = env!("CARGO_MANIFEST_DIR");
    let reference = format!("{dir}/tests/references/maria.txt");
    let all = (0..NTSC).map(|n| (n, Region::Ntsc)).chain((0..PAL).map(|n| (NTSC + n, Region::Pal)));
    let named = all.map(|(n, r)| (format!("{}{n}", if r == Region::Pal { "pal" } else { "ntsc" }), n, r));
    if let Ok(to) = std::env::var("CARTS") {
        for (name, n, _) in named {
            std::fs::write(format!("{to}/{name}.bin"), cartridge(n)).unwrap();
        }
        return;
    }
    let mut text = String::from(
        "# Random cartridges on MiSTer's MARIA, SALLY and RIOT, made from the chips' schematics: the bus\n\
         # cycles from the reset on, how many, their hash, and the hash of the pictures\n",
    );
    let traces = std::env::var("TRACES").ok();
    let refs = std::fs::read_to_string(&reference).unwrap_or_default();
    for (name, n, region) in named {
        let run = ours(&cartridge(n), region);
        if let Some(d) = &traces {
            let want = circuit(d, &name, region);
            let count = want.cycles.len().min(run.cycles.len());
            if let Some(k) = (0..count).find(|&k| want.cycles[k] != run.cycles[k]) {
                for j in k.saturating_sub(5)..k + 5 {
                    eprintln!("  {j}: the circuit {:x?}, ours {:x?}", want.cycles[j], run.cycles[j]);
                }
                panic!("{name}: bus cycle {k} of {count} differs");
            }
            assert_eq!(want.pictures.len(), FRAMES - 1, "{name}: pictures");
            for (f, (w, o)) in want.pictures.iter().zip(&run.pictures).enumerate() {
                if let Some(k) = (0..w.len()).find(|&k| w[k] != o[k]) {
                    panic!("{name}: frame {f}, line {}, dot {}: {:x}, ours {:x}", 16 + k / WIDTH, k % WIDTH, w[k], o[k]);
                }
            }
            let dots = run.pictures.iter().flatten().copied();
            writeln!(text, "{name} {count} {:016x} {:016x}", hash_cycles(&run.cycles[..count]), fnv(dots)).unwrap();
        } else {
            let line = refs.lines().find_map(|l| l.strip_prefix(&format!("{name} "))).expect("a reference");
            let f: Vec<&str> = line.split(' ').collect();
            let count: usize = f[0].parse().unwrap();
            assert_eq!(format!("{:016x}", hash_cycles(&run.cycles[..count])), f[1], "{name}: the bus cycles");
            let dots = run.pictures.iter().flatten().copied();
            assert_eq!(format!("{:016x}", fnv(dots)), f[2], "{name}: the picture");
        }
    }
    if traces.is_some() && std::env::var("WRITE_REF").is_ok() {
        std::fs::write(reference, text).unwrap();
    }
}
