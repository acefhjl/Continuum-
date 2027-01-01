//! Gecko codes, run the way the code handler on the console runs them (its source, MIT licence,
//! by Nuke, brkirch, Y.S, Kenobi and gamemasterplc, is what this follows, quirks included).
//!
//! The list of codes lives in the game's memory where the console's handler keeps it, in the
//! part below 0x80003000 that games leave alone: codes put branches into it (C2), run it (C0),
//! point at it (4E) and count in it (A8). The handler itself is here, outside the game.
//!
//! Every code starts with the base address and the pointer at 0x80000000 and nothing skipped,
//! whatever the one before it left behind. The sixteen numbered registers are shared.

use super::{Line, Memory};
use crate::bus::Bus;
use crate::cpu::{Cpu, MSR_DR, MSR_EE, MSR_FP, MSR_IR};
use crate::hw::Hw;

const HOME: u32 = 0x8000_1800;
const END: u32 = 0x8000_3000;
/// The sixteen registers, then the sixteen repeat blocks (an address and a count each).
const REGS: u32 = HOME + 8;
const BLOCKS: u32 = REGS + 0x40;
/// The codes, after the two words that start every list.
const LIST: u32 = BLOCKS + 0x80;
const MAGIC: u32 = 0x00D0_C0DE;
/// How many lines one code may run per picture: a loop that never ends must not stop the app.
const MOST_LINES: u32 = 100_000;
/// How many instructions a C0 code may run per picture.
const MOST_INSTRUCTIONS: u32 = 2_000_000;

/// Whether plain numbers can be a Gecko code: every line is a kind the handler knows, in the
/// form its makers' list gives, with its data all there. Most Action Replay codes fail this, and
/// the two habits that gave away the rest (in 2,900 published codes, never seen in a Gecko one):
/// a repeated write spread over more than 256 KB, and a 16-bit condition before plain writes
/// that nothing ends.
pub fn reads_as_gecko(lines: &[Line]) -> bool {
    let mut pointer = false;
    let (mut open, mut plain) = (false, true);
    let mut at = 0;
    while let Some(&(word, value)) = lines.get(at) {
        at += 1;
        let (kind, sub) = (word >> 29, (word >> 25) & 7);
        let only = |bits: u32| word & 0x01FF_FFFF & !bits == 0;
        let digit = (word >> 20) & 0xF;
        if word == 0 || (kind != 7 && word & 0x1000_0000 != 0 && !pointer) {
            return false;
        }
        let mut data = 0;
        let fine = match (kind, sub) {
            (0, 0) => value & 0xFF00 == 0,
            (0, 1) => word & 1 == 0,
            (0, 2) => word & 3 == 0,
            (0, 3) => {
                data = value.div_ceil(8);
                value > 0
            }
            (0, 4) => {
                data = 1;
                lines.get(at).is_some_and(|l| l.0 >> 28 <= 2 && (l.0 >> 16 & 0xFFF) * (l.0 & 0xFFFF) <= 0x4_0000)
            }
            (1, _) => true,
            (2, 0 | 1 | 4 | 5) => only(0x0011_100F),
            (2, 2 | 6) => only(0x0001_100F),
            (2, 3 | 7) => only(0xFFFF) && value == 0,
            (3, 0) => only(0xFFFF) && value < 16,
            (3, 1) => only(0) && value < 16,
            (3, 2..=4) => only(0x0030_FFFF) && value < 16,
            (4, 0) => only(0x0011_000F),
            (4, 1) => only(0x0031_000F) && digit < 3,
            (4, 2) => only(0x0031_FFFF) && digit < 3,
            (4, 3) => only(0x00F3_000F) && digit < 11,
            (4, 4) => only(0x00F3_000F) && digit < 11 && value < 16,
            (4, 5 | 6) => true,
            (5, 0..=3) => value & 0x00FF_0000 == 0,
            (5, _) => true,
            (6, 0..=2) => {
                data = value;
                value > 0 && (sub != 0 || only(0))
            }
            (6, 3) => super::place(value | 0x8000_0000, 4).is_some(),
            (6, 6) => only(0),
            (6, 7) => only(1),
            (7, _) if word & 0x1000_0000 == 0 => sub < 2,
            (7, 0) => true,
            (7, 1 | 2) => {
                data = value & 0xFF;
                true
            }
            (7, 3) => {
                data = word & 0xFF;
                true
            }
            _ => false,
        };
        if !fine || data as usize > lines.len() - at {
            return false;
        }
        at += data as usize;
        open |= kind == 1 && sub >= 4;
        plain &= kind < 2;
        pointer |= matches!((kind, sub), (2, 4..=7) | (7, 2 | 3)) || (kind == 7 && value & 0xFFFF != 0);
    }
    !(open && plain)
}

struct Entry {
    start: u32,
    end: u32,
    /// Its own instructions crashed or never came back: it stays off.
    broken: bool,
}

/// The codes in the game's memory.
#[derive(Default)]
pub struct List {
    codes: Vec<Entry>,
}

impl List {
    /// Writes the codes into the game's memory. One that doesn't fit is left out, and the log
    /// says so.
    pub(super) fn write<'a>(hw: &mut Hw, codes: impl Iterator<Item = &'a [Line]>, log: &mut Vec<String>) -> List {
        let mut out = Vec::new();
        let mut list = List::default();
        for (k, lines) in codes.enumerate() {
            let start = LIST + 8 + out.len() as u32;
            let end = start + 8 * lines.len() as u32;
            // Room for the line that ends the list.
            if end + 8 > END {
                log.push(format!("Gecko code {} does not fit: all of them together can have {} lines", k + 1, (END - LIST) / 8 - 2));
                continue;
            }
            out.extend(lines.iter().flat_map(|(a, v)| [a.to_be_bytes(), v.to_be_bytes()]).flatten());
            list.codes.push(Entry { start, end, broken: false });
        }
        if !list.codes.is_empty() {
            out.extend([0xF0, 0, 0, 0, 0, 0, 0, 0]);
            let first = list.codes[0].start - 8;
            hw.dma_write(HOME, &vec![0; (LIST - HOME) as usize]);
            hw.dma_write(first, &[MAGIC.to_be_bytes(), MAGIC.to_be_bytes()].concat());
            hw.dma_write(first + 8, &out);
        }
        list
    }

    /// Whether the game wrote over the list (or cleared its memory).
    pub(super) fn lost(&self, hw: &mut Hw) -> bool {
        !self.codes.is_empty() && (hw.read32(LIST & 0x0FFF_FFFF), hw.read32((LIST + 4) & 0x0FFF_FFFF)) != (MAGIC, MAGIC)
    }

    /// Whether the game is in the middle of a code's own instructions.
    pub(super) fn in_use(&self, cpu: &Cpu) -> bool {
        [cpu.pc, cpu.lr, cpu.srr0].iter().any(|a| (HOME..END).contains(&(a & 0x0FFF_FFFF | 0x8000_0000)))
            && !self.codes.is_empty()
    }

    /// Runs every code once. Returns the processor time their own instructions took.
    pub(super) fn run(&mut self, cpu: &mut Cpu, mem: &mut Memory, log: &mut Vec<String>) -> u64 {
        let from = cpu.cycles;
        for (k, code) in self.codes.iter_mut().enumerate() {
            if !code.broken && !run(code.start, code.end, cpu, mem) {
                code.broken = true;
                log.push(format!("Gecko code {} stopped the processor or never ended, and is off now", k + 1));
            }
        }
        cpu.cycles - from
    }
}

/// A number's low 16 bits with their sign.
fn short(v: u32) -> u32 {
    v as i16 as u32
}

/// Runs the code from `next` to `end` once. False when it can't be trusted to run again.
fn run(mut next: u32, end: u32, cpu: &mut Cpu, mem: &mut Memory) -> bool {
    // The base address and the pointer.
    let (mut ba, mut po) = (0x8000_0000u32, 0x8000_0000u32);
    // The conditions so far, one bit each, the newest lowest: 1 = false, so lines are skipped.
    let mut skip = 0u32;
    for _ in 0..MOST_LINES {
        if !(HOME..end).contains(&next) {
            return true;
        }
        let here = next;
        let (word, value) = (mem.read(here, 4), mem.read(here + 4, 4));
        next += 8;
        let (kind, sub) = (word >> 29, (word >> 25) & 7);
        let pointed = word & 0x1000_0000 != 0;
        let low = word & 0x01FF_FFFF;
        let base = if pointed { po } else { ba & 0xFE00_0000 };
        let addr = base.wrapping_add(low);
        let run = skip & 1 == 0;
        let reg = |n: u32| REGS + 4 * (n & 15);
        let block = BLOCKS + 8 * (value & 15);
        let past = |lines: u32| next.wrapping_add(lines.wrapping_mul(8));
        match kind {
            0 => match sub {
                3 => {
                    for k in 0..if run { value } else { 0 } {
                        let b = mem.read(next.wrapping_add(k), 1);
                        mem.write(addr.wrapping_add(k), 1, b);
                    }
                    next = next.wrapping_add(value).wrapping_add(7) & !7;
                }
                4.. => {
                    let (how, step) = (mem.read(next, 4), mem.read(next + 4, 4));
                    next += 8;
                    if run {
                        let n = [1, 2, 4][(how >> 28).min(2) as usize];
                        for k in 0..=(how >> 16) & 0xFFF {
                            let v = value.wrapping_add(step.wrapping_mul(k));
                            mem.write(addr.wrapping_add((how & 0xFFFF) * k), n, v & u32::MAX >> (32 - 8 * n));
                        }
                    }
                }
                _ if !run => {}
                2 => mem.write(addr & !3, 4, value),
                _ => {
                    let n = sub + 1;
                    for k in 0..=value >> 16 {
                        mem.write(addr.wrapping_add(k * n), n, value & u32::MAX >> (32 - 8 * n));
                    }
                }
            },
            2 if run => {
                let n = mem.read(reg(word), 4);
                let mut v = value.wrapping_add(if word & 0x1000 != 0 { n } else { 0 });
                let on_base = word & 0x1_0000 != 0;
                let own = if sub < 4 { ba } else { po };
                match sub & 3 {
                    2 => {
                        mem.write(base.wrapping_add(v), 4, own);
                        continue;
                    }
                    3 => v = next.wrapping_add(short(word)),
                    s => {
                        if on_base {
                            v = v.wrapping_add(base);
                        }
                        if s == 0 {
                            v = mem.read(v, 4);
                        }
                        if word & 0x10_0000 != 0 {
                            v = v.wrapping_add(own);
                        }
                    }
                }
                *(if sub < 4 { &mut ba } else { &mut po }) = v;
            }
            3 => match sub {
                0 if run => {
                    mem.put_own(block, next);
                    mem.put_own(block + 4, word & 0xFFFF);
                }
                1 if run => {
                    let left = mem.read(block + 4, 4);
                    if left > 0 {
                        mem.put_own(block + 4, left - 1);
                        next = mem.read(block, 4);
                    }
                }
                2.. => {
                    // When: lines run, lines are skipped, always.
                    let go = match (word >> 20) & 3 {
                        0 => run,
                        1 => !run,
                        _ => true,
                    };
                    if go {
                        if sub == 2 {
                            next = mem.read(block, 4);
                        } else {
                            if sub >= 4 {
                                mem.put_own(block, next);
                            }
                            next = past(short(word));
                        }
                    }
                }
                _ => {}
            },
            4 if run => {
                let size = ((word >> 20) & 3).min(2);
                let n = 1 << size;
                let all = u32::MAX >> (32 - 8 * n);
                let on_base = word & 0x1_0000 != 0;
                let at = value.wrapping_add(if on_base { base } else { 0 });
                let own = mem.read(reg(word), 4);
                match sub {
                    0 => mem.put_own(reg(word), at.wrapping_add(if word & 0x10_0000 != 0 { own } else { 0 })),
                    1 => {
                        let v = mem.read(at, n);
                        mem.put_own(reg(word), v);
                    }
                    2 => {
                        for k in 0..=(word >> 4) & 0xFFF {
                            mem.write(at.wrapping_add(k * n), n, own & all);
                        }
                    }
                    3 | 4 => {
                        // The first number: the register, or what it points at, where the answer
                        // goes too. The second: the value, or a register, or what those point at.
                        let to = if on_base { own } else { reg(word) };
                        let mut second = if sub == 3 { value } else { mem.read(reg(value), 4) };
                        if word & 0x2_0000 != 0 {
                            second = mem.read(if sub == 3 { second.wrapping_add(base) } else { second }, 4);
                        }
                        let first = mem.read(to, 4);
                        // A NaN comes out as PowerPC has it, whatever this phone's processor does.
                        let float = |f: fn(f32, f32) -> f32| {
                            let (a, b) = (f32::from_bits(second), f32::from_bits(first));
                            let r = f(a, b);
                            match (a.is_nan(), b.is_nan(), r.is_nan()) {
                                (true, ..) => second | 0x0040_0000,
                                (_, true, _) => first | 0x0040_0000,
                                (.., true) => 0x7FC0_0000,
                                _ => r.to_bits(),
                            }
                        };
                        let by = first & 63;
                        let answer = match (word >> 20) & 15 {
                            0 => second.wrapping_add(first),
                            1 => second.wrapping_mul(first),
                            2 => second | first,
                            3 => second & first,
                            4 => second ^ first,
                            5 => second.checked_shl(by).unwrap_or(0),
                            6 => second.checked_shr(by).unwrap_or(0),
                            7 => second.rotate_left(first & 31),
                            8 => (second as i32 >> by.min(31)) as u32,
                            9 => float(|a, b| a + b),
                            10 => float(|a, b| a * b),
                            _ => continue,
                        };
                        if on_base {
                            mem.write(to, 4, answer);
                        } else {
                            mem.put_own(to, answer);
                        }
                    }
                    _ => {
                        let mut end_of = |n: u32| if n & 15 == 15 { base } else { mem.read(reg(n), 4) };
                        let (mut from, mut to) = (end_of(word >> 4), end_of(word));
                        *(if sub == 5 { &mut to } else { &mut from }) = if sub == 5 { to } else { from }.wrapping_add(value);
                        for k in 0..(word >> 8) & 0xFFFF {
                            let b = mem.read(from.wrapping_add(k), 1);
                            mem.write(to.wrapping_add(k), 1, b);
                        }
                    }
                }
            }
            // The conditions: 2x compares memory with a value, Ax registers or a counter, CE the
            // base address or the pointer with a range.
            1 | 5 | 6 if kind != 6 || matches!(sub, 4 | 5 | 7) => {
                if word & 1 != 0 {
                    // First the end of the one before.
                    skip >>= 1;
                }
                let run = skip & 1 == 0;
                skip = skip << 1 | (skip & 1);
                let compare = |a: u32, b: u32| match sub & 3 {
                    0 => a == b,
                    1 => a != b,
                    2 => a > b,
                    _ => a < b,
                };
                let masked = |v: u32| v & !(value >> 16) & 0xFFFF;
                let mut yes = true;
                if run {
                    yes = match (kind, sub) {
                        (6, _) => (value >> 16..value & 0xFFFF).contains(&(base >> 16)),
                        (1, 0..=3) => compare(mem.read(addr & !3, 4), value),
                        (1, _) => compare(masked(mem.read(addr & !1, 2)), value & 0xFFFF),
                        (_, 0..=3) => {
                            let mut side = |n: u32| {
                                let at = if n & 15 == 15 { addr & !1 } else { mem.read(reg(n), 4) };
                                mem.read(at, 2) & !value & 0xFFFF
                            };
                            let (first, second) = (side(value >> 28), side(value >> 24));
                            compare(second, first)
                        }
                        _ => compare(masked(word >> 4), value & 0xFFFF),
                    };
                    skip |= !yes as u32;
                }
                if kind == 5 && sub >= 4 {
                    // The counter in the line itself: one more, or back to 0 when its lines
                    // aren't reached (or, if asked, once it has got there).
                    let back = !run || (word & 8 != 0 && yes);
                    let count = if back { 0 } else { word.wrapping_add(0x10) & 0x000F_FFF0 };
                    mem.put_own(here, word & !0x000F_FFF0 | count);
                }
            }
            6 => match sub {
                0 => {
                    if run && !call(next, ba, po, cpu, mem) {
                        return false;
                    }
                    next = past(value);
                }
                1 | 2 => {
                    if run {
                        hook(addr, next, value, mem);
                    }
                    next = past(value);
                }
                3 if run => {
                    let at = addr & !3;
                    mem.write_hook(at, branch(at, value) | (word & 1));
                }
                6 => {
                    // On and off by turns, each time its lines are reached again.
                    let mut v = value;
                    if (v >> 1 ^ 1) & 1 != skip & 1 {
                        v = v & !2 | (!skip & 1) << 1;
                        if v & 2 != 0 {
                            v ^= 1;
                        }
                        mem.put_own(here + 4, v);
                    }
                    skip = skip & !1 | v & 1;
                }
                _ => {}
            },
            7 if !pointed => {
                if sub == 0 {
                    skip = 0;
                } else {
                    skip = skip.checked_shr(word & 31).unwrap_or(0);
                    // Else: the other way round, unless the lines around it are skipped too.
                    if skip & 2 == 0 {
                        skip ^= (word >> 20) & 1;
                    }
                }
                if value >> 16 != 0 {
                    ba = value & 0xFFFF_0000;
                }
                if value & 0xFFFF != 0 {
                    po = value << 16;
                }
            }
            7 => match sub {
                1 | 2 => {
                    // A hook that first makes sure the code around it is the one it was made for.
                    let lines = value & 0xFF;
                    let base = if sub == 1 { ba & 0xFE00_0000 } else { po };
                    let at = base.wrapping_add(low);
                    if run {
                        let count = (value >> 24) as i8 as i32;
                        let from = (at & !3).wrapping_add_signed(if count < 0 { 2 * count } else { 4 });
                        let sum = (0..count.unsigned_abs()).fold(0, |x, k| x ^ mem.read(from.wrapping_add(2 * k), 2));
                        if sum == (value >> 8) & 0xFFFF {
                            hook(at, next, lines, mem);
                        }
                    }
                    next = past(lines);
                }
                3 => {
                    // Finds the pointer by what is there, once.
                    let lines = word & 0xFF;
                    let run = skip & 1 == 0;
                    skip = skip << 1 | (skip & 1);
                    if run {
                        match word & 0x300 {
                            0 => match find(next, lines * 2, value, mem) {
                                Some(at) => {
                                    mem.put_own(here, word | 0x300);
                                    mem.put_own(here + 4, at);
                                    po = at;
                                }
                                None => {
                                    mem.put_own(here, word | 0x100);
                                    skip |= 1;
                                }
                            },
                            0x100 => skip |= 1,
                            _ => po = value,
                        }
                    }
                    next = past(lines);
                }
                _ => return true,
            },
            _ => {}
        }
    }
    false
}

/// `b` from one address to another.
fn branch(from: u32, to: u32) -> u32 {
    0x4800_0000 | (to & !3).wrapping_sub(from) & 0x03FF_FFFC
}

/// C2: the game's instruction at `at` leads to the code's own at `code` (`lines` of two), whose
/// last word leads back to the one after.
fn hook(at: u32, code: u32, lines: u32, mem: &mut Memory) {
    let at = at & !3;
    if lines == 0 || super::place(at, 4).is_none() {
        return;
    }
    let last = code.wrapping_add(lines.wrapping_mul(8)).wrapping_sub(4);
    if (code..END).contains(&last) {
        mem.put_own(last, branch(last, at + 4));
        mem.write_hook(at, branch(at, code));
    }
}

/// Where the `words` at `what` are in the game's memory, looked for from the first half of
/// `range` to the second (the top halves of two addresses).
fn find(what: u32, words: u32, range: u32, mem: &mut Memory) -> Option<u32> {
    let what: Vec<u8> = (0..4 * words).map(|k| mem.read(what + k, 1) as u8).collect();
    let mut from = range & 0xFFFF_0000;
    if from == 0x8000_0000 {
        // Not the list itself.
        from = END;
    }
    let (from, to) = (super::place(from, 0)? as usize, super::place(range << 16, 0)? as usize);
    let at = mem.hw.mem1.get(from..to)?.chunks_exact(4).enumerate().map(|(k, _)| from + 4 * k).find(|&at| at + what.len() <= to && mem.hw.mem1[at..at + what.len()] == what[..])?;
    Some(0x8000_0000 | at as u32)
}

/// C0: runs the code's own instructions at `code` until they return, with interrupts off, and
/// puts every register back. False when they crash or take far too long.
fn call(code: u32, ba: u32, po: u32, cpu: &mut Cpu, mem: &mut Memory) -> bool {
    if cpu.msr & (MSR_IR | MSR_DR) != MSR_IR | MSR_DR {
        // The game is in the first instructions of an interrupt: not now.
        return true;
    }
    let own = (cpu.gpr, cpu.ps0, cpu.ps1, cpu.gqr);
    let (cr, xer, lr, ctr, fpscr) = (cpu.cr, cpu.xer, cpu.lr, cpu.ctr, cpu.fpscr);
    let (msr, pc, srr0, srr1, reserve) = (cpu.msr, cpu.pc, cpu.srr0, cpu.srr1, cpu.reserve);
    let taken: u64 = cpu.exceptions.iter().sum();
    cpu.msr = msr & !MSR_EE | MSR_FP;
    cpu.gpr[1] = (cpu.gpr[1] & !7).wrapping_sub(0x100);
    (cpu.gpr[6], cpu.gpr[7], cpu.gpr[8]) = (ba, REGS, 0);
    (cpu.gpr[15], cpu.gpr[16], cpu.gpr[31]) = (code, po, 0x8000_0000);
    cpu.lr = HOME;
    cpu.pc = code;
    let mut fine = false;
    for _ in 0..MOST_INSTRUCTIONS {
        if cpu.pc == HOME {
            fine = true;
            break;
        }
        cpu.step(&mut *mem.hw);
        if cpu.exceptions.iter().sum::<u64>() != taken {
            break;
        }
    }
    (cpu.gpr, cpu.ps0, cpu.ps1, cpu.gqr) = own;
    (cpu.cr, cpu.xer, cpu.lr, cpu.ctr, cpu.fpscr) = (cr, xer, lr, ctr, fpscr);
    (cpu.msr, cpu.pc, cpu.srr0, cpu.srr1, cpu.reserve) = (msr, pc, srr0, srr1, reserve);
    fine
}
