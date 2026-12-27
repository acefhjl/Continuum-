//! Steady Sound against a phone's sound output, played out in time.
//!
//! The rest of the path is here as the app has it: the pacer deciding how many frames a screen
//! refresh owes, the sink stretching what they make, and `Device`, which is `AudioSampleRing` from
//! `native/ios/AudioOutput.swift` step for step - what is
//! written showing one tick late, playback starting only once enough is banked, and again after every gap.

use super::{AudioSink, DeviceQueue, RateControl, RingAudioSink, CHANNELS};
use crate::timing::FramePacer;

const RATE: f64 = 48_000.0;
/// `AudioOutput.primeSeconds`.
const PRIMED: usize = (RATE * 0.033) as usize;

/// The app's own queue in front of the sound hardware, in frames.
#[derive(Default)]
struct Device {
    written: usize,
    published: usize,
    read: usize,
    primed: bool,
    played: usize,
    gaps: u32,
}

impl Device {
    fn pull(&mut self, frames: usize) {
        let ready = self.published - self.read;
        if !self.primed {
            if ready < PRIMED {
                return;
            }
            self.primed = true;
        }
        let got = frames.min(ready);
        self.read += got;
        self.played += got;
        if got < frames {
            self.gaps += 1;
            self.primed = false;
        }
    }
}

/// A repeatable stand-in for the weather: 0 to 1.
struct Noise(u64);

impl Noise {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) as f64 / f64::from(1u32 << 31)
    }
}

#[derive(Clone, Copy)]
struct Scene {
    /// The console's frames a second.
    fps: f64,
    /// Frames the sound hardware takes at a time.
    chunk: usize,
    /// How far off the sound hardware's clock is from the screen's.
    clock: f64,
    /// A refresh comes up to this many milliseconds late.
    jitter: f64,
    /// Every so many refreshes one is `hitch` milliseconds late.
    every: usize,
    hitch: f64,
}

#[derive(Debug, Default)]
struct Heard {
    gaps: u32,
    dropped: u64,
    /// Over the second half: the stretch's average, and its furthest from nothing.
    stretch: f64,
    furthest: f64,
    /// The queue's average depth, in milliseconds.
    depth: f64,
}

fn play(scene: Scene, steady: bool, seconds: usize) -> Heard {
    const REFRESH: f64 = 1000.0 / 60.0;
    let mut pacer = FramePacer::new(scene.fps);
    let mut sink = RingAudioSink::new(48_000, 48_000, scene.fps, crate::bridge::AUDIO_LATENCY_FRAMES);
    let (mut rate, mut device, mut noise) = (RateControl::default(), Device::default(), Noise(7));
    let mut heard = Heard::default();
    let made = |n: usize| (n as f64 * RATE / scene.fps) as usize;
    let mut out = vec![0.0f32; 8192 * CHANNELS];
    let (mut frames, mut next_pull, mut seen) = (0, 5.3, 0usize);
    let every = scene.chunk as f64 / (RATE * (1.0 + scene.clock)) * 1000.0;
    if steady {
        sink.set_stretch(0.0);
    }
    let (refreshes, mut now) = (seconds * 60, 0.0f64);
    for i in 0..refreshes {
        let late = if scene.every != 0 && i % scene.every == scene.every - 1 { scene.hitch } else { noise.next() * scene.jitter };
        // A late refresh pushes back the ones it runs into, as the display link does.
        now = (i as f64 * REFRESH + late).max(now + 1.0);
        while next_pull < now {
            device.pull(scene.chunk);
            next_pull += every;
        }
        // The tick, then `AudioOutput.pump`.
        for _ in 0..pacer.plan(now).steps {
            let samples = vec![0.25f32; (made(frames + 1) - made(frames)) * CHANNELS];
            sink.submit_f32(&samples);
            frames += 1;
        }
        device.published = device.written;
        if steady && device.played > 0 {
            let queue = DeviceQueue {
                unplayed: (device.written - device.read) as u32,
                banked: PRIMED as u32,
                block: scene.chunk as u32,
                gaps: device.gaps,
            };
            sink.set_stretch(rate.update(queue, pacer.owed_frames() * RATE / scene.fps));
        }
        device.written += sink.drain(&mut out) / CHANNELS;
        if i >= refreshes / 2 {
            seen += 1;
            heard.stretch += rate.stretch();
            heard.furthest = heard.furthest.max(rate.stretch().abs());
            heard.depth += (device.written - device.read) as f64 / RATE * 1000.0;
        }
    }
    heard.gaps = device.gaps;
    heard.dropped = sink.stats().overruns;
    heard.stretch /= seen as f64;
    heard.depth /= seen as f64;
    heard
}

/// A Game Boy on a 60 Hz screen, which now and then owes no frame, and refreshes up to 4 ms late.
const PLAIN: Scene = Scene { fps: 59.7275, chunk: 512, clock: 0.0, jitter: 4.0, every: 0, hitch: 0.0 };

/// Every block size a phone's sound session is known to use.
const BLOCKS: [usize; 4] = [256, 480, 512, 1024];

/// Both ways at once: (off, on).
fn both(scene: Scene, seconds: usize) -> (Heard, Heard) {
    std::thread::scope(|s| {
        let off = s.spawn(move || play(scene, false, seconds));
        (off.join().unwrap(), play(scene, true, seconds))
    })
}

/// Build 261's fault: with nothing at all going wrong it made 26 gaps a minute in blocks of 1,024
/// (none when off) and held the stretch at -0.34%.
#[test]
fn a_game_boy_on_a_60_hz_screen_plays_without_a_gap_and_unstretched() {
    for chunk in BLOCKS {
        let (off, on) = both(Scene { chunk, jitter: 0.0, ..PLAIN }, 30);
        assert_eq!((off.gaps, on.gaps, on.dropped), (0, 0, 0), "{chunk}: {on:?}");
        assert!(on.stretch.abs() < 0.0001 && on.furthest < 0.0005, "{chunk}: {on:?}");
    }
}

#[test]
fn late_refreshes_make_no_more_gaps_than_without_it() {
    for chunk in BLOCKS {
        for jitter in [4.0, 8.0] {
            let (off, on) = both(Scene { chunk, jitter, ..PLAIN }, 30);
            assert!(on.gaps <= off.gaps.max(1) && on.dropped == 0, "{chunk}, {jitter} ms: {off:?} {on:?}");
            assert!(on.stretch.abs() < 0.001 && on.furthest < 0.002, "{chunk}, {jitter} ms: {on:?}");
        }
    }
}

/// Two clocks a fifth of a percent apart. Off, the queue runs dry again and again, or the sound
/// comes later and later.
#[test]
fn clocks_that_differ_are_made_up_for() {
    for chunk in [480, 1024] {
        let (off, on) = both(Scene { chunk, clock: 0.002, ..PLAIN }, 60);
        assert!(off.gaps >= 10 && on.gaps <= 1, "{chunk}: {off:?} {on:?}");
        assert!((on.stretch - 0.002).abs() < 0.0005, "{chunk}: {on:?}");
        let (off, on) = both(Scene { chunk, clock: -0.002, ..PLAIN }, 60);
        assert!(on.gaps <= off.gaps && on.depth < off.depth - 40.0, "{chunk}: {off:?} {on:?}");
        assert!((on.stretch + 0.002).abs() < 0.0008, "{chunk}: {on:?}");
    }
}

/// A game that stumbles for 45 or 70 ms every few seconds: the sound of the missed frames is all
/// kept, and after the first gaps the queue is deep enough (3 a minute instead of 16 at 70 ms).
#[test]
fn stumbles_make_no_more_gaps_than_without_it() {
    for chunk in [480, 1024] {
        for (every, hitch) in [(300, 45.0), (240, 70.0)] {
            let (off, on) = both(Scene { chunk, every, hitch, ..PLAIN }, 60);
            assert!(on.gaps <= off.gaps && on.dropped == 0, "{chunk}, {hitch} ms: {off:?} {on:?}");
            assert!(on.stretch.abs() < 0.006 && on.furthest < 0.0075, "{chunk}, {hitch} ms: {on:?}");
        }
    }
}
