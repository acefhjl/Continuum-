//! cMini (cores/continuum-mini, Continuum's own Pokémon Mini emulator) as a shared library
//! through the real frontend (`NativeLibretroCore`), the way the app opens a game: the picture,
//! a saved state, the memory achievements read, cheat codes, and infrared between two phones over
//! the app's own two-phone session.
//!
//! Unlike the other cores' tests here this one never skips: it builds cMini itself (a few
//! seconds), or takes a built one from `CMINI_SO`.
#![cfg(feature = "native-core")]

#[path = "../../../cores/continuum-mini/tests/common/flash.rs"]
mod flash;
#[path = "../../../cores/continuum-mini/tests/common/coloured.rs"]
mod coloured;

use std::path::{Path, PathBuf};

use emulator_bridge::cores::native_core::NativeLibretroCore;
use emulator_bridge::cores::{ContentHint, CoreDescriptor, EmulatorCore};
use emulator_bridge::frame::{FrameGeometry, PixelFormat};
use emulator_bridge::input::{Button, InputState};
use emulator_bridge::memory::MEMORY_SYSTEM_RAM;
use emulator_bridge::netplay::{NetplayConfig, NetplaySession, PeerInfo, Request, PROTOCOL_VERSION};

fn library() -> PathBuf {
    if let Ok(so) = std::env::var("CMINI_SO") {
        return so.into();
    }
    let core = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../cores/continuum-mini");
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let built = std::process::Command::new(cargo)
        .args(["build", "--release", "--lib", "--manifest-path"])
        .arg(core.join("Cargo.toml"))
        .arg("--target-dir")
        .arg(core.join("target"))
        .status()
        .expect("cargo runs");
    assert!(built.success(), "cMini does not build");
    let name = format!("{}continuum_mini{}", std::env::consts::DLL_PREFIX, std::env::consts::DLL_SUFFIX);
    core.join("target/release").join(name)
}

/// One phone's cMini, from its own copy of the library: a core keeps its console in the library's
/// own memory, and two phones never share one.
fn phone(so: &Path, dir: &Path, name: &str) -> NativeLibretroCore {
    let mut core = opened(so, dir, name);
    core.load_content(&flash::game(), &ContentHint::from_filename("flash.min")).unwrap();
    core
}

fn opened(so: &Path, dir: &Path, name: &str) -> NativeLibretroCore {
    let own = dir.join(name);
    std::fs::copy(so, &own).unwrap();
    let descriptor = CoreDescriptor {
        id: "continuum_mini".into(),
        display_name: "cMini".into(),
        systems: vec!["pokemini".into()],
        geometry: FrameGeometry { base_width: 96, base_height: 64, max_width: 576, max_height: 384, aspect_ratio: 1.5 },
        target_fps: 72.0,
        audio_sample_rate: 44_100,
        pixel_format: PixelFormat::Xrgb8888,
        module_url: own.to_str().unwrap().into(),
        priority: 0,
    };
    let folder = dir.to_str();
    unsafe { NativeLibretroCore::load(descriptor, &own, folder, folder) }.unwrap()
}

fn byte(core: &NativeLibretroCore, at: usize) -> u8 {
    core.memory_region(MEMORY_SYSTEM_RAM).expect("the memory achievements read")[at]
}

fn session(core: &NativeLibretroCore, host: bool) -> NetplaySession {
    let info = PeerInfo {
        version: PROTOCOL_VERSION,
        core_id: "continuum_mini".into(),
        core_version: core.version().unwrap_or("").into(),
        content_name: "flash.min".into(),
        content_fingerprint: 1,
        state_size: core.state_size() as u64,
        active_cheats: 0,
        options_hash: 0,
    };
    let new = if host { NetplaySession::new_host(NetplayConfig::default(), info) } else { NetplaySession::new_guest(info) };
    let mut session = new.with_link(core.link_protocol());
    session.transport_connected();
    session
}

/// One picture on one phone, as the engine's tick does it (`netplay/bridge_glue.rs`).
fn tick(core: &mut NativeLibretroCore, net: &mut NetplaySession, input: &InputState) {
    while let Some(request) = net.take_request() {
        match request {
            Request::StartLink { local, peer } => assert!(core.link_start(local, peer)),
            Request::StopLink { peer } => core.link_stop(peer),
            other => panic!("infrared asked for {other:?}"),
        }
    }
    let from = net.peer_client_id();
    for block in net.take_link_blocks() {
        core.link_receive(&block, from);
    }
    core.run_frame(&input.snapshot()).unwrap();
    core.link_poll();
    for block in core.link_take_sent() {
        net.send_link_block(&block);
    }
}

#[test]
fn cmini_through_the_frontend() {
    let so = library();
    let dir = std::env::temp_dir().join(format!("cmini-frontend-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    let (nothing, mut holding_a) = (InputState::default(), InputState::default());
    holding_a.set_button(0, Button::A, true);

    // One phone by itself.
    let mut one = phone(&so, &dir, "one.so");
    for _ in 0..30 {
        one.run_frame(&nothing.snapshot()).unwrap();
    }
    let v = one.video().expect("a picture");
    assert_eq!((v.width, v.height), (96, 64));
    let mut state = vec![0u8; one.state_size()];
    let n = one.save_state(&mut state).unwrap();
    for _ in 0..5 {
        one.run_frame(&holding_a.snapshot()).unwrap();
    }
    assert_eq!((byte(&one, flash::SENT), byte(&one, flash::WAITED)), (1, flash::NO_ANSWER));
    one.load_state(&state[..n]).unwrap();
    one.run_frame(&nothing.snapshot()).unwrap();
    assert_eq!(byte(&one, flash::SENT), 0, "the state is from before the flash");
    // A cheat code in memory, on and off.
    one.set_cheat(0, true, "1700:63").unwrap();
    one.run_frame(&nothing.snapshot()).unwrap();
    assert_eq!(byte(&one, 0x700), 0x63);
    one.reset_cheats().unwrap();
    one.memory_region_mut(MEMORY_SYSTEM_RAM).unwrap()[0x700] = 1;
    one.run_frame(&nothing.snapshot()).unwrap();
    assert_eq!(byte(&one, 0x700), 1);
    assert_eq!(emulator_bridge::cores::options::current("continuum_mini", "cmini_infrared").as_deref(), Some("on"));

    // A second phone, joined over the app's session. What each sends arrives two pictures later.
    let mut two = phone(&so, &dir, "two.so");
    let (mut host, mut guest) = (session(&one, true), session(&two, false));
    let mut on_the_way = std::collections::VecDeque::new();
    let mut play = |one: &mut NativeLibretroCore, two: &mut NativeLibretroCore, a: &InputState, b: &InputState, pictures: u32| {
        for _ in 0..pictures {
            tick(one, &mut host, a);
            tick(two, &mut guest, b);
            on_the_way.push_back((host.take_outgoing(), guest.take_outgoing()));
            if on_the_way.len() > 2 {
                let (to_guest, to_host) = on_the_way.pop_front().unwrap();
                guest.receive(&to_guest);
                host.receive(&to_host);
            }
        }
        assert_eq!((host.status_line(), guest.status_line()), ("Infrared on".into(), "Infrared on".into()));
    };
    play(&mut one, &mut two, &nothing, &nothing, 60);
    play(&mut one, &mut two, &holding_a, &nothing, 30);
    assert_eq!((byte(&one, flash::SENT), byte(&two, flash::SEEN)), (1, 1), "the other phone saw it");
    let turns = byte(&one, flash::WAITED);
    assert!((1..=10).contains(&turns), "and answered after {turns} turns");
    play(&mut one, &mut two, &nothing, &holding_a, 30);
    assert_eq!((byte(&two, flash::SENT), byte(&one, flash::SEEN)), (1, 1));
    assert!((1..=10).contains(&byte(&two, flash::WAITED)));

    // The other phone leaves: this one's game carries on by itself.
    one.link_stop(1);
    let before = byte(&one, flash::SENT);
    for input in [&nothing, &holding_a] {
        for _ in 0..5 {
            one.run_frame(&input.snapshot()).unwrap();
        }
    }
    assert_eq!((byte(&one, flash::SENT), byte(&one, flash::WAITED)), (before + 1, flash::NO_ANSWER));
    drop((one, two));

    // A game opened from its file, as the app does it, with its unofficial colour file beside it.
    let game = dir.join("Coloured.min");
    std::fs::write(&game, coloured::game()).unwrap();
    std::fs::write(dir.join("Coloured.minc"), coloured::colours()).unwrap();
    let mut three = opened(&so, &dir, "three.so");
    three.load_content(&[], &ContentHint::from_filename(game.to_str().unwrap())).unwrap();
    for _ in 0..30 {
        three.run_frame(&nothing.snapshot()).unwrap();
    }
    let v = three.video().expect("a picture");
    // Blue, as the app's two mixed pictures have it: the format's bytes run blue, green, red.
    let blue = v.data.chunks_exact(4).filter(|p| p[0] > 0xF0 && p[1] == 0 && p[2] == 0).count();
    assert!(blue > 5000, "{blue} blue dots");
    drop(three);
    let _ = std::fs::remove_dir_all(&dir);
}
