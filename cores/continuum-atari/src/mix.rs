//! How the sound chips' voices add up on their one pin each. A chip has no adder: every voice drives
//! the same pin through its own few transistors, so two loud ones together are less than twice as
//! loud as one, and one alone is louder than its share.
//!
//! The TIA's two voices share a 1 kilohm load, as Stella plays them: of 30 steps, i is
//! i / 30 * 60 / (30 + i). POKEY's four bits of volume and the curve their sum bends along are Avery
//! Lee's measurements of real chips (the Altirra Hardware Reference Manual, appendix E).

/// One step of either level, in the units the mixer adds up.
pub const STEP: u32 = 256;

pub struct Mix {
    tia: [u32; 31],
    pokey: [u32; 825],
}

impl Mix {
    fn new() -> Mix {
        let step = STEP as f64;
        Mix {
            tia: std::array::from_fn(|i| (i as f64 * 60.0 / (30.0 + i as f64) * step).round() as u32),
            pokey: std::array::from_fn(|v| {
                let x = v as f64 / 824.0;
                let bent = if x <= 0.14 { x } else { 0.14 + (1.0 - (-2.85 * (x - 0.14)).exp()) / 2.85 };
                ((2.171 * bent).min(1.0) * 60.0 * step).round() as u32
            }),
        }
    }

    /// The TIA's level of 0 to 30 as it comes out, on the same scale.
    pub fn tia(&self, level: u8) -> u32 {
        self.tia[level.min(30) as usize]
    }

    /// A POKEY's four volumes as they come out, on the scale of their sum (0 to 60).
    pub fn pokey(&self, volumes: [u8; 4]) -> u32 {
        // What each volume bit pulls the pin down by, in hundredths of a volt.
        let volts = |v: u8| [12, 26, 56, 112].iter().enumerate().map(|(b, x)| (v as usize >> b & 1) * x).sum::<usize>();
        self.pokey[volumes.iter().map(|&v| volts(v)).sum::<usize>()]
    }
}

pub fn mix() -> &'static Mix {
    static MIX: std::sync::OnceLock<Mix> = std::sync::OnceLock::new();
    MIX.get_or_init(Mix::new)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_swing_is_the_same_and_one_voice_is_more_than_its_share() {
        let m = mix();
        assert_eq!((m.tia(0), m.tia(30)), (0, 30 * STEP));
        assert_eq!(m.tia(15), 20 * STEP, "one voice at full volume, two thirds of both");
        assert_eq!(m.pokey([0; 4]), 0);
        let (one, all) = (m.pokey([15, 0, 0, 0]), m.pokey([15; 4]));
        assert!((59 * STEP..=60 * STEP).contains(&all), "{all}");
        // 2.171 * (0.14 + (1 - exp(-2.85 * 0.11)) / 2.85) of 60.
        assert!(one.abs_diff((0.509 * 60.0 * STEP as f64) as u32) < STEP / 8, "{one}");
        for v in 1..16 {
            assert!(m.pokey([v, 0, 0, 0]) > m.pokey([v - 1, 0, 0, 0]));
        }
    }
}
