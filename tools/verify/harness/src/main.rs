//! The part of Continuum's automatic checks that needs no iPhone: the real cores, loaded through
//! the app's real core loader (emulator-bridge), playing real homebrew and small programs of our
//! own. One check a process, so a crash in one is that one's failure.
//!
//!   verify roms DIR                     finish the assembled programs and make the rest
//!   verify old-states LIBS FIXTURES     save states with an older build's cores
//!   verify run LIBS FIXTURES OUT.json   every check, on the cores in LIBS
mod play;
mod roms;

use std::path::{Path, PathBuf};

use play::{folder, loudness, percentile, Game, Libs, Picture, GBA_MAGIC};
use serde_json::{json, Value};

struct Ctx {
    libs: Libs,
    fx: PathBuf,
}

type Outcome = Result<Value, String>;

macro_rules! need {
    ($ok:expr, $($why:tt)+) => { if !$ok { return Err(format!($($why)+)); } };
}

/// How alike two pictures are when their colours are not the same ones: the share of dots whose
/// colour here goes with that dot's usual colour there.
fn alike(a: &Picture, b: &Picture) -> f64 {
    if (a.w, a.h) != (b.w, b.h) || a.px.is_empty() {
        return 0.0;
    }
    let mut pairs = std::collections::HashMap::<(u32, u32), usize>::new();
    for (p, q) in a.px.iter().zip(&b.px) {
        *pairs.entry((*p, *q)).or_default() += 1;
    }
    let mut best = std::collections::HashMap::<u32, usize>::new();
    for ((p, _), n) in pairs {
        let e = best.entry(p).or_default();
        *e = (*e).max(n);
    }
    best.values().sum::<usize>() as f64 / a.px.len() as f64
}

fn rgb_file(path: &Path, w: usize, h: usize) -> Result<Picture, String> {
    let b = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(Picture { w, h, px: b.chunks(3).map(|p| u32::from(p[0]) << 16 | u32::from(p[1]) << 8 | u32::from(p[2])).collect() })
}

fn write_rgb(path: &Path, p: &Picture) {
    let b: Vec<u8> = p.px.iter().flat_map(|c| [(c >> 16) as u8, (c >> 8) as u8, *c as u8]).collect();
    std::fs::write(path, b).unwrap();
}

/// The games build 260 saves states of: core, game, picture size.
const OLD: [(&str, &str); 4] = [
    ("continuum_gb", "libbet.gb"),
    ("continuum_gb", "skyland.gba"),
    ("continuum_sms", "astroforce.sms"),
    ("continuum_sms", "tunnel.gg"),
];

fn old_states(c: &Ctx) -> Result<(), String> {
    let to = c.fx.join("old");
    std::fs::create_dir_all(&to).unwrap();
    for (core, game) in OLD {
        let dir = folder("old");
        let mut g = Game::open(&c.libs, core, &c.fx.join("homebrew").join(game), &dir, &[])?;
        for f in 0..900 {
            g.play(f)?;
        }
        std::fs::write(to.join(format!("{game}.state")), g.state()?).unwrap();
        let p = g.frames(60)?.clone();
        need!(p.alive(), "{game}: blank on the old build itself");
        write_rgb(&to.join(format!("{game}.rgb")), &p);
        println!("{game}: {} byte state", std::fs::metadata(to.join(format!("{game}.state"))).unwrap().len());
    }
    Ok(())
}

/// Loads build 260's state of each game into this build and plays on for a second.
fn old_states_load(c: &Ctx, only: &[usize]) -> Outcome {
    let mut out = vec![];
    for &i in only {
        let (core, game) = OLD[i];
        let state = std::fs::read(c.fx.join("old").join(format!("{game}.state"))).map_err(|e| e.to_string())?;
        let dir = folder("states");
        let mut g = Game::open(&c.libs, core, &c.fx.join("homebrew").join(game), &dir, &[])?;
        g.frames(5)?;
        use emulator_bridge::cores::EmulatorCore;
        g.core().load_state(&state).map_err(|e| format!("{game}: build 260's state was refused: {e:?}"))?;
        g.tape.0.clear();
        let mut black = 0;
        for _ in 0..60 {
            black += usize::from(!g.frame()?.alive());
        }
        let p = g.frames(0)?.clone();
        need!(black == 0, "{game}: {black} of the 60 frames after loading were blank");
        let same = alike(&p, &rgb_file(&c.fx.join("old").join(format!("{game}.rgb")), p.w, p.h)?);
        need!(same > 0.9, "{game}: a second on, the picture is not the one build 260 had ({:.1}% alike)", same * 100.0);
        for f in 0..600 {
            g.play(f)?;
        }
        let (rms, peak) = loudness(&g.tape.0);
        need!(!g.tape.0.is_empty(), "{game}: no sound came");
        out.push(json!({"game": game, "state_bytes": state.len(), "black_frames": black,
            "like_260_percent": same * 100.0, "rms": rms, "peak": peak}));
    }
    // The Master System and Game Gear games must also be heard; the two cBoy games are quiet there.
    if only.contains(&2) {
        need!(out.iter().all(|o| o["rms"].as_f64() > Some(50.0)), "a game made no sound after its state was loaded: {out:?}");
    }
    Ok(json!({"games": out}))
}

/// Frames of one colour that come and go between drawn ones: what a flicker is. A screen a game
/// clears for longer than two frames is the game's own.
fn flickers(blank: &[bool]) -> usize {
    let mut n = 0;
    let mut i = 0;
    while i < blank.len() {
        let end = (i..blank.len()).find(|&k| blank[k] != blank[i]).unwrap_or(blank.len());
        if blank[i] && i > 0 && end < blank.len() && end - i <= 2 {
            n += end - i;
        }
        i = end;
    }
    n
}

fn play_games(c: &Ctx, core: &str, games: &[&str], frames: usize, sounds: bool) -> Result<Vec<Value>, String> {
    let mut out = vec![];
    for game in games {
        let dir = folder("play");
        let mut g = Game::open(&c.libs, core, &c.fx.join("homebrew").join(game), &dir, &[])?;
        let mut blank = vec![];
        for f in 0..frames {
            blank.push(g.play(f)?.colours() < 2);
        }
        let drawn = blank.iter().filter(|b| !**b).count();
        let (rms, peak) = loudness(&g.tape.0);
        let clipped = g.tape.0.iter().filter(|s| s.unsigned_abs() >= 32767).count();
        let (median, p99) = (percentile(&g.ms, 0.5), percentile(&g.ms, 0.99));
        let flicker = flickers(&blank);
        need!(drawn * 2 > frames, "{game}: only {drawn} of {frames} frames had a picture");
        // What the same game does on SameBoy: a game that clears its screen does so there too.
        let its_own: usize = std::fs::read_to_string(c.fx.join("bess").join(format!("{game}.blanks"))).ok()
            .and_then(|t| t.trim().parse().ok()).ok_or(format!("{game}: no SameBoy count to compare with"))?;
        need!(flicker <= its_own, "{game}: {flicker} blank frames flickered, {its_own} on SameBoy");
        need!(clipped == 0, "{game}: {clipped} sound samples were cut off");
        need!(!sounds || rms > 20.0, "{game}: silent (rms {rms:.1})");
        need!(median < 16.7, "{game}: {median:.2} ms a frame");
        out.push(json!({"game": game, "median_ms": median, "p99_ms": p99, "drawn": drawn, "frames": frames, "flicker": flicker - flicker.min(its_own), "cleared_by_the_game": its_own,
            "rms": rms, "peak": peak, "clipped": clipped}));
    }
    Ok(out)
}

fn gb_games(c: &Ctx) -> Outcome {
    let games = play_games(c, "continuum_gb", &["libbet.gb", "adjustris.gb", "ucity.gbc", "petris.gbc"], 600, true)?;
    Ok(json!({"games": games}))
}

fn gba_saves(c: &Ctx) -> Outcome {
    let mut out = vec![];
    for (rom, bytes) in [("save_sram", 0x8000usize), ("save_flash64", 0x10000), ("save_flash128", 0x20000), ("save_eeprom", 0x2000)] {
        let dir = folder(rom);
        let path = c.fx.join("roms").join(format!("{rom}.gba"));
        let sav = dir.join(format!("{rom}.srm"));
        let mut found = vec![];
        for start in 0..2 {
            let mut g = Game::open(&c.libs, "continuum_gb", &path, &dir, &[])?;
            if start == 1 {
                g.restore(0, &std::fs::read(&sav).unwrap())?;
            }
            for _ in 0..1200 {
                g.frame()?;
                if g.word(0)? == GBA_MAGIC {
                    break;
                }
            }
            need!(g.word(0)? == GBA_MAGIC, "{rom}: the program never finished");
            found.push((g.word(1)?, g.word(2)?));
            let now = g.save(0);
            need!(now.len() == bytes, "{rom}: the save is {} bytes, not {bytes}", now.len());
            if start == 0 {
                let want: Vec<u8> = (0..bytes as u32).map(|i| (i.wrapping_mul(167).wrapping_add((i >> 8).wrapping_mul(59)) + 0x3B) as u8).collect();
                let bad = now.iter().zip(&want).filter(|(a, b)| a != b).count();
                need!(bad == 0, "{rom}: {bad} bytes of the save are not what the game wrote");
                std::fs::write(&sav, &now).unwrap();
            } else {
                need!(now == std::fs::read(&sav).unwrap(), "{rom}: the save changed on reopening");
            }
        }
        need!(found[0].0 == 1, "{rom}: a new cartridge was not blank ({})", found[0].0);
        need!(found[1].0 == 2, "{rom}: the game did not find its save again ({})", found[1].0);
        need!(found[0].1 == found[1].1, "{rom}: the game read other bytes the second time");
        out.push(json!({"kind": rom, "bytes": bytes, "read_back_sum": format!("{:08X}", found[1].1)}));
    }
    Ok(json!({"saves": out}))
}

fn loudness_limit(c: &Ctx) -> Outcome {
    let rom = c.fx.join("roms/loud.gba");
    let mut out = serde_json::Map::new();
    let mut tapes = vec![];
    // SOUNDBIAS rests at $200, a step is 32 of ours: the console's ten bits reach from -16384 to
    // 16352. The program asks for eight-bit pulses (65 KHz), so Exact moves in fours of those.
    const LOW: i32 = -16384;
    const HIGH: i32 = 0x1FF * 32;
    for mode in ["on", "exact", "off"] {
        let dir = folder("loud");
        let mut g = Game::open(&c.libs, "continuum_gb", &rom, &dir, &[("cboy_gba_sound_limit", mode), ("cboy_highpass", "off")])?;
        g.frames(60)?;
        g.tape.0.clear();
        g.frames(300)?;
        let t: Vec<i32> = g.tape.0.iter().map(|s| i32::from(*s)).collect();
        need!(!t.is_empty(), "{mode}: silent");
        let (min, max) = (*t.iter().min().unwrap(), *t.iter().max().unwrap());
        let mut levels = t.clone();
        levels.sort_unstable();
        levels.dedup();
        let rails = t.iter().filter(|v| **v <= LOW || **v >= HIGH).count() as f64 * 100.0 / t.len() as f64;
        out.insert(mode.into(), json!({"min": min, "max": max, "levels": levels.len(), "at_or_past_limit_percent": rails}));
        tapes.push((mode, min, max, levels, rails));
    }
    let (on, exact, off) = (&tapes[0], &tapes[1], &tapes[2]);
    need!((on.1, on.2) == (LOW, HIGH), "Like the console: {} to {}, not cut at {LOW} and {HIGH}", on.1, on.2);
    need!(on.4 > 5.0, "Like the console: only {:.1}% of the sound was cut", on.4);
    need!(exact.1 >= LOW && exact.2 <= HIGH, "Exact: {} to {} is past the limit", exact.1, exact.2);
    need!(exact.3.iter().all(|v| (v - LOW) % 128 == 0), "Exact: levels off the console's steps: {:?}", &exact.3[..exact.3.len().min(12)]);
    need!(exact.3.len() < on.3.len(), "Exact has {} levels, Like the console {}", exact.3.len(), on.3.len());
    need!(off.1 < LOW && off.2 > HIGH, "Off: {} to {} never went past the console's limit", off.1, off.2);
    Ok(Value::Object(out))
}

fn sprite_limit(c: &Ctx) -> Outcome {
    let rom = c.fx.join("roms/sprites.gba");
    let mut seen = vec![];
    for mode in ["on", "off"] {
        let dir = folder("sprites");
        let mut g = Game::open(&c.libs, "continuum_gb", &rom, &dir, &[("cboy_gba_sprite_limit", mode)])?;
        g.frames(20)?;
        let p = g.frames(1)?;
        // Each sprite shows seven dots (the first one 64) on line 80, in a colour of its own.
        let mut line: Vec<u32> = p.px[80 * p.w..81 * p.w].iter().copied().filter(|v| *v != 0).collect();
        let dots = line.len();
        line.dedup();
        seen.push((line.len(), dots));
    }
    need!(seen[1] == (24, 64 + 23 * 7), "limit off: {} of 24 sprites, {} dots", seen[1].0, seen[1].1);
    // 1,210 cycles are 18 whole sprites and part of a nineteenth.
    need!((18..=19).contains(&seen[0].0), "limit on: {} sprites drawn, not the 18 or 19 there is time for", seen[0].0);
    Ok(json!({"sprites_on_the_line": 24, "drawn_limit_on": seen[0].0, "drawn_limit_off": seen[1].0,
        "dots_limit_on": seen[0].1, "dots_limit_off": seen[1].1}))
}

fn cartridge_clock(c: &Ctx) -> Outcome {
    let rom = c.fx.join("roms/rtc.gbc");
    let dir = folder("rtc");
    let clock = |g: &mut Game| -> Result<i64, String> {
        need!(g.peek(0xC000, 1)?[0] == 0xA5, "the program did not run");
        let t = g.peek(0xC010, 5)?;
        let day = i64::from(t[3]) | i64::from(t[4] & 1) << 8;
        Ok(i64::from(t[0]) + 60 * i64::from(t[1]) + 3600 * i64::from(t[2]) + 86400 * day)
    };
    let mut g = Game::open(&c.libs, "continuum_gb", &rom, &dir, &[])?;
    g.frames(180)?;
    need!(g.peek(0xC001, 1)?[0] == 1, "the first start did not set the clock");
    let before = clock(&mut g)?;
    let set = 3600 + 2 * 60 + 3;
    need!((set..=set + 5).contains(&before), "set to {set} s, read {before} s");
    let (ram, mut rtc) = (g.save(0), g.save(1));
    drop(g);
    need!(rtc.len() == 24, "the clock's save is {} bytes", rtc.len());
    // Two hours pass while it is shut: the time it was saved at becomes two hours earlier.
    let stamp = i64::from_le_bytes(rtc[16..24].try_into().unwrap());
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
    need!((now - stamp).abs() < 30, "the save's time {stamp} is not the wall clock's {now}");
    rtc[16..24].copy_from_slice(&(stamp - 7200).to_le_bytes());
    let mut g = Game::open(&c.libs, "continuum_gb", &rom, &dir, &[])?;
    g.restore(0, &ram)?;
    g.restore(1, &rtc)?;
    g.frames(30)?;
    need!(g.peek(0xC001, 1)?[0] == 2, "the second start did not find its save");
    let after = clock(&mut g)?;
    let moved = after - before;
    need!((7200..=7203).contains(&moved), "the clock moved {moved} s, not 7200");
    Ok(json!({"before_s": before, "after_s": after, "moved_s": moved}))
}

fn solar_and_clock(c: &Ctx) -> Outcome {
    let rom = c.fx.join("roms/solar.gba");
    let dir = folder("solar");
    let mut g = Game::open(&c.libs, "continuum_gb", &rom, &dir, &[("cboy_solar", "0")])?;
    let secs = |v: u32| {
        let two = |b: u32| i64::from((b >> 4 & 15) * 10 + (b & 15));
        two(v >> 16) * 3600 + two(v >> 8 & 0xFF) * 60 + two(v & 0xFF)
    };
    let mut rows = vec![];
    let mut last = None::<(u32, i64)>;
    g.frames(10)?;
    let first = secs(g.word(2)?);
    let t0 = std::time::Instant::now();
    for level in ["0", "25", "50", "75", "100"] {
        emulator_bridge::cores::options::set("continuum_gb", "cboy_solar", level, false)?;
        // In step with the wall clock, which the cartridge's follows.
        for _ in 0..66 {
            g.frame()?;
            std::thread::sleep(std::time::Duration::from_millis(16));
        }
        need!(g.word(0)? == GBA_MAGIC, "the program did not run");
        let (count, time) = (g.word(3)?, secs(g.word(2)?));
        if let Some((c0, t0)) = last {
            need!(count < c0, "at {level}% light the count is {count}, not below {c0}");
            need!((time - t0).rem_euclid(86400) >= 1, "the clock stood still between readings");
        }
        last = Some((count, time));
        rows.push(json!({"light_percent": level, "count": count, "clock_s": time}));
    }
    let (moved, real) = ((last.unwrap().1 - first).rem_euclid(86400), t0.elapsed().as_secs() as i64);
    need!((moved - real).abs() <= 1, "the clock moved {moved} s in {real} s");
    need!(rows[0]["count"] == 0xE8 && rows[4]["count"] == 0x50, "the ends are {} and {}, not 232 and 80", rows[0]["count"], rows[4]["count"]);
    Ok(json!({"readings": rows, "clock_moved_s": moved, "real_s": real}))
}

/// An achievement of ours and the memory it watches, as RetroAchievements writes them.
pub const ACHIEVEMENTS: [(&str, &str, &[(&str, &str)]); 3] = [
    ("ra.gb", "gb", &[("GB work memory $C123", "0xHc123=60"), ("GB high memory $FF85", "0xHff85=90")]),
    (
        "ra.gbc",
        "gbc",
        &[
            ("GBC work memory $C123", "0xHc123=60"),
            ("GBC bank 2", "0xH010040=18"), ("GBC bank 3", "0xH011040=19"), ("GBC bank 4", "0xH012040=20"),
            ("GBC bank 5", "0xH013040=21"), ("GBC bank 6", "0xH014040=22"), ("GBC bank 7", "0xH015040=23"),
            ("GBC high memory $FF85", "0xHff85=90"),
        ],
    ),
    ("ra_gba.gba", "gba", &[("GBA inner memory $03006120", "0xH006120=60"), ("GBA outer memory $02031240", "0xH039240=119")]),
];

/// The server's answers to everything the app asks while such a game runs, keyed by request.
fn server(set: usize) -> Value {
    let (_, system, list) = ACHIEVEMENTS[set];
    let console = match system { "gb" => 4, "gbc" => 6, _ => 5 };
    let id = 9000 + set as u32 * 100;
    let entries: Vec<Value> = list.iter().enumerate().map(|(i, (title, mem))| json!({
        "ID": id + i as u32, "Title": title, "Description": "An automatic check", "MemAddr": mem, "Points": 5,
        "Author": "verify", "Modified": 1_700_000_000, "Created": 1_700_000_000, "BadgeName": "00000", "Flags": 3,
        "Type": null, "Rarity": 50.0, "RarityHardcore": 50.0, "BadgeURL": "", "BadgeLockedURL": "",
    })).collect();
    let title = format!("Continuum check {}", ACHIEVEMENTS[set].1);
    json!({
        "login2": {"Success": true, "User": "verify", "DisplayName": "verify", "Token": "token", "Score": 0, "SoftcoreScore": 0, "Messages": 0},
        "gameid": {"Success": true, "GameID": id},
        "achievementsets": {"Success": true, "GameId": id, "Title": title, "ConsoleId": console, "ImageIconUrl": "", "RichPresenceGameId": id, "RichPresencePatch": "",
            "Sets": [{"AchievementSetId": id, "GameId": id, "Title": null, "Type": "core", "ImageIconUrl": "", "Achievements": entries, "Leaderboards": []}]},
        "patch": {"Success": true, "PatchData": {"ID": id, "Title": title, "ConsoleID": console, "ImageIcon": "", "ImageIconURL": "", "RichPresencePatch": "", "Achievements": entries, "Leaderboards": []}},
        "startsession": {"Success": true, "HardcoreUnlocks": [], "Unlocks": [], "ServerNow": 1_700_000_000},
        "awardachievement": {"Success": true, "Score": 5, "SoftcoreScore": 5, "AchievementID": 0, "AchievementsRemaining": 1},
        "ping": {"Success": true},
    })
}

fn achievements(c: &Ctx) -> Outcome {
    use emulator_bridge::achievements::{AchievementEvent, Achievements};
    use emulator_bridge::cores::EmulatorCore;
    let mut out = vec![];
    for (set, (rom, system, list)) in ACHIEVEMENTS.iter().enumerate() {
        let answers = server(set);
        let mut asked = vec![];
        let mut a = Achievements::new()?;
        let mut serve = |a: &mut Achievements| -> Result<(), String> {
            loop {
                let requests = a.take_requests();
                if requests.is_empty() {
                    return Ok(());
                }
                for r in requests {
                    let form = r.post_data.clone().unwrap_or_default();
                    let field = |k: &str| form.split('&').find_map(|p| p.strip_prefix(k)).unwrap_or("").to_string();
                    let what = field("r=");
                    let mut body = answers[&what].clone();
                    need!(!body.is_null(), "asked the server for {what:?}: {form}");
                    if what == "awardachievement" {
                        body["AchievementID"] = json!(field("a=").parse::<u32>().unwrap_or(0));
                    }
                    asked.push(what);
                    a.complete_request(r.id, 200, body.to_string().as_bytes())?;
                }
            }
        };
        a.login_with_password("verify", "verify")?;
        serve(&mut a)?;
        let path = c.fx.join("roms").join(rom);
        let dir = folder("ra");
        let mut g = Game::open(&c.libs, "continuum_gb", &path, &dir, &[])?;
        // The engine throws out an achievement whose memory isn't there, so the memory comes first,
        // as it does in the app, where the game is running before its set arrives.
        let core = g.core();
        a.load_game(system, path.to_str().unwrap(), &[])?;
        a.set_memory(core.memory_map(), |id| core.memory_region(id).map(|m| (m.as_ptr(), m.len())));
        serve(&mut a)?;
        need!(a.is_game_loaded(), "{rom}: the set did not load: {:?} ({})", a.take_events(), a.last_log());
        a.take_events();
        let mut unlocked = vec![];
        for f in 0..240 {
            g.frame()?;
            let core = g.core();
            a.set_memory(core.memory_map(), |id| core.memory_region(id).map(|m| (m.as_ptr(), m.len())));
            a.do_frame();
            serve(&mut a)?;
            for e in a.take_events() {
                if let AchievementEvent::Unlocked { title, .. } = e {
                    unlocked.push(json!({"title": title, "frame": f}));
                }
            }
        }
        a.clear_memory();
        need!(unlocked.len() == list.len(), "{rom}: {} of {} unlocked: {unlocked:?}; {}", unlocked.len(), list.len(), a.last_log());
        let sent = asked.iter().filter(|r| *r == "awardachievement").count();
        need!(sent == list.len(), "{rom}: {sent} unlocks were sent to the server");
        out.push(json!({"game": rom, "unlocked": unlocked}));
    }
    Ok(json!({"sets": out}))
}

fn sameboy_states(c: &Ctx) -> Outcome {
    use emulator_bridge::cores::EmulatorCore;
    let mut out = vec![];
    for game in ["adjustris.gb", "ucity.gbc"] {
        let state = std::fs::read(c.fx.join("bess").join(format!("{game}.s0"))).map_err(|e| e.to_string())?;
        need!(state.ends_with(b"BESS"), "{game}: SameBoy's state has no BESS block");
        let dir = folder("bess");
        let mut g = Game::open(&c.libs, "continuum_gb", &c.fx.join("homebrew").join(game), &dir, &[])?;
        g.frames(5)?;
        g.core().load_state(&state).map_err(|e| format!("{game}: refused: {e:?}"))?;
        let mut black = 0;
        let mut same = 0f64;
        let theirs = rgb_file(&c.fx.join("bess").join(format!("{game}.rgb")), 160, 144)?;
        // Theirs is the picture 60 frames on; ours may be a frame early or late.
        for f in 1..=62 {
            let p = g.frame()?;
            black += usize::from(!p.alive());
            if f >= 58 {
                same = same.max(alike(p, &theirs));
            }
        }
        need!(black <= 1, "{game}: {black} blank frames");
        need!(same > 0.95, "{game}: the picture is not SameBoy's ({:.1}% alike)", same * 100.0);
        out.push(json!({"game": game, "state_bytes": state.len(), "like_sameboy_percent": same * 100.0, "black_frames": black}));
    }
    Ok(json!({"states": out}))
}

fn unlicensed(c: &Ctx) -> Outcome {
    let mut out = vec![];
    for t in &roms::BOARDS {
        let dir = folder("board");
        let mut g = Game::open(&c.libs, "continuum_gb", &c.fx.join("roms").join(format!("board {}.gb", t.name)), &dir, &[])?;
        g.frames(60)?;
        need!(g.peek(0xC0FF, 1)?[0] == 0xA5, "{}: the program never finished", t.name);
        let want = roms::answers(t);
        let got = g.peek(0xC000, want.len())?;
        need!(got == want, "{}: read {got:02X?}, not {want:02X?}", t.name);
        // The bytes read, drawn: each is a tile of eight rows of that byte.
        let p = g.frame()?;
        let dark = |x: usize, y: usize| p.px[y * p.w + x] & 0xFF < 0x40;
        let wrong = (0..want.len() * 8).flat_map(|x| (0..8).map(move |y| (x, y)))
            .filter(|&(x, y)| dark(x, y) != (want[x / 8] >> (7 - x % 8) & 1 != 0)).count();
        need!(wrong == 0, "{}: {wrong} dots of the picture are wrong", t.name);
        out.push(json!({"board": t.name, "bank_reads": want.len(), "wrong_dots": 0}));
    }
    Ok(json!({"boards": out}))
}

/// A cartridge whose save must be found again after closing: the baseball chip and the Mini's.
fn baseball(c: &Ctx) -> Outcome {
    let rom = c.fx.join("roms/eeprom.gg");
    let dir = folder("baseball");
    use emulator_bridge::cores::EmulatorCore;
    let mut first = vec![];
    for start in 0..2 {
        let mut g = Game::open(&c.libs, "continuum_sms", &rom, &dir, &[])?;
        if start == 1 {
            g.restore(0, &std::fs::read(dir.join("eeprom.srm")).unwrap())?;
        }
        g.frames(120)?;
        let lit = g.frames(1)?.lit();
        let ram = g.core().memory_region(2).ok_or("no work memory")?.to_vec();
        need!(ram[0x100] == 0xA5, "the program never finished ({:02X})", ram[0x100]);
        need!(ram[0x101] == start + 1, "start {}: answer {} (1 wrote it, 2 found it, 3 lost it)", start + 1, ram[0x101]);
        need!(lit > 0, "a black picture");
        let save = g.save(0);
        need!(save[..128] == ram[0x180..0x200], "the save is not what the game read back");
        if start == 0 {
            std::fs::write(dir.join("eeprom.srm"), &save).unwrap();
            first = save[..128].to_vec();
        } else {
            need!(save[..128] == first[..], "the save changed on reopening");
        }
    }
    Ok(json!({"words_kept": 64, "contents_crc": format!("{:08X}", roms::BASEBALL)}))
}

fn atari_7800(c: &Ctx) -> Outcome {
    let dir = folder("7800");
    let mut g = Game::open(&c.libs, "continuum_atari", &c.fx.join("homebrew/chase.a78"), &dir, &[])?;
    let mut drawn = 0;
    let mut colours = 0;
    for _ in 0..300 {
        let p = g.frame()?;
        drawn += usize::from(p.alive());
        colours = colours.max(p.colours());
    }
    let (rms, peak) = loudness(&g.tape.0);
    need!(drawn > 200, "{drawn} of 300 frames had a picture");
    need!(rms > 20.0, "silent (rms {rms:.1})");
    Ok(json!({"game": "chase.a78", "frames": 300, "drawn": drawn, "colours": colours, "rms": rms, "peak": peak, "median_ms": percentile(&g.ms, 0.5)}))
}

fn mini(c: &Ctx) -> Outcome {
    use emulator_bridge::cores::EmulatorCore;
    let dir = folder("mini");
    // A public homebrew game boots and plays.
    let mut g = Game::open(&c.libs, "continuum_mini", &c.fx.join("homebrew/deathtrap.min"), &dir, &[])?;
    let mut drawn = 0;
    for _ in 0..600 {
        drawn += usize::from(g.frame()?.colours() > 1);
    }
    need!(drawn > 300, "deathtrap.min: {drawn} of 600 frames had a picture");
    drop(g);
    // And ours saves, once while playing and once only as the console is switched off.
    let rom = c.fx.join("roms/eeprom.min");
    let mut g = Game::open(&c.libs, "continuum_mini", &rom, &dir, &[])?;
    g.frames(240)?;
    let off = g.core().memory_region(emulator_bridge::memory::MEMORY_MINI_POWER_OFF_SAVE).ok_or("no save at power-off")?.to_vec();
    for (at, v) in roms::MINI_SAVES {
        need!(off[at] == v, "byte ${at:04X} of the closed game's save is ${:02X}, not ${v:02X}", off[at]);
    }
    drop(g);
    let mut g = Game::open(&c.libs, "continuum_mini", &rom, &dir, &[])?;
    g.restore(0, &off)?;
    g.frames(240)?;
    let now = g.save(0);
    // The chip's last ten bytes are the console's own: its clock, set at every start.
    let game = off.len() - 10;
    need!(now[..game] == off[..game], "the save changed on reopening");
    Ok(json!({"homebrew": "deathtrap.min", "drawn": drawn, "frames": 600, "save_bytes": off.len(), "kept": roms::MINI_SAVES.len()}))
}

/// Words the GameCube program draws: 32 columns of 20 dots for each, 60 lines a word.
fn gc_word(p: &Picture, band: usize) -> u32 {
    let y = (band * 60 + 30) * p.h / 240;
    (0..32).fold(0, |v, i| v << 1 | u32::from(p.px[y * p.w + (i * 20 + 10) * p.w / 640] & 0xFF > 0x80))
}

fn card_b(c: &Ctx) -> Outcome {
    use emulator_bridge::cores::EmulatorCore;
    let mut out = vec![];
    for (size, bytes) in [("empty", 0usize), ("59", 512 << 10), ("251", 2 << 20), ("1019", 8 << 20)] {
        let dir = folder("card");
        let mut g = Game::open(&c.libs, "continuum_gc", &c.fx.join("roms/cards.dol"), &dir, &[("cgc_memory_card_b", size)])?;
        g.frames(12)?;
        let p = g.frame()?.clone();
        let (status, id, a) = (gc_word(&p, 0), gc_word(&p, 1), gc_word(&p, 3));
        need!((status & 0x1000 != 0) == (bytes > 0), "{size}: slot B's status is {status:08X}");
        need!(id as usize == bytes >> 17, "{size}: slot B's card says {id:08X}, not {:08X}", bytes >> 17);
        need!(a == 16, "{size}: slot A's card says {a:08X}");
        let here = g.core().memory_region(emulator_bridge::memory::MEMORY_GAMECUBE_CARD_B).map_or(0, <[u8]>::len);
        need!(here == bytes, "{size}: the app is given {here} bytes for card B, not {bytes}");
        out.push(json!({"blocks": size, "card_id": format!("{id:08X}"), "bytes": here}));
    }
    Ok(json!({"sizes": out}))
}

type Check = (&'static str, &'static str, fn(&Ctx) -> Outcome);
const CHECKS: [Check; 14] = [
    ("1", "Build 260 states on this build (GB, GBA)", |c| old_states_load(c, &[0, 1])),
    ("2", "Four GB and GBC games, 600 frames each", gb_games),
    ("3", "GBA saves: SRAM, Flash, EEPROM", gba_saves),
    ("5", "Advance loudness limit", loudness_limit),
    ("7", "GBA sprite limit", sprite_limit),
    ("8", "GBC cartridge clock, two hours shut", cartridge_clock),
    ("9", "Achievements unlock (engine half)", achievements),
    ("10", "Boktai's sun and clock together", solar_and_clock),
    ("12", "SameBoy states (engine half)", sameboy_states),
    ("13", "Unlicensed cartridges", unlicensed),
    ("14", "Build 260 states on this build (SMS, GG)", |c| old_states_load(c, &[2, 3])),
    ("15", "Game Gear baseball save chip", baseball),
    ("17", "Atari 7800 homebrew", atari_7800),
    ("18", "Pokemon Mini save (engine half)", mini),
];
const CARD_B: Check = ("19", "GameCube memory card B (engine half)", card_b);

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let at = |i: usize| PathBuf::from(args.get(i).expect("a folder"));
    let ctx = || Ctx { libs: Libs(at(2).canonicalize().unwrap()), fx: at(3).canonicalize().unwrap() };
    let all = || CHECKS.into_iter().chain([CARD_B]);
    match args.get(1).map(String::as_str) {
        Some("roms") => {
            roms::write_all(&at(2));
            for (i, (rom, ..)) in ACHIEVEMENTS.iter().enumerate() {
                std::fs::write(at(2).join(format!("{rom}.json")), server(i).to_string()).unwrap();
            }
        }
        Some("old-states") => old_states(&ctx()).unwrap(),
        Some("one") => {
            let id = &args[4];
            let (_, _, check) = all().find(|c| c.0 == id).expect("a check");
            let answer = match check(&ctx()) {
                Ok(v) => json!({"pass": true, "metrics": v}),
                Err(why) => json!({"pass": false, "why": why}),
            };
            println!("\n@@{answer}");
        }
        Some("run") => {
            let me = std::env::current_exe().unwrap();
            let mut rows = vec![];
            for (id, name, _) in all() {
                let run = std::process::Command::new(&me).args(["one", &args[2], &args[3], id]).output().unwrap();
                let text = String::from_utf8_lossy(&run.stdout);
                let mut row: Value = text.lines().rev().find_map(|l| l.strip_prefix("@@")).and_then(|l| serde_json::from_str(l).ok())
                    .unwrap_or_else(|| {
                        let err = String::from_utf8_lossy(&run.stderr);
                        let tail: Vec<&str> = err.lines().rev().take(8).collect();
                        json!({"pass": false, "why": format!("crashed ({}): {}", run.status, tail.into_iter().rev().collect::<Vec<_>>().join(" | "))})
                    });
                row["row"] = json!(id);
                row["name"] = json!(name);
                println!("{} #{id} {name}: {}", if row["pass"] == true { "PASS" } else { "FAIL" }, if row["pass"] == true { &row["metrics"] } else { &row["why"] });
                rows.push(row);
            }
            let failed = rows.iter().filter(|r| r["pass"] != true).count();
            let where_ = format!("{} {}", std::env::consts::OS, std::env::consts::ARCH);
            std::fs::write(at(4), serde_json::to_string_pretty(&json!({"where": where_, "rows": rows})).unwrap()).unwrap();
            std::process::exit(i32::from(failed > 0));
        }
        _ => {
            eprintln!("verify roms DIR | old-states LIBS FIXTURES | run LIBS FIXTURES OUT.json");
            std::process::exit(2);
        }
    }
}
