//! The 7800 homebrew makers' own test cartridges (scripts/fetch-test-suites.sh fetches them; they
//! are never committed, and without them these tests fail):
//!
//! - The BankSet Test Suite: ten cartridges with separate ROM for the processor and for MARIA, plain
//!   and banked, with RAM on both sides and with a POKEY at $4000 or $0800. Each writes the name of
//!   the banks it reads over a moving pattern. Its hash here is of a picture looked at and found to
//!   be what the suite's README says.
//!   The pattern is rewritten while it is on the screen, so where the program and the beam cross, a few
//!   dots hang on the exact clock. Four hashes were made again after the timing became the circuit's
//!   (tests/maria_circuit.rs): over 260 frames of all ten, every line that changed (2,510 of them) has a
//!   byte the program rewrote within three lines of MARIA reading it, nearly all within half a line.
//! - The snes2atari test cartridge: says which port has a pad and shows its buttons.
//!
//! HOMEBREW_PPM=<dir> writes each picture there.

use continuum_atari::cart::Cart;
use continuum_atari::machine::{Atari7800, PortKind, Region};
use std::path::PathBuf;

fn start(file: &str) -> Atari7800 {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("test-suites/homebrew").join(file);
    let data = std::fs::read(&path)
        .unwrap_or_else(|_| panic!("{file} isn't here: run scripts/fetch-test-suites.sh once, then test again"));
    Atari7800::new(Cart::load(&data).unwrap(), Region::Ntsc, None)
}

fn picture(m: &Atari7800, name: &str) -> Vec<u8> {
    let (first, end) = Region::Ntsc.visible();
    let pic = m.picture(first, end - first).to_vec();
    if let Ok(dir) = std::env::var("HOMEBREW_PPM") {
        let palette = continuum_atari::palette::build(continuum_atari::palette::Preset::Atari, 100, 100);
        let mut out = format!("P6 320 {} 255\n", end - first).into_bytes();
        out.extend(pic.iter().flat_map(|&c| palette[c as usize].to_be_bytes()[1..].to_vec()));
        std::fs::write(PathBuf::from(dir).join(format!("{name}.ppm")), out).unwrap();
    }
    pic
}

fn fnv(data: &[u8]) -> u64 {
    data.iter().fold(0xCBF2_9CE4_8422_2325, |h, &b| (h ^ b as u64).wrapping_mul(0x0100_0000_01B3))
}

#[test]
fn the_bankset_suite_shows_every_bank_and_plays_its_pokeys() {
    let mut wrong = Vec::new();
    for (name, want) in [
        ("2x32K", 0xd448f0ad594627cbu64),
        ("2x32K Pokey4000", 0x4f0c6aad3fd73685),
        ("2x32K RAM Pokey800", 0xfd7bba7674ef3097),
        ("2x48K", 0x347db83a404c7ba3),
        ("2x48K Pokey4000", 0xf463262973cca40b),
        ("2x52K", 0x192793071bd79797),
        ("2x52K Pokey4000", 0x98e6a07fdc2a425f),
        ("2x128K", 0x4d14c53b1a176bf1),
        ("2x128K RAM", 0xc7fb30e44f3b1043),
        ("2x128K RAM Pokey800", 0x7cef09dd2bf6721f),
    ] {
        let mut m = start(&format!("Bankset Test - {name}.a78"));
        let (mut low, mut high) = (f32::MAX, f32::MIN);
        for _ in 0..200 {
            m.run_frame();
            for s in m.sys.out.drain(..) {
                (low, high) = (low.min(s.pokey), high.max(s.pokey));
            }
        }
        let got = fnv(&picture(&m, name));
        if got != want {
            wrong.push(format!("{name}: {got:#018x}"));
        }
        assert_eq!(high - low > 1.0, name.contains("Pokey"), "{name}: the POKEY swings {low} to {high}");
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn the_snes_test_cartridge_finds_the_pad_in_either_port_and_sees_every_button() {
    // The cartridge looks at one port, then the other, until it finds a pad, and stays there.
    for port in 0..2 {
        let mut m = start("snescontrollers.bas.a78");
        let mut run = |kind: PortKind, buttons: u16, name: &str| {
            m.sys.ports[port] = kind;
            m.sys.pads[port].buttons = buttons;
            for _ in 0..90 {
                m.run_frame();
            }
            picture(&m, &format!("snes {port} {name}"))
        };
        let none = run(PortKind::Joystick, 0, "none");
        let found = run(PortKind::Snes, 0, "found");
        assert!(found != none, "port {port}: found");
        let mut seen = vec![found];
        for b in 0..12 {
            let pic = run(PortKind::Snes, 1 << b, &b.to_string());
            assert!(!seen.contains(&pic), "port {port}: button {b} shows");
            seen.push(pic);
        }
    }
}
