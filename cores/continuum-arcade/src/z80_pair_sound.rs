//! The sound boards of Time Pilot, Pooyan, 1942 and Bomb Jack (`z80_pair`): a Z80 of its own, two or three
//! AY-3-8910s, and a latch or two the main board leaves its commands in.
//!
//! - **Time Pilot and Pooyan** (Konami): 1.79 MHz (14.318 MHz / 8). The first AY's port A reads the command
//!   and its port B a counter on the Z80's clock. Each channel has two capacitors a write to 8000h-FFFFh
//!   switches in, the address being the data. The command's interrupt waits until it is taken.
//! - **1942** (Capcom): 3 MHz, the AYs at half that. Two latches, an interrupt four times a frame (from the
//!   main board's timing PROM), and a reset line the main board holds.
//! - **Bomb Jack** (Tehkan): 3 MHz, three AYs at half that on the Z80's I/O ports. An NMI at VBLANK; reading
//!   the latch empties it.
//!
//! The main board hands over what it did in time order, each with the moment in this Z80's own cycles, and
//! then this board runs to the end of the frame. A command reaches a read that comes at that moment or later.
//!
//! The Z80, the latches and the AYs are exact. The circuits after the AYs are models: Konami's filters as
//! MAME has them (one RC stage a channel), 1942's resistors and coupling capacitors from its schematic.

use std::collections::VecDeque;

use serde::{Deserialize, Serialize};

use crate::ay8910::{self, Ay8910};
use crate::konami_sound::level_resistance;
use crate::z80::{Bus, Z80};

pub const SAMPLE_RATE: u32 = 48_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    Konami,
    Capcom,
    Tehkan,
}

impl Kind {
    pub const fn cpu_hz(self) -> u32 {
        match self {
            Kind::Konami => 1_789_772,
            Kind::Capcom | Kind::Tehkan => 3_000_000,
        }
    }

    /// Z80 cycles to one step of the AYs (eight of their own clocks).
    const fn cycles_per_tick(self) -> u64 {
        match self {
            Kind::Konami => 8,
            Kind::Capcom | Kind::Tehkan => 16,
        }
    }

    const fn chips(self) -> usize {
        if matches!(self, Kind::Tehkan) { 3 } else { 2 }
    }

    const fn rom_size(self) -> usize {
        if matches!(self, Kind::Konami) { 0x3000 } else { 0x4000 }
    }

    const fn ram_size(self) -> usize {
        if matches!(self, Kind::Konami) { 0x400 } else { 0x800 }
    }
}

/// Something the main board did.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Event {
    /// A byte written to command latch 0 or 1.
    Latch(u8, u8),
    /// An interrupt that waits until it is taken.
    Irq,
    Nmi,
    /// The Z80's reset line, held or let go.
    Hold(bool),
    /// The amplifier's mute.
    Mute(bool),
    /// The watchdog reset the whole machine.
    Reset,
}

/// The AY's output above silence at each level, full volume 1, for a fixed amplitude and for the envelope, into
/// 1 kohm: the AY's output transistors as MAME fitted them to a real chip (the same numbers as Jump Bug's).
const LEVELS: [[i16; 16]; 2] = [
    [0, 112, 145, 189, 258, 358, 480, 780, 963, 1576, 2182, 2898, 3872, 4905, 6492, 8192],
    [0, 74, 108, 153, 221, 321, 444, 746, 929, 1546, 2154, 2873, 3852, 4890, 6484, 8192],
];

/// The circuit after the AYs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Analog {
    ay: Vec<Ay8910>,
    /// Konami's filter switches, two a channel: 0.22 uF, then 0.047 uF.
    switches: u16,
    filters: [f64; 6],
    ticks: u64,
    sum: f64,
    count: u32,
    samples: u64,
    /// What the coupling capacitors have charged to.
    coupling: [f64; 2],
    muted: bool,
    #[serde(skip)]
    out: Vec<i16>,
}

/// What's worked out once from the circuit.
struct Tables {
    /// Each level's voltage above silence, as a share of full scale: fixed amplitudes, then the envelope.
    level: [[f64; 16]; 2],
    /// How far a filter follows its input in a tick, by switch setting.
    follow: [f64; 4],
    /// How much of the output each coupling capacitor takes up in a sample.
    couple: [f64; 2],
}

impl Tables {
    fn new(kind: Kind) -> Tables {
        let plain = |gain: f64| LEVELS.map(|t| t.map(|v| f64::from(v) / 8192.0 * 0.5 * gain));
        let charge = |tau: f64| 1.0 - (-1.0 / (f64::from(SAMPLE_RATE) * tau)).exp();
        let mut follow = [1.0; 4];
        match kind {
            Kind::Konami => {
                // 1 kohm in, 5.1 kohm to ground.
                let r = 1000.0 * 5100.0 / 6100.0;
                let dt = kind.cycles_per_tick() as f64 / f64::from(kind.cpu_hz());
                for (i, f) in follow.iter_mut().enumerate().skip(1) {
                    let c = if i & 1 != 0 { 0.22e-6 } else { 0.0 } + if i & 2 != 0 { 0.047e-6 } else { 0.0 };
                    *f = 1.0 - (-dt / (r * c)).exp();
                }
                Tables { level: plain(0.6), follow, couple: [charge(0.1), 0.0] }
            }
            Kind::Tehkan => Tables { level: plain(0.13), follow, couple: [charge(0.1), 0.0] },
            Kind::Capcom => {
                // Each channel: 5 V through the AY's transistor to 10 kohm, 10 uF, 220 kohm into the volume pot (2 kohm, half
                // way), then 10 uF into the 100 kohm output. MAME takes the voltage there times 70000/32768, times 5.
                let load = 1.0 / (1.0 / 10e3 + 1.0 / 220e3);
                let out = |l: usize| 5.0 * load / (load + level_resistance(l, 10e3));
                let share = (1.0 / 220e3) / (6.0 / 220e3 + 1.0 / 2e3) * 0.5 * 70_000.0 / 32_768.0 * 5.0;
                let fixed: [f64; 16] = std::array::from_fn(|l| (out(l) - out(0)) * share);
                Tables { level: [fixed; 2], follow, couple: [charge(10e-6 * 222e3), charge(10e-6 * 100.5e3)] }
            }
        }
    }
}

impl Analog {
    fn new(kind: Kind) -> Analog {
        Analog {
            ay: vec![Ay8910::new(); kind.chips()],
            switches: 0,
            filters: [0.0; 6],
            ticks: 0,
            sum: 0.0,
            count: 0,
            samples: 0,
            coupling: [0.0; 2],
            muted: false,
            out: Vec::new(),
        }
    }

    /// Steps the AYs that start before Z80 cycle `cycle`.
    fn run_to(&mut self, kind: Kind, cycle: u64, t: &Tables) {
        let per = kind.cycles_per_tick();
        while self.ticks * per < cycle {
            let mut v = 0.0;
            for (chip, ay) in self.ay.iter_mut().enumerate() {
                let levels = ay.tick();
                for (ch, &l) in levels.iter().enumerate() {
                    let envelope = usize::from(ay.regs[ay8910::AMPLITUDE_A as usize + ch] & 0x10 != 0);
                    let x = t.level[envelope][usize::from(l & 15)];
                    if kind == Kind::Konami {
                        // The first AY's switches are address bits 6-11, the second's 0-5.
                        let set = usize::from(self.switches >> ((1 - chip) * 6 + 2 * ch) & 3);
                        let y = &mut self.filters[chip * 3 + ch];
                        *y += (x - *y) * t.follow[set];
                        v += *y;
                    } else {
                        v += x;
                    }
                }
            }
            let sample = self.ticks * per * u64::from(SAMPLE_RATE) / u64::from(kind.cpu_hz());
            while sample > self.samples {
                self.finish_sample(t);
            }
            self.sum += v;
            self.count += 1;
            self.ticks += 1;
        }
    }

    fn finish_sample(&mut self, t: &Tables) {
        let mut v = if self.count > 0 { self.sum / f64::from(self.count) } else { 0.0 };
        for (c, k) in self.coupling.iter_mut().zip(t.couple) {
            *c += (v - *c) * k;
            v -= *c;
        }
        let s = if self.muted { 0.0 } else { v };
        self.out.push((s * 32_767.0).round().clamp(-32_768.0, 32_767.0) as i16);
        self.sum = 0.0;
        self.count = 0;
        self.samples += 1;
    }
}

/// The board's state: what a save state holds.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct State {
    cpu: Z80,
    pub ram: Vec<u8>,
    latch: [u8; 2],
    /// The Z80's clock since power-on, and when it last came out of reset (Konami's counter starts there).
    now: u64,
    reset_at: u64,
    held: bool,
    queue: VecDeque<(u64, Event)>,
    analog: Analog,
}

pub struct Sound {
    kind: Kind,
    rom: Vec<u8>,
    tables: Tables,
    pub state: State,
}

struct SoundBus<'a> {
    kind: Kind,
    rom: &'a [u8],
    tables: &'a Tables,
    ram: &'a mut [u8],
    latch: &'a mut [u8; 2],
    queue: &'a mut VecDeque<(u64, Event)>,
    analog: &'a mut Analog,
    reset_at: u64,
    at: u64,
    acked: bool,
}

/// Konami's first AY: the command and the counter on its ports.
struct KonamiPorts {
    latch: u8,
    timer: u8,
}

impl ay8910::Ports for KonamiPorts {
    fn read(&mut self, port: ay8910::Port) -> Option<u8> {
        Some(if port == ay8910::Port::A { self.latch } else { self.timer })
    }
}

/// Konami's counter: the Z80's clock / 512, then ten steps round through a divide-by-five and a divide-by-two.
pub fn konami_timer(cycles: u64) -> u8 {
    [0x00, 0x10, 0x20, 0x30, 0x40, 0x90, 0xA0, 0xB0, 0xA0, 0xD0][(cycles / 512 % 10) as usize]
}

impl SoundBus<'_> {
    /// The command latches take what has been written by now.
    fn latches(&mut self) {
        let (at, latch) = (self.at, &mut *self.latch);
        self.queue.retain(|&(t, e)| match e {
            Event::Latch(n, v) if t <= at => {
                latch[usize::from(n)] = v;
                false
            }
            _ => true,
        });
    }

    fn ay_read(&mut self, chip: usize) -> u8 {
        if self.kind == Kind::Konami && chip == 0 {
            self.latches();
            let mut ports = KonamiPorts { latch: self.latch[0], timer: konami_timer(self.at - self.reset_at) };
            return self.analog.ay[0].read_data(&mut ports);
        }
        self.analog.ay[chip].read_data(&mut ay8910::NoPorts)
    }

    fn ay_write(&mut self, chip: usize, address: bool, val: u8) {
        self.analog.run_to(self.kind, self.at, self.tables);
        let ay = &mut self.analog.ay[chip];
        if address {
            ay.write_address(val);
        } else {
            ay.write_data(val, &mut ay8910::NoPorts);
        }
    }

    fn load(&mut self, addr: u16) -> u8 {
        let a = usize::from(addr);
        match self.kind {
            Kind::Konami => match addr >> 12 {
                0..=2 => self.rom[a],
                3 => self.ram[a & 0x3FF],
                4 => self.ay_read(0),
                6 => self.ay_read(1),
                _ => 0,
            },
            Kind::Capcom => match addr {
                0..=0x3FFF => self.rom[a],
                0x4000..=0x47FF => self.ram[a & 0x7FF],
                0x6000 | 0x6001 => {
                    self.latches();
                    self.latch[a & 1]
                }
                _ => 0,
            },
            Kind::Tehkan => match addr & 0x7FFF {
                a @ 0..=0x3FFF => self.rom[usize::from(a)],
                0x4000..=0x5FFF => self.ram[a & 0x7FF],
                _ => {
                    self.latches();
                    std::mem::take(&mut self.latch[0])
                }
            },
        }
    }

    fn store(&mut self, addr: u16, val: u8) {
        let a = usize::from(addr);
        match self.kind {
            Kind::Konami => match addr >> 12 {
                3 => self.ram[a & 0x3FF] = val,
                n @ 4..=7 => self.ay_write(usize::from(n >= 6), n & 1 != 0, val),
                8.. => {
                    self.analog.run_to(self.kind, self.at, self.tables);
                    self.analog.switches = addr & 0xFFF;
                }
                _ => {}
            },
            Kind::Capcom => match addr {
                0x4000..=0x47FF => self.ram[a & 0x7FF] = val,
                0x8000 | 0x8001 => self.ay_write(0, addr & 1 == 0, val),
                0xC000 | 0xC001 => self.ay_write(1, addr & 1 == 0, val),
                _ => {}
            },
            Kind::Tehkan => {
                if addr & 0x6000 == 0x4000 {
                    self.ram[a & 0x7FF] = val;
                }
            }
        }
    }

    /// Bomb Jack's AYs answer on the I/O ports whose bits 7 and 4 are 00, 01 and 10.
    fn io_chip(port: u16) -> Option<usize> {
        match port & 0x90 {
            0x00 => Some(0),
            0x10 => Some(1),
            0x80 => Some(2),
            _ => None,
        }
    }
}

impl Bus for SoundBus<'_> {
    fn read(&mut self, addr: u16) -> u8 {
        let v = self.load(addr);
        self.at += 3;
        v
    }

    fn fetch(&mut self, addr: u16) -> u8 {
        let v = self.load(addr);
        self.at += 4;
        v
    }

    fn write(&mut self, addr: u16, val: u8) {
        self.store(addr, val);
        self.at += 3;
    }

    fn input(&mut self, port: u16) -> u8 {
        let v = match (self.kind, Self::io_chip(port)) {
            (Kind::Tehkan, Some(chip)) if port & 1 != 0 => self.ay_read(chip),
            _ => 0,
        };
        self.at += 4;
        v
    }

    fn output(&mut self, port: u16, val: u8) {
        if let (Kind::Tehkan, Some(chip)) = (self.kind, Self::io_chip(port)) {
            self.ay_write(chip, port & 1 == 0, val);
        }
        self.at += 4;
    }

    fn int_ack(&mut self) -> u8 {
        self.acked = true;
        0xFF
    }
}

impl Sound {
    pub fn new(kind: Kind, program: &[u8]) -> Sound {
        let mut rom = program[..program.len().min(kind.rom_size())].to_vec();
        rom.resize(kind.rom_size(), 0);
        Sound {
            kind,
            rom,
            tables: Tables::new(kind),
            state: State {
                cpu: Z80::new(),
                ram: vec![0; kind.ram_size()],
                latch: [0; 2],
                now: 0,
                reset_at: 0,
                held: false,
                queue: VecDeque::new(),
                analog: Analog::new(kind),
            },
        }
    }

    /// Whether `s` is a state of this board.
    pub fn fits(&self, s: &State) -> bool {
        s.ram.len() == self.state.ram.len() && s.analog.ay.len() == self.state.analog.ay.len()
    }

    /// The main board did `e` at this Z80's cycle `at`.
    pub fn post(&mut self, at: u64, e: Event) {
        self.state.queue.push_back((at, e));
    }

    fn apply(&mut self, at: u64, e: Event) {
        let s = &mut self.state;
        match e {
            Event::Latch(n, v) => s.latch[usize::from(n)] = v,
            // An interrupt that comes while the Z80 is held is still there when it's let go.
            Event::Irq => s.cpu.set_irq(true),
            Event::Nmi => s.cpu.nmi(),
            Event::Hold(on) => {
                s.now = s.now.max(at);
                if on != s.held {
                    s.cpu.reset();
                }
                s.held = on;
            }
            Event::Mute(on) => {
                s.analog.run_to(self.kind, at, &self.tables);
                s.analog.muted = on;
            }
            Event::Reset => {
                s.analog.run_to(self.kind, at, &self.tables);
                s.cpu.reset();
                s.now = at;
                s.reset_at = at;
                s.held = false;
                for ay in &mut s.analog.ay {
                    ay.reset();
                }
            }
        }
    }

    /// Runs to this Z80's cycle `until` and adds the samples finished by then to `out`.
    pub fn run(&mut self, until: u64, out: &mut Vec<i16>) {
        loop {
            // What came by the time this instruction starts; while the Z80 is held, everything up to the end.
            let due = if self.state.held { until } else { self.state.now };
            if let Some(&(at, e)) = self.state.queue.front().filter(|q| q.0 <= due) {
                self.state.queue.pop_front();
                self.apply(at, e);
                continue;
            }
            if self.state.held {
                self.state.now = self.state.now.max(until);
            }
            if self.state.now >= until {
                break;
            }
            let s = &mut self.state;
            let mut bus = SoundBus {
                kind: self.kind,
                rom: &self.rom,
                tables: &self.tables,
                ram: &mut s.ram,
                latch: &mut s.latch,
                queue: &mut s.queue,
                analog: &mut s.analog,
                reset_at: s.reset_at,
                at: s.now,
                acked: false,
            };
            let t = s.cpu.step(&mut bus);
            if bus.acked {
                s.cpu.set_irq(false);
            }
            s.now += u64::from(t);
        }
        self.state.analog.run_to(self.kind, until, &self.tables);
        out.append(&mut self.state.analog.out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_latch_is_seen_from_its_moment_and_bomb_jacks_empties() {
        // LD A,(6000h) / LD (4000h),A / LD A,(6000h) / LD (4001h),A / HALT
        let program = [0x3A, 0x00, 0x60, 0x32, 0x00, 0x40, 0x3A, 0x00, 0x60, 0x32, 0x01, 0x40, 0x76];
        let mut s = Sound::new(Kind::Tehkan, &program);
        // The first read is at cycle 10, the second at 36.
        s.post(10, Event::Latch(0, 0x42));
        s.run(200, &mut Vec::new());
        assert_eq!(s.state.ram[..2], [0x42, 0]);
        let mut s = Sound::new(Kind::Capcom, &program);
        s.post(11, Event::Latch(0, 0x42));
        s.run(200, &mut Vec::new());
        assert_eq!(s.state.ram[..2], [0, 0x42]);
    }

    #[test]
    fn a_held_z80_waits() {
        let mut s = Sound::new(Kind::Capcom, &[0x21, 0x00, 0x40, 0x34, 0x18, 0xFD]);
        s.post(0, Event::Hold(true));
        s.run(1000, &mut Vec::new());
        assert_eq!(s.state.ram[0], 0);
        s.post(1000, Event::Hold(false));
        s.run(1100, &mut Vec::new());
        assert!(s.state.ram[0] >= 3);
    }
}
