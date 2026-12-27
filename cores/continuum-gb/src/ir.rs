//! Infrared: the Color's own port ($FF56, "RP") and the one inside a HuC1 or HuC3 cartridge.
//!
//! Both are a lamp the game switches and an eye that says whether it sees infrared light. The
//! eye has to be on for a few milliseconds before it sees anything, it sees the console's own
//! lamp as well as anybody else's, and it gets used to a light that stays on: after a few
//! milliseconds of steady light it reports darkness until it has had a rest. Games signal with
//! short pulses for that reason (Pan Docs, "Infrared Communications").
//!
//! Nothing here runs by itself. Every change of a lamp carries the time it happened, in picture
//! dots, and what the eye sees is worked out when a game looks, so a console whose game never
//! touches the port pays nothing.

use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

/// Dots the eye must be on before it sees, about 3.8 ms.
const WAKES_AFTER: u32 = 16_000;
/// Dots of steady light after which the eye no longer reports it, about 2.7 ms.
const TIRES_AFTER: u32 = 11_500;
/// Lamp changes kept each way. A game sends a few hundred pulses for a gift; past this nobody is
/// taking them.
const EDGES_MAX: usize = 8192;

/// A lamp going on or off, and when, in this machine's dots.
pub type Edge = (u64, bool);

/// What the eye has been through up to `at`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Eye {
    #[serde(skip)]
    at: u64,
    /// Dots it has been on, up to `WAKES_AFTER`.
    awake: u32,
    /// Dots of light it has looked at, up to twice `TIRES_AFTER`.
    tired: u32,
}

impl Eye {
    fn pass(&mut self, until: u64, on: bool, lit: bool) {
        let dots = until.saturating_sub(self.at).min(1 << 30) as u32;
        self.at = self.at.max(until);
        if !on {
            self.awake = self.awake.saturating_sub(dots);
            self.tired = self.tired.saturating_sub(dots);
            return;
        }
        let waking = dots.min(WAKES_AFTER - self.awake);
        self.awake += waking;
        self.tired = self.tired.saturating_sub(waking);
        let looking = dots - waking;
        self.tired = if lit { (self.tired + looking).min(2 * TIRES_AFTER) } else { self.tired.saturating_sub(looking) };
    }

    fn sees(&self, on: bool, lit: bool) -> bool {
        on && lit && self.awake == WAKES_AFTER && self.tired < TIRES_AFTER
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Infrared {
    /// $FF56 as written: bit 0 the lamp, bits 6 and 7 the eye.
    rp: u8,
    /// The cartridge's lamp, and whether its eye is switched in.
    cart_lamp: bool,
    cart_eye: bool,
    /// The other console's lamp shines on this one.
    outside: bool,
    eye: Eye,
    /// Changes of the other console's lamp that this machine has not reached yet, oldest first.
    #[serde(skip)]
    coming: VecDeque<Edge>,
    /// There is another console to signal to, so changes of this one's lamp are kept for it.
    #[serde(skip)]
    pub facing: bool,
    /// Changes of this console's lamps, oldest first, for the other console.
    #[serde(skip)]
    pub out: VecDeque<Edge>,
}

impl Infrared {
    pub fn lamp(&self) -> bool {
        self.rp & 1 != 0 || self.cart_lamp
    }

    fn eye_on(&self) -> bool {
        self.rp & 0xC0 == 0xC0 || self.cart_eye
    }

    /// A game is signalling or listening, so two consoles must be kept closely in step.
    pub fn busy(&self) -> bool {
        self.eye_on() || self.lamp()
    }

    /// Everything as a console has it from the start: nothing worth saving.
    pub fn untouched(&self) -> bool {
        self.rp == 0 && !self.cart_lamp && !self.cart_eye && !self.outside && self.eye.awake == 0 && self.eye.tired == 0
    }

    /// The eye and the outside light as they are at `now`, without changing anything.
    fn at(&self, now: u64) -> (Eye, bool, usize) {
        let (mut eye, mut outside, mut used) = (self.eye, self.outside, 0);
        for (when, lit) in &self.coming {
            if *when > now {
                break;
            }
            eye.pass(*when, self.eye_on(), outside || self.lamp());
            outside = *lit;
            used += 1;
        }
        eye.pass(now, self.eye_on(), outside || self.lamp());
        (eye, outside, used)
    }

    fn settle(&mut self, now: u64) {
        let (eye, outside, used) = self.at(now);
        (self.eye, self.outside) = (eye, outside);
        self.coming.drain(..used);
    }

    /// As it is at `now`, for a state.
    pub fn settled(&self, now: u64) -> Self {
        let mut ir = self.clone();
        ir.settle(now);
        ir
    }

    fn sees(&self, now: u64) -> bool {
        let (eye, outside, _) = self.at(now);
        eye.sees(self.eye_on(), outside || self.lamp())
    }

    fn change(&mut self, now: u64, how: impl FnOnce(&mut Self)) {
        self.settle(now);
        let before = self.lamp();
        how(self);
        if self.lamp() != before && self.facing && self.out.len() < EDGES_MAX {
            self.out.push_back((now, self.lamp()));
        }
    }

    pub fn write_rp(&mut self, now: u64, v: u8) {
        self.change(now, |ir| ir.rp = v & 0xC1);
    }

    /// $FF56 read: bit 1 is low while light is seen. A Color of revision E has bit 4 low; an
    /// Advance has the register and nothing behind it.
    pub fn read_rp(&self, now: u64, rev_e: bool, advance: bool) -> u8 {
        let dark = advance || self.rp & 0xC0 != 0xC0 || !self.sees(now);
        self.rp | 0x2C | u8::from(!rev_e) << 4 | u8::from(dark) << 1
    }

    pub fn cart_lamp(&mut self, now: u64, on: bool) {
        self.change(now, |ir| ir.cart_lamp = on);
    }

    /// The cartridge has switched its infrared part in or out.
    pub fn cart_eye(&mut self, now: u64, on: bool) {
        if self.cart_eye != on {
            self.change(now, |ir| ir.cart_eye = on);
        }
    }

    pub fn cart_sees(&self, now: u64) -> bool {
        self.sees(now)
    }

    /// The other console's lamp changes at `when`, by this machine's clock.
    pub fn shine(&mut self, when: u64, lit: bool) {
        if self.coming.len() < EDGES_MAX {
            let after = self.coming.back().map_or(self.eye.at, |e| e.0);
            self.coming.push_back((when.max(after), lit));
        }
    }

    /// The other console has gone, and its light with it.
    pub fn alone(&mut self, now: u64) {
        self.settle(now);
        self.facing = false;
        self.outside = false;
        self.coming.clear();
        self.out.clear();
    }

    /// The machine's clock starts again from 0 (a state was loaded): what was on its way is gone.
    pub fn restart_clock(&mut self) {
        self.eye.at = 0;
        self.coming.clear();
        self.out.clear();
    }

    /// What the register was set to, for a state that has only that.
    pub(crate) fn set_rp(&mut self, v: u8) {
        self.rp = v & 0xC1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_eye_wakes_sees_and_tires() {
        let mut ir = Infrared::default();
        assert_eq!(ir.read_rp(0, true, false), 0x2E, "off, revision E");
        assert_eq!(ir.read_rp(0, false, false), 0x3E, "off, an older Color");
        ir.write_rp(0, 0xFF);
        assert_eq!(ir.read_rp(100, true, false), 0xEF, "its own lamp, but the eye is not awake");
        let t = u64::from(WAKES_AFTER);
        assert_eq!(ir.read_rp(t, true, false), 0xED, "now it sees its own lamp");
        assert_eq!(ir.read_rp(t, true, true), 0xEF, "an Advance sees nothing");
        assert_eq!(ir.read_rp(t + u64::from(TIRES_AFTER), true, false), 0xEF, "and a steady light fades");
        ir.write_rp(t + 100, 0xC0);
        assert_eq!(ir.read_rp(t + 100, true, false), 0xC2 | 0x2C, "dark");
    }

    #[test]
    fn another_lamp_is_seen_when_its_time_comes() {
        let mut ir = Infrared::default();
        ir.write_rp(0, 0xC0);
        ir.shine(20_000, true);
        ir.shine(20_100, false);
        for (now, seen) in [(19_999, false), (20_000, true), (20_099, true), (20_100, false)] {
            assert_eq!(ir.read_rp(now, true, false) & 2 == 0, seen, "{now}");
        }
        ir.write_rp(20_050, 0xC1); // settling half way keeps what is still to come
        assert!(ir.read_rp(20_150, true, false) & 2 == 0);
        ir.write_rp(20_160, 0xC0);
        assert!(ir.read_rp(20_170, true, false) & 2 != 0);
    }
}
