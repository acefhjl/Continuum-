//! Keeping the device's queue at one depth by stretching the sound very slightly.
//!
//! The game's clock and the phone's sound hardware never agree exactly, and a heavy moment makes
//! the game late. Left alone the queue then drifts until it runs dry (a crackle) or fills up
//! (late sound, then a jump). So the sound is resampled a hair longer or shorter depending on how
//! much is queued.
//!
//! What is held at one depth is the sound the device can still take. That is not the same as what
//! was handed over and not yet reported back: the hardware takes a block at a time, and for as long
//! as it plays one, that block counts as handed over although it is gone. Build 261 steered by that
//! larger figure, against the smaller amount playback starts with. The queue always looked too
//! full, so the sound was shortened all the time, until there was less left than the hardware's
//! next block: the gaps came from the control itself.
//!
//! The figures are the TV app's (`tv/webos/src/audio.rs`), settled there by ear: a nudge of up to
//! 0.5% that nobody hears, up to 2% when the queue is really short or long, and a glide of about a
//! second towards either, because a sudden change of speed is what is heard and not the speed
//! itself.

/// The most the sound is nudged around the target depth, reached half the target away from it.
const NUDGE: f64 = 0.005;
/// What is added to it when the queue is below half its target, or above twice.
const PUSH: f64 = 0.015;
/// How much of the way to the wanted stretch each tick goes.
const GLIDE: f64 = 0.04;
/// How fast a difference that stays is learnt (the two clocks'), per tick and per whole nudge.
const LEARN: f64 = 1.0 / 1500.0;
/// A gap means the queue was too short for this phone and game: it is kept this much deeper
/// from then on, as a share of what playback starts with, up to `DEEPEST`.
const DEEPER: f64 = 1.0;
const DEEPEST: f64 = 3.0;
/// And goes back by this share of the extra each tick, half of it in about two minutes.
const SHALLOWER: f64 = 1.0 / 10_000.0;

/// The host's own queue in front of the sound hardware, all in frames.
#[derive(Debug, Clone, Copy, Default)]
pub struct DeviceQueue {
    /// Handed over and not yet taken by the hardware.
    pub unplayed: u32,
    /// How much there has to be before playback starts.
    pub banked: u32,
    /// How much the hardware takes at a time.
    pub block: u32,
    /// Times the hardware found too little, since playback was set up.
    pub gaps: u32,
}

#[derive(Debug, Default)]
pub struct RateControl {
    stretch: f64,
    /// The part of it that makes up for the clocks.
    learnt: f64,
    /// The device has banked its first sound. Until then an empty queue means "not started".
    playing: bool,
    gaps: u32,
    /// Extra depth, as a share of what playback starts with.
    deeper: f64,
}

impl RateControl {
    /// One tick. `owed` is the sound of the part of a frame that has gone by and is not made
    /// yet: the screen and the console are not in step, and without it the queue seems to swing by
    /// a whole frame. Returns how much longer to make the sound, as a fraction (0.01 is one
    /// percent).
    pub fn update(&mut self, queue: DeviceQueue, owed: f64) -> f64 {
        let banked = f64::from(queue.banked);
        if !(banked > 0.0 && owed.is_finite()) {
            return self.stretch;
        }
        if queue.gaps > self.gaps && self.playing {
            self.deeper = (self.deeper + DEEPER).min(DEEPEST);
        } else {
            self.deeper -= self.deeper * SHALLOWER;
        }
        self.gaps = queue.gaps;
        let target = banked * (1.0 + self.deeper) + f64::from(queue.block);
        let fill = ((f64::from(queue.unplayed) + owed) / target).max(0.0);
        if !self.playing {
            if fill < 0.5 {
                return self.stretch;
            }
            self.playing = true;
        }
        let nudge = ((1.0 - fill) * 2.0).clamp(-1.0, 1.0) * NUDGE;
        // Far off, it is a stumble or a new depth being reached, and says nothing of the clocks.
        if nudge.abs() < NUDGE {
            self.learnt = (self.learnt + nudge * LEARN).clamp(-NUDGE, NUDGE);
        }
        let mut want = nudge + self.learnt;
        if fill < 0.5 {
            want += PUSH * (0.5 - fill) / 0.5;
        } else if fill > 2.0 {
            want -= PUSH * (fill - 2.0).min(1.0);
        }
        want = want.clamp(-NUDGE - PUSH, NUDGE + PUSH);
        self.stretch += (want - self.stretch) * GLIDE;
        // Nearly empty: no time to be gentle.
        if fill < 0.2 {
            self.stretch = self.stretch.max(want);
        }
        self.stretch
    }

    /// The queue was emptied, or the game is paused: what it says next means nothing.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn stretch(&self) -> f64 {
        self.stretch
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `unplayed` against a target of exactly 1,000: 800 to start with and blocks of 200.
    fn queue(unplayed: u32) -> DeviceQueue {
        DeviceQueue { unplayed, banked: 800, block: 200, gaps: 0 }
    }

    #[test]
    fn the_pitch_glides_and_never_leaves_two_percent() {
        let mut rc = RateControl::default();
        rc.update(queue(1000), 0.0);
        let mut last = 0.0;
        for _ in 0..600 {
            let s = rc.update(queue(450), 0.0);
            assert!((s - last).abs() < 0.0006, "{last} to {s}");
            last = s;
        }
        for q in [0, 100_000] {
            for _ in 0..6000 {
                assert!(rc.update(queue(q), 0.0).abs() <= NUDGE + PUSH + 1e-12);
            }
        }
    }

    #[test]
    fn nothing_moves_until_the_device_has_started() {
        let mut rc = RateControl::default();
        for _ in 0..100 {
            assert_eq!(rc.update(queue(0), 0.0), 0.0);
        }
    }

    #[test]
    fn at_its_depth_the_sound_is_left_alone() {
        let mut rc = RateControl::default();
        for _ in 0..600 {
            assert_eq!(rc.update(queue(1000), 0.0), 0.0);
        }
        assert_eq!(rc.update(queue(900), 100.0), 0.0, "part of it is still to be made");
    }

    #[test]
    fn a_gap_makes_the_queue_deeper_for_a_while() {
        let mut rc = RateControl::default();
        rc.update(queue(1000), 0.0);
        let gap = DeviceQueue { gaps: 1, ..queue(1000) };
        for _ in 0..60 {
            rc.update(gap, 0.0);
        }
        assert!(rc.stretch() > 0.003, "the same depth is short now: {}", rc.stretch());
        for _ in 0..60 * 600 {
            rc.update(DeviceQueue { gaps: 1, ..queue(1025) }, 0.0);
        }
        assert!(rc.deeper < 0.03, "and ten minutes on it is not: {}", rc.deeper);
    }
}
