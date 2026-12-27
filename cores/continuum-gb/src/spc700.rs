//! The SPC700, the processor of a Super NES's sound unit, with its three timers and the four
//! ports it hears the console through. A Super Game Boy game can send its own sound program
//! there (`sgb_sound.rs`). Written from the published instruction set; an instruction is run
//! whole and its cycles counted after it.

use serde::{Deserialize, Serialize};

use crate::sdsp::Dsp;

const N: u8 = 0x80;
const V: u8 = 0x40;
const P: u8 = 0x20;
const B: u8 = 0x10;
const H: u8 = 0x08;
const I: u8 = 0x04;
const Z: u8 = 0x02;
const C: u8 = 0x01;

/// Cycles of each instruction (a branch taken costs two more).
#[rustfmt::skip]
const CYCLES: [u8; 256] = [
    2, 8, 4, 5, 3, 4, 3, 6, 2, 6, 5, 4, 5, 4, 6, 8,
    2, 8, 4, 5, 4, 5, 5, 6, 5, 5, 6, 5, 2, 2, 4, 6,
    2, 8, 4, 5, 3, 4, 3, 6, 2, 6, 5, 4, 5, 4, 5, 4,
    2, 8, 4, 5, 4, 5, 5, 6, 5, 5, 6, 5, 2, 2, 3, 8,
    2, 8, 4, 5, 3, 4, 3, 6, 2, 6, 4, 4, 5, 4, 6, 6,
    2, 8, 4, 5, 4, 5, 5, 6, 5, 5, 4, 5, 2, 2, 4, 3,
    2, 8, 4, 5, 3, 4, 3, 6, 2, 6, 4, 4, 5, 4, 5, 5,
    2, 8, 4, 5, 4, 5, 5, 6, 5, 5, 5, 5, 2, 2, 3, 6,
    2, 8, 4, 5, 3, 4, 3, 6, 2, 6, 5, 4, 5, 2, 4, 5,
    2, 8, 4, 5, 4, 5, 5, 6, 5, 5, 5, 5, 2, 2, 12, 5,
    3, 8, 4, 5, 3, 4, 3, 6, 2, 6, 4, 4, 5, 2, 4, 4,
    2, 8, 4, 5, 4, 5, 5, 6, 5, 5, 5, 5, 2, 2, 3, 4,
    3, 8, 4, 5, 4, 5, 4, 7, 2, 5, 6, 4, 5, 2, 4, 9,
    2, 8, 4, 5, 5, 6, 6, 7, 4, 5, 5, 5, 2, 2, 6, 3,
    2, 8, 4, 5, 3, 4, 3, 6, 2, 4, 5, 3, 4, 3, 4, 3,
    2, 8, 4, 5, 4, 5, 5, 6, 3, 4, 5, 4, 2, 2, 4, 3,
];

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Timer {
    /// Cycles into the current step of the timer's own clock.
    part: u8,
    /// Steps into the period.
    steps: u8,
    period: u8,
    /// What the program reads (and clears): periods gone by, 4 bits.
    out: u8,
    on: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Spc {
    pub pc: u16,
    pub a: u8,
    pub x: u8,
    pub y: u8,
    pub sp: u8,
    pub psw: u8,
    /// SLEEP or STOP: nothing wakes it here.
    pub asleep: bool,
    timers: [Timer; 3],
    dsp_reg: u8,
    /// What the console wrote for the program, and what the program wrote for the console.
    pub to_spc: [u8; 4],
    pub from_spc: [u8; 4],
    /// Cycles left over from the last sample.
    ahead: u8,
}

impl Default for Spc {
    fn default() -> Self {
        Spc {
            pc: 0, a: 0, x: 0, y: 0, sp: 0xEF, psw: 0, asleep: false,
            timers: Default::default(), dsp_reg: 0, to_spc: [0; 4], from_spc: [0; 4], ahead: 0,
        }
    }
}

/// The processor with the memory and sound chip it works on, for as long as it runs.
struct Run<'a> {
    c: &'a mut Spc,
    ram: &'a mut [u8],
    dsp: &'a mut Dsp,
}

impl Spc {
    pub fn start(&mut self, at: u16) {
        *self = Spc { pc: at, to_spc: self.to_spc, ..Spc::default() };
    }

    /// Runs until the sound chip's next sample is due: 32 cycles.
    pub fn run_sample(&mut self, ram: &mut [u8], dsp: &mut Dsp) {
        while self.ahead < 32 {
            let cycles = if self.asleep { 32 - self.ahead } else { Run { c: self, ram, dsp }.step() };
            for (i, t) in self.timers.iter_mut().enumerate() {
                t.run(cycles, if i == 2 { 16 } else { 128 });
            }
            self.ahead += cycles;
        }
        self.ahead -= 32;
    }
}

impl Timer {
    fn run(&mut self, cycles: u8, clock: u8) {
        let mut part = self.part + cycles;
        while part >= clock {
            part -= clock;
            if self.on {
                self.steps = self.steps.wrapping_add(1);
                if self.steps == self.period {
                    self.steps = 0;
                    self.out = (self.out + 1) & 0xF;
                }
            }
        }
        self.part = part;
    }
}

impl Run<'_> {
    fn read(&mut self, at: u16) -> u8 {
        match at {
            0xF2 => self.c.dsp_reg,
            0xF3 => self.dsp.read(self.c.dsp_reg),
            0xF4..=0xF7 => self.c.to_spc[usize::from(at - 0xF4)],
            0xFD..=0xFF => std::mem::take(&mut self.c.timers[usize::from(at - 0xFD)].out),
            0xF0 | 0xF1 | 0xFA..=0xFC => 0,
            _ => self.ram[usize::from(at)],
        }
    }

    fn write(&mut self, at: u16, v: u8) {
        match at {
            0xF1 => {
                for (i, t) in self.c.timers.iter_mut().enumerate() {
                    let on = v >> i & 1 != 0;
                    if on && !t.on {
                        (t.steps, t.out) = (0, 0);
                    }
                    t.on = on;
                }
                if v & 0x10 != 0 {
                    self.c.to_spc[..2].fill(0);
                }
                if v & 0x20 != 0 {
                    self.c.to_spc[2..].fill(0);
                }
            }
            0xF2 => self.c.dsp_reg = v,
            0xF3 => {
                if self.c.dsp_reg < 0x80 {
                    self.dsp.write(self.c.dsp_reg, v);
                }
            }
            0xF4..=0xF7 => self.c.from_spc[usize::from(at - 0xF4)] = v,
            0xFA..=0xFC => self.c.timers[usize::from(at - 0xFA)].period = v,
            _ => {}
        }
        // The memory behind the registers takes the write too.
        self.ram[usize::from(at)] = v;
    }

    fn next(&mut self) -> u8 {
        let v = self.ram[usize::from(self.c.pc)];
        self.c.pc = self.c.pc.wrapping_add(1);
        v
    }

    fn next16(&mut self) -> u16 {
        let low = self.next();
        u16::from_le_bytes([low, self.next()])
    }

    /// An address in the direct page.
    fn page(&self, at: u8) -> u16 {
        u16::from(at) | if self.c.psw & P != 0 { 0x100 } else { 0 }
    }

    /// A pointer in the direct page.
    fn pointer(&mut self, at: u8) -> u16 {
        let (low, high) = (self.page(at), self.page(at.wrapping_add(1)));
        let low = self.read(low);
        u16::from_le_bytes([low, self.read(high)])
    }

    fn dp(&mut self) -> u16 {
        let at = self.next();
        self.page(at)
    }

    fn dp_plus(&mut self, by: u8) -> u16 {
        let at = self.next().wrapping_add(by);
        self.page(at)
    }

    fn push(&mut self, v: u8) {
        self.ram[0x100 | usize::from(self.c.sp)] = v;
        self.c.sp = self.c.sp.wrapping_sub(1);
    }

    fn pop(&mut self) -> u8 {
        self.c.sp = self.c.sp.wrapping_add(1);
        self.ram[0x100 | usize::from(self.c.sp)]
    }

    fn push16(&mut self, v: u16) {
        let [low, high] = v.to_le_bytes();
        self.push(high);
        self.push(low);
    }

    fn pop16(&mut self) -> u16 {
        let low = self.pop();
        u16::from_le_bytes([low, self.pop()])
    }

    fn flag(&mut self, f: u8, on: bool) {
        if on { self.c.psw |= f } else { self.c.psw &= !f }
    }

    fn nz(&mut self, v: u8) -> u8 {
        self.flag(Z, v == 0);
        self.flag(N, v & 0x80 != 0);
        v
    }

    fn nz16(&mut self, v: u16) {
        self.flag(Z, v == 0);
        self.flag(N, v & 0x8000 != 0);
    }

    fn carry(&self) -> u8 {
        self.c.psw & C
    }

    fn compare(&mut self, a: u8, b: u8) {
        self.flag(C, a >= b);
        self.nz(a.wrapping_sub(b));
    }

    fn add(&mut self, a: u8, b: u8) -> u8 {
        let c = self.carry();
        let sum = u16::from(a) + u16::from(b) + u16::from(c);
        let r = sum as u8;
        self.flag(C, sum > 0xFF);
        self.flag(H, (a & 0xF) + (b & 0xF) + c > 0xF);
        self.flag(V, !(a ^ b) & (a ^ r) & 0x80 != 0);
        self.nz(r)
    }

    /// The six operations of the regular part of the map, by its row. A comparison gives nothing
    /// to write back.
    fn alu(&mut self, row: u8, a: u8, b: u8) -> Option<u8> {
        Some(match row {
            0 => self.nz(a | b),
            1 => self.nz(a & b),
            2 => self.nz(a ^ b),
            3 => {
                self.compare(a, b);
                return None;
            }
            4 => self.add(a, b),
            _ => self.add(a, !b),
        })
    }

    /// ASL, ROL, LSR, ROR, DEC, INC, by the row of the map.
    fn shift(&mut self, row: u8, v: u8) -> u8 {
        let c = self.carry();
        let r = match row {
            0 | 1 => {
                self.flag(C, v & 0x80 != 0);
                v << 1 | if row == 1 { c } else { 0 }
            }
            2 | 3 => {
                self.flag(C, v & 1 != 0);
                v >> 1 | if row == 3 { c << 7 } else { 0 }
            }
            4 => v.wrapping_sub(1),
            _ => v.wrapping_add(1),
        };
        self.nz(r)
    }

    fn branch(&mut self, yes: bool) -> u8 {
        let by = self.next() as i8;
        if !yes {
            return 0;
        }
        self.c.pc = self.c.pc.wrapping_add(by as u16);
        2
    }

    /// The operand of the bit instructions: 13 bits of address and which bit.
    fn bit(&mut self) -> (u16, u8) {
        let v = self.next16();
        (v & 0x1FFF, 1 << (v >> 13))
    }

    /// One instruction; its cycles.
    fn step(&mut self) -> u8 {
        let op = self.next();
        let mut extra = 0;
        let (row, odd) = (op >> 5, op & 0x10 != 0);
        match (op & 0xF, row) {
            // The regular part: OR, AND, EOR, CMP, ADC, SBC, then storing and loading A.
            (0x4..=0x7, _) => {
                let at = match (op & 0xF, odd) {
                    (4, false) => self.dp(),
                    (4, true) => self.dp_plus(self.c.x),
                    (5, false) => self.next16(),
                    (5, true) => self.next16().wrapping_add(u16::from(self.c.x)),
                    (6, false) => self.page(self.c.x),
                    (6, true) => self.next16().wrapping_add(u16::from(self.c.y)),
                    (_, false) => {
                        let at = self.next().wrapping_add(self.c.x);
                        self.pointer(at)
                    }
                    (_, true) => {
                        let at = self.next();
                        self.pointer(at).wrapping_add(u16::from(self.c.y))
                    }
                };
                match row {
                    6 => self.write(at, self.c.a),
                    7 => {
                        let v = self.read(at);
                        self.c.a = self.nz(v);
                    }
                    _ => {
                        let v = self.read(at);
                        if let Some(r) = self.alu(row, self.c.a, v) {
                            self.c.a = r;
                        }
                    }
                }
            }
            (0x8, 0..=5) if !odd => {
                let v = self.next();
                if let Some(r) = self.alu(row, self.c.a, v) {
                    self.c.a = r;
                }
            }
            // Memory with memory.
            (0x8 | 0x9, 0..=5) => {
                let (from, to) = match (op & 0xF, odd) {
                    (8, _) => {
                        let v = self.next();
                        (v, self.dp())
                    }
                    (_, false) => {
                        let at = self.dp();
                        let v = self.read(at);
                        (v, self.dp())
                    }
                    (_, true) => {
                        let at = self.page(self.c.y);
                        (self.read(at), self.page(self.c.x))
                    }
                };
                let v = self.read(to);
                if let Some(r) = self.alu(row, v, from) {
                    self.write(to, r);
                }
            }
            (0xB | 0xC, 0..=5) => {
                if op & 0xF == 0xC && odd {
                    self.c.a = self.shift(row, self.c.a);
                } else {
                    let at = match (op & 0xF, odd) {
                        (0xB, false) => self.dp(),
                        (0xB, true) => self.dp_plus(self.c.x),
                        _ => self.next16(),
                    };
                    let v = self.read(at);
                    let r = self.shift(row, v);
                    self.write(at, r);
                }
            }
            (0x0, _) if odd => {
                let on = match row {
                    0 | 1 => self.c.psw & N,
                    2 | 3 => self.c.psw & V,
                    4 | 5 => self.c.psw & C,
                    _ => self.c.psw & Z,
                } != 0;
                extra = self.branch(on == (row & 1 != 0));
            }
            (0x0, _) => match row {
                1 => self.flag(P, false),
                2 => self.flag(P, true),
                3 => self.flag(C, false),
                4 => self.flag(C, true),
                5 => self.flag(I, true),
                6 => self.flag(I, false),
                7 => self.flag(V | H, false),
                _ => {} // NOP
            },
            (0x1, _) => {
                let n = usize::from(op >> 4);
                self.push16(self.c.pc);
                self.c.pc = u16::from_le_bytes([self.ram[0xFFDE - 2 * n], self.ram[0xFFDF - 2 * n]]);
            }
            (0x2, _) => {
                let at = self.dp();
                let v = self.read(at);
                self.write(at, if odd { v & !(1 << row) } else { v | 1 << row });
            }
            (0x3, _) => {
                let at = self.dp();
                let v = self.read(at);
                extra = self.branch((v >> row & 1 != 0) != odd);
            }
            _ => extra = self.odd_ones(op),
        }
        CYCLES[usize::from(op)] + extra
    }

    /// The part of the map without a pattern.
    fn odd_ones(&mut self, op: u8) -> u8 {
        let ya = u16::from_le_bytes([self.c.a, self.c.y]);
        match op {
            // One bit of memory and the carry.
            0x0A | 0x2A | 0x4A | 0x6A | 0x8A | 0xAA => {
                let (at, bit) = self.bit();
                let m = self.read(at) & bit != 0;
                let c = self.carry() != 0;
                self.flag(C, match op {
                    0x0A => c || m,
                    0x2A => c || !m,
                    0x4A => c && m,
                    0x6A => c && !m,
                    0x8A => c != m,
                    _ => m,
                });
            }
            0xCA => {
                let (at, bit) = self.bit();
                let v = self.read(at);
                self.write(at, if self.carry() != 0 { v | bit } else { v & !bit });
            }
            0xEA => {
                let (at, bit) = self.bit();
                let v = self.read(at);
                self.write(at, v ^ bit);
            }
            // Sixteen bits: DECW, INCW, CMPW, ADDW, SUBW, MOVW.
            0x1A | 0x3A | 0x5A | 0x7A | 0x9A | 0xBA => {
                let at = self.next();
                let v = self.pointer(at);
                match op {
                    0x1A | 0x3A => {
                        let r = if op == 0x1A { v.wrapping_sub(1) } else { v.wrapping_add(1) };
                        let [low, high] = r.to_le_bytes();
                        let (to, then) = (self.page(at), self.page(at.wrapping_add(1)));
                        self.write(to, low);
                        self.write(then, high);
                        self.nz16(r);
                    }
                    0x5A => {
                        self.flag(C, ya >= v);
                        self.nz16(ya.wrapping_sub(v));
                    }
                    0x7A | 0x9A => {
                        self.flag(C, op == 0x9A);
                        let [low, high] = if op == 0x7A { v } else { !v }.to_le_bytes();
                        self.c.a = self.add(self.c.a, low);
                        self.c.y = self.add(self.c.y, high);
                        let r = u16::from_le_bytes([self.c.a, self.c.y]);
                        self.nz16(r);
                    }
                    _ => {
                        [self.c.a, self.c.y] = v.to_le_bytes();
                        self.nz16(v);
                    }
                }
            }
            0xDA => {
                let at = self.next();
                let (to, then) = (self.page(at), self.page(at.wrapping_add(1)));
                self.write(to, self.c.a);
                self.write(then, self.c.y);
            }
            0x0D => self.push(self.c.psw),
            0x2D => self.push(self.c.a),
            0x4D => self.push(self.c.x),
            0x6D => self.push(self.c.y),
            0x8E => self.c.psw = self.pop(),
            0xAE => self.c.a = self.pop(),
            0xCE => self.c.x = self.pop(),
            0xEE => self.c.y = self.pop(),
            0x1D => self.c.x = self.shift(4, self.c.x),
            0x3D => self.c.x = self.shift(5, self.c.x),
            0xDC => self.c.y = self.shift(4, self.c.y),
            0xFC => self.c.y = self.shift(5, self.c.y),
            0x5D => self.c.x = self.nz(self.c.a),
            0x7D => self.c.a = self.nz(self.c.x),
            0x9D => self.c.x = self.nz(self.c.sp),
            0xBD => self.c.sp = self.c.x,
            0xDD => self.c.a = self.nz(self.c.y),
            0xFD => self.c.y = self.nz(self.c.a),
            // Loading and storing X and Y.
            0x8D | 0xCD | 0xEB | 0xEC | 0xFB | 0xE9 | 0xF8 | 0xF9 => {
                let v = match op {
                    0x8D | 0xCD => self.next(),
                    _ => {
                        let at = match op {
                            0xEB | 0xF8 => self.dp(),
                            0xFB => self.dp_plus(self.c.x),
                            0xF9 => self.dp_plus(self.c.y),
                            _ => self.next16(),
                        };
                        self.read(at)
                    }
                };
                self.nz(v);
                if matches!(op, 0xCD | 0xE9 | 0xF8 | 0xF9) { self.c.x = v } else { self.c.y = v }
            }
            0xC9 | 0xD8 | 0xD9 | 0xCB | 0xCC | 0xDB => {
                let at = match op {
                    0xC9 | 0xCC => self.next16(),
                    0xD8 | 0xCB => self.dp(),
                    0xD9 => self.dp_plus(self.c.y),
                    _ => self.dp_plus(self.c.x),
                };
                let v = if matches!(op, 0xC9 | 0xD8 | 0xD9) { self.c.x } else { self.c.y };
                self.write(at, v);
            }
            0xE8 => {
                let v = self.next();
                self.c.a = self.nz(v);
            }
            0x8F => {
                let v = self.next();
                let at = self.dp();
                self.write(at, v);
            }
            0xFA => {
                let from = self.dp();
                let v = self.read(from);
                let at = self.dp();
                self.write(at, v);
            }
            0xAF => {
                let at = self.page(self.c.x);
                self.write(at, self.c.a);
                self.c.x = self.c.x.wrapping_add(1);
            }
            0xBF => {
                let at = self.page(self.c.x);
                let v = self.read(at);
                self.c.a = self.nz(v);
                self.c.x = self.c.x.wrapping_add(1);
            }
            // Comparing X and Y.
            0xC8 | 0x1E | 0x3E | 0xAD | 0x5E | 0x7E => {
                let v = match op {
                    0xC8 | 0xAD => self.next(),
                    _ => {
                        let at = if matches!(op, 0x3E | 0x7E) { self.dp() } else { self.next16() };
                        self.read(at)
                    }
                };
                let r = if matches!(op, 0xC8 | 0x1E | 0x3E) { self.c.x } else { self.c.y };
                self.compare(r, v);
            }
            // TSET1 and TCLR1: the flags are of A less the memory.
            0x0E | 0x4E => {
                let at = self.next16();
                let v = self.read(at);
                self.nz(self.c.a.wrapping_sub(v));
                self.write(at, if op == 0x0E { v | self.c.a } else { v & !self.c.a });
            }
            0x2E | 0xDE => {
                let at = if op == 0x2E { self.dp() } else { self.dp_plus(self.c.x) };
                let v = self.read(at);
                return self.branch(v != self.c.a);
            }
            0x6E => {
                let at = self.dp();
                let v = self.read(at).wrapping_sub(1);
                self.write(at, v);
                return self.branch(v != 0);
            }
            0xFE => {
                self.c.y = self.c.y.wrapping_sub(1);
                return self.branch(self.c.y != 0);
            }
            0x2F => {
                // Its two extra cycles are in the table.
                self.branch(true);
            }
            0x0F => {
                self.push16(self.c.pc);
                self.push(self.c.psw);
                self.flag(B, true);
                self.flag(I, false);
                self.c.pc = u16::from_le_bytes([self.ram[0xFFDE], self.ram[0xFFDF]]);
            }
            0x1F => {
                let at = self.next16().wrapping_add(u16::from(self.c.x));
                let low = self.read(at);
                self.c.pc = u16::from_le_bytes([low, self.read(at.wrapping_add(1))]);
            }
            0x3F => {
                let to = self.next16();
                self.push16(self.c.pc);
                self.c.pc = to;
            }
            0x4F => {
                let to = 0xFF00 | u16::from(self.next());
                self.push16(self.c.pc);
                self.c.pc = to;
            }
            0x5F => self.c.pc = self.next16(),
            0x6F => self.c.pc = self.pop16(),
            0x7F => {
                self.c.psw = self.pop();
                self.c.pc = self.pop16();
            }
            0x9E => self.divide(ya),
            0xCF => {
                let r = u16::from(self.c.y) * u16::from(self.c.a);
                [self.c.a, self.c.y] = r.to_le_bytes();
                self.nz(self.c.y);
            }
            0x9F => {
                self.c.a = self.nz(self.c.a.rotate_left(4));
            }
            0xDF => {
                if self.carry() != 0 || self.c.a > 0x99 {
                    self.c.a = self.c.a.wrapping_add(0x60);
                    self.flag(C, true);
                }
                if self.c.psw & H != 0 || self.c.a & 0xF > 9 {
                    self.c.a = self.c.a.wrapping_add(6);
                }
                self.nz(self.c.a);
            }
            0xBE => {
                if self.carry() == 0 || self.c.a > 0x99 {
                    self.c.a = self.c.a.wrapping_sub(0x60);
                    self.flag(C, false);
                }
                if self.c.psw & H == 0 || self.c.a & 0xF > 9 {
                    self.c.a = self.c.a.wrapping_sub(6);
                }
                self.nz(self.c.a);
            }
            0xED => self.c.psw ^= C,
            _ => self.c.asleep = true, // SLEEP and STOP
        }
        0
    }

    /// DIV YA,X. A quotient past 9 bits comes out as the divider's own shifting leaves it.
    fn divide(&mut self, ya: u16) {
        let x = u32::from(self.c.x);
        let ya = u32::from(ya);
        self.flag(H, self.c.x & 0xF <= self.c.y & 0xF);
        self.flag(V, self.c.y >= self.c.x);
        if u32::from(self.c.y) < x << 1 {
            self.c.a = (ya / x) as u8;
            self.c.y = (ya % x) as u8;
        } else {
            let over = ya - (x << 9);
            self.c.a = (255 - over / (256 - x)) as u8;
            self.c.y = (x + over % (256 - x)) as u8;
        }
        self.nz(self.c.a);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs a program at $0400 until it sleeps; the machine and its memory.
    fn run(code: &[u8], set: impl FnOnce(&mut Spc, &mut [u8])) -> (Spc, Vec<u8>) {
        let mut ram = vec![0u8; 0x10000];
        ram[0x400..0x400 + code.len()].copy_from_slice(code);
        ram[0x400 + code.len()] = 0xFF;
        let (mut c, mut dsp) = (Spc::default(), Dsp::default());
        c.start(0x400);
        set(&mut c, &mut ram);
        for _ in 0..10_000 {
            if c.asleep {
                return (c, ram);
            }
            c.run_sample(&mut ram, &mut dsp);
        }
        panic!("never got to the end");
    }

    #[test]
    fn sums_and_their_flags() {
        // MOV A,#$7F / CLRC / ADC A,#1
        let (c, _) = run(&[0xE8, 0x7F, 0x60, 0x88, 0x01], |_, _| {});
        assert_eq!((c.a, c.psw), (0x80, N | V | H));
        // SETC / MOV A,#$10 / SBC A,#$20: a borrow
        let (c, _) = run(&[0x80, 0xE8, 0x10, 0xA8, 0x20], |_, _| {});
        assert_eq!((c.a, c.psw), (0xF0, N | H));
        // ADDW YA,$10 and SUBW YA,$10
        let words = |c: &mut Spc, m: &mut [u8]| {
            (c.y, c.a) = (0x12, 0xFF);
            (m[0x10], m[0x11]) = (0x01, 0x01);
        };
        let (c, _) = run(&[0x7A, 0x10], words);
        assert_eq!((c.y, c.a, c.psw), (0x14, 0x00, 0));
        let (c, _) = run(&[0x9A, 0x10], words);
        assert_eq!((c.y, c.a, c.psw & C), (0x11, 0xFE, C));
        // CMP $10,#$05 with 4 there: less, so no carry, and nothing written.
        let (c, m) = run(&[0x78, 0x05, 0x10], |_, m| m[0x10] = 4);
        assert_eq!((m[0x10], c.psw & (C | N)), (4, N));
        // Decimal: 19 + 28 = 47
        let (c, _) = run(&[0xE8, 0x19, 0x60, 0x88, 0x28, 0xDF], |_, _| {});
        assert_eq!(c.a, 0x47);
    }

    #[test]
    fn multiplying_and_dividing() {
        let (c, _) = run(&[0xCF], |c, _| (c.y, c.a) = (0x34, 0x12));
        assert_eq!((c.y, c.a), (0x03, 0xA8));
        let (c, _) = run(&[0x9E], |c, _| (c.y, c.a, c.x) = (0x01, 0x05, 0x10));
        assert_eq!((c.a, c.y), (0x10, 0x05));
    }

    #[test]
    fn every_way_to_reach_memory() {
        let set = |c: &mut Spc, m: &mut [u8]| {
            (c.x, c.y) = (2, 3);
            for (at, v) in [(0x10, 1u8), (0x12, 2), (0x02, 3), (0x1234, 4), (0x1236, 5), (0x1237, 6), (0x2003, 7), (0x2100, 8)] {
                m[at] = v;
            }
            (m[0x20], m[0x21], m[0x32], m[0x33]) = (0x00, 0x20, 0x00, 0x21);
        };
        for (code, v) in [
            (&[0xE4, 0x10][..], 1),
            (&[0xF4, 0x10], 2),
            (&[0xE6], 3),
            (&[0xE5, 0x34, 0x12], 4),
            (&[0xF5, 0x34, 0x12], 5),
            (&[0xF6, 0x34, 0x12], 6),
            (&[0xF7, 0x20], 7),
            (&[0xE7, 0x30], 8),
        ] {
            assert_eq!(run(code, set).0.a, v, "{code:02X?}");
        }
        // SETP moves the direct page to $0100.
        assert_eq!(run(&[0x40, 0xE4, 0x10], |_, m| m[0x110] = 9).0.a, 9);
        // MOV $11,$10 and MOV $11,#5, OR $11,$10
        let (_, m) = run(&[0xFA, 0x10, 0x11, 0x8F, 0x06, 0x12, 0x09, 0x10, 0x12], |_, m| m[0x10] = 0x41);
        assert_eq!((m[0x11], m[0x12]), (0x41, 0x47));
    }

    #[test]
    fn calls_branches_and_bits() {
        // CALL $0500 / SLEEP; there: INC X / DBNZ $10,-3 / RET. Also SET1, CLR1, BBS, MOV1.
        let (c, _) = run(&[0x3F, 0x00, 0x05], |_, m| {
            m[0x10] = 5;
            m[0x500..0x505].copy_from_slice(&[0x3D, 0x6E, 0x10, 0xFC, 0x6F]);
        });
        assert_eq!((c.x, c.sp), (5, 0xEF));
        let (_, m) = run(&[0x62, 0x10, 0x12, 0x11, 0x63, 0x10, 0x02, 0x3D, 0x3D, 0xAA, 0x10, 0x60, 0xCA, 0x12, 0x20, 0xD8, 0x13], |_, m| m[0x11] = 0xFF);
        assert_eq!((m[0x10], m[0x11], m[0x12], m[0x13]), (0x08, 0xFE, 0x02, 0), "bit 3 set, bit 0 cleared, bit 3 copied to bit 1, BBS jumped");
        // TCALL 0 goes through $FFDE.
        let (c, _) = run(&[0x01], |_, m| {
            (m[0xFFDE], m[0xFFDF]) = (0x00, 0x05);
            (m[0x500], m[0x501]) = (0x3D, 0x6F);
        });
        assert_eq!(c.x, 1);
    }

    #[test]
    fn a_timer_counts() {
        // Timer 0 at 8 steps (1 ms): MOV $FA,#8 / MOV $F1,#1 / wait: MOV A,$FD / BEQ wait / INC X / CMP X,#10 / BNE wait
        let code = [0x8F, 8, 0xFA, 0x8F, 1, 0xF1, 0xE4, 0xFD, 0xF0, 0xFC, 0x3D, 0xC8, 10, 0xD0, 0xF7];
        let mut ram = vec![0u8; 0x10000];
        ram[0x400..0x40F].copy_from_slice(&code);
        ram[0x40F] = 0xFF;
        let (mut c, mut dsp) = (Spc::default(), Dsp::default());
        c.start(0x400);
        let mut samples = 0;
        while !c.asleep {
            c.run_sample(&mut ram, &mut dsp);
            samples += 1;
        }
        assert!((315..=325).contains(&samples), "10 ms is 320 samples: {samples}");
    }
}
