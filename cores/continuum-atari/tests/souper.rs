//! The Souper board (Rikki & Vikki's) against its designer's own logic: after every eighth of 4,096
//! pseudo-random writes to its registers, where each 128 bytes of $4000-$FFFF go, for the processor
//! and for MARIA (tests/references/souper.txt, made by tests/souper/harness.cpp from the board's
//! published Verilog).

use continuum_atari::cart::{Cart, Kind};

fn board() -> Cart {
    // Every 128 bytes of the ROM and the RAM say which they are: the even bytes the number's low
    // half, the odd ones the rest, with bit 7 set for ROM.
    let rom = (0..0x80000usize).map(|i| if i & 1 == 0 { (i >> 7) as u8 } else { 0x80 | (i >> 15) as u8 });
    let mut file = vec![0u8; 128];
    file[1..10].copy_from_slice(b"ATARI7800");
    file[49..53].copy_from_slice(&0x80000u32.to_be_bytes());
    file[53] = 0x10;
    file.extend(rom);
    let mut c = Cart::load(&file).unwrap();
    assert_eq!(c.kind, Kind::Souper);
    for (i, b) in c.ram.iter_mut().enumerate() {
        *b = if i & 1 == 0 { (i >> 7) as u8 } else { 0 };
    }
    c.reset();
    c
}

fn hash(read: impl Fn(u16) -> u8) -> u64 {
    (0x4000..=0xFFFFu32).step_by(0x80).fold(0xCBF2_9CE4_8422_2325u64, |h, a| {
        let step = |h: u64, v: u8| (h ^ v as u64).wrapping_mul(0x0100_0000_01B3);
        step(step(h, read(a as u16)), read(a as u16 + 1))
    })
}

#[test]
fn the_souper_board_maps_every_address_as_its_designer_s_logic_does() {
    let mut c = board();
    let mut r = 1u32;
    let mut next = || {
        r = r.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        (r >> 16 & 0x7FFF) as u16
    };
    let text = include_str!("references/souper.txt");
    let mut rounds = 0;
    for (round, line) in text.lines().filter(|l| !l.starts_with('#')).enumerate() {
        let mut last = Vec::new();
        for _ in 0..8 {
            let (a, v) = (0x8000 | next(), next() as u8);
            c.write(a, v);
            last.push(format!("{a:04x}={v:02x}"));
        }
        let w: Vec<u64> = line.split(' ').map(|w| u64::from_str_radix(w, 16).unwrap()).collect();
        assert_eq!(hash(|a| c.peek(a)), w[0], "round {round}, the processor, after {last:?}");
        assert_eq!(hash(|a| c.maria_peek(a)), w[1], "round {round}, MARIA, after {last:?}");
        rounds += 1;
    }
    assert_eq!(rounds, 512);
}
