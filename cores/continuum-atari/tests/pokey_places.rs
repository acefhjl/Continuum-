//! A POKEY sounds the same wherever a board puts it. test-programs/pokey.asm, whose sound at $4000
//! matches MAME's at every clock (tests/pokey_mame.rs), has its stores moved to each other place a
//! 7800 cartridge has one: $0440, $0450, anywhere in $0800-$0FFF, and either half of the dual
//! board. Every write must land on the same clock and every clock give the same level.

use continuum_atari::cart::Cart;
use continuum_atari::machine::{Atari7800, Region};
use continuum_atari::m6502::Bus;

/// The test cartridge with its POKEY at `base`, for a board the header's `mapper` word names.
fn cartridge(base: u16, mapper: u16) -> Vec<u8> {
    let dir = env!("CARGO_MANIFEST_DIR");
    let mut rom = std::fs::read(format!("{dir}/test-programs/pokey.bin")).unwrap();
    let mut moved = 0;
    for i in 0..0x400 {
        // sta $4000-$400F
        if rom[i] == 0x8D && rom[i + 1] < 0x10 && rom[i + 2] == 0x40 {
            let at = base + rom[i + 1] as u16;
            rom[i + 1..i + 3].copy_from_slice(&at.to_le_bytes());
            moved += 1;
        }
    }
    assert_eq!(moved, 21, "the program's stores to POKEY");
    let mut h = vec![0u8; 128];
    h[1..10].copy_from_slice(b"ATARI7800");
    h[49..53].copy_from_slice(&(rom.len() as u32).to_be_bytes());
    h[53..55].copy_from_slice(&mapper.to_be_bytes());
    h.extend(rom);
    h
}

type Heard = (Vec<u8>, Vec<(u64, u8, u8)>);

/// POKEY's level at every clock, and each write's clock, register and value.
fn play(file: &[u8]) -> Heard {
    let mut m = Atari7800::new(Cart::load(file).unwrap(), Region::Ntsc, None);
    m.sys.slow_io = true;
    m.sys.pokey_log = Some(Vec::new());
    m.sys.pokey_writes = Some(Vec::new());
    for _ in 0..210 {
        m.run_frame();
    }
    let writes = m.sys.pokey_writes.take().unwrap();
    (m.sys.pokey_log.take().unwrap(), writes.iter().map(|w| (w.0, w.2 as u8 & 15, w.3)).collect())
}

#[test]
fn a_pokey_sounds_the_same_at_every_address() {
    let want = play(&cartridge(0x4000, 0x0001));
    let loudest = want.0.iter().max().unwrap();
    assert!(want.1.len() > 200 && *loudest > 30, "{} writes, {loudest}", want.1.len());
    std::thread::scope(|s| {
        for (base, mapper) in [
            (0x0440, 0x0400),
            (0x0450, 0x0040),
            (0x0800, 0x8000),
            (0x0AB0, 0x8000),
            (0x0FF0, 0x8000),
            (0x0440, 0x0440), // the dual board's second
            (0x0450, 0x0440), // and its first
        ] {
            let want = &want;
            s.spawn(move || {
                let got = play(&cartridge(base, mapper));
                assert!(got.1 == want.1, "${base:04x}, board {mapper:04x}: a write lands elsewhere");
                let first = got.0.iter().zip(&want.0).position(|(a, b)| a != b);
                assert_eq!((got.0.len(), first), (want.0.len(), None), "${base:04x}, board {mapper:04x}");
            });
        }
    });
}

#[test]
fn its_random_numbers_can_be_read_there_and_one_beside_it_stays_out() {
    let read = |base: u16, mapper: u16, at: u16| {
        let mut m = Atari7800::new(Cart::load(&cartridge(base, mapper)).unwrap(), Region::Ntsc, None);
        for _ in 0..40 {
            m.run_frame();
        }
        m.sys.held.bus = 0x00;
        (0..64).map(|_| m.sys.read(at)).collect::<std::collections::BTreeSet<u8>>().len()
    };
    for (base, mapper) in [(0x4000, 0x0001), (0x0440, 0x0400), (0x0450, 0x0040), (0x0800, 0x8000), (0x0450, 0x0440)] {
        assert!(read(base, mapper, base + 0x0A) > 20, "${base:04x}: RANDOM");
    }
    assert!(read(0x0FF0, 0x8000, 0x080A) > 20, "$0800-$0FFF is all one chip");
    assert_eq!(read(0x0440, 0x0400, 0x045A), 1, "a board with a POKEY at $0440 has none at $0450");
    assert_eq!(read(0x0450, 0x0040, 0x044A), 1, "nor the other way round");
}
