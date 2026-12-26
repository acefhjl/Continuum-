//! Test programs put together byte by byte: the unlicensed boards', the printer's, Pokémon
//! Mini's, and the finishing of the ones an assembler makes. No game, logo or BIOS is in them.

use std::path::Path;

fn crc_table() -> [u32; 256] {
    std::array::from_fn(|i| (0..8).fold(i as u32, |c, _| if c & 1 != 0 { c >> 1 ^ 0xEDB8_8320 } else { c >> 1 }))
}

/// Sets the last four bytes of `data` so that the whole has the CRC-32 `want`.
fn force_crc(data: &mut [u8], want: u32) {
    let t = crc_table();
    let split = data.len() - 4;
    let now = data[..split].iter().fold(!0u32, |c, b| c >> 8 ^ t[usize::from(c as u8 ^ b)]);
    let mut c = !want;
    for _ in 0..4 {
        let i = t.iter().position(|e| e >> 24 == c >> 24).unwrap();
        c = (c ^ t[i]) << 8 | i as u32;
    }
    data[split..].copy_from_slice(&(c ^ now).to_le_bytes());
    let end = data.iter().fold(!0u32, |c, b| c >> 8 ^ t[usize::from(c as u8 ^ b)]);
    assert_eq!(!end, want);
}

/// A step of a cartridge test: a register written, or a byte read and what it must be.
#[derive(Clone, Copy)]
pub enum Step {
    Write(u16, u8),
    Read(u16, u8),
}
use Step::{Read, Write};

pub struct BoardTest {
    pub name: &'static str,
    pub steps: &'static [Step],
}

/// Every bank holds its number in its first byte and $22 in its second. What each board makes of
/// them is worked out by hand from mGBA's and hhugboy's descriptions of the boards.
pub const BOARDS: [BoardTest; 8] = [
    BoardTest {
        name: "Wisdom Tree",
        steps: &[Read(0x4000, 1), Write(0x0003, 0xFF), Read(0x0000, 6), Read(0x4000, 7), Write(0x0005, 0), Read(0x0000, 10), Read(0x4000, 11)],
    },
    BoardTest {
        // The outer bank listens only while the inner one is $30 or up.
        name: "Sachen 1",
        steps: &[
            Write(0x2000, 5), Read(0x4000, 5), Write(0x0000, 0x10), Read(0x0000, 0), Write(0x2000, 0x30),
            Write(0x0000, 0x10), Write(0x4000, 0x38), Write(0x2000, 2), Read(0x0000, 0x10), Read(0x4000, 0x12),
        ],
    },
    BoardTest {
        name: "Sachen 2",
        steps: &[
            Write(0x2000, 7), Read(0x4000, 7), Write(0x2000, 0x30), Write(0x0000, 0x20), Write(0x4000, 0x30),
            Write(0x2000, 3), Read(0x0000, 0x20), Read(0x4000, 0x23),
        ],
    },
    BoardTest {
        name: "BBD",
        steps: &[
            Write(0x2000, 9), Read(0x4000, 9),
            Write(0x2080, 3), Write(0x2000, 0x0A), Read(0x4000, 0x11),
            Write(0x2001, 7), Write(0x2000, 0x0A), Read(0x4001, 0x06),
            Write(0x2001, 5), Write(0x2000, 0x0A), Read(0x4001, 0x30),
        ],
    },
    BoardTest {
        name: "HiTek",
        steps: &[
            Write(0x2000, 9), Read(0x4000, 9),
            Write(0x2080, 1), Write(0x2000, 0x12), Read(0x4000, 0x14),
            Write(0x2001, 2), Write(0x2000, 0x12), Read(0x4001, 0x42),
            Write(0x2001, 1), Write(0x2000, 0x12), Read(0x4001, 0x24),
        ],
    },
    BoardTest {
        name: "GGB-81",
        steps: &[
            Write(0x2000, 5), Read(0x4000, 5),
            Write(0x2001, 1), Write(0x2000, 5), Read(0x4001, 0x44),
            Write(0x2001, 6), Write(0x2000, 5), Read(0x4001, 0x42),
        ],
    },
    BoardTest {
        name: "Li Cheng",
        steps: &[Write(0x2000, 7), Read(0x4000, 7), Write(0x2180, 9), Read(0x4000, 7), Write(0x2100, 9), Read(0x4000, 9)],
    },
    BoardTest {
        name: "Sintax",
        steps: &[
            Write(0x2000, 9), Read(0x4000, 9),
            Write(0x5010, 5), Read(0x4000, 0x18), Write(0x2000, 2), Read(0x4000, 0x20),
            Write(0x7040, 0x55), Read(0x4000, 0x75), Read(0x4001, 0x77),
            Write(0x2000, 1), Read(0x4000, 0x10),
        ],
    },
];

/// Where a Sachen board really reads the header's page.
fn uncross(a: usize) -> usize {
    a & 0xFFAC | (a & 0x40) >> 6 | (a & 0x10) >> 3 | (a & 0x02) << 3 | (a & 0x01) << 6
}

/// A 1 MiB cartridge on `board`. Its program runs from work memory (some boards swap the first
/// bank from under it), takes the steps, keeps each byte read at $C000 on, and draws each as a
/// tile whose eight rows are that byte.
pub fn board(test: &BoardTest) -> Vec<u8> {
    let mut rom = vec![0u8; 64 * 0x4000];
    for b in 0..64 {
        rom[b * 0x4000] = b as u8;
        rom[b * 0x4000 + 1] = 0x22;
    }
    let mut code: Vec<u8> = Vec::new();
    let mut n = 0u8;
    for step in test.steps {
        match *step {
            Write(at, v) => code.extend([0x3E, v, 0xEA, at as u8, (at >> 8) as u8]),
            Read(at, _) => {
                code.extend([0xFA, at as u8, (at >> 8) as u8, 0xEA, n, 0xC0]);
                n += 1;
            }
        }
    }
    #[rustfmt::skip]
    code.extend([
        0xF0, 0x44, 0xFE, 145, 0x20, 0xFA,  // wait for line 145
        0xAF, 0xE0, 0x40,                   // display off
        0x21, 0x00, 0x80, 0x06, 16,         // tile 0 empty
        0x22, 0x05, 0x20, 0xFC,
        0x11, 0x00, 0xC0, 0x0E, n,          // tile k: byte k-1 on all 16 bytes
        0x1A, 0x13, 0x06, 16,
        0x22, 0x05, 0x20, 0xFC,
        0x0D, 0x20, 0xF5,
        0x21, 0x00, 0x98, 0x01, 0x00, 0x04, // the map empty
        0xAF, 0x22, 0x0B, 0x78, 0xB1, 0x20, 0xF9,
        0x21, 0x00, 0x98, 0x3E, 1, 0x0E, n, // then tiles 1 to n along the top
        0x22, 0x3C, 0x0D, 0x20, 0xFB,
        0x3E, 0xE4, 0xE0, 0x47, 0xAF, 0xE0, 0x42, 0xE0, 0x43,
        0x3E, 0x91, 0xE0, 0x40,
        0x3E, 0xA5, 0xEA, 0xFF, 0xC0,       // done
        0x18, 0xFE,
    ]);
    let sachen = test.name.starts_with("Sachen");
    let mut head = |at: usize, v: u8| rom[if sachen { uncross(at) } else { at }] = v;
    for (i, b) in [0x00, 0xC3, 0x00, 0x02].into_iter().enumerate() {
        head(0x100 + i, b);
    }
    #[rustfmt::skip]
    let copy = [
        0xF3, 0x31, 0xFE, 0xFF,             // DI / LD SP
        0x21, 0x00, 0x03, 0x11, 0x00, 0xC2, // from $0300 to $C200
        0x01, 0x00, 0x02,
        0x2A, 0x12, 0x13, 0x0B, 0x78, 0xB1, 0x20, 0xF8,
        0xC3, 0x00, 0xC2,
    ];
    rom[0x200..0x200 + copy.len()].copy_from_slice(&copy);
    assert!(code.len() <= 0x200);
    rom[0x300..0x300 + code.len()].copy_from_slice(&code);
    let marked = |rom: &mut Vec<u8>, crc: u32| {
        rom[0x147] = 0x19;
        rom[0x148] = 5;
        for (i, b) in rom[0x184..0x1B0].iter_mut().enumerate() {
            *b = (i as u8).wrapping_mul(37) ^ 0x5C;
        }
        force_crc(&mut rom[0x184..0x1B4], crc);
    };
    match test.name {
        "Wisdom Tree" => {
            rom[0x14D] = 0xE7;
            rom[0x1F0..0x1FB].copy_from_slice(b"WISDOM TREE");
            // Its header must be empty, and each 32 KiB half carries the program for a reset.
        }
        // The three bytes the board is known by, where its crossed lines put them.
        "Sachen 1" => (rom[0x104], rom[0x144], rom[0x114]) = (0xCE, 0xED, 0x66),
        "Sachen 2" => (rom[0x184], rom[0x1C4], rom[0x194]) = (0xCE, 0xED, 0x66),
        "BBD" => marked(&mut rom, 0xC7D8_C1DF),
        "HiTek" => marked(&mut rom, 0x4FDA_B691),
        "GGB-81" => marked(&mut rom, 0x79F3_4594),
        "Li Cheng" => {
            marked(&mut rom, 0x20D0_92E2);
            rom[0x148] = 0; // a size that isn't the file's, as those cartridges have
        }
        "Sintax" => marked(&mut rom, 0x6C1D_CF2D),
        other => panic!("{other}"),
    }
    if !sachen && test.name != "Wisdom Tree" {
        rom[0x14D] = rom[0x134..=0x14C].iter().fold(0u8, |a, b| a.wrapping_sub(*b).wrapping_sub(1));
    }
    rom
}

/// What the steps must have read, in order.
pub fn answers(test: &BoardTest) -> Vec<u8> {
    test.steps.iter().filter_map(|s| if let Read(_, v) = s { Some(*v) } else { None }).collect()
}

fn packet(command: u8, data: &[u8]) -> Vec<u8> {
    let mut p = vec![0x88, 0x33, command, 0, data.len() as u8, (data.len() >> 8) as u8];
    p.extend(data);
    let sum: u16 = p[2..].iter().map(|b| u16::from(*b)).sum();
    p.extend(sum.to_le_bytes());
    p.extend([0, 0]);
    p
}

/// A game that prints a page: four rows of twenty tiles, checked and striped (the first row
/// white, the last black), and leaves the printer's last answer at $C000.
fn printer() -> Vec<u8> {
    let tiles = |f: fn(usize, usize) -> u8| -> Vec<u8> { (0..640).map(|i| f(i / 16, i % 16)).collect() };
    let mut sent = packet(0x01, &[]);
    sent.extend(packet(0x04, &tiles(|t, r| if t < 20 { 0x00 } else if (r / 2) & 4 == 0 { 0xF0 } else { 0x0F })));
    sent.extend(packet(0x04, &tiles(|t, r| if t >= 20 { 0xFF } else if r & 1 == 0 { 0xAA } else { 0xCC })));
    sent.extend(packet(0x04, &[]));
    sent.extend(packet(0x02, &[1, 0x13, 0xE4, 0x40]));
    let end = 0x1000 + sent.len();
    let mut rom = vec![0u8; 0x8000];
    rom[0x100..0x104].copy_from_slice(&[0x00, 0xC3, 0x50, 0x01]);
    rom[0x134..0x13D].copy_from_slice(b"VRFYPRINT");
    #[rustfmt::skip]
    let code = [
        0x21, 0x00, 0x10,             // LD HL,$1000
        0x2A, 0xE0, 0x01,             // next: LD A,(HL+) / LDH ($01),A
        0x3E, 0x81, 0xE0, 0x02,       // start the transfer
        0xF0, 0x02, 0x87, 0x38, 0xFB, // wait for bit 7 of $FF02 to fall
        0xF0, 0x01, 0xEA, 0x00, 0xC0, // what came back
        0x7C, 0xFE, (end >> 8) as u8, 0x20, 0xEA,
        0x7D, 0xFE, end as u8, 0x20, 0xE5,
        0x18, 0xFE,
    ];
    rom[0x150..0x150 + code.len()].copy_from_slice(&code);
    rom[0x1000..end].copy_from_slice(&sent);
    rom[0x14D] = rom[0x134..=0x14C].iter().fold(0u8, |a, b| a.wrapping_sub(*b).wrapping_sub(1));
    rom
}

/// Where the Pokémon Mini program writes its save chip, and what: at the start, and when the
/// power button is pressed.
pub const MINI_SAVES: [(usize, u8); 2] = [(0x0456, 0xA7), (0x0123, 0x5A)];

/// A Pokémon Mini program (after cMini's own test's): a sprite that moves, a tone, a count at
/// $1500, a byte written to the save chip at the start and another at power-off.
fn mini() -> Vec<u8> {
    let mut b = vec![0xFFu8; 0x8000];
    b[0x2100..0x2102].copy_from_slice(b"MN");
    let jrl = |b: &mut Vec<u8>, at: usize, to: usize| {
        let off = (to as i64 - at as i64 - 2) as u16;
        b[at..at + 3].copy_from_slice(&[0xF3, off as u8, (off >> 8) as u8]);
    };
    const SDA: u8 = 0x04;
    const SCL: u8 = 0x08;
    let save = |(at, v): (usize, u8)| -> Vec<u8> {
        let mut code = Vec::new();
        let mut lines = |v: u8| code.extend_from_slice(&[0xDD, 0x61, v]);
        lines(SDA | SCL);
        lines(SCL);
        lines(0);
        for byte in [0xA0u8, (at >> 8) as u8, at as u8, v] {
            for k in (0..8).rev() {
                let d = if byte >> k & 1 != 0 { SDA } else { 0 };
                lines(d);
                lines(d | SCL);
                lines(d);
            }
            lines(0);
            lines(SCL);
            lines(0);
        }
        lines(SCL);
        lines(SDA | SCL);
        code
    };
    jrl(&mut b, 0x2102, 0x4800);
    // The frame interrupt: answer it and return.
    b[0x2300..0x2304].copy_from_slice(&[0xDD, 0x27, 0xFF, 0xF9]);
    jrl(&mut b, 0x210E, 0x2300);
    let mut code = vec![0xB4, 0x20];
    for (reg, v) in [
        (0x80, 0x0E), (0x81, 0x08), (0x87, 0x00), (0x88, 0x30), (0x89, 0x00),
        (0x19, 0x30), (0x1C, 0x0B), (0x1D, 0x00), (0x4A, 0x00), (0x4B, 0x02), (0x4C, 0x00), (0x4D, 0x01), (0x48, 0x86), (0x71, 0x03),
        (0x20, 0xC0), (0x23, 0x40),
    ] {
        code.extend_from_slice(&[0xDD, reg, v]);
    }
    code.extend_from_slice(&[0xC7, 0x00, 0x13, 0xB7, 40, 0xC7, 0x01, 0x13, 0xB7, 30, 0xC7, 0x02, 0x13, 0xB7, 0, 0xC7, 0x03, 0x13, 0xB7, 0x08]);
    code.extend_from_slice(&[0x9C, 0x3F]);
    let top = code.len();
    code.extend_from_slice(&[0xCE, 0xAE, 0xC5, 0x00, 0x15, 0x86, 0xC5, 0x00, 0x13, 0x86, 0x85, 0x4C]);
    let at = 0x2400 + code.len();
    b[0x2400..at].copy_from_slice(&code);
    jrl(&mut b, at, 0x2400 + top);
    for k in 0..64 {
        b[0x3000 + k] = if (16..32).contains(&k) || k >= 48 { 0x5A ^ k as u8 } else { 0x00 };
    }
    // The power button: its save, the interrupt answered, return.
    let mut off = save(MINI_SAVES[1]);
    off.extend_from_slice(&[0xDD, 0x29, 0x80, 0xF9]);
    b[0x4000..0x4000 + off.len()].copy_from_slice(&off);
    jrl(&mut b, 0x215C, 0x4000);
    // The start: the chip's lines as outputs, the buttons' interrupts on, a save, and on.
    let mut start = vec![0xB4, 0x20, 0xDD, 0x60, SDA | SCL, 0xDD, 0x21, 0x0C, 0xDD, 0x25, 0x80];
    start.extend(save(MINI_SAVES[0]));
    b[0x4800..0x4800 + start.len()].copy_from_slice(&start);
    jrl(&mut b, 0x4800 + start.len(), 0x2400);
    b
}

/// "Pro Yakyuu GG League '94": one of the baseball cartridges with a save chip, known to cGear by
/// its contents' CRC-32 (cart_list.rs). The program is ours; only the number is made to match.
pub const BASEBALL: u32 = 0xA1A1_9135;

/// Writes the programs made here into `dir`, and finishes the assembled ones there.
pub fn write_all(dir: &Path) {
    for test in &BOARDS {
        std::fs::write(dir.join(format!("board {}.gb", test.name)), board(test)).unwrap();
    }
    std::fs::write(dir.join("printer.gb"), printer()).unwrap();
    std::fs::write(dir.join("eeprom.min"), mini()).unwrap();
    let code = std::fs::read(dir.join("eeprom.bin")).expect("eeprom.bin: run build.sh first");
    let mut gg = vec![0u8; 0x8000];
    gg[..code.len()].copy_from_slice(&code);
    force_crc(&mut gg, BASEBALL);
    std::fs::write(dir.join("eeprom.gg"), gg).unwrap();
}
