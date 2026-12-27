//! Achievements through everything the app goes through: the engine object Swift holds, cBoy as a
//! shared library, the display-link step, and the request and notice loop of `Achievements.swift`,
//! with a stand-in for RetroAchievements' server. Three small games of our own change the memory
//! the achievements watch.

use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, Mutex, OnceLock};

use super::super::{ContinuumEngine, CoreDeclaration};
use super::{AchievementNotice, AchievementRequest};

/// cBoy as the app has it, built here if it is not there yet or is out of date.
fn cboy() -> &'static str {
    static LIBRARY: OnceLock<String> = OnceLock::new();
    LIBRARY.get_or_init(|| {
        let crate_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../cores/continuum-gb");
        let target = crate_dir.join("target");
        let built = Command::new(env!("CARGO"))
            .args(["build", "--release", "--lib", "--target-dir"])
            .arg(&target)
            .current_dir(&crate_dir)
            .status()
            .expect("cargo runs");
        assert!(built.success(), "cBoy did not build");
        let name = format!(
            "{}continuum_gb{}",
            std::env::consts::DLL_PREFIX,
            std::env::consts::DLL_SUFFIX
        );
        target.join("release").join(name).to_string_lossy().into_owned()
    })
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

/// The app's side: its polling loop, and the server behind it.
struct Phone {
    engine: Arc<ContinuumEngine>,
    console: u32,
    achievements: &'static [(&'static str, &'static str)],
    asked: Vec<String>,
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
) {
    // A core library holds one game at a time, as it does in the app.
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let engine = ContinuumEngine::new();
    let core = format!("achievements_{system}");
    engine
        .declare_core(CoreDeclaration {
            id: core.clone(),
            display_name: "cBoy".into(),
            systems: vec![system.into()],
            module_path: cboy().into(),
            base_width: 160,
            base_height: 144,
            max_width: 240,
            max_height: 160,
            aspect_ratio: 1.5,
            target_fps: 59.7275,
            audio_sample_rate: 48_000,
            pixel_format: 1,
            priority: 0,
        })
        .unwrap();
    engine.load_native_core(core.clone(), cboy().into(), None, None).unwrap();
    let dir = std::env::temp_dir().join(format!("continuum-achievements-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(file);
    std::fs::write(&path, rom).unwrap();

    let mut phone =
        Phone { engine: engine.clone(), console, achievements, asked: vec![], unlocked: vec![], now: 0.0 };
    engine.achievements_login_password("phone".into(), "secret".into()).unwrap();
    phone.pump();
    // `launch` without the screen it insists on; every later call is the app's.
    engine.lock().launch_headless_named_for_test(&core, rom, file).unwrap();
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
    engine.stop();
    let _ = std::fs::remove_file(&path);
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
