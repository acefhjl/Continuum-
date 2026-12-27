//! What is plugged into a controller port beyond the joystick, the light gun, the paddles and the
//! SaveKey, as the console's port lines see it.
//!
//! A port has four lines on the RIOT's port A (pins 1 to 4: up, down, left, right), which the
//! console can also drive, one on the TIA's INPT4 or INPT5 (pin 6) and two on INPT0-3 (pins 5
//! and 9). Where each device's wiring comes from:
//!
//! - The SNES pad on a "snes2atari" adapter: its author's wiring and driver, on 7800.8bitdev.org.
//!   Up is the pad's clock, down its latch, pin 6 its data.
//! - The Mega 7800 (Mega Drive pads): the adapter's own reader, by its maker RetroHQ. An ordinary
//!   two-button stick until a program pulls up and down low together; then left and right carry the
//!   buttons, two at a time, down stepping from pair to pair and up ending it.
//! - The CX22 trak-ball (each axis a direction line and one that flips with every step), the
//!   Atari ST and Amiga mice and the driving controller (each axis a two-bit Gray code), and the
//!   keypad (four rows picked on port A, three columns read on the TIA): as 7800basic reads them,
//!   the toolkit most 7800 homebrew is written with, and the a7800 emulator plays them.

use serde::{Deserialize, Serialize};

/// The SNES pad's buttons are in the order it sends them, which is libretro's order too: B, Y,
/// Select, Start, Up, Down, Left, Right, A, X, L, R.
pub const SNES_BUTTONS: u32 = 12;

/// A six-button Mega Drive pad's buttons, in the order the Mega 7800 sends them.
pub mod mega {
    pub const B: u16 = 0x001;
    pub const C: u16 = 0x002;
    pub const A: u16 = 0x004;
    pub const START: u16 = 0x008;
    pub const Z: u16 = 0x010;
    pub const Y: u16 = 0x020;
    pub const X: u16 = 0x040;
    pub const MODE: u16 = 0x080;
}

/// One axis of something that rolls or turns. Its steps are spread evenly over the frame, because
/// a program counts them by watching the lines, as it would a real one's.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Motion {
    /// Where it was when the frame began, in steps.
    from: i64,
    /// This frame's steps, and when they began and how far apart they are, in MARIA clocks.
    steps: i32,
    start: u64,
    every: u64,
    /// The way it last rolled.
    back: bool,
}

impl Motion {
    /// The most steps in a frame: about three hundred processor cycles each, time enough for a
    /// program's loop to see every one.
    pub const MOST: i32 = 100;

    /// Rolls `steps` over the next `frame` MARIA clocks, from `now`.
    pub fn roll(&mut self, steps: i32, now: u64, frame: u64) {
        if self.steps != 0 {
            self.back = self.steps < 0;
        }
        self.from += i64::from(self.steps);
        self.steps = steps.clamp(-Self::MOST, Self::MOST);
        self.start = now;
        self.every = frame / (self.steps.unsigned_abs() as u64 + 1);
    }

    fn taken(&self, now: u64) -> i64 {
        let n = now.saturating_sub(self.start) / self.every.max(1);
        n.min(u64::from(self.steps.unsigned_abs())) as i64
    }

    pub fn position(&self, now: u64) -> i64 {
        self.from + self.taken(now) * i64::from(self.steps.signum())
    }

    /// The Gray code: 0, 2, 3, 1 going right or down.
    fn gray(&self, now: u64) -> u8 {
        [0, 2, 3, 1][(self.position(now) & 3) as usize]
    }

    /// The trak-ball's pair: bit 0 set going right or down, bit 1 flipping with every step.
    fn trakball(&self, now: u64) -> u8 {
        let back = if self.taken(now) > 0 { self.steps < 0 } else { self.back };
        u8::from(!back) | ((self.position(now) & 1) as u8) << 1
    }
}

/// One port's device: what the player does with it, and where it is in talking to the console.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Pad {
    /// The SNES pad's or the Mega Drive pad's buttons held.
    pub buttons: u16,
    /// The keypad's keys held: bit 0 is 1, bit 8 is 9, then *, 0 and #.
    pub keys: u16,
    pub x: Motion,
    pub y: Motion,
    /// The up and down lines as the console last left them, true when pulled low.
    up_low: bool,
    down_low: bool,
    /// How many times the SNES pad's clock has risen since its latch fell.
    snes_bit: u8,
    /// The Mega 7800's pair of buttons on the lines, while a program reads them.
    mega_pair: Option<u8>,
}

impl Pad {
    /// The console's side of the port changed: `drive` is what it puts on the four lines (high
    /// where it doesn't drive them).
    pub fn drive(&mut self, drive: u8) {
        let (up_low, down_low) = (drive & 1 == 0, drive & 2 == 0);
        if !down_low {
            self.snes_bit = 0;
        } else if self.up_low && !up_low {
            self.snes_bit = self.snes_bit.saturating_add(1);
        }
        self.mega_pair = match self.mega_pair {
            _ if !up_low => None,
            None if down_low => Some(0),
            Some(n) if down_low && !self.down_low => Some(n.saturating_add(1)),
            same => same,
        };
        (self.up_low, self.down_low) = (up_low, down_low);
    }

    /// The SNES pad's data line: its buttons, low when pressed, four highs, then low for ever.
    pub fn snes_data(&self) -> bool {
        match u32::from(self.snes_bit) {
            n if n < SNES_BUTTONS => self.buttons >> n & 1 == 0,
            n => n < 16,
        }
    }

    /// The Mega 7800's left and right lines while a program reads it (bits 2 and 3): that a
    /// six-button pad is there, that the adapter is, then the buttons, low when pressed.
    pub fn mega_lines(&self) -> Option<u8> {
        let pair = match self.mega_pair? {
            0 | 1 => 0,
            n @ 2..=5 => !(self.buttons >> (2 * (n - 2))) as u8 & 3,
            _ => 3,
        };
        Some(pair << 2)
    }

    pub fn trakball_lines(&self, now: u64) -> u8 {
        self.x.trakball(now) | self.y.trakball(now) << 2
    }

    pub fn st_mouse_lines(&self, now: u64) -> u8 {
        self.x.gray(now) | self.y.gray(now) << 2
    }

    /// The Amiga mouse has the same codes on other lines: across on down and right, up and down on
    /// up and left.
    pub fn amiga_mouse_lines(&self, now: u64) -> u8 {
        let (x, y) = (self.x.gray(now), self.y.gray(now));
        (x & 2) | (x & 1) << 3 | y >> 1 | (y & 1) << 2
    }

    /// The driving controller's code is on up and down; left and right aren't connected.
    pub fn driving_lines(&self, now: u64) -> u8 {
        self.x.gray(now) | 0x0C
    }

    /// Whether the keypad pulls column `col` low, with the rows the console picks in `drive`.
    pub fn keypad_column(&self, drive: u8, col: u32) -> bool {
        (0..4).any(|row| drive >> row & 1 == 0 && self.keys >> (3 * row + col) & 1 != 0)
    }
}
