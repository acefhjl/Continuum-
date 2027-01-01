//! The processor's rough reciprocal (`fres`, `ps_res`) and rough reciprocal square root
//! (`frsqrte`, `ps_rsqrte`).
//!
//! The chip looks the answer up: 32 steps, each a starting value and a slope, good to about one
//! part in 4096. Games sharpen it with a step or two of Newton's method, so their last bits come
//! out the console's only when the rough answer is the console's too. The steps are what people
//! measured on real consoles, as the Dolphin project publishes them (`FloatUtils.cpp`); the code is ours.
//!
//! Both tables are one here, packed for the JIT, which looks up the same words: the starting
//! value in the low half, the slope in the high half.

const fn steps(table: [(u32, u32); 64]) -> [u64; 64] {
    let mut out = [0; 64];
    let mut k = 0;
    while k < 64 {
        out[k] = table[k].0 as u64 | (table[k].1 as u64) << 32;
        k += 1;
    }
    out
}

/// Where the root's steps start: first the ones for odd exponents (1 to 2), then even (2 to 4).
pub const ROOT: usize = 32;

#[rustfmt::skip]
pub static STEPS: [u64; 64] = steps([
    // The reciprocal: 23 fraction bits, the slope per 1/1024 of a step, halved.
    (0x7FF800, 0x3E1), (0x783800, 0x3A7), (0x70EA00, 0x371), (0x6A0800, 0x340),
    (0x638800, 0x313), (0x5D6200, 0x2EA), (0x579000, 0x2C4), (0x520800, 0x2A0),
    (0x4CC800, 0x27F), (0x47CA00, 0x261), (0x430800, 0x245), (0x3E8000, 0x22A),
    (0x3A2C00, 0x212), (0x360800, 0x1FB), (0x321400, 0x1E5), (0x2E4A00, 0x1D1),
    (0x2AA800, 0x1BE), (0x272C00, 0x1AC), (0x23D600, 0x19B), (0x209E00, 0x18B),
    (0x1D8800, 0x17C), (0x1A9000, 0x16E), (0x17AE00, 0x15B), (0x14F800, 0x15B),
    (0x124400, 0x143), (0x0FBE00, 0x143), (0x0D3800, 0x12D), (0x0ADE00, 0x12D),
    (0x088400, 0x11A), (0x065000, 0x11A), (0x041C00, 0x108), (0x020C00, 0x106),
    // The reciprocal root: 26 fraction bits, the slope per 1/2048 of a step.
    (0x3FFA000, 0x7A4), (0x3C29000, 0x700), (0x38AA000, 0x670), (0x3572000, 0x5F2),
    (0x3279000, 0x584), (0x2FB7000, 0x524), (0x2D26000, 0x4CC), (0x2AC0000, 0x47E),
    (0x2881000, 0x43A), (0x2665000, 0x3FA), (0x2468000, 0x3C2), (0x2287000, 0x38E),
    (0x20C1000, 0x35E), (0x1F12000, 0x332), (0x1D79000, 0x30A), (0x1BF4000, 0x2E6),
    (0x1A7E800, 0x568), (0x17CB800, 0x4F3), (0x1552800, 0x48D), (0x130C000, 0x435),
    (0x10F2000, 0x3E7), (0x0EFF000, 0x3A2), (0x0D2E000, 0x365), (0x0B7C000, 0x32E),
    (0x09E5000, 0x2FC), (0x0867000, 0x2D0), (0x06FF000, 0x2A8), (0x05AB800, 0x283),
    (0x046A000, 0x261), (0x0339800, 0x243), (0x0218800, 0x226), (0x0105800, 0x20B),
]);

const SIGN: u64 = 1 << 63;
const FRACTION: u64 = (1 << 52) - 1;

/// The exponents (as stored) whose reciprocal the table answers: below, the answer is the largest
/// single; from the end on, zero.
pub const RECIPROCAL_FROM: u64 = 895;
pub const RECIPROCAL_END: u64 = 1149;

fn step(at: usize) -> (u64, u64) {
    (STEPS[at] & 0xFFFF_FFFF, STEPS[at] >> 32)
}

/// The rough reciprocal of a number that is not zero or NaN (infinite is fine): a single.
pub fn reciprocal(b: u64) -> u64 {
    let (sign, exp, frac) = (b & SIGN, (b >> 52) & 0x7FF, b & FRACTION);
    if exp < RECIPROCAL_FROM {
        return sign | (f32::MAX as f64).to_bits();
    }
    if exp >= RECIPROCAL_END {
        return sign;
    }
    let (start, slope) = step((frac >> 47) as usize);
    let along = (frac >> 37) & 0x3FF;
    sign | (0x7FD - exp) << 52 | (start - (slope * along + 1) / 2) << 29
}

/// The rough reciprocal square root of a number above zero (infinite is fine).
pub fn root(b: u64) -> u64 {
    let (mut exp, mut frac) = ((b >> 52) as i64, b & FRACTION);
    if exp == 0x7FF {
        return 0;
    }
    if exp == 0 {
        // A denormal: normalised first.
        let shift = frac.leading_zeros() - 11;
        frac = (frac << shift) & FRACTION;
        exp = 1 - shift as i64;
    }
    let even = if exp & 1 == 0 { 16 } else { 0 };
    let (start, slope) = step(ROOT + even + (frac >> 48) as usize);
    let along = (frac >> 37) & 0x7FF;
    (((0xBFC - exp) >> 1) as u64) << 52 | (start - slope * along) << 26
}
