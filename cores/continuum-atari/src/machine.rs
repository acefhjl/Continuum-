//! The Atari 7800 itself: its memory map, its clocks, and how MARIA, the processor, the TIA and
//! the RIOT share the time.
//!
//! Time is counted in MARIA clocks (7.16 MHz on NTSC). A processor cycle is four of them, a line
//! 454, a frame 263 lines on NTSC and 313 on PAL. At the start of each line MARIA lets go of a
//! processor that wrote WSYNC; seven processor cycles in, it halts the processor for that line's
//! DMA (src/maria.rs), and when a zone asks for it, raises a display list interrupt (NMI). The
//! processor's own accesses to the TIA and the RIOT can run at the slower 1.19 MHz the real board
//! switches to for them (a setting; MAME 0.289 doesn't model it, so its tests run without).
//!
//! The memory map is the 7800's: the TIA at $00-$1F and MARIA at $20-$3F (both repeated at $100,
//! $200 and $300), the two 2 KB RAM chips at $1800 and $2000 (the second also showing at $40-$FF
//! and $140-$1FF), the RIOT's ports at $280 and its RAM at $480, the cartridge from $4000, and the
//! console's BIOS over $C000-$FFFF until the INPTCTRL register switches it out and locks itself.
//! Some cartridges answer lower down too (a second POKEY at $0440, $0450 or $0800, a 52 KB
//! BankSet image from $3000), and so does the High Score Cartridge ($1000-$17FF and
//! $3000-$3FFF) when the player has one.

use crate::cart::Cart;
use crate::cheats::Cheats;
use crate::controllers::{mega, Pad};
use crate::m6502::{Bus, M6502};
use crate::maria::Maria;
use crate::mix::{mix, STEP};
use crate::riot::Riot;
use crate::savekey::{self, SaveKey};
use crate::tia::TiaSound;
use crate::xm::Xm;
use serde::{Deserialize, Serialize};

pub const LINE_CLOCKS: u64 = 454;
pub const WIDTH: usize = 320;
/// Processor cycle in MARIA clocks, and the slow cycle for TIA and RIOT accesses.
const CYCLE: u64 = 4;
const SLOW_CYCLE: u64 = 6;
/// The XM's YM2151 makes one sample every 64 of its own clocks: 32 processor cycles.
const YM_SAMPLE: u64 = 32 * CYCLE;
/// DMA starts seven processor cycles after the line begins.
const DMA_START: u64 = 7 * CYCLE;
/// How far into a line its number changes on MARIA's own counters, and with it VBLANK's bit. She
/// counts from the sync pulse; here a line begins where a processor waiting for one goes on.
const ROW_STARTS: u64 = 42;
/// The processor's second half cycle begins this long after its first.
const HALF: u64 = 2;
/// MARIA's sequencer starts after the processor has let go, and the processor goes on after it has
/// stopped: so many clocks altogether, and then the processor waits for its next beat.
const HANDOVER: u64 = 7;
/// The picture's first dot comes this many MARIA clocks into the line; a dot is one clock.
const FIRST_DOT: u64 = LINE_CLOCKS - WIDTH as u64;
/// The Souper board's music player makes 48,000 samples a second on its own clock.
const BUP_RATE: u64 = crate::coretone::RENDER_RATE as u64;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Region {
    Ntsc,
    Pal,
}

impl Region {
    pub fn lines(self) -> u32 {
        match self {
            Region::Ntsc => 263,
            Region::Pal => 313,
        }
    }
    /// MARIA's clock in Hz (half the board's crystal).
    pub fn maria_hz(self) -> u64 {
        match self {
            Region::Ntsc => 7_159_090,
            Region::Pal => 7_093_788,
        }
    }
    /// The first and one-past-last line a TV shows: what MAME shows, which draws the first zone a
    /// line longer than the console and so everything after it a line lower.
    pub fn visible(self) -> (u32, u32) {
        match self {
            Region::Ntsc => (26, 26 + 192 + 32),
            Region::Pal => (34, 34 + 228 + 32),
        }
    }
    /// Where a frame starts: just after the picture, where the TV's vertical blank begins. The
    /// console is switched on there and every frame runs from there, as on MAME 0.289 (its screen
    /// starts in that line).
    pub fn frame_start(self) -> u32 {
        self.visible().1 + 1
    }
    pub fn fps(self) -> f64 {
        self.maria_hz() as f64 / (LINE_CLOCKS as f64 * self.lines() as f64)
    }
}

/// One output sample's parts, each averaged over its stretch of MARIA clocks.
#[derive(Clone, Copy, Debug, Default)]
pub struct Sample {
    /// The TIA's level, 0 to 30.
    pub tia: f32,
    /// Every POKEY's levels added, 0 to 60 each.
    pub pokey: f32,
    /// The XM's YM2151, left and right, -32768 to 32767.
    pub ym: (f32, f32),
    /// A cartridge's Covox, -128 to 127.
    pub covox: f32,
    /// The Souper board's music player (the BupChip), left and right, -32768 to 32767.
    pub bup: (f32, f32),
}

/// What is plugged into a controller port.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum PortKind {
    /// Atari's two-button ProLine joystick (a one-button 2600 stick reads the same way).
    #[default]
    Joystick,
    /// The light gun (port 1): its sensor on INPT4, its trigger on the stick's up line.
    LightGun,
    /// A pair of paddles: their knobs on the TIA's INPT0-3, their buttons on the stick lines.
    Paddles,
    /// A SaveKey or AtariVox (port 2): 32 KB of EEPROM on the stick's left and right lines.
    SaveKey,
    /// The rest are in controllers.rs. New ones go at the end: a save state stores the number.
    TrakBall,
    Driving,
    Keypad,
    StMouse,
    AmigaMouse,
    /// A SNES pad on a snes2atari adapter.
    Snes,
    /// A six-button Mega Drive pad on a Mega 7800 adapter.
    Mega7800,
}

/// The controls, as the hardware sees them.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Input {
    /// Per player: up, down, left, right.
    pub dirs: [[bool; 4]; 2],
    /// Per player: the left button (button 1, "fire") and the right button (button 2).
    pub buttons: [[bool; 2]; 2],
    pub reset: bool,
    pub select: bool,
    pub pause: bool,
    /// Difficulty switches: true is A ("advanced", the right position), false is B.
    pub difficulty_a: [bool; 2],
    /// Where the light gun points: the line and the MARIA clock in that line the beam is at
    /// when it passes the spot, or None when it points off the picture.
    pub gun: Option<(u32, u32)>,
    pub trigger: bool,
    /// The four paddle knobs, 0 to 255 (port 1's two, then port 2's).
    pub paddles: [u8; 4],
    /// The paddles' buttons.
    pub paddle_buttons: [bool; 4],
}

impl Default for Input {
    /// Nothing pressed, both difficulty switches at A (where MAME and ProSystem start them).
    fn default() -> Self {
        Input {
            dirs: [[false; 4]; 2],
            buttons: [[false; 2]; 2],
            reset: false,
            select: false,
            pause: false,
            difficulty_a: [true; 2],
            gun: None,
            trigger: false,
            paddles: [0; 4],
            paddle_buttons: [false; 4],
        }
    }
}

/// What the lines between the chips hold. The core stores it after the machine in a save state, so
/// that older states still load.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Held {
    /// The last byte on the data bus. Nothing pulls the bus anywhere, so a line no chip drives
    /// keeps it.
    pub bus: u8,
    /// MARIA has asked for the processor, in a cycle that was a slow one or not.
    asked_for: bool,
    slow: bool,
    /// Her interrupt reaches the processor in the first whole cycle after this.
    nmi_from: u64,
    /// How many MARIA clocks the slow cycles have added so far.
    stretched: u64,
    /// When the processor last asked to wait for a line.
    asked: u64,
    /// VBLANK's bit 6: INPT4 and INPT5 stay low once they have been low.
    latching: bool,
    latched: [bool; 2],
}

/// The parts of the machine the processor reaches through its bus.
#[derive(Clone, Serialize, Deserialize)]
pub struct Sys {
    pub region: Region,
    /// The two 2 KB RAM chips, one after the other: $1800-$1FFF, then $2000-$27FF.
    pub ram: Vec<u8>,
    pub riot: Riot,
    pub tia: TiaSound,
    pub maria: Maria,
    pub cart: Cart,
    #[serde(skip)]
    pub bios: Option<Vec<u8>>,
    /// Memory that keeps without power, what the app saves for the game: the High Score
    /// Cartridge's 2 KB of RAM (first, when it is plugged in), then the SaveKey's 32 KB.
    pub battery: Vec<u8>,
    /// The High Score Cartridge's ROM (the player's own file) when it is plugged in, between
    /// the console and the game: at $3000-$3FFF, its RAM at $1000-$17FF.
    #[serde(skip)]
    pub hsc_rom: Option<Vec<u8>>,
    pub savekey: Option<SaveKey>,
    /// The other controllers, one a port. Kept out of the machine's own state so older states
    /// still load: the core stores them after it.
    #[serde(skip)]
    pub pads: [Pad; 2],
    #[serde(skip)]
    pub cheats: Cheats,
    /// Out of the machine's own state for the same reason.
    #[serde(skip)]
    pub held: Held,
    savekey_at: usize,
    /// The XM expansion module, when the game asks for it: 128 KB of RAM, a POKEY, a YM2151 and
    /// the High Score Cartridge's saving (xm.rs).
    pub xm: Option<Xm>,
    pub ctrl_lock: bool,
    pub ctrl_reg: u8,
    /// Now, in MARIA clocks since power-on.
    pub now: u64,
    pub line: u32,
    next_line: u64,
    dma_due: Option<u64>,
    /// Waiting for the next line (WSYNC, or DMA that ran out of time).
    halted: bool,
    nmi_edge: bool,
    pub frame_done: bool,
    pub frames: u64,
    /// 320 x lines, MARIA colour values.
    pub screen: Vec<u8>,
    pub input: Input,
    p1_one_button: bool,
    p2_one_button: bool,
    pub ports: [PortKind; 2],
    /// The paddles' capacitors: held empty while VBLANK's bit 7 is set, charging from when it
    /// clears (MARIA clocks).
    paddle_grounded: bool,
    paddle_start: u64,
    line_start: u64,
    /// Slow 1.19 MHz cycles for the TIA and the RIOT, as the real board has.
    pub slow_io: bool,
    /// Does two things as MAME 0.289 does them (for the tests against it): draws each line in one go
    /// when its DMA starts, where on the console the beam draws it dot by dot while the program
    /// runs; and reads bits nothing drives as 0, where the bus keeps its last byte.
    #[serde(skip)]
    pub as_mame: bool,
    /// A chip's voices add up evenly, and not as on their one pin (`mix`).
    #[serde(skip)]
    pub even_mix: bool,
    /// The POKEYs' level as it comes out.
    #[serde(skip)]
    pokey_out: u32,
    // ---- sound ----
    /// The TIA's sound clock as a fraction of MARIA clocks: `tia_num / tia_den` per step.
    tia_num: u64,
    tia_den: u64,
    /// When the next TIA sound step is due, in MARIA clocks times `tia_den`.
    tia_next: u64,
    tia_level: u8,
    /// When the next POKEY step is due (MARIA clocks).
    pokey_next: u64,
    pokey_level: u8,
    /// The XM's YM2151 makes a sample every `ym_num / ym_den` MARIA clocks (32 processor cycles
    /// on the board; MAME 0.289 rounds its rate to whole hertz, which its test copies).
    ym_num: u64,
    ym_den: u64,
    /// When its next sample is due, in MARIA clocks times `ym_den`.
    ym_next: u64,
    ym_level: (i32, i32),
    /// When the Souper board's music player's next sample is due, in MARIA clocks times 48,000.
    #[serde(default)]
    bup_next: u64,
    #[serde(default)]
    bup_level: (i32, i32),
    /// Sound mixed so far: level x MARIA clocks, since `mix_from`.
    mix_tia: u64,
    mix_pokey: u64,
    mix_ym: (i64, i64),
    mix_covox: u64,
    #[serde(default)]
    mix_bup: (i64, i64),
    mix_from: u64,
    /// Output samples, `out_rate` a second: the TIA's average level (0-30), the POKEYs' (0-60 each)
    /// and the YM2151's two sides (-32768 to 32767).
    #[serde(skip)]
    pub out: Vec<Sample>,
    /// When the next output sample ends, in MARIA clocks times `out_rate`.
    out_next: u64,
    out_last: u64,
    pub out_rate: u64,
    /// Every TIA sound step's level (for the tests against MAME), when switched on.
    #[serde(skip)]
    pub tia_log: Option<Vec<u8>>,
    /// Every write to the TIA's sound registers, likewise: (sound steps made before it, register,
    /// value).
    #[serde(skip)]
    pub tia_writes: Option<Vec<(u64, u8, u8)>>,
    #[serde(skip)]
    tia_steps: u64,
    /// Every POKEY clock's level (the four channels added), likewise.
    #[serde(skip)]
    pub pokey_log: Option<Vec<u8>>,
    /// Every write to a POKEY, likewise: (the first POKEY clock that sees it, MARIA clock of
    /// the write, address, value).
    #[serde(skip)]
    pub pokey_writes: Option<Vec<(u64, u64, u16, u8)>>,
    /// Every sample the XM's YM2151 makes, likewise.
    #[serde(skip)]
    pub ym_log: Option<Vec<(i32, i32)>>,
    /// Every write to it, likewise: (the MARIA clock, the clock its line started on, which of its
    /// two addresses, the value).
    #[serde(skip)]
    pub ym_writes: Option<Vec<(u64, u64, u8, u8)>>,
    /// How many samples it has made.
    ym_samples: u64,
    /// Every cycle the processor makes, likewise.
    #[serde(skip)]
    pub bus_log: Option<Vec<BusCycle>>,
}

/// A bus cycle: the MARIA clock it starts on, the line and the clock in it, the address, whether it
/// was a read, and the byte.
pub type BusCycle = (u64, u16, u16, u16, bool, u8);

impl Sys {
    pub fn new(cart: Cart, region: Region, bios: Option<Vec<u8>>) -> Sys {
        let lines = region.lines();
        let mut s = Sys {
            region,
            ram: vec![0; 0x1000],
            riot: Riot::default(),
            tia: TiaSound::default(),
            maria: Maria::default(),
            cart,
            bios,
            battery: Vec::new(),
            hsc_rom: None,
            savekey: None,
            pads: Default::default(),
            cheats: Cheats::default(),
            held: Held::default(),
            savekey_at: 0,
            xm: None,
            ctrl_lock: false,
            ctrl_reg: 0,
            now: 0,
            line: region.frame_start(),
            next_line: LINE_CLOCKS,
            dma_due: Some(DMA_START),
            halted: false,
            nmi_edge: false,
            frame_done: false,
            frames: 0,
            screen: vec![0; WIDTH * lines as usize],
            input: Input::default(),
            p1_one_button: true,
            p2_one_button: true,
            ports: [PortKind::Joystick; 2],
            paddle_grounded: false,
            paddle_start: 0,
            line_start: 0,
            slow_io: false,
            as_mame: false,
            even_mix: false,
            pokey_out: 0,
            tia_num: 228,
            tia_den: 1,
            tia_next: 228,
            tia_level: 0,
            pokey_next: 0,
            pokey_level: 0,
            ym_num: YM_SAMPLE,
            ym_den: 1,
            ym_next: 0,
            ym_level: (0, 0),
            bup_next: 0,
            bup_level: (0, 0),
            mix_tia: 0,
            mix_pokey: 0,
            mix_ym: (0, 0),
            mix_covox: 0,
            mix_bup: (0, 0),
            mix_from: 0,
            out: Vec::new(),
            out_next: 0,
            out_last: 0,
            out_rate: 48_000,
            tia_log: None,
            tia_writes: None,
            tia_steps: 0,
            pokey_log: None,
            pokey_writes: None,
            ym_log: None,
            ym_writes: None,
            ym_samples: 0,
            bus_log: None,
        };
        s.set_output_rate(48_000);
        if s.bios.is_none() {
            // No BIOS: the console as its BIOS leaves it, switched out and locked.
            s.ctrl_lock = true;
            s.ctrl_reg = 0x07;
        }
        s
    }

    /// Sets the TIA's sound clock (MARIA clocks per step, as a fraction) and when its next step
    /// comes (`first` MARIA clocks from now). The real board's period is exactly 228, and the
    /// TIA's sound clock has no fixed phase against MARIA's; MAME 0.289 rounds the TIA's clock to
    /// whole hertz, which the tests copy along with the phase MAME's writes land at.
    pub fn set_tia_period(&mut self, num: u64, den: u64, first: u64) {
        self.tia_num = num;
        self.tia_den = den;
        self.tia_next = (self.now + first) * den;
    }

    /// Sets the XM's YM2151 sample rate, as MARIA clocks per sample (`num / den`). The chip's
    /// samples are counted from power-on, so the grid keeps its place.
    pub fn set_ym_period(&mut self, num: u64, den: u64) {
        self.ym_num = num;
        self.ym_den = den;
        self.ym_next = self.ym_samples * num;
        if let Some(x) = self.xm.as_mut() {
            x.ym.sample_clocks = num / den;
        }
    }

    /// Puts the beam `clock` clocks into `line`, before the console runs (for comparing it with another
    /// one that starts elsewhere).
    pub fn set_beam(&mut self, line: u32, clock: u64) {
        self.line = line;
        self.line_start = 0;
        self.now = clock;
        self.next_line = LINE_CLOCKS;
        self.dma_due = None;
    }

    /// Output samples a second: each one averages the sound over its stretch of MARIA clocks,
    /// the stretches 149 or 150 clocks long so a second holds exactly `hz` of them.
    pub fn set_output_rate(&mut self, hz: u64) {
        self.out_rate = hz.max(1);
        self.out_last = self.now;
        self.out_next = self.now * self.out_rate + self.region.maria_hz();
    }

    /// Whether anything in the machine has a POKEY to clock.
    fn has_pokey(&self) -> bool {
        self.cart.has_pokey() || self.xm.is_some()
    }

    /// Whether the XM's YM2151 is there.
    fn has_ym(&self) -> bool {
        self.xm.is_some()
    }

    /// Plugs the XM expansion module in, with the game on top of it. Its High Score part keeps
    /// its scores in the console's battery memory, as the plain cartridge does. A cartridge that
    /// carries a YM2151 at $0460 itself (its header says so, and not the module) gets the chip
    /// switched on from the start.
    pub fn plug_xm(&mut self, hsc_rom: Option<Vec<u8>>) {
        if self.xm.is_none() {
            let mut x = Xm::default();
            x.ym_always = self.cart.info.ym_on_cart;
            self.xm = Some(x);
        }
        if let Some(rom) = hsc_rom {
            self.plug_hsc(rom);
        }
    }

    /// Plugs the High Score Cartridge in with the player's own 4 KB ROM. Its RAM starts as all
    /// $FF (as MAME and the a7800 emulator have a new one) until the app puts the saved one back.
    pub fn plug_hsc(&mut self, rom: Vec<u8>) {
        if self.hsc_rom.is_none() {
            let mut b = vec![0xFF; 0x800];
            b.extend_from_slice(&self.battery);
            self.battery = b;
            if self.savekey.is_some() {
                self.savekey_at += 0x800;
            }
        }
        self.hsc_rom = Some(rom);
    }

    /// Plugs a SaveKey into the second port (an erased one, all $FF, until the app puts the
    /// saved one back).
    pub fn plug_savekey(&mut self) {
        if self.savekey.is_none() {
            self.savekey_at = self.battery.len();
            self.battery.extend(std::iter::repeat_n(0xFF, savekey::SIZE));
            self.savekey = Some(SaveKey::default());
        }
        self.ports[1] = PortKind::SaveKey;
    }

    /// The High Score Cartridge's answer at `addr`, if it is plugged in and `addr` is its.
    fn hsc_peek(&self, addr: u16) -> Option<u8> {
        let rom = self.hsc_rom.as_ref()?;
        match addr {
            0x1000..=0x17FF => Some(self.battery[(addr & 0x7FF) as usize]),
            0x3000..=0x3FFF => Some(rom.get((addr & 0xFFF) as usize).copied().unwrap_or(0xFF)),
            _ => None,
        }
    }

    /// Rolls or turns what is in `port` over the coming frame: steps right and down.
    pub fn roll(&mut self, port: usize, x: i32, y: i32) {
        let frame = LINE_CLOCKS * self.region.lines() as u64;
        self.pads[port].x.roll(x, self.now, frame);
        self.pads[port].y.roll(y, self.now, frame);
    }

    /// The four lines of port A the console drives on controller port `p`.
    fn port_drive(&self, p: usize) -> u8 {
        let drive = self.riot.pa_drive();
        if p == 0 {
            drive >> 4
        } else {
            drive & 0x0F
        }
    }

    /// The console's drive on port A changed: whatever listens to it sees its lines.
    fn update_ports(&mut self) {
        for p in 0..2 {
            let drive = self.port_drive(p);
            self.pads[p].drive(drive);
        }
        if let Some(k) = self.savekey.as_mut() {
            let drive = self.riot.pa_drive();
            let at = self.savekey_at;
            k.lines(drive & 0x08 != 0, drive & 0x04 != 0, &mut self.battery[at..at + savekey::SIZE]);
        }
    }

    fn bios_enabled(&self) -> bool {
        self.bios.is_some() && self.ctrl_reg & 0x04 == 0
    }

    // ---- time ------------------------------------------------------------------------------

    /// Brings the sound chips up to `t`.
    fn sound_to(&mut self, t: u64) {
        loop {
            let tia_at = self.tia_next.div_ceil(self.tia_den);
            let pokey_at = if self.has_pokey() { self.pokey_next } else { u64::MAX };
            let ym_at = if self.has_ym() { self.ym_next.div_ceil(self.ym_den) } else { u64::MAX };
            let bup_at = if self.cart.bupchip.is_some() { self.bup_next.div_ceil(BUP_RATE) } else { u64::MAX };
            let out_at = self.out_next.div_ceil(self.out_rate);
            let next = tia_at.min(pokey_at).min(ym_at).min(bup_at).min(out_at);
            if next > t {
                break;
            }
            self.mix_to(next);
            if next == tia_at {
                self.tia_level = self.tia.clock();
                if let Some(log) = self.tia_log.as_mut() {
                    log.push(self.tia_level);
                }
                self.tia_steps += 1;
                self.tia_next += self.tia_num;
            }
            if next == pokey_at {
                self.pokey_level = self.cart.clock_pokeys();
                if let Some(x) = self.xm.as_mut() {
                    self.pokey_level += x.clock_pokey();
                }
                if let Some(log) = self.pokey_log.as_mut() {
                    log.push(self.pokey_level);
                }
                self.pokey_out = if self.even_mix {
                    self.pokey_level as u32 * STEP
                } else {
                    self.cart.pokeys_out() + self.xm.as_ref().map_or(0, |x| x.pokey_out())
                };
                self.pokey_next += CYCLE;
            }
            if next == ym_at {
                if let Some(x) = self.xm.as_mut() {
                    self.ym_level = x.ym.sample(ym_at);
                }
                if let Some(log) = self.ym_log.as_mut() {
                    log.push(self.ym_level);
                }
                self.ym_samples += 1;
                self.ym_next += self.ym_num;
            }
            if next == bup_at {
                if let Some(b) = self.cart.bupchip.as_mut() {
                    let (l, r) = b.next_sample();
                    self.bup_level = (l as i32, r as i32);
                }
                self.bup_next += self.region.maria_hz();
            }
            if next == out_at {
                let p = (out_at - self.out_last).max(1) as f32;
                self.out.push(Sample {
                    tia: self.mix_tia as f32 / STEP as f32 / p,
                    pokey: self.mix_pokey as f32 / STEP as f32 / p,
                    ym: (self.mix_ym.0 as f32 / p, self.mix_ym.1 as f32 / p),
                    covox: if self.cart.covox.is_some() { self.mix_covox as f32 / p - 128.0 } else { 0.0 },
                    bup: (self.mix_bup.0 as f32 / p, self.mix_bup.1 as f32 / p),
                });
                self.mix_covox = 0;
                self.mix_bup = (0, 0);
                self.mix_tia = 0;
                self.mix_pokey = 0;
                self.mix_ym = (0, 0);
                self.out_last = out_at;
                self.out_next += self.region.maria_hz();
            }
        }
        self.mix_to(t);
    }

    /// Before the processor reads or writes POKEY: its clocks up to the one this cycle starts
    /// (that one already sees a write), as on MAME 0.289.
    fn pokey_sync(&mut self) {
        self.sound_to(self.now.saturating_sub(1));
    }

    /// True if `addr` is the XM's FM chip. Its reads and writes bring the sound right up to the
    /// moment (MAME 0.289 does the same), while POKEY's stop a clock short.
    fn is_ym(&self, addr: u16) -> bool {
        self.xm.as_ref().is_some_and(|x| matches!(x.low_kind(addr), crate::xm::Low::Ym))
    }

    /// Brings the sound chips up to the processor's cycle before a read or write of one of them.
    fn chip_sync(&mut self, addr: u16) {
        if self.is_ym(addr) || (addr == 0x0430 && self.cart.covox.is_some()) {
            self.sound_to(self.now);
        } else if self.has_pokey() {
            self.pokey_sync();
        }
    }

    fn log_bus(&mut self, addr: u16, read: bool, v: u8) {
        let (now, line, clock) = (self.now, self.line as u16, self.now.wrapping_sub(self.line_start) as u16);
        if let Some(log) = self.bus_log.as_mut() {
            log.push((now, line, clock, addr, read, v));
        }
    }

    fn log_pokey_write(&mut self, addr: u16, v: u8) {
        let (clock, now) = (self.pokey_next / CYCLE, self.now);
        if let Some(log) = self.pokey_writes.as_mut() {
            log.push((clock, now, addr, v));
        }
    }

    fn mix_to(&mut self, t: u64) {
        if t > self.mix_from {
            let dt = t - self.mix_from;
            let tia = if self.even_mix { self.tia_level as u32 * STEP } else { mix().tia(self.tia_level) };
            self.mix_tia += tia as u64 * dt;
            self.mix_pokey += self.pokey_out as u64 * dt;
            if let Some(c) = self.cart.covox {
                self.mix_covox += c as u64 * dt;
            }
            self.mix_ym.0 += self.ym_level.0 as i64 * dt as i64;
            self.mix_ym.1 += self.ym_level.1 as i64 * dt as i64;
            self.mix_bup.0 += self.bup_level.0 as i64 * dt as i64;
            self.mix_bup.1 += self.bup_level.1 as i64 * dt as i64;
            self.mix_from = t;
        }
    }

    /// Everything due before the processor's next cycle, which starts at `self.now`: new lines,
    /// MARIA's DMA, and waiting out a halt. A cycle runs before an event only if it is over by the
    /// time the event comes (it can't be cut in two), the way MAME's scheduler runs a processor.
    fn catch_up(&mut self, len: u64, write: bool) {
        if !self.as_mame {
            return self.catch_up_with_chips(len, write);
        }
        loop {
            if self.now + len > self.next_line {
                self.start_line();
                continue;
            }
            if let Some(at) = self.dma_due {
                if self.now + len > at {
                    self.dma_due = None;
                    self.dma(at);
                    continue;
                }
            }
            if self.halted {
                // The processor's clock keeps its own beat while it waits: it starts again on
                // its last beat before the line begins.
                let wait = self.next_line - self.now;
                self.now += wait - wait % CYCLE;
                continue;
            }
            break;
        }
    }

    /// The same as the console's chips do it. MARIA asks for the processor at one clock of the line.
    /// The first cycle to begin from there on still runs; the next one has put out its address when
    /// she takes the bus, and is done when she gives it back. A processor waiting for the line (WSYNC)
    /// goes on reading, and only a read can wait.
    fn catch_up_with_chips(&mut self, len: u64, write: bool) {
        loop {
            if self.now + HALF >= self.next_line {
                self.start_line();
            } else if self.held.asked_for {
                self.held.asked_for = false;
                self.take_bus(len);
            } else if self.halted && !write {
                self.halt_due(CYCLE);
                self.now += CYCLE;
            } else {
                self.halt_due(len);
                break;
            }
        }
    }

    /// Whether MARIA asks for the processor by the time a cycle `len` clocks long begins.
    fn halt_due(&mut self, len: u64) {
        if self.dma_due.is_some_and(|at| self.now >= at) {
            self.dma_due = None;
            self.held.asked_for = true;
            self.held.slow = len > CYCLE;
        }
    }

    /// MARIA has the bus, for a line's work or for finding the picture's first zone. `now` moves on
    /// by the cycles the processor loses to it; `len` is how long the cycle she cuts in two is. A slow
    /// cycle gives her sequencer a head start.
    fn take_bus(&mut self, len: u64) {
        let start = 2 * (len > CYCLE) as u64 + self.held.slow as u64;
        let mut maria = std::mem::take(&mut self.maria);
        let limit = (self.next_line + self.held.slow as u64).saturating_sub(self.now + 2) as u32;
        let (res, last) = {
            let me = &*self;
            let mut last = me.held.bus;
            let mut mem = |a: u16| {
                last = me.dma_peek(a);
                last
            };
            let res = if me.line == 15 { maria.first_zone(&mut mem) } else { maria.fill_line(limit, &mut mem) };
            (res, last)
        };
        self.maria = maria;
        self.held.bus = last;
        if res.cycles > 0 {
            self.now += (res.cycles as u64 + HANDOVER - start).div_ceil(CYCLE) * CYCLE;
        }
        if res.nmi {
            self.nmi_edge = true;
            self.held.nmi_from = self.now + len;
        }
    }

    /// The picture's line drawn as far as the beam is at `at`.
    fn draw_to(&mut self, at: u64) {
        let dots = at.saturating_sub(self.line_start + FIRST_DOT).min(WIDTH as u64) as usize;
        let row = self.line as usize * WIDTH;
        self.maria.draw(dots, &mut self.screen[row..row + WIDTH]);
    }

    fn start_line(&mut self) {
        let at = self.next_line;
        self.draw_to(at);
        self.sound_to(at);
        self.line_start = at;
        self.line += 1;
        let lines = self.region.lines();
        if self.line >= lines {
            self.line = 0;
        }
        if self.line == self.region.frame_start() {
            self.frame_done = true;
            self.frames += 1;
        }
        self.maria.line_start(self.line, lines);
        // A wait asked for as the line runs out is for the line after it.
        let next = !self.as_mame && self.held.asked + CYCLE + HALF >= at;
        if self.halted && !next {
            self.halted = false;
            self.maria.wsync = false;
        }
        self.dma_due = Some(at + DMA_START);
        if !self.as_mame {
            self.maria.swap();
            self.dma_due = match self.line {
                15 => Some(at + ROW_STARTS),
                l if l > 15 && l < lines - 5 => Some(at + DMA_START),
                _ => None,
            };
        }
        self.next_line = at + LINE_CLOCKS;
    }

    fn dma(&mut self, at: u64) {
        let lines = self.region.lines();
        let line = self.line;
        let mut maria = std::mem::take(&mut self.maria);
        let (res, bus) = {
            let me = &*self;
            let mut last = me.held.bus;
            let mut mem = |a: u16| {
                last = me.dma_peek(a);
                last
            };
            let res = maria.line(line, lines, &mut mem);
            (res, last)
        };
        self.maria = maria;
        self.held.bus = if self.as_mame { 0 } else { bus };
        if self.as_mame {
            self.draw_to(self.next_line);
        }
        if res.overrun {
            self.halted = true;
        } else if res.cycles > 0 && !self.halted {
            // The processor loses that many of its own cycles, rounded up: MARIA lets go of it on
            // the beat of the processor's clock it stopped it on.
            let _ = at;
            self.now += (res.cycles as u64).div_ceil(4) * CYCLE;
        }
        if res.nmi {
            self.nmi_edge = true;
        }
    }

    // ---- memory ----------------------------------------------------------------------------

    /// What MARIA's DMA reads: memory without side effects.
    fn dma_peek(&self, addr: u16) -> u8 {
        match addr {
            0x0040..=0x00FF | 0x0140..=0x01FF => self.ram[0x800 + (addr & 0x1FF) as usize],
            0x0400..=0x047F | 0x0800..=0x17FF | 0x3000..=0x3FFF => {
                self.cart.peek_low(addr, true).or_else(|| self.hsc_peek(addr)).unwrap_or(0)
            }
            0x0480..=0x04FF | 0x0580..=0x05FF => self.riot.ram[(addr & 0x7F) as usize],
            0x1800..=0x1FFF => self.ram[(addr - 0x1800) as usize],
            0x2000..=0x27FF => self.ram[(addr - 0x1800) as usize],
            0x4000..=0xFFFF => {
                if let Some(x) = self.xm.as_ref().filter(|x| x.ram_at(addr)) {
                    x.read_ram(addr, true)
                } else if addr >= 0xC000 && self.bios_enabled() {
                    self.bios_read(addr)
                } else {
                    self.cart.maria_peek(addr)
                }
            }
            _ => 0,
        }
    }

    fn bios_read(&self, addr: u16) -> u8 {
        let b = self.bios.as_ref().unwrap();
        // A 4 KB BIOS sits at $F000 with $FF below it; a 16 KB one fills $C000-$FFFF.
        let off = (addr - 0xC000) as usize;
        let start = 0x4000 - b.len().min(0x4000);
        if off >= start {
            b[off - start]
        } else {
            0xFF
        }
    }

    fn is_slow(addr: u16) -> bool {
        // The board drops to 1.19 MHz for the TIA ($00-$1F and its mirrors) and the RIOT.
        matches!(addr, 0x0000..=0x001F | 0x0100..=0x011F | 0x0200..=0x021F | 0x0300..=0x031F)
            || Self::riot_io(addr)
            || matches!(addr, 0x0480..=0x04FF | 0x0580..=0x05FF)
    }

    fn riot_io(addr: u16) -> bool {
        addr & !0x0160 & 0xFF80 == 0x0280 && addr < 0x0400
    }

    /// A paddle's capacitor is charged once the time since VBLANK let it go passes its knob
    /// (about 97 processor cycles a step, as the 7800 community's a7800 measures it).
    fn paddle_charged(&self, i: usize) -> bool {
        if self.paddle_grounded {
            return false;
        }
        let steps = (self.now - self.paddle_start) / (97 * CYCLE);
        steps > self.input.paddles[i] as u64
    }

    /// The light gun's sensor sees the beam when it passes within eight dots of where it aims.
    fn gun_lit(&self) -> bool {
        let Some((line, clock)) = self.input.gun else { return false };
        let beam = (self.now.saturating_sub(self.line_start) / 2) as i64;
        let dx = beam - (clock / 2) as i64;
        let dy = self.line as i64 - line as i64;
        dx * dx + dy * dy < 64
    }

    /// INPT0-5 (`reg` $08-$0D) as the controllers in controllers.rs leave them, or None when
    /// that register's port has another kind.
    fn pad_input(&self, reg: u8) -> Option<bool> {
        // Pins 9 and 5 of the first port, the same of the second, then each port's pin 6.
        let (p, fire) = if reg < 0x0C { ((reg as usize - 8) / 2, false) } else { (reg as usize - 0x0C, true) };
        let col = if fire { 2 } else { reg as u32 & 1 };
        let pad = &self.pads[p];
        let [button, second] = self.input.buttons[p];
        let one_button = if p == 0 { self.p1_one_button } else { self.p2_one_button };
        Some(match self.ports[p] {
            PortKind::Keypad => !pad.keypad_column(self.port_drive(p), col),
            PortKind::TrakBall | PortKind::Driving => fire && !button,
            // The second button pulls both of the other lines low: programs read either one.
            PortKind::StMouse | PortKind::AmigaMouse => !(if fire { button } else { second }),
            // In two-button mode the console holds pin 6 at 5 volts, over the pad's data.
            PortKind::Snes => fire && (!one_button || pad.snes_data()),
            // Its A and B are the stick's left and right buttons.
            PortKind::Mega7800 => {
                let held = |b: u16| pad.buttons & b != 0;
                match col {
                    0 => held(mega::B),
                    1 => held(mega::A),
                    _ => !(one_button && held(mega::A | mega::B)),
                }
            }
            _ => return None,
        })
    }

    /// The TIA's answer. It drives bit 7 only, and bit 6 for all but one of its collision registers
    /// (always clear: MARIA draws the picture); the rest of the byte is what the bus held, for most
    /// instructions the last byte of the instruction itself. M.I.A. and Choplifter! count on that.
    fn tia_read(&mut self, offset: u8) -> u8 {
        let reg = offset & 0x0F;
        let (v, driven) = match reg {
            0x06 => (0, 0x80),
            0x00..=0x07 => (0, 0xC0),
            0x08..=0x0D => ((self.tia_input(reg) as u8) << 7, 0x80),
            _ => (0, 0),
        };
        v | self.held.bus & !driven
    }

    /// INPT0-5 (`reg` $08-$0D): whether the line is high.
    fn tia_input(&mut self, reg: u8) -> bool {
        let high = self.pad_input(reg).unwrap_or_else(|| self.own_input(reg));
        if reg < 0x0C {
            return high;
        }
        let latched = &mut self.held.latched[reg as usize - 0x0C];
        *latched |= self.held.latching && !high;
        high && !*latched
    }

    /// The same for the devices that aren't in controllers.rs.
    fn own_input(&self, reg: u8) -> bool {
        let b = &self.input.buttons;
        let (p, fire) = if reg < 0x0C { ((reg as usize - 8) / 2, false) } else { (reg as usize - 0x0C, true) };
        let paddles = self.ports[p] == PortKind::Paddles;
        let one_button = if p == 0 { self.p1_one_button } else { self.p2_one_button };
        if !fire {
            // The two buttons have lines of their own only while the program has the port set for
            // them; otherwise either one pulls the fire line, and these stay low. (MAME gives both.)
            return if paddles {
                self.paddle_charged(reg as usize - 8)
            } else {
                b[p][1 - (reg as usize & 1)] && (self.as_mame || !one_button)
            };
        }
        match self.ports[p] {
            PortKind::LightGun if p == 0 => !self.gun_lit(),
            _ if paddles => true,
            _ => !((b[p][0] || b[p][1]) && one_button),
        }
    }

    /// VBLANK's bit: low from the start of the console's row 16 to five rows before the last.
    fn vblank(&self) -> u8 {
        let row = self.line + (self.now + HALF >= self.line_start + ROW_STARTS) as u32;
        if (16..self.region.lines() - 5).contains(&row) { 0x00 } else { 0x80 }
    }

    /// MARIA's answer: her status register drives bit 7, and nothing else of hers can be read.
    fn maria_read(&self, offset: u8) -> u8 {
        if offset & 0x1F == 0x08 {
            let vblank = if self.as_mame { self.maria.vblank } else { self.vblank() };
            vblank | self.held.bus & 0x7F
        } else {
            self.held.bus
        }
    }

    fn tia_write(&mut self, offset: u8, v: u8) {
        if !self.ctrl_lock {
            // INPTCTRL answers every TIA address until it locks itself.
            self.ctrl_lock = v & 0x01 != 0;
            self.ctrl_reg = v;
        } else if offset & 0x1F == 0x01 {
            // VBLANK: bit 6 makes INPT4 and INPT5 remember a press; clearing it forgets.
            self.held.latching = v & 0x40 != 0;
            self.held.latched = [false; 2];
            // Bit 7 holds the paddles' capacitors empty; letting go starts their count.
            if v & 0x80 != 0 {
                self.paddle_grounded = true;
            } else if self.paddle_grounded {
                self.paddle_grounded = false;
                self.paddle_start = self.now;
            }
        }
        self.sound_to(self.now);
        if let Some(log) = self.tia_writes.as_mut() {
            if (0x15..=0x1A).contains(&(offset & 0x1F)) {
                log.push((self.tia_steps, offset & 0x1F, v));
            }
        }
        self.tia.write(offset, v);
        // A new volume is heard at once, not from the next sound clock.
        self.tia_level = self.tia.level();
    }

    fn pa_in(&self) -> u8 {
        let mut v = 0xFF;
        for p in 0..2 {
            let shift = if p == 0 { 4 } else { 0 };
            let (pad, now) = (&self.pads[p], self.now);
            let lines = match self.ports[p] {
                PortKind::TrakBall => pad.trakball_lines(now),
                PortKind::StMouse => pad.st_mouse_lines(now),
                PortKind::AmigaMouse => pad.amiga_mouse_lines(now),
                PortKind::Driving => pad.driving_lines(now),
                PortKind::Mega7800 => pad.mega_lines().unwrap_or(0x0F),
                _ => 0x0F,
            };
            v &= !((!lines & 0x0F) << shift);
            match self.ports[p] {
                PortKind::Mega7800 if pad.mega_lines().is_some() => {}
                PortKind::Joystick | PortKind::Mega7800 => {
                    for (i, &on) in self.input.dirs[p].iter().enumerate() {
                        if on {
                            v &= !(1 << (shift + i));
                        }
                    }
                }
                PortKind::LightGun => {
                    // The gun's trigger reads high on the stick's up line while pulled, low
                    // otherwise; its other lines read high.
                    v &= !(0x01 << shift);
                    if self.input.trigger {
                        v |= 1 << shift;
                    }
                }
                PortKind::Paddles => {
                    // The two paddles' buttons, on the stick's right and left lines.
                    if self.input.paddle_buttons[2 * p] {
                        v &= !(0x08 << shift);
                    }
                    if self.input.paddle_buttons[2 * p + 1] {
                        v &= !(0x04 << shift);
                    }
                }
                PortKind::SaveKey => {
                    // SDA, on the left line, low while the EEPROM pulls it; SCL reads high.
                    if self.savekey.as_ref().is_some_and(|k| !k.sda_out()) {
                        v &= !(0x04 << shift);
                    }
                }
                _ => {}
            }
        }
        v
    }

    fn pb_in(&self) -> u8 {
        let i = &self.input;
        let mut v = 0xFF;
        if i.reset {
            v &= !0x01;
        }
        if i.select {
            v &= !0x02;
        }
        if i.pause {
            v &= !0x08;
        }
        if !i.difficulty_a[0] {
            v &= !0x40;
        }
        if !i.difficulty_a[1] {
            v &= !0x80;
        }
        v
    }

    /// The cheat codes for the console's memory, written before a frame runs.
    fn write_cheats(&mut self) {
        for i in 0..self.cheats.ram.len() {
            let c = self.cheats.ram[i];
            if c.compare.is_none_or(|x| x == self.read_mem(c.addr)) {
                self.write_mem(c.addr, c.value);
            }
        }
    }

    fn update_buttons_mode(&mut self) {
        let pb = self.riot.pb_drive();
        self.p1_one_button = pb & 0x04 != 0;
        self.p2_one_button = pb & 0x10 != 0;
    }

    fn read_mem(&mut self, addr: u16) -> u8 {
        match addr {
            0x0000..=0x001F | 0x0100..=0x011F | 0x0200..=0x021F | 0x0300..=0x031F => self.tia_read(addr as u8),
            0x0020..=0x003F | 0x0120..=0x013F | 0x0220..=0x023F | 0x0320..=0x033F => self.maria_read(addr as u8),
            0x0040..=0x00FF | 0x0140..=0x01FF => self.ram[0x800 + (addr & 0x1FF) as usize],
            0x0400..=0x047F | 0x0800..=0x17FF | 0x3000..=0x3FFF => {
                self.chip_sync(addr);
                let now = self.now;
                if let Some(v) = self.xm.as_mut().and_then(|x| x.read_low(addr, now)) {
                    return v;
                }
                match self.cart.read_low(addr) {
                    Some(v) => v,
                    None => self.hsc_peek(addr).unwrap_or(self.held.bus),
                }
            }
            0x0480..=0x04FF | 0x0580..=0x05FF => self.riot.ram[(addr & 0x7F) as usize],
            0x1800..=0x1FFF => self.ram[(addr - 0x1800) as usize],
            0x2000..=0x27FF => self.ram[(addr - 0x1800) as usize],
            0x4000..=0xFFFF => {
                if self.xm.as_ref().is_some_and(|x| x.ram_at(addr)) {
                    return self.xm.as_ref().unwrap().read_ram(addr, false);
                }
                if addr >= 0xC000 && self.bios_enabled() {
                    self.bios_read(addr)
                } else {
                    if addr < 0x8000 && self.cart.has_pokey() {
                        self.pokey_sync();
                    }
                    if !self.cart.answers(addr) {
                        return self.held.bus;
                    }
                    self.cart.read(addr)
                }
            }
            a if Self::riot_io(a) => {
                let (pa, pb) = (self.pa_in(), self.pb_in());
                self.riot.read_io(a, self.now - self.held.stretched, pa, pb)
            }
            _ => self.held.bus,
        }
    }

    fn write_mem(&mut self, addr: u16, v: u8) {
        match addr {
            0x0000..=0x001F | 0x0100..=0x011F | 0x0200..=0x021F | 0x0300..=0x031F => self.tia_write(addr as u8, v),
            0x0020..=0x003F | 0x0120..=0x013F | 0x0220..=0x023F | 0x0320..=0x033F => {
                // What the beam has drawn keeps its colours; the write counts from the cycle's end.
                self.draw_to(self.now + if self.as_mame { CYCLE } else { HALF });
                if self.maria.write(addr as u8, v) {
                    self.halted = true;
                    self.held.asked = self.now;
                }
            }
            0x0040..=0x00FF | 0x0140..=0x01FF => self.ram[0x800 + (addr & 0x1FF) as usize] = v,
            0x0400..=0x047F | 0x0800..=0x17FF | 0x3000..=0x3FFF => {
                self.chip_sync(addr);
                let now = self.now;
                if let Some(x) = self.xm.as_mut() {
                    if !matches!(x.low_kind(addr), crate::xm::Low::None | crate::xm::Low::HscRam) {
                        let ym = matches!(x.low_kind(addr), crate::xm::Low::Ym);
                        if x.write_low(addr, v, now) {
                            self.log_pokey_write(addr, v);
                        }
                        if ym {
                            let (at, line) = (self.now, self.line_start);
                            if let Some(log) = self.ym_writes.as_mut() {
                                log.push((at, line, addr as u8 & 1, v));
                            }
                        }
                        return;
                    }
                }
                match self.cart.write_low(addr, v) {
                    Some(true) => self.log_pokey_write(addr, v),
                    Some(false) => {}
                    None => {
                        if self.hsc_rom.is_some() && (0x1000..0x1800).contains(&addr) {
                            self.battery[(addr & 0x7FF) as usize] = v;
                        }
                    }
                }
            }
            0x0480..=0x04FF | 0x0580..=0x05FF => self.riot.ram[(addr & 0x7F) as usize] = v,
            0x1800..=0x1FFF => self.ram[(addr - 0x1800) as usize] = v,
            0x2000..=0x27FF => self.ram[(addr - 0x1800) as usize] = v,
            0x4000..=0xFFFF => {
                if self.xm.as_ref().is_some_and(|x| x.ram_at(addr)) {
                    self.xm.as_mut().unwrap().write_ram(addr, v);
                    return;
                }
                if addr < 0x8000 && self.cart.has_pokey() {
                    self.pokey_sync();
                }
                if addr >= 0x8000 && addr & 7 == 7 && self.cart.bupchip.is_some() {
                    // A command for the music player: its samples up to now come first.
                    self.sound_to(self.now);
                }
                if self.cart.write(addr, v) {
                    self.log_pokey_write(addr, v);
                }
            }
            a if Self::riot_io(a) => {
                self.riot.write_io(a, v, self.now - self.held.stretched);
                self.update_buttons_mode();
                self.update_ports();
            }
            _ => {}
        }
    }

    /// A slow cycle holds the processor's clock, and the RIOT and a POKEY on the cartridge run on it.
    fn stretch(&mut self, len: u64) {
        self.held.stretched += len - CYCLE;
        if len > CYCLE && self.has_pokey() {
            self.sound_to(self.now - (len - CYCLE));
            self.pokey_next += len - CYCLE;
        }
    }

    fn cycle_len(&self, addr: u16) -> u64 {
        if self.slow_io && Self::is_slow(addr) {
            SLOW_CYCLE
        } else {
            CYCLE
        }
    }
}

impl Bus for Sys {
    fn read(&mut self, addr: u16) -> u8 {
        let len = self.cycle_len(addr);
        self.catch_up(len, false);
        let mut v = self.read_mem(addr);
        if addr >= 0x4000 && !self.cheats.rom.is_empty() {
            v = self.cheats.read(addr, v);
        }
        self.held.bus = if self.as_mame { 0 } else { v };
        self.log_bus(addr, true, v);
        self.now += len;
        self.stretch(len);
        v
    }

    fn write(&mut self, addr: u16, value: u8) {
        let len = self.cycle_len(addr);
        self.catch_up(len, true);
        self.held.bus = value;
        self.log_bus(addr, false, value);
        self.write_mem(addr, value);
        self.now += len;
        self.stretch(len);
    }

    /// The 7800 itself drives nothing onto the processor's IRQ line; a cartridge whose header says
    /// so connects its POKEY's or its YM2151's interrupt to it.
    fn irq(&mut self) -> bool {
        let wired = self.cart.info.irq;
        if wired == 0 {
            return false;
        }
        // The chips' timers run on in between, so bring them up to this cycle first.
        let now = self.now;
        self.sound_to(now);
        if self.cart.irq() {
            return true;
        }
        wired & crate::cart::IRQ_YM != 0 && self.xm.as_mut().is_some_and(|x| x.ym_irq(now))
    }

    fn take_nmi(&mut self) -> bool {
        if self.now <= self.held.nmi_from {
            return false;
        }
        std::mem::take(&mut self.nmi_edge)
    }
}

/// The whole console.
#[derive(Clone, Serialize, Deserialize)]
pub struct Atari7800 {
    pub cpu: M6502,
    pub sys: Sys,
}

impl Atari7800 {
    pub fn new(cart: Cart, region: Region, bios: Option<Vec<u8>>) -> Atari7800 {
        let mut m = Atari7800 { cpu: M6502::new(), sys: Sys::new(cart, region, bios) };
        m.reset();
        m
    }

    /// The console's reset (the Reset switch on a 7800 is a game input; this is power-on/reset).
    pub fn reset(&mut self) {
        self.sys.cart.reset();
        if let Some(x) = self.sys.xm.as_mut() {
            x.reset();
        }
        self.sys.maria = Maria::default();
        if self.sys.bios.is_some() {
            self.sys.ctrl_lock = false;
            self.sys.ctrl_reg = 0;
        }
        self.cpu.reset(&mut self.sys);
    }

    /// Runs until the current frame is finished (the start of line 0).
    pub fn run_frame(&mut self) {
        self.sys.frame_done = false;
        self.sys.write_cheats();
        while !self.sys.frame_done {
            self.cpu.step(&mut self.sys);
        }
        let now = self.sys.now;
        self.sys.sound_to(now);
    }

    /// The visible picture: `rows` lines of 320 MARIA colour values from line `first`.
    pub fn picture(&self, first: u32, rows: u32) -> &[u8] {
        let s = first as usize * WIDTH;
        &self.sys.screen[s..s + rows as usize * WIDTH]
    }
}
