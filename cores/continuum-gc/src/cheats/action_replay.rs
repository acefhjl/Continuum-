//! Action Replay codes for the GameCube.
//!
//! Printed codes (`ABCD-EFGH-JKLMN`) are enciphered with plain DES under one fixed key: each line
//! is 64 bits and a parity bit in letters of five bits. The first line of a code names the game
//! and holds a checksum over the rest. (Worked out by Parasyte for GCNcrypt, 2003.)
//!
//! A plain line is an address word and a value. The address word: two bits for what to do with
//! the address (or what a failed condition skips), three for the condition, two for the size
//! (1, 2, 4 bytes, float) and 25 for the place in memory. An address word of 0 is a command.

use super::{Line, Memory};

/// A printed line's thirteen letters as numbers, or None if it isn't one.
pub fn letters(token: &str) -> Option<[u8; 13]> {
    let t: Vec<u8> = match token.split('-').collect::<Vec<_>>()[..] {
        [a, b, c] if (a.len(), b.len(), c.len()) == (4, 4, 5) => [a, b, c].concat().into_bytes(),
        [a] if a.len() == 13 => a.to_owned().into_bytes(),
        _ => return None,
    };
    let mut out = [0; 13];
    for (o, c) in out.iter_mut().zip(t) {
        *o = match c {
            b'O' => 0,
            b'I' | b'L' => 1,
            b'S' => 5,
            _ => b"0123456789ABCDEFGHJKMNPQRTUVWXYZ".iter().position(|x| *x == c)? as u8,
        };
    }
    Some(out)
}

/// The plain lines of a printed code. None when a letter is wrong (the parity bit says so).
pub fn decrypt(code: &[[u8; 13]]) -> Option<Vec<Line>> {
    let mut lines = Vec::new();
    for l in code {
        // 65 bits: the line, then its parity.
        let bits = l.iter().fold(0u128, |v, c| v << 5 | *c as u128);
        let line = (bits >> 1) as u64;
        if line.count_ones() & 1 != (bits & 1) as u32 {
            return None;
        }
        // The cipher sees each word's bytes lowest first.
        let swap = |v: u64| (((v >> 32) as u32).swap_bytes() as u64) << 32 | (v as u32).swap_bytes() as u64;
        let plain = swap(des::decipher(swap(line)));
        lines.push(((plain >> 32) as u32, plain as u32));
    }
    // The first line: a checksum over everything else, then the game and the code's number.
    let (sum, first) = (lines[0].0 >> 28, lines[0].0 & 0x0FFF_FFFF);
    if checksum(std::iter::once((first, lines[0].1)).chain(lines[1..].iter().copied())) == sum {
        lines.remove(0);
    }
    (!lines.is_empty()).then_some(lines)
}

/// CRC-16 (the CCITT polynomial, lowest bit first) folded to four bits.
fn checksum(lines: impl Iterator<Item = Line>) -> u32 {
    let mut crc = 0u16;
    for b in lines.flat_map(|(a, v)| [a.to_le_bytes(), v.to_le_bytes()]).flatten() {
        crc ^= b as u16;
        for _ in 0..8 {
            crc = crc >> 1 ^ if crc & 1 != 0 { 0x8408 } else { 0 };
        }
    }
    ((crc >> 12 ^ crc >> 8 ^ crc >> 4 ^ crc) & 15) as u32
}

/// The size of a value: the float kind is four bytes too.
fn bytes(size: u32) -> u32 {
    [1, 2, 4, 4][size as usize]
}

/// Runs a code once.
pub(super) fn run(lines: &[Line], mem: &mut Memory) {
    let mut at = 0;
    while let Some(&(word, value)) = lines.get(at) {
        at += 1;
        if word == 0 {
            match value >> 29 {
                // The end of the code.
                0 => return,
                // Fill and slide, or copy: the next line says what.
                4 => {
                    let Some(&next) = lines.get(at) else { return };
                    at += 1;
                    if (value >> 25) & 3 == 3 {
                        copy(value, next, mem);
                    } else {
                        slide(value, next, mem);
                    }
                }
                // The end of a condition; how many codes run per picture.
                _ => {}
            }
            continue;
        }
        let (what, condition, size) = (word >> 30, (word >> 27) & 7, (word >> 25) & 3);
        let addr = 0x8000_0000 | (word & 0x01FF_FFFF);
        let n = bytes(size);
        let all = u32::MAX >> (32 - 8 * n);
        if condition != 0 {
            let (here, value) = (mem.read(addr, n), value & all);
            // The signed compares take a byte or a halfword as it is, without its sign.
            let yes = match condition {
                1 => here == value,
                2 => here != value,
                3 => (here as i32) < value as i32,
                4 => here as i32 > value as i32,
                5 => here < value,
                6 => here > value,
                _ => here & value != 0,
            };
            if !yes {
                match what {
                    0 | 1 => at += 1 + what as usize,
                    // To the line that ends the condition.
                    2 => {
                        while lines.get(at).is_some_and(|l| *l != (0, 0x4000_0000)) {
                            at += 1;
                        }
                        at += 1;
                    }
                    _ => return,
                }
            }
            continue;
        }
        match what {
            // The device's own memory: switches for other codes, which are always on here.
            0 if (0x2000..0x3000).contains(&word) => {}
            0 => {
                // The bits above the value: how many more times to write it.
                let more = if n == 4 { 0 } else { value >> (8 * n) };
                for k in 0..=more.min(0x0180_0000 / n) {
                    mem.write(addr + k * n, n, value & all);
                }
            }
            1 => {
                let to = mem.read(addr, 4);
                let along = if n == 4 { 0 } else { (value >> (8 * n)) * n };
                mem.write(to.wrapping_add(along), n, value & all);
            }
            2 => {
                let here = mem.read(addr, n);
                let sum = if size == 3 { (f32::from_bits(here) + value as f32).to_bits() } else { here.wrapping_add(value) };
                mem.write(addr, n, sum);
            }
            // Master codes start the device itself, and aren't needed here.
            _ => {}
        }
    }
}

/// `80...: 1234 writes`: a value and an address that both move on with every write.
fn slide(what: u32, (mut value, how): Line, mem: &mut Memory) {
    let n = bytes((what >> 25) & 3);
    let mut addr = 0x8000_0000 | (what & 0x01FF_FFFF);
    let (value_step, count, step) = ((how >> 24) as i8 as u32, (how >> 16) & 0xFF, how as i16 as i32);
    for _ in 0..count {
        mem.write(addr, n, value & u32::MAX >> (32 - 8 * n));
        addr = addr.wrapping_add_signed(step * n as i32);
        value = value.wrapping_add(value_step);
    }
}

/// Copies memory, straight or through pointers at both ends.
fn copy(what: u32, (from, how): Line, mem: &mut Memory) {
    let place = |w: u32| 0x8000_0000 | (w & 0x01FF_FFFF);
    let (mut to, mut from) = (place(what), place(from));
    if how & 0x00FF_0000 != 0 {
        return;
    }
    if how >> 24 != 0 {
        (to, from) = (mem.read(to, 4), mem.read(from, 4));
    }
    for k in 0..how & 0x7FFF {
        let b = mem.read(from.wrapping_add(k), 1);
        mem.write(to.wrapping_add(k), 1, b);
    }
}

/// DES (FIPS 46-3), one block, with the Action Replay's key.
mod des {
    const KEY: u64 = 0x341C_849E_FDA4_B67B;

    #[rustfmt::skip]
    const IP: [u8; 64] = [
        58, 50, 42, 34, 26, 18, 10, 2, 60, 52, 44, 36, 28, 20, 12, 4, 62, 54, 46, 38, 30, 22, 14, 6, 64, 56, 48, 40, 32, 24, 16, 8,
        57, 49, 41, 33, 25, 17, 9, 1, 59, 51, 43, 35, 27, 19, 11, 3, 61, 53, 45, 37, 29, 21, 13, 5, 63, 55, 47, 39, 31, 23, 15, 7,
    ];
    #[rustfmt::skip]
    const FP: [u8; 64] = [
        40, 8, 48, 16, 56, 24, 64, 32, 39, 7, 47, 15, 55, 23, 63, 31, 38, 6, 46, 14, 54, 22, 62, 30, 37, 5, 45, 13, 53, 21, 61, 29,
        36, 4, 44, 12, 52, 20, 60, 28, 35, 3, 43, 11, 51, 19, 59, 27, 34, 2, 42, 10, 50, 18, 58, 26, 33, 1, 41, 9, 49, 17, 57, 25,
    ];
    #[rustfmt::skip]
    const E: [u8; 48] = [
        32, 1, 2, 3, 4, 5, 4, 5, 6, 7, 8, 9, 8, 9, 10, 11, 12, 13, 12, 13, 14, 15, 16, 17,
        16, 17, 18, 19, 20, 21, 20, 21, 22, 23, 24, 25, 24, 25, 26, 27, 28, 29, 28, 29, 30, 31, 32, 1,
    ];
    #[rustfmt::skip]
    const P: [u8; 32] = [
        16, 7, 20, 21, 29, 12, 28, 17, 1, 15, 23, 26, 5, 18, 31, 10, 2, 8, 24, 14, 32, 27, 3, 9, 19, 13, 30, 6, 22, 11, 4, 25,
    ];
    #[rustfmt::skip]
    const PC1: [u8; 56] = [
        57, 49, 41, 33, 25, 17, 9, 1, 58, 50, 42, 34, 26, 18, 10, 2, 59, 51, 43, 35, 27, 19, 11, 3, 60, 52, 44, 36,
        63, 55, 47, 39, 31, 23, 15, 7, 62, 54, 46, 38, 30, 22, 14, 6, 61, 53, 45, 37, 29, 21, 13, 5, 28, 20, 12, 4,
    ];
    #[rustfmt::skip]
    const PC2: [u8; 48] = [
        14, 17, 11, 24, 1, 5, 3, 28, 15, 6, 21, 10, 23, 19, 12, 4, 26, 8, 16, 7, 27, 20, 13, 2,
        41, 52, 31, 37, 47, 55, 30, 40, 51, 45, 33, 48, 44, 49, 39, 56, 34, 53, 46, 42, 50, 36, 29, 32,
    ];
    const SHIFTS: [u32; 16] = [1, 1, 2, 2, 2, 2, 2, 2, 1, 2, 2, 2, 2, 2, 2, 1];
    #[rustfmt::skip]
    const S: [[u8; 64]; 8] = [
        [14, 4, 13, 1, 2, 15, 11, 8, 3, 10, 6, 12, 5, 9, 0, 7, 0, 15, 7, 4, 14, 2, 13, 1, 10, 6, 12, 11, 9, 5, 3, 8,
         4, 1, 14, 8, 13, 6, 2, 11, 15, 12, 9, 7, 3, 10, 5, 0, 15, 12, 8, 2, 4, 9, 1, 7, 5, 11, 3, 14, 10, 0, 6, 13],
        [15, 1, 8, 14, 6, 11, 3, 4, 9, 7, 2, 13, 12, 0, 5, 10, 3, 13, 4, 7, 15, 2, 8, 14, 12, 0, 1, 10, 6, 9, 11, 5,
         0, 14, 7, 11, 10, 4, 13, 1, 5, 8, 12, 6, 9, 3, 2, 15, 13, 8, 10, 1, 3, 15, 4, 2, 11, 6, 7, 12, 0, 5, 14, 9],
        [10, 0, 9, 14, 6, 3, 15, 5, 1, 13, 12, 7, 11, 4, 2, 8, 13, 7, 0, 9, 3, 4, 6, 10, 2, 8, 5, 14, 12, 11, 15, 1,
         13, 6, 4, 9, 8, 15, 3, 0, 11, 1, 2, 12, 5, 10, 14, 7, 1, 10, 13, 0, 6, 9, 8, 7, 4, 15, 14, 3, 11, 5, 2, 12],
        [7, 13, 14, 3, 0, 6, 9, 10, 1, 2, 8, 5, 11, 12, 4, 15, 13, 8, 11, 5, 6, 15, 0, 3, 4, 7, 2, 12, 1, 10, 14, 9,
         10, 6, 9, 0, 12, 11, 7, 13, 15, 1, 3, 14, 5, 2, 8, 4, 3, 15, 0, 6, 10, 1, 13, 8, 9, 4, 5, 11, 12, 7, 2, 14],
        [2, 12, 4, 1, 7, 10, 11, 6, 8, 5, 3, 15, 13, 0, 14, 9, 14, 11, 2, 12, 4, 7, 13, 1, 5, 0, 15, 10, 3, 9, 8, 6,
         4, 2, 1, 11, 10, 13, 7, 8, 15, 9, 12, 5, 6, 3, 0, 14, 11, 8, 12, 7, 1, 14, 2, 13, 6, 15, 0, 9, 10, 4, 5, 3],
        [12, 1, 10, 15, 9, 2, 6, 8, 0, 13, 3, 4, 14, 7, 5, 11, 10, 15, 4, 2, 7, 12, 9, 5, 6, 1, 13, 14, 0, 11, 3, 8,
         9, 14, 15, 5, 2, 8, 12, 3, 7, 0, 4, 10, 1, 13, 11, 6, 4, 3, 2, 12, 9, 5, 15, 10, 11, 14, 1, 7, 6, 0, 8, 13],
        [4, 11, 2, 14, 15, 0, 8, 13, 3, 12, 9, 7, 5, 10, 6, 1, 13, 0, 11, 7, 4, 9, 1, 10, 14, 3, 5, 12, 2, 15, 8, 6,
         1, 4, 11, 13, 12, 3, 7, 14, 10, 15, 6, 8, 0, 5, 9, 2, 6, 11, 13, 8, 1, 4, 10, 7, 9, 5, 0, 15, 14, 2, 3, 12],
        [13, 2, 8, 4, 6, 15, 11, 1, 10, 9, 3, 14, 5, 0, 12, 7, 1, 15, 13, 8, 10, 3, 7, 4, 12, 5, 6, 11, 0, 14, 9, 2,
         7, 11, 4, 1, 9, 12, 14, 2, 0, 6, 10, 13, 15, 3, 5, 8, 2, 1, 14, 7, 4, 10, 8, 13, 15, 12, 9, 0, 3, 5, 6, 11],
    ];

    /// The bits of a `width`-bit number that `table` names (1 = the highest), in its order.
    fn pick(v: u64, width: u32, table: &[u8]) -> u64 {
        table.iter().fold(0, |out, &b| out << 1 | (v >> (width - b as u32)) & 1)
    }

    fn keys() -> [u64; 16] {
        let k = pick(KEY, 64, &PC1);
        let (mut c, mut d) = (k >> 28, k & 0x0FFF_FFFF);
        SHIFTS.map(|s| {
            let turn = |v: u64| (v << s | v >> (28 - s)) & 0x0FFF_FFFF;
            (c, d) = (turn(c), turn(d));
            pick(c << 28 | d, 56, &PC2)
        })
    }

    fn block(v: u64, keys: impl Iterator<Item = u64>) -> u64 {
        let v = pick(v, 64, &IP);
        let (mut l, mut r) = (v >> 32, v & 0xFFFF_FFFF);
        for k in keys {
            let x = pick(r, 32, &E) ^ k;
            let s = (0..8).fold(0, |out, n| {
                let six = (x >> (42 - 6 * n)) as usize & 63;
                out << 4 | S[n][six & 32 | (six & 1) << 4 | six >> 1 & 15] as u64
            });
            (l, r) = (r, l ^ pick(s, 32, &P));
        }
        pick(r << 32 | l, 64, &FP)
    }

    pub fn decipher(v: u64) -> u64 {
        block(v, keys().into_iter().rev())
    }
}
