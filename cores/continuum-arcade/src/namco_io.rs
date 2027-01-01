//! The input side of Namco's three-Z80 boards (Galaga, Bosconian, Dig Dug, Xevious): the 06xx, a small bus
//! controller, and the helper chips behind it, each a Fujitsu MB88 (`mb88`) with its own program:
//!
//! - **51xx**: reads the sticks, buttons and coins, keeps the credits and debounces the starts.
//! - **53xx** (Dig Dug): reads the DIP switches.
//! - **50xx** (Bosconian's two, Xevious): keeps a score of its own, which the game checks as copy protection.
//! - **52xx** (Bosconian): the voice (`namco_52xx`).
//! - **54xx** (Galaga, Bosconian, Xevious): the explosions, as three 4-bit noise outputs (`namco_54xx`).
//!
//! The main Z80 writes a command to the 06xx: which chips (bits 0-3), read or write (bit 4), and
//! how fast (bits 5-7). From then on the 06xx pulses the chips' interrupt pins and the Z80's NMI
//! together, one byte moving at each, until it is told to stop. On a read the first NMI is held
//! back, which gives the chip a turn to put its first byte out.
//!
//! The helper chips' programs are chips of their own: some copies of a game carry them (51xx.bin,
//! 54xx.bin and so on, or namco51.zip next to the game), most don't. With the program there, the chip runs
//! it. Without it, `StandIn` answers as the chip is documented to, so a plain galaga.zip plays.
//!
//! Time here is in main Z80 cycles (3.072 MHz) since power-on. An MB88 runs an instruction cycle
//! every 12 of them (1.536 MHz, divided by 6 inside).

use serde::{Deserialize, Serialize};

use crate::mb88::{Mb88, Pins};
use crate::namco_52xx::Speech;

/// Main Z80 cycles to one MB88 instruction cycle.
const CYCLES_PER_MB88: u64 = 12;
/// Main Z80 cycles to one tick of the 06xx's 48 kHz clock.
pub const CYCLES_PER_06XX: u64 = 64;

/// Which helper chip sits on each of the 06xx's four select lines.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    C50,
    C51,
    C53,
    C54,
    C52,
}

impl Kind {
    /// The chip's program as MAME names it, its size, and the set it comes in.
    pub fn file(self) -> (&'static str, usize, &'static str) {
        match self {
            Kind::C50 => ("50xx.bin", 0x800, "namco50"),
            Kind::C51 => ("51xx.bin", 0x400, "namco51"),
            Kind::C53 => ("53xx.bin", 0x400, "namco53"),
            Kind::C54 => ("54xx.bin", 0x400, "namco54"),
            Kind::C52 => ("52xx.bin", 0x400, "namco52"),
        }
    }

    /// Its CRC32, as MAME lists it.
    pub fn crc(self) -> u32 {
        match self {
            Kind::C50 => 0xA0AC_BAF7,
            Kind::C51 => 0xC2F5_7EF8,
            Kind::C53 => 0xB326_FECB,
            Kind::C54 => 0xEE73_57E0,
            Kind::C52 => 0x3257_D11E,
        }
    }
}

/// What the helper chips read from the cabinet.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Panel {
    /// The sticks and buttons, as the 51xx reads them (its four 4-bit ports, low nibbles first).
    pub in0: u8,
    pub in1: u8,
    pub dsw_a: u8,
    pub dsw_b: u8,
    /// Dig Dug's three mode lines to the 53xx (bits 0-2).
    pub mode: u8,
}

/// One change of the sound helpers' outputs: when, which (0-2 the 54xx's, 3 the 52xx's) and the 4-bit level.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Noise {
    pub at: u64,
    pub output: usize,
    pub level: u8,
}

/// The latches between the 06xx and one chip.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Latches {
    /// The byte the Z80 last wrote (the 50xx's and 54xx's command).
    command: u8,
    /// The chip's 8-bit output, which the Z80 reads. The 51xx shares it with the byte written to it.
    out: u8,
    /// The 06xx's read line.
    reading: bool,
}

/// An MB88 on its board: the pins of one kind of helper chip.
struct Wired<'a> {
    kind: Kind,
    latches: &'a mut Latches,
    panel: Panel,
    at: u64,
    noise: &'a mut Vec<Noise>,
}

impl Pins for Wired<'_> {
    fn read_k(&mut self) -> u8 {
        match self.kind {
            Kind::C51 => u8::from(self.latches.reading) << 3 | (self.latches.out & 7),
            Kind::C50 | Kind::C54 => self.latches.command >> 4,
            // K0 isn't connected.
            Kind::C53 => (self.panel.mode & 7) << 1,
            Kind::C52 => unreachable!("namco_52xx wires its own"),
        }
    }

    fn write_o(&mut self, value: u8, mask: u8) {
        match self.kind {
            Kind::C54 => {
                let (output, level) = if mask == 0x0F { (0, value & 0x0F) } else { (1, value >> 4) };
                self.noise.push(Noise { at: self.at, output, level });
            }
            _ => self.latches.out = value,
        }
    }

    fn write_p(&mut self, _value: u8) {
        // The 51xx's P port lights the start lamps and steps the coin counters; the 53xx's picks an input
        // bank through chips these boards don't have.
    }

    fn read_r(&mut self, port: usize) -> u8 {
        let p = &self.panel;
        match (self.kind, port) {
            (Kind::C51, 0) => p.in0 & 0x0F,
            (Kind::C51, 1) => p.in0 >> 4,
            (Kind::C51, 2) => p.in1 & 0x0F,
            (Kind::C51, _) => p.in1 >> 4,
            (Kind::C53, 0) => p.dsw_a & 0x0F,
            (Kind::C53, 1) => p.dsw_a >> 4,
            (Kind::C53, 2) => p.dsw_b & 0x0F,
            (Kind::C53, _) => p.dsw_b >> 4,
            (Kind::C50 | Kind::C54, 0) => self.latches.command & 0x0F,
            (Kind::C50, 2) => u8::from(self.latches.reading),
            _ => 0,
        }
    }

    fn write_r(&mut self, port: usize, value: u8) {
        if self.kind == Kind::C54 && port == 1 {
            self.noise.push(Noise { at: self.at, output: 2, level: value & 0x0F });
        }
    }
}

/// A chip that runs its own program, or our stand-in for it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
enum Brain {
    Program {
        cpu: Box<Mb88>,
        /// When its next instruction starts.
        next: u64,
        #[serde(skip)]
        rom: Vec<u8>,
    },
    StandIn(StandIn),
    /// The 52xx, whichever of the two it has.
    Speech(Box<Speech>),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Chip {
    kind: Kind,
    latches: Latches,
    brain: Brain,
    /// Its interrupt pin (the 06xx's select line).
    selected: bool,
}

impl Chip {
    fn new(kind: Kind, rom: Option<Vec<u8>>, samples: &[u8]) -> Chip {
        let brain = match rom {
            rom if kind == Kind::C52 => Brain::Speech(Box::new(Speech::new(rom, samples.to_vec()))),
            Some(rom) => {
                // The 50xx is the MB8842 with twice the program and memory of the others.
                let cpu = if kind == Kind::C50 { Mb88::new(11, 7) } else { Mb88::new(10, 6) };
                Brain::Program { cpu: Box::new(cpu), next: 0, rom }
            }
            None => Brain::StandIn(StandIn::new(kind)),
        };
        Chip { kind, latches: Latches::default(), brain, selected: false }
    }

    fn reset(&mut self) {
        match &mut self.brain {
            Brain::Program { cpu, .. } => cpu.reset(),
            Brain::StandIn(s) => *s = StandIn::new(self.kind),
            Brain::Speech(s) => s.reset(),
        }
    }

    fn run_until(&mut self, t: u64, held: bool, panel: Panel, noise: &mut Vec<Noise>) {
        match &mut self.brain {
            Brain::Program { cpu, next, rom } => {
                if held {
                    *next = (*next).max(t.next_multiple_of(CYCLES_PER_MB88));
                    return;
                }
                while *next < t {
                    let mut pins =
                        Wired { kind: self.kind, latches: &mut self.latches, panel, at: *next, noise };
                    *next += u64::from(cpu.step(rom, &mut pins)) * CYCLES_PER_MB88;
                }
            }
            Brain::StandIn(s) => {
                if !held {
                    s.run_until(t, noise);
                }
            }
            Brain::Speech(s) => s.run_until(t, held, noise),
        }
    }

    fn select(&mut self, on: bool, held: bool, panel: Panel) {
        let was = std::mem::replace(&mut self.selected, on);
        match &mut self.brain {
            Brain::Program { cpu, .. } => cpu.set_irq(on),
            Brain::Speech(s) => s.select(on),
            // The stand-in puts the next byte out between two of the Z80's reads, as the real chip does.
            Brain::StandIn(s) => {
                if was && !on && !held && self.latches.reading {
                    if let Some(v) = s.answer(panel) {
                        self.latches.out = v;
                    }
                }
            }
        }
    }

    fn write(&mut self, at: u64, val: u8, held: bool) {
        match self.kind {
            Kind::C51 => self.latches.out = val,
            Kind::C50 | Kind::C54 => self.latches.command = val,
            Kind::C53 => return,
            Kind::C52 => {}
        }
        if let Brain::Speech(s) = &mut self.brain {
            s.write(at, val, held);
        }
        if let (Brain::StandIn(s), false) = (&mut self.brain, held) {
            s.command(at, val);
        }
    }

    fn read(&self) -> u8 {
        if matches!(self.kind, Kind::C52 | Kind::C54) {
            0xFF
        } else {
            self.latches.out
        }
    }
}

/// The 06xx and the chips it serves.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NamcoIo {
    /// Main Z80 cycles to a tick of the 06xx's clock.
    #[serde(skip)]
    tick: u64,
    chips: Vec<(u8, Chip)>,
    control: u8,
    /// When the 06xx's clock next changes level, while it runs.
    edge: Option<u64>,
    /// Half its period.
    half: u64,
    /// The clock's level: high is when the chips are selected and the NMI is given.
    high: bool,
    hold_back: bool,
    nmi: bool,
    /// The board's reset line holds the chips.
    held: bool,
    now: u64,
    /// The sound outputs' changes not turned into sound yet.
    pub noise: Vec<Noise>,
}

impl NamcoIo {
    /// `chips`: each chip's select line, what it is, and its program if the game's files have it.
    pub fn new(chips: Vec<(u8, Kind, Option<Vec<u8>>)>) -> NamcoIo {
        NamcoIo::with(chips, CYCLES_PER_06XX, &[])
    }

    /// The same, with a clock of `tick` main Z80 cycles and the 52xx's sample ROMs.
    pub fn with(chips: Vec<(u8, Kind, Option<Vec<u8>>)>, tick: u64, samples: &[u8]) -> NamcoIo {
        NamcoIo {
            tick,
            chips: chips.into_iter().map(|(line, kind, rom)| (line, Chip::new(kind, rom, samples))).collect(),
            control: 0,
            edge: None,
            half: 0,
            high: false,
            hold_back: false,
            nmi: false,
            held: true,
            now: 0,
            noise: Vec::new(),
        }
    }

    /// The chips' programs aren't in a save state: they come from the board they're loaded into.
    pub fn take_programs(&mut self, from: &NamcoIo) -> Result<(), String> {
        self.tick = from.tick;
        let same = self.chips.len() == from.chips.len();
        for ((_, a), (_, b)) in self.chips.iter_mut().zip(&from.chips) {
            match (&mut a.brain, &b.brain) {
                (Brain::Program { rom, .. }, Brain::Program { rom: ours, .. }) if a.kind == b.kind => rom.clone_from(ours),
                (Brain::StandIn(_), Brain::StandIn(_)) if a.kind == b.kind => {}
                (Brain::Speech(a), Brain::Speech(b)) => a.take_roms(b)?,
                _ => return Err("that state was saved with other helper chips".into()),
            }
        }
        if same { Ok(()) } else { Err("that state is from a different board".into()) }
    }

    /// The whole board's reset: the 06xx stops.
    pub fn reset(&mut self) {
        self.control = 0;
        self.edge = None;
        self.high = false;
        self.nmi = false;
        self.held = true;
    }

    /// The reset line to the helper chips (latch bit 3 of the CPU board), at time `at`.
    pub fn hold(&mut self, at: u64, held: bool, panel: Panel) -> bool {
        let nmi = self.run_until(at, panel);
        if held && !self.held {
            for (_, c) in &mut self.chips {
                c.reset();
            }
        }
        self.held = held;
        nmi
    }

    /// The 51xx's TC pin, on the screen's VBLANK: up as VBLANK ends, down (which counts) as it starts.
    pub fn vblank(&mut self, on: bool) {
        for (_, c) in &mut self.chips {
            if c.kind == Kind::C51 {
                match &mut c.brain {
                    Brain::Program { cpu, .. } => cpu.set_tc(!on),
                    Brain::StandIn(s) => {
                        if on {
                            s.frames = s.frames.wrapping_add(1);
                        }
                    }
                    Brain::Speech(_) => {}
                }
            }
        }
    }

    /// Runs the 06xx and the chips up to (not including) time `t`; returns whether the main Z80 got
    /// an NMI on the way.
    pub fn run_until(&mut self, t: u64, panel: Panel) -> bool {
        let mut nmi = false;
        while let Some(e) = self.edge.filter(|&e| e <= t) {
            self.run_chips(e, panel);
            self.high = !self.high;
            if self.high {
                let reading = self.control & 0x10 != 0;
                for (_, c) in &mut self.chips {
                    c.latches.reading = reading;
                }
            }
            let want = self.high && !self.hold_back;
            nmi |= want && !self.nmi;
            self.nmi = want;
            self.hold_back = false;
            self.select(panel);
            self.edge = Some(e + self.half);
        }
        self.run_chips(t, panel);
        nmi
    }

    fn run_chips(&mut self, t: u64, panel: Panel) {
        if t > self.now {
            for (_, c) in &mut self.chips {
                c.run_until(t, self.held, panel, &mut self.noise);
            }
            self.now = t;
        }
    }

    fn select(&mut self, panel: Panel) {
        for (line, c) in &mut self.chips {
            c.select(self.high && self.control >> *line & 1 != 0, self.held, panel);
        }
    }

    pub fn control(&self) -> u8 {
        self.control
    }

    /// The main Z80 writes the 06xx's control byte at time `at`.
    pub fn write_control(&mut self, at: u64, val: u8, panel: Panel) -> bool {
        let nmi = self.run_until(at, panel);
        self.control = val;
        for (line, c) in &mut self.chips {
            if let Brain::StandIn(s) = &mut c.brain {
                if val & 0x10 != 0 && val >> *line & 1 != 0 {
                    // Each new read starts with the answer's first byte.
                    s.index = 0;
                }
            }
        }
        if val & 0xE0 == 0 {
            self.edge = None;
            self.high = false;
            self.nmi = false;
            self.select(panel);
        } else {
            self.hold_back = val & 0x10 != 0;
            if self.hold_back {
                self.nmi = false;
            }
            self.half = (self.tick / 2) << (val >> 5);
            self.edge = Some((at / self.tick + 1) * self.tick);
        }
        nmi
    }

    /// The main Z80 reads the data port: every selected chip's output, together.
    pub fn read(&self) -> u8 {
        if self.control & 0x10 == 0 {
            return 0;
        }
        self.chips
            .iter()
            .filter(|(line, _)| self.control >> line & 1 != 0)
            .fold(0xFF, |v, (_, c)| v & c.read())
    }

    /// The main Z80 writes the data port at time `at`.
    pub fn write(&mut self, at: u64, val: u8, panel: Panel) -> bool {
        let nmi = self.run_until(at, panel);
        if self.control & 0x10 == 0 {
            for (line, c) in &mut self.chips {
                if self.control >> *line & 1 != 0 {
                    c.write(at, val, self.held);
                }
            }
        }
        nmi
    }
}

/// What a helper chip does, without its program: the documented commands of each, written from the
/// notes on what the chips answer. The timing is a byte at each of the 06xx's pulses, as the real
/// chips keep up with.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct StandIn {
    kind: Kind,
    /// Bytes of a longer command still to come, and the ones so far.
    wanted: u8,
    args: Vec<u8>,
    pending: u8,
    /// Which byte of an answer is next.
    index: u8,
    /// VBLANKs counted.
    frames: u32,
    // The 51xx.
    mode: Mode,
    remap: bool,
    /// Coins a credit takes and credits a coin gives, for the two slots.
    coins_needed: [u8; 2],
    credits_given: [u8; 2],
    coins: [u8; 2],
    credits: u8,
    was_in1: u8,
    fire_was: [bool; 2],
    // The 50xx.
    score: Score,
    // The 54xx.
    noise: NoiseMaker,
}

/// The 51xx's three ways of answering a read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum Mode {
    /// The panel as it is (the service mode's switch test).
    Switches,
    /// Credits, with the start buttons live.
    Credits,
    /// Credits, during a game.
    Playing,
}

/// The stick's four switches (up, right, down, left, active low) as the 51xx hands them to the game:
/// 0 to 7 clockwise from up, 8 centred, and 9 to 15 for switches no stick can close together.
const STICK: [u8; 16] = [15, 14, 13, 5, 12, 9, 7, 6, 11, 3, 10, 4, 1, 2, 0, 8];

impl StandIn {
    fn new(kind: Kind) -> StandIn {
        StandIn {
            kind,
            wanted: 0,
            args: Vec::new(),
            pending: 0,
            index: 0,
            frames: 0,
            mode: Mode::Switches,
            remap: false,
            coins_needed: [0; 2],
            credits_given: [0; 2],
            coins: [0; 2],
            credits: 0,
            was_in1: 0xFF,
            fire_was: [false; 2],
            score: Score::default(),
            noise: NoiseMaker::default(),
        }
    }

    fn command(&mut self, at: u64, val: u8) {
        if self.wanted > 0 {
            self.args.push(val);
            self.wanted -= 1;
            if self.wanted == 0 {
                let args = std::mem::take(&mut self.args);
                self.whole(at, self.pending, &args);
            }
            return;
        }
        self.wanted = match self.kind {
            Kind::C51 if val & 7 == 1 => 4,
            Kind::C50 if matches!(val >> 4, 2 | 3 | 5) => 3,
            Kind::C54 if matches!(val >> 4, 3 | 4) => 4,
            Kind::C54 if val >> 4 == 6 => 5,
            _ => 0,
        };
        self.pending = val;
        self.args.clear();
        if self.wanted == 0 {
            self.whole(at, val, &[]);
        }
    }

    /// A command with all its bytes.
    fn whole(&mut self, at: u64, val: u8, args: &[u8]) {
        match self.kind {
            Kind::C51 => match val & 7 {
                1 => {
                    self.coins_needed = [args[0] & 7, args[2] & 7];
                    self.credits_given = [args[1] & 7, args[3] & 7];
                    self.credits = 0;
                    self.coins = [0; 2];
                }
                2 => {
                    self.mode = Mode::Credits;
                    self.index = 0;
                }
                3 => self.remap = false,
                4 => self.remap = true,
                5 => {
                    self.mode = Mode::Switches;
                    self.index = 0;
                }
                _ => {}
            },
            Kind::C50 => {
                self.score.command(val, args);
                self.index = 0;
            }
            Kind::C52 | Kind::C53 => {}
            Kind::C54 => self.noise.command(at, val, args),
        }
    }

    /// The next byte of an answer.
    fn answer(&mut self, panel: Panel) -> Option<u8> {
        match self.kind {
            Kind::C51 => {
                let v = self.panel_byte(panel);
                self.index = (self.index + 1) % 3;
                Some(v)
            }
            Kind::C53 => {
                // Mode 7, the one Dig Dug uses: the two banks of switches in turn.
                let v = if self.index == 0 { panel.dsw_a } else { panel.dsw_b };
                self.index ^= 1;
                Some(v)
            }
            Kind::C50 => {
                let v = self.score.byte(self.index);
                self.index = (self.index + 1) & 3;
                Some(v)
            }
            Kind::C52 | Kind::C54 => None,
        }
    }

    fn panel_byte(&mut self, panel: Panel) -> u8 {
        if self.mode == Mode::Switches {
            return match self.index {
                0 => panel.in0,
                1 => panel.in1,
                _ => 0,
            };
        }
        match self.index {
            0 => {
                self.count_coins(panel.in1);
                // The service switch.
                if panel.in1 & 0x80 == 0 {
                    0xBB
                } else if self.credits >= 100 {
                    0xA0
                } else {
                    self.credits / 10 * 16 + self.credits % 10
                }
            }
            side => {
                let p = usize::from(side - 1);
                let stick = panel.in0 >> (4 * p) & 0x0F;
                let stick = if self.remap { STICK[usize::from(stick)] } else { stick };
                let fire = panel.in1 >> p & 1 == 0;
                let new = fire && !std::mem::replace(&mut self.fire_was[p], fire);
                // Bit 4 clear: the button was pressed just now. Bit 5 clear: it is down.
                stick | u8::from(!new) << 4 | u8::from(!fire) << 5
            }
        }
    }

    /// Coins, the service coin and the starts, each on the press.
    fn count_coins(&mut self, in1: u8) {
        let pressed = self.was_in1 & !in1;
        self.was_in1 = in1;
        if self.coins_needed[0] == 0 {
            // No coins needed for a credit: free play.
            self.credits = 100;
        } else if self.credits < 99 {
            for slot in 0..2 {
                if pressed & 0x10 << slot != 0 {
                    self.coins[slot] += 1;
                    if self.coins[slot] >= self.coins_needed[slot] {
                        self.coins[slot] -= self.coins_needed[slot];
                        self.credits = (self.credits + self.credits_given[slot]).min(99);
                    }
                }
            }
            if pressed & 0x40 != 0 {
                self.credits += 1;
            }
        }
        if self.mode == Mode::Credits {
            for (button, price) in [(0x04, 1), (0x08, 2)] {
                if pressed & button != 0 && self.credits >= price && self.mode == Mode::Credits {
                    if self.credits < 100 {
                        self.credits -= price;
                    }
                    self.mode = Mode::Playing;
                }
            }
        }
    }

    fn run_until(&mut self, t: u64, out: &mut Vec<Noise>) {
        if self.kind == Kind::C54 {
            self.noise.run_until(t, out);
        }
    }
}

/// The 50xx's score keeping: two players' scores in BCD, the high score and the bonus scores.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Score {
    scores: [u32; 2],
    player: usize,
    subtract: bool,
    high: u32,
    first_bonus: u32,
    interval: u32,
    next_bonus: [u32; 2],
    flags: u8,
}

/// What each low half of an 8x, Bx or Ex command is worth (9x and Ax are 8x's ten and a hundred
/// times over, and so on).
const WORTH_8: [u32; 16] = [5, 10, 15, 20, 25, 30, 40, 50, 60, 70, 80, 90, 100, 200, 300, 500];
const WORTH_B: [u32; 16] = [10, 20, 30, 40, 50, 60, 80, 100, 120, 140, 160, 180, 200, 400, 600, 1000];
const WORTH_E: [u32; 16] = [15, 30, 45, 60, 75, 90, 120, 150, 180, 210, 240, 270, 300, 600, 900, 1500];

impl Score {
    fn command(&mut self, val: u8, args: &[u8]) {
        let number = || args.iter().fold(0, |n, &b| n * 100 + u32::from(b >> 4) * 10 + u32::from(b & 0x0F));
        let low = usize::from(val & 0x0F);
        match val >> 4 {
            1 => {
                self.scores = [0; 2];
                self.next_bonus = [self.first_bonus; 2];
                self.flags = 0;
            }
            2 => {
                self.first_bonus = number();
                self.next_bonus = [self.first_bonus; 2];
            }
            3 => self.interval = number(),
            5 => self.high = number(),
            6 => self.player = usize::from(val >> 3 & 1),
            7 => self.subtract = val & 0x0F != 0,
            0x8 => self.add(WORTH_8[low]),
            0x9 => self.add(WORTH_8[low] * 10),
            0xA => self.add(WORTH_8[low] * 100),
            0xB => self.add(WORTH_B[low]),
            0xC => self.add(WORTH_B[low] * 10),
            0xD => self.add(WORTH_B[low] * 100),
            0xE => self.add(WORTH_E[low]),
            0xF => self.add(WORTH_E[low] * 10),
            _ => {}
        }
    }

    fn add(&mut self, n: u32) {
        let p = self.player;
        if self.subtract {
            self.scores[p] = self.scores[p].saturating_sub(n);
            return;
        }
        self.scores[p] = (self.scores[p] + n) % 10_000_000;
        if self.scores[p] > self.high && self.high > 0 {
            self.high = self.scores[p];
            self.flags |= 0x80;
        }
        if self.next_bonus[p] > 0 && self.scores[p] >= self.next_bonus[p] {
            self.flags |= if self.next_bonus[p] == self.first_bonus { 0x40 } else { 0x20 };
            self.next_bonus[p] = if self.interval > 0 { self.next_bonus[p] + self.interval } else { 0 };
        }
    }

    /// Byte `i` of the answer: the score in BCD, most significant first, the first with the flags.
    fn byte(&mut self, i: u8) -> u8 {
        let pair = self.scores[self.player] / 100u32.pow(u32::from(3 - i)) % 100;
        let bcd = (pair / 10 * 16 + pair % 10) as u8;
        if i == 0 {
            bcd & 0x0F | std::mem::take(&mut self.flags)
        } else {
            bcd
        }
    }
}

/// Our stand-in for the 54xx: the same three outputs, each a noise that starts loud and dies away.
/// How it sounds is our own guess at a bang; the real chip's program shapes it from the
/// parameter bytes in ways nobody has written down.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct NoiseMaker {
    now: u64,
    voices: [NoiseVoice; 3],
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
struct NoiseVoice {
    /// 0 to 15, 0 silent.
    level: u8,
    shift: u32,
    /// Main Z80 cycles between two steps of the noise, and between two of its fading.
    step: u64,
    fade: u64,
    next_step: u64,
    next_fade: u64,
    was: u8,
}

impl Default for NoiseMaker {
    fn default() -> NoiseMaker {
        let voice = |step: u64, ms: u64| NoiseVoice {
            level: 0,
            shift: 1,
            step,
            fade: ms * 3072 / 15,
            next_step: 0,
            next_fade: 0,
            was: 0,
        };
        // Outputs 0 (the deepest filter), 1 and 2 (the brightest).
        NoiseMaker { now: 0, voices: [voice(2800, 900), voice(1200, 500), voice(400, 260)] }
    }
}

impl NoiseMaker {
    fn command(&mut self, at: u64, val: u8, _args: &[u8]) {
        let voice = match val >> 4 {
            1 => 0,
            2 => 1,
            5 => 2,
            _ => return,
        };
        let v = &mut self.voices[voice];
        v.level = 15;
        v.next_step = at;
        v.next_fade = at + v.fade;
    }

    fn run_until(&mut self, t: u64, out: &mut Vec<Noise>) {
        for (output, v) in self.voices.iter_mut().enumerate() {
            while v.level > 0 && v.next_step < t {
                if v.next_fade <= v.next_step {
                    v.level -= 1;
                    v.next_fade += v.fade;
                }
                let bit = (v.shift ^ v.shift >> 1) & 1;
                v.shift = v.shift >> 1 | bit << 16;
                let level = if v.shift & 1 != 0 { v.level } else { 0 };
                if level != v.was {
                    v.was = level;
                    out.push(Noise { at: v.next_step, output, level });
                }
                v.next_step += v.step;
            }
        }
        out.sort_by_key(|n| n.at);
        self.now = t;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs a write of `bytes` to a chip through the 06xx, a byte at each NMI; returns the time after.
    fn send(io: &mut NamcoIo, mut t: u64, line: u8, bytes: &[u8], panel: Panel) -> u64 {
        io.write_control(t, 0xA0 | 1 << line, panel);
        for &b in bytes {
            while !io.run_until(t, panel) {
                t += 8;
            }
            t += 40;
            io.write(t, b, panel);
        }
        io.write_control(t + 40, 0x10, panel);
        t + 80
    }

    fn ask(io: &mut NamcoIo, mut t: u64, line: u8, n: usize, panel: Panel) -> (Vec<u8>, u64) {
        io.write_control(t, 0x70 | 1 << line, panel);
        let mut got = Vec::new();
        for _ in 0..n {
            while !io.run_until(t, panel) {
                t += 8;
            }
            t += 40;
            got.push(io.read());
        }
        io.write_control(t + 40, 0x10, panel);
        (got, t + 80)
    }

    fn at_rest() -> Panel {
        Panel { in0: 0xFF, in1: 0xFF, dsw_a: 0x97, dsw_b: 0xF7, mode: 7 }
    }

    #[test]
    fn the_51xx_stand_in_takes_a_coin_and_starts_a_game() {
        let mut io = NamcoIo::new(vec![(0, Kind::C51, None)]);
        let mut p = at_rest();
        io.hold(0, false, p);
        // One coin a credit on both slots, the stick's directions as 0-8, credits mode.
        let t = send(&mut io, 100, 0, &[1, 1, 1, 1, 1, 4, 2], p);
        let (a, t) = ask(&mut io, t, 0, 3, p);
        assert_eq!(a, [0x00, 0x38, 0x38], "no credits, both sticks centred, no button down");
        p.in1 = 0xEF;
        let (a, t) = ask(&mut io, t, 0, 3, p);
        assert_eq!(a[0], 0x01);
        let (a, t) = ask(&mut io, t, 0, 3, p);
        assert_eq!(a[0], 0x01, "a coin held down is one coin");
        // Start, with the stick to the right and the button down.
        p = Panel { in0: 0xFD, in1: 0xFA, ..at_rest() };
        let (a, t) = ask(&mut io, t, 0, 3, p);
        assert_eq!(a, [0x00, 0x02, 0x38], "the credit is spent; right; the button just pressed");
        let (a, t) = ask(&mut io, t, 0, 3, p);
        assert_eq!(a[1], 0x12, "still down, not new");
        // The switch test sees the panel itself.
        let t = send(&mut io, t, 0, &[5], p);
        assert_eq!(ask(&mut io, t, 0, 3, p).0, [0xFD, 0xFA, 0x00]);
    }

    #[test]
    fn the_50xx_stand_in_keeps_score() {
        let mut io = NamcoIo::new(vec![(2, Kind::C50, None)]);
        let p = at_rest();
        io.hold(0, false, p);
        let t = send(&mut io, 100, 2, &[0x10, 0x80], p);
        let (a, t) = ask(&mut io, t, 2, 4, p);
        assert_eq!(a, [0, 0, 0, 0x05]);
        let t = send(&mut io, t, 2, &[0xE5], p);
        assert_eq!(ask(&mut io, t, 2, 4, p).0, [0, 0, 0, 0x95]);
    }

    #[test]
    fn the_53xx_stand_in_reads_the_switches() {
        let mut io = NamcoIo::new(vec![(1, Kind::C53, None)]);
        let p = at_rest();
        io.hold(0, false, p);
        assert_eq!(ask(&mut io, 100, 1, 2, p).0, [0x97, 0xF7]);
    }

    #[test]
    fn the_54xx_stand_in_bangs_and_stops() {
        let mut io = NamcoIo::new(vec![(3, Kind::C54, None)]);
        let p = at_rest();
        io.hold(0, false, p);
        let t = send(&mut io, 100, 3, &[0x30, 1, 2, 3, 4, 0x10], p);
        io.run_until(t + 3_072_000 * 2, p);
        let loud = io.noise.iter().map(|n| n.level).max();
        assert_eq!(loud, Some(15));
        assert!(io.noise.iter().all(|n| n.output == 0), "only the output it was told to sound");
        assert!(io.noise.last().unwrap().at < 3_072_000 * 3 / 2, "it dies away");
        assert_eq!(io.noise.last().unwrap().level, 0);
    }
}
