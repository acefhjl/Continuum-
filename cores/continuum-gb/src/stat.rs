//! The STAT interrupt: when the picture hardware asks for it, and what a write to STAT or LYC
//! does about it.
//!
//! A line of the picture has at most four moments that can ask: the object scan coming up, LY
//! reaching LYC, the end of mode 3 and the start of VBlank. All of them share one line to the
//! CPU, which only notices it rising, so a moment is not noticed while another one's enable
//! already holds the line up. The hardware decides that with STAT and LYC as they were a little
//! before the moment, not as a write on the way has just made them: `Asks` keeps both, as they
//! are and as each comparison still sees them.
//!
//! A write can raise the line by itself. A Game Boy sees every enable on for an instant when STAT
//! is written; a Color only what the write newly switches on.
//!
//! The rules are held to Gambatte's tests (`tests/gambatte.rs`), whose answers were read off a
//! Game Boy and a Color, and the emulator of the same name was read for what they are (GPL-2.0;
//! none of its code is here).

use serde::{Deserialize, Serialize};

use super::{Ppu, LINE};

const LYC: u8 = 0x40;
const SCAN: u8 = 0x20;
const VBLANK: u8 = 0x10;
const HBLANK: u8 = 0x08;

/// Dots in a frame.
const FRAME: u32 = 154 * LINE as u32;

/// A dot of `Ppu::dot` at which a write sees the line it is counted against begin: up to there a
/// write still belongs to the line before.
const LINE_AT: u16 = 8;

/// A register as one of the comparisons sees it: the value it uses, and the one that takes its
/// place unless the moment it is compared at comes within a few ticks of the write.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
struct Seen {
    now: u8,
    /// The value on its way, and where in the frame it was written.
    next: Option<(u8, u32)>,
}

impl Seen {
    fn set(v: u8) -> Seen {
        Seen { now: v, next: None }
    }
}

/// What the interrupt line's comparisons see of STAT and LYC. Carried after the fixed layout of a
/// save state (gb.rs), like `Clock`.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct Asks {
    /// STAT's enables and LYC as last written. (The registers themselves can be a tick behind.)
    stat: u8,
    lyc: u8,
    /// As the moments that belong to a mode see them.
    mode_stat: Seen,
    mode_lyc: Seen,
    /// As the LY=LYC moment sees them, and where in the frame it looks next.
    lyc_stat: u8,
    lyc_lyc: u8,
    lyc_at: Option<u32>,
    /// HBlank's enable was on at some time since the last HBlank: this one is looked at.
    hblank_armed: bool,
    /// Mode 3 is over on this line, as the interrupt line knows it.
    hblank: bool,
    /// Ticks until a request already decided on is made (a Color's LYC write).
    soon: u8,
}

/// The dots from `from` to the next time the frame is at `to`: never 0.
fn until(from: u32, to: u32) -> u32 {
    (to + FRAME - from - 1) % FRAME + 1
}

/// Where in the frame LY=LYC looks for this LYC: as LY's line begins, and for line 0, whose LY
/// comes early, in line 153.
fn lyc_place(stat: u8, lyc: u8) -> Option<u32> {
    let line = u32::from(LINE);
    (stat & LYC != 0 && lyc < 154).then(|| if lyc == 0 { 153 * line + 6 } else { u32::from(lyc) * line - 2 })
}

impl Ppu {
    /// The line and the ticks of the CPU's clock left in it, as a write on this dot counts them.
    fn line_left(&self) -> (u8, i32) {
        let ds = u32::from(self.clock.double);
        if self.dot >= LINE_AT {
            (self.ly, i32::from(LINE + LINE_AT - self.dot) << ds)
        } else {
            (if self.ly == 0 { 153 } else { self.ly - 1 }, i32::from(LINE_AT - self.dot) << ds)
        }
    }

    /// The LY that LYC is compared with, and the ticks it still is.
    fn compared(&self) -> (u8, i32) {
        let ds = i32::from(self.clock.double);
        let (ly, left) = self.line_left();
        let line = i32::from(LINE) << ds;
        if ly == 153 {
            let left = left - (line - 6 - 6 * ds);
            if left > 0 { (153, left) } else { (0, left + line) }
        } else {
            let left = left - (2 + 2 * ds);
            if left > 0 { (ly, left) } else { (ly + 1, left + line) }
        }
    }

    /// Where in the frame this dot is.
    fn place(&self) -> u32 {
        (u32::from(self.ly) * u32::from(LINE) + u32::from(self.dot) + FRAME - u32::from(LINE_AT)) % FRAME
    }

    /// Ticks from a write now to the frame being at `to`.
    fn ticks_to(&self, to: Option<u32>) -> u32 {
        to.map_or(u32::MAX, |t| until(self.place(), t) << u32::from(self.clock.double))
    }

    /// Whether mode 3 is still to end on the line a write now is counted against.
    fn hblank_to_come(&self) -> bool {
        self.dot >= LINE_AT && self.ly < 144 && !self.asks.hblank
    }

    /// Everything the comparisons see is what the registers hold (the LCD coming on, or a state
    /// from before any of this was saved).
    pub(crate) fn asks_reset(&mut self, whole: bool) {
        let (stat, lyc) = (self.stat_enable, self.lyc);
        let a = &mut self.asks;
        (a.stat, a.lyc) = (stat, lyc);
        if whole {
            a.mode_stat = Seen::set(stat);
        }
        a.mode_lyc = Seen::set(lyc);
        (a.lyc_stat, a.lyc_lyc) = (stat, lyc);
        a.lyc_at = lyc_place(stat, lyc);
        a.hblank_armed = stat & HBLANK != 0;
        a.hblank = false;
        a.soon = 0;
    }

    /// An older state's: with the line where it is.
    pub(crate) fn adopt_asks(&mut self) {
        self.asks_reset(true);
        self.asks.hblank = self.ly < 144 && self.dot >= LINE_AT && self.clock.end != 0 && self.dot > self.clock.end;
    }

    /// `seen` as it is for a moment on this dot: a value written more than `hold` ticks ago counts.
    fn settled(&self, seen: Seen, hold: u32) -> u8 {
        match seen.next {
            // The moment is at the end of this dot.
            Some((v, at)) if until(at, (self.place() + 1) % FRAME) << u32::from(self.clock.double) > hold => v,
            _ => seen.now,
        }
    }

    fn mode_stat(&self) -> u8 {
        self.settled(self.asks.mode_stat, if self.cgb_hardware { 2 } else { 0 })
    }

    fn mode_lyc(&self) -> u8 {
        let hold = 1 - u32::from(self.clock.double) + if self.cgb_hardware { 5 } else { 0 };
        self.settled(self.asks.mode_lyc, hold)
    }

    fn mode_looked(&mut self) {
        self.asks.mode_stat = Seen::set(self.asks.stat);
        self.asks.mode_lyc = Seen::set(self.asks.lyc);
    }

    /// Line `ly`'s object scan is coming up. HBlank's enable holds the line up through the end of
    /// the line before, so with it on only line 0's, after VBlank, is looked at.
    pub(super) fn scan_asks(&mut self, ly: u8) -> bool {
        if self.asks.stat & SCAN == 0 || (ly != 0 && self.asks.stat & HBLANK != 0) {
            return false;
        }
        let held = self.mode_stat();
        let by_vblank = ly == 0 && held & VBLANK != 0;
        let by_lyc = held & LYC != 0 && ly.saturating_sub(1) == self.mode_lyc();
        self.mode_looked();
        !by_vblank && !by_lyc
    }

    /// Mode 3 is over.
    pub(super) fn hblank_asks(&mut self) -> bool {
        #[cfg(feature = "trace")]
        eprintln!("M0 ly {} dot {}", self.ly, self.dot);
        if std::mem::replace(&mut self.asks.hblank, true) || !self.asks.hblank_armed {
            return false;
        }
        let held = self.mode_stat();
        let asked = (self.asks.stat | held) & HBLANK != 0 && (held & LYC == 0 || self.ly != self.mode_lyc());
        self.mode_looked();
        self.asks.hblank_armed = self.asks.stat & HBLANK != 0;
        asked
    }

    /// VBlank begins.
    pub(super) fn vblank_asks(&mut self) -> bool {
        let held = self.mode_stat();
        self.asks.mode_stat = Seen::set(self.asks.stat);
        self.asks.stat & VBLANK != 0 && held & (SCAN | HBLANK) == 0
    }

    /// LY has become `ly`: LYC is compared with it, if this is where it was to be.
    pub(super) fn lyc_asks(&mut self, ly: u8) -> bool {
        if self.asks.lyc_at != Some((self.place() + 1) % FRAME) {
            return false;
        }
        let a = &self.asks;
        let held = if (1..=144).contains(&a.lyc_lyc) { SCAN } else { VBLANK };
        let asked = (a.lyc_stat | self.asks.stat) & LYC != 0 && a.lyc_lyc == ly && a.lyc_stat & held == 0;
        (self.asks.lyc_stat, self.asks.lyc_lyc) = (self.asks.stat, self.asks.lyc);
        self.asks.lyc_at = lyc_place(self.asks.stat, self.asks.lyc);
        asked
    }

    /// STAT or LYC has been written: whether the LY=LYC comparison, if it is just about to be
    /// made, still takes the old ones.
    fn lyc_moment_moves(&mut self) {
        let place = lyc_place(self.asks.stat, self.asks.lyc);
        if self.ticks_to(place) < self.ticks_to(self.asks.lyc_at) {
            self.asks.lyc_at = place;
        }
        let left = self.ticks_to(self.asks.lyc_at);
        let sooner = self.ticks_to(place) != left;
        if self.cgb_hardware {
            if left > 6 + 4 * u32::from(self.clock.double) || (sooner && left > 2) {
                self.asks.lyc_lyc = self.asks.lyc;
            }
            if left > 2 {
                self.asks.lyc_stat = self.asks.stat;
            }
        } else {
            if left > 4 || sooner {
                self.asks.lyc_lyc = self.asks.lyc;
            }
            self.asks.lyc_stat = self.asks.stat;
        }
    }

    /// The CPU writes STAT; true when the write itself asks for the interrupt.
    pub fn write_stat(&mut self, v: u8) -> bool {
        let new = v & 0x78;
        let old = std::mem::replace(&mut self.asks.stat, new);
        self.stat_enable = new;
        if !self.on() {
            // LY=LYC stands as it was when the picture stopped.
            self.asks_reset(true);
            return self.lyc_eq && old & LYC == 0 && (new & LYC != 0 || !self.cgb_hardware);
        }
        self.lyc_moment_moves();
        self.asks.hblank_armed |= new & HBLANK != 0;
        let asked = if self.cgb_hardware { self.stat_write_asks(old, new) } else { self.stat_glitch_asks(old) };
        self.asks.mode_stat = Seen { now: self.mode_stat(), next: Some((new, self.place())) };
        asked
    }

    /// A Game Boy: every enable is on for an instant, so whatever holds now and did not already
    /// hold the line up asks.
    fn stat_glitch_asks(&self, old: u8) -> bool {
        let by_lyc = self.compared().0 == self.asks.lyc;
        let (ly, _) = self.line_left();
        if ly < 144 && self.hblank_to_come() {
            return by_lyc && old & LYC == 0;
        }
        old & if ly < 144 { HBLANK } else { VBLANK } == 0 && !(by_lyc && old & LYC != 0)
    }

    /// A Color: what the write switches on, if it holds now and nothing held the line up.
    fn stat_write_asks(&self, old: u8, new: u8) -> bool {
        if new & !old == 0 {
            return false;
        }
        let ds = i32::from(self.clock.double);
        let (ly, left) = self.line_left();
        let (with, for_ticks) = self.compared();
        let equal = with == self.asks.lyc && for_ticks > 2;
        if equal && old & LYC != 0 {
            return false;
        }
        let by_lyc = equal && new & LYC != 0;
        let by_mode = if ly < 143 || (ly == 143 && left > 2 * (1 + ds)) {
            if self.hblank_to_come() || left <= if ly < 143 { 4 + 4 * ds } else { 4 + 2 * ds } {
                by_lyc
            } else {
                old & HBLANK == 0 && (new & HBLANK != 0 || by_lyc)
            }
        } else if old & VBLANK != 0 && (ly < 153 || left > 3 + 3 * ds) {
            false
        } else {
            (new & VBLANK != 0 && (ly < 153 || left > 4 + 2 * ds)) || by_lyc
        };
        // The scan of the line about to begin, for as long as its own moment lasts.
        let by_scan = old & SCAN == 0
            && new & (SCAN | HBLANK) == SCAN
            && match ly {
                0..=142 => left <= 4 * (1 + ds) && left > 2,
                143 => left <= 4 * (1 + ds) && left > 4 + 2 * ds,
                153 => left <= 2 * (1 + ds) && left > 2,
                _ => false,
            };
        by_mode || by_scan
    }

    /// What a write to LYC does to the interrupt line; true when it asks at once. The register
    /// itself is `write_lyc`'s.
    pub fn lyc_write_asks(&mut self, v: u8) -> bool {
        let old = std::mem::replace(&mut self.asks.lyc, v);
        if old == self.asks.lyc {
            return false;
        }
        if !self.on() {
            return false;
        }
        self.lyc_moment_moves();
        self.asks.mode_lyc = Seen { now: self.mode_lyc(), next: Some((self.asks.lyc, self.place())) };
        if self.asks.stat & LYC == 0 || self.asks.lyc >= 154 {
            return false;
        }
        let (ds, colour) = (i32::from(self.clock.double), i32::from(self.cgb_hardware));
        let (ly, left) = self.line_left();
        let held = if ly < 144 {
            self.asks.stat & HBLANK != 0 && !self.hblank_to_come() && self.asks.lyc == ly
        } else {
            self.asks.stat & VBLANK != 0 && !(ly == 153 && left <= 2 + 2 * ds + 2 * colour)
        };
        if held {
            return false;
        }
        let (mut with, for_ticks) = self.compared();
        if for_ticks <= 4 + 4 * ds + 2 * colour {
            // LY and LYC change together: a match that goes from one to the other never lets go.
            if old == with && for_ticks > 2 * colour {
                return false;
            }
            with = if with == 153 { 0 } else { with + 1 };
        }
        if self.asks.lyc != with {
            return false;
        }
        if self.cgb_hardware && !self.clock.double {
            self.asks.soon = 5;
            return false;
        }
        true
    }

    /// A tick goes by: whether a request decided on earlier is made now.
    pub(super) fn asks_soon(&mut self) -> bool {
        if self.asks.soon == 0 {
            return false;
        }
        self.asks.soon -= 1;
        self.asks.soon == 0
    }

    pub(super) fn asks_waiting(&self) -> bool {
        self.asks.soon != 0
    }

    pub(super) fn asks_new_line(&mut self) {
        self.asks.hblank = false;
    }
}
