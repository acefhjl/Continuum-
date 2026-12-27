//! The console's own timing (`Machine::set_exact`), against what was measured on a real one and
//! written down at github.com/pokemon-mini/pm-dev-docs (PM_PRC, PM_Audio, Timers), and against
//! PokeMini's timing for what must not change.

#[path = "common/pokemini.rs"]
mod pokemini;

use continuum_mini::audio::RATE;
use continuum_mini::machine::Machine;

/// A cartridge that writes these registers, then `code`, looping for ever at its end; every
/// interrupt is answered and returns.
fn cartridge(registers: &[(u8, u8)], code: &[u8]) -> Vec<u8> {
    let mut b = vec![0xFFu8; 0x8000];
    b[0x2100..0x2102].copy_from_slice(b"MN");
    let jrl = |b: &mut Vec<u8>, at: usize, to: usize| {
        let off = (to as i64 - at as i64 - 2) as u16;
        b[at..at + 3].copy_from_slice(&[0xF3, off as u8, (off >> 8) as u8]);
    };
    jrl(&mut b, 0x2102, 0x2400);
    for k in 0..0x1D {
        jrl(&mut b, 0x2108 + 6 * k, 0x2300);
    }
    b[0x2300..0x230D].copy_from_slice(&[0xDD, 0x27, 0xFF, 0xDD, 0x28, 0xFF, 0xDD, 0x29, 0xFF, 0xDD, 0x2A, 0xFF, 0xF9]);
    let mut all = vec![0xB4, 0x20];
    for &(reg, v) in registers {
        all.extend_from_slice(&[0xDD, reg, v]);
    }
    all.extend_from_slice(code);
    let end = 0x2400 + all.len();
    b[0x2400..end].copy_from_slice(&all);
    jrl(&mut b, end, end - code.len());
    b
}

const NOP: &[u8] = &[0xFF; 8];

fn started(rom: &[u8], exact: bool) -> Machine {
    let mut m = Machine::new(rom, continuum_mini::bios::image()).unwrap();
    m.set_exact(exact);
    // Past the start-up program and the cartridge's own set-up.
    for _ in 0..40 {
        m.run_frame();
    }
    m
}

/// Timer 3 as a 16-bit tone: this preset and pivot, on the system clock halved.
fn tone(preset: u16, pivot: u16, volume: u8) -> Vec<(u8, u8)> {
    let ([pl, ph], [vl, vh]) = (preset.to_le_bytes(), pivot.to_le_bytes());
    vec![(0x19, 0x30), (0x1C, 0x08), (0x4A, pl), (0x4B, ph), (0x4C, vl), (0x4D, vh), (0x48, 0x86), (0x70, 0), (0x71, volume)]
}

/// The cycles of each stretch the processor waits for the picture chip, and from the start of one
/// to the next.
fn waits(m: &mut Machine, stretches: usize) -> (f64, f64) {
    let (mut starts, mut waited, mut stalled) = (Vec::new(), 0u64, m.prc.stall);
    let mut now = 0u64;
    while starts.len() <= stretches {
        let spent = u64::from(m.slice());
        now += spent;
        if m.prc.stall && !stalled {
            starts.push(now);
        }
        stalled = m.prc.stall;
        if stalled && !starts.is_empty() && starts.len() <= stretches {
            waited += spent;
        }
    }
    let n = stretches as f64;
    (waited as f64 / n, (starts[stretches] - starts[0]) as f64 / n)
}

/// "The time for each logical frame is 55634 cycles + a few ... my estimation is 55638"; drawing
/// and copying hold the processor for 44 of the frame's 65 counts, copying alone for 11.
#[test]
fn a_frame_and_the_picture_chip_s_share_of_it_are_as_measured() {
    const COUNT: f64 = 55_638.0 / 65.0;
    for (mode, counts) in [(0x0E, 44.0), (0x08, 11.0)] {
        // Rate 4: every second frame.
        let mut m = started(&cartridge(&[(0x80, mode), (0x81, 0x08)], NOP), true);
        let (waited, apart) = waits(&mut m, 200);
        assert!((apart / 2.0 - 55_638.0).abs() < 1.0, "a frame of {} cycles", apart / 2.0);
        assert!((waited / COUNT - counts).abs() < 0.05, "mode {mode:02X}: {} counts", waited / COUNT);
    }
}

/// The chip's drawing done, its interrupt comes and its frame count starts again as its counter
/// reaches 3, whether it drew or not.
#[test]
fn the_picture_chip_is_done_at_count_3() {
    for mode in [0x00, 0x08, 0x0E] {
        let mut m = started(&cartridge(&[(0x80, mode), (0x81, 0x08)], NOP), true);
        let mut before = m.io()[0x81] >> 4;
        let mut seen = 0;
        for _ in 0..100_000 {
            m.slice();
            let now = m.io()[0x81] >> 4;
            if now != before {
                assert_eq!(m.peek_count(), 3, "mode {mode:02X}, from {before} to {now}");
                seen += 1;
            }
            before = now;
        }
        assert!(seen > 10);
    }
}

/// "Sound_Frequency = Timer3_Frequency / (Preset_Value + 1)", the picture chip drawing or not.
#[test]
fn a_tone_has_the_pitch_its_formula_gives() {
    for preset in [299u16, 1_999, 4_544] {
        for mode in [0x00, 0x0E] {
            let mut setup = vec![(0x80, mode), (0x81, 0x08)];
            setup.extend(tone(preset, preset / 2, 3));
            let mut m = started(&cartridge(&setup, NOP), true);
            m.audio.piezo = false;
            let mut sound = Vec::new();
            for _ in 0..288 {
                m.run_frame();
                sound.extend_from_slice(&m.audio.samples);
            }
            // Where the wave rises through its middle, to a fraction of a sample.
            let middle = 0x2000 as f64;
            let rises: Vec<f64> = sound.windows(2).enumerate().filter(|(_, w)| f64::from(w[0]) < middle && f64::from(w[1]) >= middle)
                .map(|(i, w)| i as f64 + (middle - f64::from(w[0])) / f64::from(w[1] - w[0])).collect();
            let periods = (rises.len() - 1) as f64;
            let hz = periods * f64::from(RATE) / (rises[rises.len() - 1] - rises[0]);
            let right = 2_000_000.0 / (f64::from(preset) + 1.0);
            assert!((hz / right - 1.0).abs() < 0.000_1, "preset {preset}, mode {mode:02X}: {hz} Hz for {right}");
        }
    }
}

/// "Commercial games use very small Pulse-Width length to generate weak sounds": each period has
/// the same small pulse, and none at all with the pivot at 0.
#[test]
fn a_thin_pulse_is_weak_and_steady() {
    // 500 Hz, a pulse of 10 microseconds (20 counts of 4000): under half a sample long.
    let mut m = started(&cartridge(&tone(3_999, 20, 3), NOP), true);
    m.audio.piezo = false;
    let mut sound: Vec<i64> = Vec::new();
    for _ in 0..144 {
        m.run_frame();
        sound.extend(m.audio.samples.iter().map(|&s| i64::from(s)));
    }
    let each = 0x4000 as f64 * 20.0 / 4_000.0 * f64::from(RATE) / 500.0;
    let pulses: Vec<i64> = sound.split(|&s| s == 0).filter(|p| !p.is_empty()).map(|p| p.iter().sum()).collect();
    assert!((998..=1002).contains(&pulses.len()), "{} pulses in two seconds", pulses.len());
    for &p in &pulses[1..pulses.len() - 1] {
        assert!((p as f64 - each).abs() < each * 0.03, "a pulse of {p} for {each}");
    }
    let mut m = started(&cartridge(&tone(3_999, 0, 3), NOP), true);
    m.audio.piezo = false;
    m.run_frame();
    m.run_frame();
    assert!(m.audio.samples.iter().all(|&s| s == 0));
}

/// Timers 1 and 2 and the pivot's interrupt: as many as the clock divided by the preset plus one,
/// in both widths and on both oscillators.
#[test]
fn timers_interrupt_once_every_preset_plus_one_counts() {
    // The interrupts' bits in $2027, what sets the timer up, and the counts a second.
    let cases: [(u8, Vec<(u8, u8)>, f64); 5] = [
        (0x20, vec![(0x19, 0x30), (0x1A, 0x08), (0x3A, 0xE7), (0x3B, 0x03), (0x38, 0x86)], 2_000_000.0 / 1_000.0),
        (0x10, vec![(0x19, 0x30), (0x1A, 0x0A), (0x3A, 99), (0x38, 0x06)], 125_000.0 / 100.0),
        (0x08, vec![(0x19, 0x30), (0x18, 0x90), (0x33, 199), (0x31, 0x06)], 500_000.0 / 200.0),
        (0x04, vec![(0x19, 0x31), (0x18, 0x09), (0x32, 9), (0x30, 0x06)], 16_384.0 / 10.0),
        (0x01, tone(999, 400, 0), 2_000.0),
    ];
    for (bit, setup, right) in cases {
        let mut m = started(&cartridge(&setup, NOP), true);
        let (mut count, mut cycles) = (0u32, 0u64);
        while cycles < 8_000_000 {
            cycles += u64::from(m.slice());
            // Seen as it is raised, and answered here.
            if m.io()[0x27] & bit != 0 {
                count += 1;
                m.mem[0x1027] &= !bit;
            }
        }
        let rate = f64::from(count) / 2.0;
        assert!((rate / right - 1.0).abs() < 0.001, "bit {bit:02X}: {rate} a second for {right}");
    }
}

/// A saved state goes on exactly as the console did, sound included.
#[test]
fn the_same_console_twice_is_the_same_twice() {
    let mut setup = vec![(0x80, 0x0E), (0x81, 0x08)];
    setup.extend(tone(777, 300, 3));
    let mut a = started(&cartridge(&setup, NOP), true);
    let mut b = a.clone();
    for _ in 0..50 {
        a.run_frame();
        b.run_frame();
        assert_eq!((&a.mem, &a.audio.samples, &a.lcd), (&b.mem, &b.audio.samples, &b.lcd));
    }
}

/// PokeMini's example programs show the same pictures in the same order either way.
#[test]
fn the_same_pictures_as_with_pokemini_s_timing() {
    let mut compared = 0;
    for entry in std::fs::read_dir(pokemini::programs()).unwrap().flatten() {
        for file in std::fs::read_dir(entry.path()).into_iter().flatten().flatten() {
            if !file.path().extension().is_some_and(|e| e == "min") {
                continue;
            }
            let rom = std::fs::read(file.path()).unwrap();
            let pictures = |exact: bool| {
                let mut m = Machine::new(&rom, std::fs::read(pokemini::bios()).unwrap()).unwrap();
                m.set_exact(exact);
                let mut seen: Vec<Vec<u8>> = Vec::new();
                for _ in 0..600 {
                    m.run_frame();
                    if seen.last() != Some(&m.lcd.pixels) {
                        seen.push(m.lcd.pixels.clone());
                    }
                }
                seen
            };
            let (exact, usual) = (pictures(true), pictures(false));
            let n = exact.len().min(usual.len());
            assert!(exact.len().abs_diff(usual.len()) <= 2, "{}: {} pictures for {}", file.path().display(), exact.len(), usual.len());
            assert!(exact[..n] == usual[..n], "{}", file.path().display());
            compared += 1;
        }
    }
    assert_eq!(compared, 5);
}
