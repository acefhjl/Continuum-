//! What Galaga's, Bosconian's and Xevious's boards do with the 54xx's three noise outputs: each 4-bit output goes
//! through a resistor ladder (47, 22, 10 and 4.7 kohm) into an op-amp band-pass filter of its own, a bright, a
//! middle and a deep one, and a last op-amp adds the three.
//!
//! The parts are the board's; the chip's output level (4 V) and the supply are as MAME takes them.
//! Each filter is the usual two-capacitor band-pass, turned into a digital one with its centre kept in
//! place (the bilinear transform), run at 48 kHz, and its op-amp stops at the supply's rails, which is
//! part of how the explosions sound.

use serde::{Deserialize, Serialize};

pub const RATE: u32 = 48_000;

/// The ladder's resistors, bit 0 first, and what it looks like to the filter behind it.
const LADDER: [f64; 4] = [47e3, 22e3, 10e3, 4.7e3];
const HIGH_VOLTS: f64 = 4.0;
/// The op-amps' middle voltage (5 V over 3.3 and 2.2 kohm) and how high their output goes.
const MIDDLE: f64 = 5.0 * 2.2 / 5.5;
const TOP: f64 = 3.5;

/// Per output (0, 1, 2 of the chip): the filter's series, ground and feedback resistors, its two (equal)
/// capacitors, and its resistor into the last op-amp.
const FILTERS: [(f64, f64, f64, f64, f64); 3] =
    [(150e3, 22e3, 470e3, 0.01e-6, 10e3), (47e3, 10e3, 150e3, 0.01e-6, 33e3), (100e3, 22e3, 220e3, 0.001e-6, 33e3)];
/// The last op-amp's feedback, its coupling capacitor into the amplifier, taken as 100 kohm.
const MIX_FEEDBACK: f64 = 3.3e3;
const COUPLING: f64 = 0.1e-6 * 100e3;
/// Volts to a 16-bit sample, as MAME scales it.
const GAIN: f64 = 40_800.0;
const BOSCO_GAIN: f64 = 462_000.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Filter {
    x: [f64; 2],
    y: [f64; 2],
}

/// A filter's numbers: what the ladder's voltage is divided by on its way in, and the recurrence's.
#[derive(Clone, Copy, Debug)]
struct Shape {
    divide: f64,
    b0: f64,
    a1: f64,
    a2: f64,
}

fn shape(n: usize) -> Shape {
    let ladder = 1.0 / LADDER.iter().map(|r| 1.0 / r).sum::<f64>();
    let (series, ground, feedback, c, _) = FILTERS[n];
    let series = series + ladder;
    let r_in = 1.0 / (1.0 / series + 1.0 / ground);
    let rate = f64::from(RATE);
    let centre = 1.0 / (std::f64::consts::TAU * (r_in * feedback).sqrt() * c);
    let damping = 2.0 / (feedback / r_in).sqrt();
    let gain = -feedback / r_in / 2.0;
    let w = 2.0 * rate * (std::f64::consts::PI * centre / rate).tan();
    let k = 2.0 * rate;
    let den = k * k + damping * w * k + w * w;
    Shape {
        divide: r_in / series,
        b0: gain * damping * w * k / den,
        a1: 2.0 * (w * w - k * k) / den,
        a2: (k * k - damping * w * k + w * w) / den,
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Explosions {
    levels: [u8; 3],
    filters: [Filter; 3],
    coupling: f64,
}

impl Default for Explosions {
    fn default() -> Self {
        Explosions::new()
    }
}

/// The filters' numbers, worked out once.
#[derive(Clone, Copy, Debug)]
pub struct Shapes([Shape; 3], f64);

impl Default for Shapes {
    fn default() -> Self {
        Shapes([shape(0), shape(1), shape(2)], 1.0 - (-1.0 / (f64::from(RATE) * COUPLING)).exp())
    }
}

impl Explosions {
    pub fn new() -> Explosions {
        Explosions { levels: [0; 3], filters: Default::default(), coupling: 0.0 }
    }

    /// The chip changes an output.
    pub fn set(&mut self, output: usize, level: u8) {
        self.levels[output] = level & 0x0F;
    }

    /// One 48 kHz sample, 16-bit scale.
    pub fn sample(&mut self, shapes: &Shapes) -> f64 {
        let mix = self.mix(shapes);
        self.coupled(mix, shapes) * GAIN
    }

    /// The same on Bosconian's board, where the voice (`speech`, in volts) joins the explosions in a mixer of
    /// three resistors: 10 kohm from each, and the 1 kohm volume control to ground.
    pub fn sample_with(&mut self, speech: f64, shapes: &Shapes) -> f64 {
        let mix = (self.mix(shapes) + speech) / 12.0;
        self.coupled(mix, shapes) * BOSCO_GAIN
    }

    fn coupled(&mut self, mix: f64, shapes: &Shapes) -> f64 {
        self.coupling += (mix - self.coupling) * shapes.1;
        mix - self.coupling
    }

    /// The three filters' outputs, added by the last op-amp.
    fn mix(&mut self, shapes: &Shapes) -> f64 {
        let conductance: f64 = LADDER.iter().map(|r| 1.0 / r).sum();
        let mut mix = 0.0;
        for (n, f) in self.filters.iter_mut().enumerate() {
            let on: f64 =
                LADDER.iter().enumerate().filter(|(b, _)| self.levels[n] >> b & 1 != 0).map(|(_, r)| 1.0 / r).sum();
            let volts = HIGH_VOLTS * on / conductance;
            let s = &shapes.0[n];
            let x = (volts - MIDDLE) * s.divide;
            let y = s.b0 * (x - f.x[1]) - s.a1 * f.y[0] - s.a2 * f.y[1];
            let y = (y + MIDDLE).clamp(0.0, TOP) - MIDDLE;
            f.x = [x, f.x[0]];
            f.y = [y, f.y[0]];
            mix -= y * MIX_FEEDBACK / FILTERS[n].4;
        }
        mix
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How loud each filter lets a square wave of a given pitch through.
    fn level(output: usize, hz: f64) -> f64 {
        let (mut e, shapes) = (Explosions::new(), Shapes::default());
        let mut sum = 0.0;
        for i in 0..48_000 {
            e.set(output, if (f64::from(i) * hz / 48_000.0).fract() < 0.5 { 15 } else { 0 });
            let s = e.sample(&shapes);
            if i >= 24_000 {
                sum += s * s;
            }
        }
        (sum / 24_000.0).sqrt()
    }

    #[test]
    fn each_output_has_its_own_pitch() {
        // The parts' own centres: about 163 Hz, 430 Hz and 2.5 kHz.
        for (output, centre) in [(0, 170.0), (1, 450.0), (2, 2550.0)] {
            let here = level(output, centre);
            assert!(here > 3.0 * level(output, centre * 8.0), "output {output} is dull above");
            assert!(here > 1000.0, "output {output} sounds");
        }
    }
}
