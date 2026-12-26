//! One core with one game in it, opened the way the app opens it, and what it put out.

use std::path::{Path, PathBuf};
use std::time::Instant;

use emulator_bridge::audio::{AudioSink, AudioSpec, AudioStats};
use emulator_bridge::cores::native_core::NativeLibretroCore;
use emulator_bridge::cores::{options, ContentHint, CoreDescriptor, EmulatorCore};
use emulator_bridge::frame::{FrameGeometry, PixelFormat};
use emulator_bridge::input::{Button, InputSnapshot, InputState};

/// Keeps every sample a core sends, as it sent it.
#[derive(Debug, Default)]
pub struct Tape(pub Vec<i16>);

impl AudioSink for Tape {
    fn spec(&self) -> AudioSpec {
        AudioSpec::default()
    }
    fn submit_f32(&mut self, s: &[f32]) {
        self.0.extend(s.iter().map(|v| (v * 32767.0) as i16));
    }
    fn submit_i16(&mut self, s: &[i16]) {
        self.0.extend_from_slice(s);
    }
    fn drain(&mut self, _: &mut [f32]) -> usize {
        0
    }
    fn stats(&self) -> AudioStats {
        AudioStats::default()
    }
    fn flush(&mut self) {}
    fn set_output_rate(&mut self, _: u32) {}
}

/// A picture as 0RGB.
#[derive(Clone, PartialEq, Default)]
pub struct Picture {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u32>,
}

impl Picture {
    pub fn colours(&self) -> usize {
        let mut c = self.px.clone();
        c.sort_unstable();
        c.dedup();
        c.len()
    }
    pub fn lit(&self) -> usize {
        self.px.iter().filter(|p| **p & 0xF8F8F8 != 0).count()
    }
    /// More than one colour, and not black.
    pub fn alive(&self) -> bool {
        self.colours() > 1 && self.lit() > 0
    }
}

pub struct Game {
    core: Option<NativeLibretroCore>,
    pub tape: Tape,
    pub ms: Vec<f64>,
    last: Picture,
    input: InputSnapshot,
}

pub struct Libs(pub PathBuf);

impl Libs {
    pub fn path(&self, core: &str) -> PathBuf {
        let name = format!("lib{core}.{}", if cfg!(target_os = "macos") { "dylib" } else { "so" });
        self.0.join(name)
    }
}

/// A folder for one check's saves and settings, emptied.
pub fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("continuum-verify-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    options::set_root(Some(dir.join("options")));
    dir
}

impl Game {
    /// Opens `rom` in `core` (a crate's name, like `continuum_gb`) with these settings.
    pub fn open(libs: &Libs, core: &str, rom: &Path, dir: &Path, settings: &[(&str, &str)]) -> Result<Game, String> {
        let so = libs.path(core);
        let desc = CoreDescriptor {
            id: core.into(),
            display_name: core.into(),
            systems: vec![],
            geometry: FrameGeometry { base_width: 240, base_height: 160, max_width: 720, max_height: 576, aspect_ratio: 4.0 / 3.0 },
            target_fps: 60.0,
            audio_sample_rate: 48000,
            pixel_format: PixelFormat::Xrgb8888,
            module_url: so.display().to_string(),
            priority: 0,
        };
        let d = dir.to_str().unwrap();
        let mut c = unsafe { NativeLibretroCore::load(desc, &so, Some(d), Some(d)) }.map_err(|e| format!("{core}: {e:?}"))?;
        for (key, value) in settings {
            options::set(core, key, value, false).map_err(|e| format!("setting {key}={value}: {e}"))?;
        }
        let name = rom.to_str().unwrap();
        let mut hint = ContentHint::from_filename(name);
        hint.full_path = Some(name.into());
        c.load_content(&[], &hint).map_err(|e| format!("{name}: {e:?}"))?;
        Ok(Game { core: Some(c), tape: Tape::default(), ms: vec![], last: Picture::default(), input: InputState::default().snapshot() })
    }

    pub fn core(&mut self) -> &mut NativeLibretroCore {
        self.core.as_mut().unwrap()
    }

    /// One frame. A core that hands over no new picture shows the last one again.
    pub fn frame(&mut self) -> Result<&Picture, String> {
        let core = self.core.as_mut().unwrap();
        let t = Instant::now();
        core.run_frame(&self.input).map_err(|e| format!("{e:?}"))?;
        self.ms.push(t.elapsed().as_secs_f64() * 1000.0);
        if let Some(v) = core.video() {
            let (w, h) = (v.width as usize, v.height as usize);
            let px = (0..h).flat_map(|y| {
                let row = &v.data[y * v.stride_bytes..];
                (0..w).map(move |x| match v.format {
                    PixelFormat::Rgb565 => {
                        let p = u32::from(u16::from_le_bytes([row[x * 2], row[x * 2 + 1]]));
                        (p >> 11) << 19 | (p >> 5 & 0x3F) << 10 | (p & 0x1F) << 3
                    }
                    _ => u32::from_le_bytes([row[x * 4], row[x * 4 + 1], row[x * 4 + 2], 0]),
                })
            });
            self.last = Picture { w, h, px: px.collect() };
        }
        core.drain_audio(&mut self.tape);
        Ok(&self.last)
    }

    /// Holds these buttons of player 1 from the next frame on.
    pub fn hold(&mut self, buttons: &[Button]) {
        let mut now = InputState::default();
        for b in buttons {
            now.set_button(0, *b, true);
        }
        self.input = now.snapshot();
    }

    /// Frame `f` of a game played by pressing Start, then A, over and over: past the titles and in.
    pub fn play(&mut self, f: usize) -> Result<&Picture, String> {
        match f % 60 {
            20 => self.hold(&[if f / 60 % 2 == 0 { Button::Start } else { Button::A }]),
            26 => self.hold(&[]),
            _ => {}
        }
        self.frame()
    }

    pub fn frames(&mut self, n: usize) -> Result<&Picture, String> {
        for _ in 0..n {
            self.frame()?;
        }
        Ok(&self.last)
    }

    pub fn save(&self, id: u32) -> Vec<u8> {
        self.core.as_ref().unwrap().memory_region(id).map(<[u8]>::to_vec).unwrap_or_default()
    }

    /// Puts a save back as the app does: right after the game is loaded, before its first frame.
    pub fn restore(&mut self, id: u32, bytes: &[u8]) -> Result<(), String> {
        let to = self.core().memory_region_mut(id).ok_or(format!("no memory {id:#x} to put the save in"))?;
        if to.len() != bytes.len() {
            return Err(format!("the save is {} bytes and the cartridge's {}", bytes.len(), to.len()));
        }
        to.copy_from_slice(bytes);
        Ok(())
    }

    /// `n` bytes from the console's own address, through the memory map or its work memory.
    pub fn peek(&mut self, addr: u32, n: usize) -> Result<Vec<u8>, String> {
        let map = self.core().memory_map();
        let (i, off) = emulator_bridge::memory_maps::find(map, addr).ok_or(format!("{addr:#x} is not in the memory map"))?;
        let at = map[i].host() + off;
        // The core's own buffer, which lives as long as the game does.
        Ok(unsafe { std::slice::from_raw_parts(at as *const u8, n) }.to_vec())
    }

    /// Word `i` of what a Game Boy Advance test program left at $02030000.
    pub fn word(&mut self, i: u32) -> Result<u32, String> {
        self.peek(0x0203_0000 + i * 4, 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()))
    }

    pub fn state(&mut self) -> Result<Vec<u8>, String> {
        let core = self.core();
        let mut b = vec![0u8; core.state_size()];
        let n = core.save_state(&mut b).map_err(|e| format!("{e:?}"))?;
        b.truncate(n);
        Ok(b)
    }
}

pub const GBA_MAGIC: u32 = 0x5946_5256;

pub fn percentile(ms: &[f64], p: f64) -> f64 {
    let mut s = ms.to_vec();
    s.sort_by(f64::total_cmp);
    if s.is_empty() { 0.0 } else { s[((s.len() - 1) as f64 * p) as usize] }
}

/// The sound's loudness (root mean square) and its loudest sample.
pub fn loudness(tape: &[i16]) -> (f64, i32) {
    let sum: f64 = tape.iter().map(|s| f64::from(*s).powi(2)).sum();
    ((sum / tape.len().max(1) as f64).sqrt(), tape.iter().map(|s| i32::from(*s).abs()).max().unwrap_or(0))
}
