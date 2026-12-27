//! Achievements through everything the app goes through: the engine object Swift holds, cBoy as a
//! shared library, the display-link step, and the request and notice loop of `Achievements.swift`,
//! with a stand-in for RetroAchievements' server. Small games of our own change the memory the
//! achievements watch. Continuum GC goes through the same with a disc of our own.

use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, Mutex};

use super::super::{ContinuumEngine, CoreDeclaration};
use super::{AchievementNotice, AchievementRequest};

/// A core of our own as the app has it ("gb" is cBoy, "gc" Continuum GC), built here if it is not
/// there yet or is out of date.
fn library(core: &str) -> String {
    let crate_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("../../cores/continuum-{core}"));
    let target = crate_dir.join("target");
    let built = Command::new(env!("CARGO"))
        .args(["build", "--release", "--lib", "--target-dir"])
        .arg(&target)
        .current_dir(&crate_dir)
        .status()
        .expect("cargo runs");
    assert!(built.success(), "continuum-{core} did not build");
    let name = format!(
        "{}continuum_{core}{}",
        std::env::consts::DLL_PREFIX,
        std::env::consts::DLL_SUFFIX
    );
    target.join("release").join(name).to_string_lossy().into_owned()
}

/// Counts frames in $C123, puts $5A in $FF85 at frame 90, and from frame 100 puts $12 to $17 at
/// $D040 in the Color's work memory banks 2 to 7, a bank a frame.
fn game_boy(color: bool) -> Vec<u8> {
    let program = [
        0xAF, // xor a
        0xEA, 0x23, 0xC1, // ld [$C123], a
        0xE0, 0x85, // ldh [$FF85], a
        0x4F, // ld c, a
        0xF0, 0x44, 0xFE, 0x90, 0x20, 0xFA, // wait for line 144
        0x0C, 0x79, // inc c / ld a, c
        0xEA, 0x23, 0xC1, // ld [$C123], a
        0xFE, 0x5A, 0x20, 0x02, 0xE0, 0x85, // at 90: ldh [$FF85], a
        0xD6, 0x64, 0x38, 0x11, // sub 100 / jr c, past
        0xFE, 0x06, 0x30, 0x0D, // cp 6 / jr nc, past
        0xC6, 0x02, 0xE0, 0x70, // add 2 / ldh [$FF70], a
        0xC6, 0x10, 0xEA, 0x40, 0xD0, // add $10 / ld [$D040], a
        0x3E, 0x01, 0xE0, 0x70, // back to bank 1
        0xF0, 0x44, 0xFE, 0x90, 0x28, 0xFA, // past: wait for line 144 to end
        0x18, 0xD2, // jr to the first wait
    ];
    let mut rom = vec![0; 0x8000];
    rom[0x100..0x104].copy_from_slice(&[0x00, 0xC3, 0x50, 0x01]);
    rom[0x143] = if color { 0xC0 } else { 0 };
    rom[0x14D] = rom[0x134..0x14D].iter().fold(0u8, |sum, b| sum.wrapping_sub(*b).wrapping_sub(1));
    rom[0x150..0x150 + program.len()].copy_from_slice(&program);
    rom
}

/// Counts frames at $03006120 and puts $77 at $02031240 at frame 90.
fn advance() -> Vec<u8> {
    let program: [u32; 24] = [
        0xE3A0_0301, // mov r0, #$04000000
        0xE3A0_1403, 0xE281_1C61, // r1 = $03006100
        0xE3A0_2402, 0xE282_2A31, // r2 = $02031000
        0xE3A0_4000, 0xE5C1_4020, 0xE5C2_4240, // both start at 0
        0xE5D0_3006, 0xE353_00A0, 0x1AFF_FFFC, // wait for line 160
        0xE284_4001, 0xE5C1_4020, // count
        0xE354_005A, 0x03A0_5077, 0x05C2_5240, // at 90: $77
        0xE5D0_3006, 0xE353_00A0, 0x0AFF_FFFC, // wait for line 160 to end
        0xEAFF_FFF3, 0, 0, 0, 0,
    ];
    let mut rom = vec![0; 0x1_0000];
    rom[..4].copy_from_slice(&0xEA00_002Eu32.to_le_bytes()); // b $080000C0
    rom[0xAC..0xB0].copy_from_slice(b"VRAE");
    rom[0xB2] = 0x96;
    rom[0xBD] = rom[0xA0..0xBD].iter().fold(0u8, |sum, b| sum.wrapping_sub(*b)).wrapping_sub(0x19);
    for (at, word) in program.iter().enumerate() {
        rom[0xC0 + at * 4..][..4].copy_from_slice(&word.to_le_bytes());
    }
    rom
}

/// A GameCube disc: a start-up program that loads the game, which counts pictures (two fields
/// each) at $80004000, two bytes, most significant first, and puts $77 at $81700000 at the 65th.
fn game_cube_disc() -> Vec<u8> {
    let start_up: [u32; 45] = [
        0x3CC0_8120, // the entry: where init, main and close are
        0x38E6_0040, 0x90E3_0000, 0x38E6_0044, 0x90E4_0000, 0x38E6_00A0, 0x90E5_0000, 0x4E80_0020,
        0, 0, 0, 0, 0, 0, 0, 0,
        0x4E80_0020, // $40, init
        0x7C69_1B78, 0x3CC0_8120, // $44, main: $100 bytes at $4000 to $80003100, once
        0x80E6_00B0, 0x2C07_0000, 0x3900_0000, 0x9106_00B0, 0x9104_0000, 0x3860_0000, 0x4D82_0020,
        0x3D00_8000, 0x6108_3100, 0x9109_0000, 0x3900_0100, 0x9104_0000, 0x3900_4000, 0x9105_0000,
        0x3860_0001, 0x4E80_0020, 0, 0, 0, 0, 0,
        0x3C60_8000, // $A0, close: the game's first instruction
        0x6063_3100, 0x4E80_0020, 0,
        1, // $B0: main has not run yet
    ];
    let game: [u32; 25] = [
        0x3C60_CC00, 0x3880_0F06, 0xB083_2000, 0x3880_2850, 0xB083_2048, 0x3880_0005, 0xB083_2002, // the display on
        0x3CA0_8000, 0x3CC0_8170, 0x38E0_0000, 0xB0E5_4000, 0x98E6_0000,
        0xA103_202C, 0x2C08_00C8, 0x4180_FFF8, // wait for line 200
        0x38E7_0001, 0xB0E5_4000, // count
        0x2C07_0041, 0x4082_000C, 0x3920_0077, 0x9926_0000, // at 65: $77
        0xA103_202C, 0x2C08_0064, 0x4181_FFF8, // wait for line 100
        0x4BFF_FFD0,
    ];
    let mut disc = vec![0u8; 0x8000];
    let put = |disc: &mut Vec<u8>, at: usize, words: &[u32]| {
        for (k, w) in words.iter().enumerate() {
            disc[at + 4 * k..][..4].copy_from_slice(&w.to_be_bytes());
        }
    };
    disc[..6].copy_from_slice(b"GOURS1");
    put(&mut disc, 0x1C, &[0xC233_9F3D]);
    put(&mut disc, 0x420, &[0x3000]);
    put(&mut disc, 0x458, &[1]);
    put(&mut disc, 0x2450, &[0x8120_0000, 4 * start_up.len() as u32, 0]);
    put(&mut disc, 0x2460, &start_up);
    // The main program's own header, which only the identity looks at here.
    put(&mut disc, 0x3000, &[0x4000]);
    put(&mut disc, 0x3000 + 0x90, &[4 * game.len() as u32]);
    put(&mut disc, 0x4000, &game);
    disc
}

/// The same disc as a CISO: blocks of $8000 bytes, the empty ones left out.
fn ciso(disc: &[u8]) -> Vec<u8> {
    let mut out = vec![0u8; 0x8000];
    out[..4].copy_from_slice(b"CISO");
    out[4..8].copy_from_slice(&0x8000u32.to_le_bytes());
    for (k, block) in disc.chunks(0x8000).enumerate() {
        if block.iter().any(|&b| b != 0) {
            out[8 + k] = 1;
            out.extend_from_slice(block);
        }
    }
    out
}

/// The app's side: its polling loop, and the server behind it.
struct Phone {
    engine: Arc<ContinuumEngine>,
    console: u32,
    achievements: &'static [(&'static str, &'static str)],
    asked: Vec<String>,
    /// What the game was identified as.
    hash: String,
    unlocked: Vec<String>,
    /// A display-link time, in milliseconds.
    now: f64,
}

impl Phone {
    fn answer(&mut self, request: &AchievementRequest) -> String {
        let form = request.post_data.clone().unwrap_or_default();
        let field = |key: &str| form.split('&').find_map(|part| part.strip_prefix(key)).unwrap_or("").to_string();
        let what = field("r=");
        self.asked.push(what.clone());
        match what.as_str() {
            "login2" => r#"{"Success":true,"User":"phone","DisplayName":"phone","Token":"token","Score":0,"SoftcoreScore":0,"Messages":0}"#.into(),
            "gameid" => r#"{"Success":true,"GameID":9000}"#.into(),
            "achievementsets" => {
                self.hash = field("m=");
                let list: Vec<String> = (0..).zip(self.achievements).map(|(i, (title, memory))| format!(
                    r#"{{"ID":{},"Title":"{title}","Description":"","MemAddr":"{memory}","Points":5,"Author":"","Modified":1700000000,"Created":1700000000,"BadgeName":"00000","Flags":3,"Type":null,"Rarity":50.0,"RarityHardcore":50.0,"BadgeURL":"","BadgeLockedURL":""}}"#,
                    9000 + i
                )).collect();
                format!(
                    r#"{{"Success":true,"GameId":9000,"Title":"Ours","ConsoleId":{},"ImageIconUrl":"","RichPresenceGameId":9000,"RichPresencePatch":"","Sets":[{{"AchievementSetId":9000,"GameId":9000,"Title":null,"Type":"core","ImageIconUrl":"","Achievements":[{}],"Leaderboards":[]}}]}}"#,
                    self.console,
                    list.join(",")
                )
            }
            "startsession" => r#"{"Success":true,"HardcoreUnlocks":[],"Unlocks":[],"ServerNow":1700000000}"#.into(),
            "awardachievement" => format!(
                r#"{{"Success":true,"Score":5,"SoftcoreScore":5,"AchievementID":{},"AchievementsRemaining":1}}"#,
                field("a=")
            ),
            "ping" => r#"{"Success":true}"#.into(),
            other => panic!("the server was asked for {other:?}: {form}"),
        }
    }

    /// `AchievementsStore.pump`.
    fn pump(&mut self) {
        for request in self.engine.achievements_take_requests() {
            let body = self.answer(&request);
            self.engine.achievements_complete_request(request.id, 200, body.into_bytes()).unwrap();
        }
        for notice in self.engine.achievements_take_notices() {
            match notice {
                AchievementNotice::Unlocked { title, .. } => self.unlocked.push(title),
                AchievementNotice::GameLoadFailed { message } => panic!("the set did not load: {message}"),
                _ => {}
            }
        }
    }

    /// A second and a bit of play is 70 steps; the app polls every fifteenth.
    fn play(&mut self, steps: u32) {
        for step in 0..steps {
            self.now += 1000.0 / 60.0;
            self.engine.tick(self.now);
            if step % 15 == 14 {
                self.pump();
            }
        }
    }
}

fn unlocks(
    system: &str,
    console: u32,
    file: &str,
    rom: &[u8],
    achievements: &'static [(&'static str, &'static str)],
) -> String {
    let module = library(if system == "gamecube" { "gc" } else { "gb" });
    // A core library holds one game at a time, as it does in the app.
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let engine = ContinuumEngine::new();
    let core = if system == "gamecube" { "continuum_gc".to_string() } else { format!("achievements_{system}") };
    engine
        .declare_core(CoreDeclaration {
            id: core.clone(),
            display_name: core.clone(),
            systems: vec![system.into()],
            module_path: module.clone(),
            base_width: 160,
            base_height: 144,
            max_width: 720,
            max_height: 576,
            aspect_ratio: 1.5,
            target_fps: 59.7275,
            audio_sample_rate: 48_000,
            pixel_format: 1,
            priority: 0,
        })
        .unwrap();
    engine.load_native_core(core.clone(), module, None, None).unwrap();
    let dir = std::env::temp_dir().join(format!("continuum-achievements-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(file);
    std::fs::write(&path, rom).unwrap();

    let mut phone =
        Phone { engine: engine.clone(), console, achievements, asked: vec![], hash: String::new(), unlocked: vec![], now: 0.0 };
    engine.achievements_login_password("phone".into(), "secret".into()).unwrap();
    phone.pump();
    // `launch` without the screen it insists on; every later call is the app's.
    if system == "gamecube" {
        // This core opens its discs itself, by path.
        engine.lock().launch_headless_named_for_test(&core, &[], path.to_str().unwrap()).unwrap();
    } else {
        engine.lock().launch_headless_named_for_test(&core, rom, file).unwrap();
    }
    engine.achievements_load_game(system.into(), path.to_string_lossy().into_owned()).unwrap();

    phone.play(45);
    let listed = engine.achievements_list();
    assert_eq!(listed.len(), achievements.len(), "{system}: the set, {}", engine.achievements_status().last_log);
    assert!(phone.unlocked.is_empty(), "{system}: unlocked before it was earned: {:?}", phone.unlocked);

    phone.play(105);
    let mut wanted: Vec<&str> = achievements.iter().map(|(title, _)| *title).collect();
    let mut got = phone.unlocked.clone();
    wanted.sort_unstable();
    got.sort_unstable();
    assert_eq!(got, wanted, "{system}: {:?}", engine.achievements_list());
    assert!(engine.achievements_list().iter().all(|a| a.unlocked));
    let told = phone.asked.iter().filter(|what| *what == "awardachievement").count();
    assert_eq!(told, achievements.len(), "{system}: unlocks the server was told of");
    if file == "ours.iso" {
        search_for_the_count(&engine);
    }
    engine.stop();
    let _ = std::fs::remove_file(&path);
    phone.hash
}

/// Memory search on the GameCube game: its count is found as the number it is, goes up as it
/// plays, and the cheat made from it holds it there.
fn search_for_the_count(engine: &Arc<ContinuumEngine>) {
    use crate::cheats::search::{SearchFilter, SearchWidth};
    let mut bridge = engine.lock();
    let count = u32::from_be_bytes([&[0, 0][..], &bridge.read_memory(2, 0x4000, 2).unwrap()].concat().try_into().unwrap());
    assert!((65..200).contains(&count), "{count}");
    // The same memory under both of its names; the search itself once.
    bridge.search_start_in("system", SearchWidth::Bits16, true).unwrap();
    assert_eq!(bridge.search_poke_code(0x4000, 1000, 2).unwrap(), "poke:80004000:03E8:2:bus:be");
    bridge.search_start_in("map:0", SearchWidth::Bits16, true).unwrap();
    bridge.search_filter(SearchFilter::EqualTo(count)).unwrap();
    bridge.step_headless_for_test(10).unwrap();
    assert_eq!(bridge.search_filter(SearchFilter::IncreasedBy(5)).unwrap(), 1);
    assert_eq!(bridge.search_results(3)[0].address, 0x8000_4000);
    assert_eq!(bridge.search_poke_code(0x8000_4000, 1000, 2).unwrap(), "poke:80004000:03E8:2:bus:be");
    bridge.apply_cheats(vec!["poke:80004000:03E8:2:bus:be".into()], &[1]).unwrap();
    bridge.step_headless_for_test(3).unwrap();
    assert_eq!(bridge.read_memory(2, 0x4000, 2).unwrap(), 1000u16.to_be_bytes());
}

#[test]
fn a_game_boy_game_unlocks_its_achievements_in_the_app() {
    unlocks("gb", 4, "ours.gb", &game_boy(false), &[
        ("Work memory", "0xHc123=60"),
        ("High memory", "0xHff85=90"),
    ]);
}

#[test]
fn a_color_game_unlocks_its_achievements_in_the_app() {
    unlocks("gbc", 6, "ours.gbc", &game_boy(true), &[
        ("Work memory", "0xHc123=60"),
        ("High memory", "0xHff85=90"),
        ("Bank 2", "0xH010040=18"),
        ("Bank 3", "0xH011040=19"),
        ("Bank 4", "0xH012040=20"),
        ("Bank 5", "0xH013040=21"),
        ("Bank 6", "0xH014040=22"),
        ("Bank 7", "0xH015040=23"),
    ]);
}

#[test]
fn an_advance_game_unlocks_its_achievements_in_the_app() {
    unlocks("gba", 5, "ours.gba", &advance(), &[
        ("Inner memory", "0xH006120=60"),
        ("Outer memory", "0xH039240=119"),
    ]);
}

#[test]
fn a_gamecube_game_unlocks_its_achievements_in_the_app() {
    // Two bytes most significant first (I), and one near the top of main memory.
    let achievements = &[("The count", "0xI004000=30"), ("High memory", "0xH1700000=119")];
    let disc = game_cube_disc();
    let plain = unlocks("gamecube", 16, "ours.iso", &disc, achievements);
    // The same game compressed is known as the same game.
    let compressed = unlocks("gamecube", 16, "ours.ciso", &ciso(&disc), achievements);
    assert_eq!(plain.len(), 32, "{plain}");
    assert_eq!(compressed, plain);
}
