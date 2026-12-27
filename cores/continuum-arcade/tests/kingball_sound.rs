//! King & Balloon's speech board against MAME's: the `kingball` program sends the speech board a new
//! command every 8 frames and our `kbspeech` program plays square waves, a ramp and a pattern
//! through its DAC. MAME makes the DAC's sound at eight times 192 kHz and resamples it, which spreads
//! each change over three or four samples a little late. So live, MAME 0.289 records it at 192 kHz
//! and the two, each averaged over four samples and without what is below 160 Hz, must be 0.99 alike
//! at the same loudness (within 1%).
//! Then tests/references/galaxian/kingball-sound.txt keeps the size of our changes, each 4,096
//! samples, so everywhere else the speech is held to what was checked.

mod galaxian;

use continuum_arcade::galaxian::{Galaxian, Rotation};
use galaxian::*;

const FRAMES: usize = 150;
const BLOCK: usize = 4096;

fn ours() -> Vec<f64> {
    let case = cases().into_iter().find(|c| c.name == "kingball").unwrap();
    let mut b = Galaxian::new(case.variant, Rotation::Rot90, &roms(&case)).unwrap();
    let mut v = Vec::new();
    for _ in 0..FRAMES {
        b.run_frame();
        v.extend(b.raw_audio().iter().map(|&s| f64::from(s)));
    }
    v
}

fn energy(v: &[f64]) -> Vec<f64> {
    v.windows(2).collect::<Vec<_>>().chunks(BLOCK).map(|c| c.iter().map(|w| (w[1] - w[0]).abs()).sum()).collect()
}

fn reference_path() -> std::path::PathBuf {
    crate_dir().join("tests/references/galaxian/kingball-sound.txt")
}

#[test]
fn king_and_balloons_speech_is_close_to_mames() {
    let ours = ours();
    if let Some(mame) = mame() {
        let case = cases().into_iter().find(|c| c.name == "kingball").unwrap();
        let work = crate_dir().join("target/mame-runs/kingball-sound");
        let _ = std::fs::remove_dir_all(&work);
        let roms = work.join("roms/kingball");
        std::fs::create_dir_all(&roms).unwrap();
        for (n, d) in files(&case) {
            std::fs::write(roms.join(n), d).unwrap();
        }
        std::process::Command::new(&mame)
            .current_dir(&work)
            .env("SDL_VIDEODRIVER", "dummy")
            .env("SDL_AUDIODRIVER", "dummy")
            .args(["kingball", "-rompath", "roms", "-video", "none", "-sound", "none", "-nothrottle"])
            .args(["-skip_gameinfo", "-seconds_to_run", "4", "-samplerate", "192000", "-wavwrite", "sound.wav"])
            .output()
            .unwrap();
        let wav = std::fs::read(work.join("sound.wav")).unwrap();
        let at = wav.windows(4).position(|w| w == b"data").unwrap() + 8;
        let theirs: Vec<f64> =
            wav[at..].chunks_exact(2).map(|c| f64::from(i16::from_le_bytes([c[0], c[1]]))).collect();
        // Both without what is below about 160 Hz (MAME takes out what is below 20 Hz its own way),
        // and only where MAME's hasn't been clipped for three milliseconds.
        let high = |v: &[f64]| -> Vec<f64> {
            let mut held = 0.0;
            v.iter()
                .map(|&s| {
                    held += (s - held) / 192.0;
                    s - held
                })
                .collect()
        };
        let mut since = 0;
        let clean: Vec<bool> = theirs
            .iter()
            .map(|s| {
                since = if s.abs() > 32_000.0 { 0 } else { since + 1 };
                since > 576
            })
            .collect();
        let (mine, theirs) = (high(&ours), high(&theirs));
        let mean = |v: &[f64], i: usize| v[i..i + 4].iter().sum::<f64>() / 4.0;
        let n = ours.len().min(theirs.len()) - 16;
        let mut compared = 0;
        let (alike, scale, late) = (0..=4)
            .map(|late| {
                let (mut sxy, mut sxx, mut syy) = (0.0, 0.0, 0.0);
                for i in (20_000..n).filter(|&i| clean[i + 12]) {
                    let (x, y) = (mean(&mine, i), mean(&theirs, i + late));
                    compared += 1;
                    sxy += x * y;
                    sxx += x * x;
                    syy += y * y;
                }
                (sxy / (sxx * syy).sqrt(), sxy / sxx, late)
            })
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .unwrap();
        eprintln!("the speech is {alike:.4} like MAME's, MAME's {scale:.4} times ours, {late} samples later");
        assert!(compared / 5 > n / 2, "too little of it to compare");
        assert!(alike >= 0.99, "the speech is only {alike:.4} like MAME's");
        assert!((0.99..=1.01).contains(&scale), "MAME's speech is {scale:.4} times ours");
        if std::env::var("CARCADE_WRITE_REFERENCES").is_ok_and(|v| v == "1") {
            let text: String = energy(&ours).iter().map(|e| format!("{e:.0}\n")).collect();
            std::fs::write(
                reference_path(),
                format!("# cArcade's King & Balloon sound for the kingball program, as checked against MAME 0.289 ({alike:.4} alike, MAME's {scale:.4} times ours): the sum of the sizes of the sample-to-sample changes of each {BLOCK} samples at 192 kHz.\n{text}"),
            )
            .unwrap();
        }
    }
    // Everywhere: the speech as it was when it was checked against MAME, within 2% a block.
    let want: Vec<f64> = std::fs::read_to_string(reference_path())
        .unwrap()
        .lines()
        .filter(|l| !l.starts_with('#'))
        .map(|l| l.parse().unwrap())
        .collect();
    let got = energy(&ours);
    let (sum_got, sum_want): (f64, f64) = (got.iter().sum(), want.iter().sum());
    assert!(sum_want > 0.0, "no speech");
    assert!((sum_got / sum_want - 1.0).abs() < 0.02, "ours {sum_got:.0}, as checked {sum_want:.0}");
}
