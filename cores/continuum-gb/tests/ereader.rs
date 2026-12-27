//! The e-Reader end to end: the camera switched on and read the way the reader's own program does
//! it (GBATEK's flow charts), a card slid past, and the card's bytes read back out of the pictures.

use continuum_gb::gba::ereader::{self, LINES};
use continuum_gb::gba::Gba;

const FLAG: u32 = 0x0E00_FFB1;
const CONTROL: u32 = 0x0E00_FFB0;

fn reader() -> Gba {
    let mut rom = vec![0u8; 0x1000];
    rom[..4].copy_from_slice(&0xEAFF_FFFEu32.to_le_bytes());
    rom[0xAC..0xB0].copy_from_slice(b"PSAE");
    rom[0xB2] = 0x96;
    let mut gba = Gba::new(rom);
    gba.run_frame();
    gba
}

fn wait(g: &mut Gba, cycles: u32) {
    for _ in 0..cycles.div_ceil(200) {
        g.bus.idle(200);
        g.bus.run_pending();
    }
}

// The two-wire bus, bit by bit.
fn lines(g: &mut Gba, data: bool, clock: bool, out: bool) {
    let keep = g.bus.read8(CONTROL) as u8 & 0x78;
    g.bus.write8(CONTROL, keep | u8::from(data) | u8::from(clock) << 1 | u8::from(out) << 2);
    wait(g, 40);
}
fn begin(g: &mut Gba) {
    lines(g, true, true, true);
    lines(g, false, true, true);
    lines(g, false, false, true);
}
fn end(g: &mut Gba) {
    lines(g, false, false, true);
    lines(g, false, true, true);
    lines(g, true, true, true);
}
fn put_bit(g: &mut Gba, bit: bool) {
    lines(g, bit, false, true);
    lines(g, bit, true, true);
    lines(g, bit, false, true);
}
fn get_bit(g: &mut Gba) -> bool {
    lines(g, false, false, false);
    lines(g, false, true, false);
    let bit = g.bus.read8(CONTROL) & 1 != 0;
    lines(g, false, false, false);
    bit
}
fn put_byte(g: &mut Gba, v: u8) {
    (0..8).rev().for_each(|i| put_bit(g, v >> i & 1 != 0));
    assert!(!get_bit(g), "the camera says it heard {v:02X}");
}
fn set_registers(g: &mut Gba, first: u8, values: &[u8]) {
    begin(g);
    put_byte(g, 0x22);
    put_byte(g, first);
    values.iter().for_each(|v| put_byte(g, *v));
    end(g);
}
fn get_registers(g: &mut Gba, first: u8, n: usize) -> Vec<u8> {
    begin(g);
    put_byte(g, 0x22);
    put_byte(g, first);
    begin(g);
    put_byte(g, 0x23);
    let mut out = Vec::new();
    for i in 0..n {
        out.push((0..8).fold(0u8, |a, _| a << 1 | u8::from(get_bit(g))));
        put_bit(g, i + 1 == n);
    }
    end(g);
    out
}

fn switch_on(g: &mut Gba) {
    g.bus.write16(0x0DFA_0000, 2);
    wait(g, 10_000);
    g.bus.write8(CONTROL, 0x40);
    g.bus.write16(0x0DFA_0000, 0);
    g.bus.write8(FLAG, 0x20);
    g.bus.write8(CONTROL, 0x67);
    set_registers(g, 0x10, &[0, 34, 0, 0x30, 0, 0xF6, 1, 0x40]);
    set_registers(g, 0x20, &[0, 0xC4, 4, 0]);
    assert_eq!(get_registers(g, 0x14, 4), [0, 0xF6, 1, 0x40]);
    assert_eq!(get_registers(g, 0, 1), [0x12], "the camera's number");
    let on = g.bus.read8(CONTROL) as u8 | 0x10;
    g.bus.write8(CONTROL, on);
    // The settings from the save memory.
    for i in 0..0x30 {
        let v = g.bus.read8(0x0E00_D016 + i) as u8;
        g.bus.write8(0x0E00_FF80 + i, v);
    }
    for i in 0..2 {
        let v = g.bus.read8(0x0E00_D048 + i) as u8;
        g.bus.write8(0x0E00_FFB2 + i, v);
    }
    g.bus.write8(CONTROL, on | 8);
}

/// One picture into $02000000, a line at a time by DMA 3, as the reader's program takes it.
fn picture(g: &mut Gba) -> Vec<u8> {
    for y in 0..LINES {
        let mut spins = 0;
        while g.bus.read8(FLAG) & 2 == 0 {
            wait(g, 40);
            spins += 1;
            assert!(spins < 1000, "line {y} never came");
        }
        assert!(g.bus.read16(0x0400_0202) & 0x2000 != 0, "and the cartridge asked for attention");
        g.bus.write16(0x0400_0202, 0x2000);
        g.bus.write32(0x0400_00D4, 0x0DFC_0000);
        g.bus.write32(0x0400_00D8, 0x0200_0000 + y * 40);
        g.bus.write32(0x0400_00DC, 0x8000_0014);
        wait(g, 200);
        g.bus.write8(FLAG, 0x20);
        assert!(g.bus.read8(FLAG) & 2 == 0);
    }
    g.bus.ewram[..LINES as usize * 40].to_vec()
}

/// The number printed left of each block of a long strip, by GBATEK's rule.
fn number(i: u32) -> u32 {
    (1..=i).fold(0x3FF, |a, i| {
        a ^ (i & i.wrapping_neg()) * 0x769
            ^ if i & 7 == 0 { 0x769 } else { 0 }
            ^ if i & 15 == 0 { 0x769 * 2 } else { 0 }
            ^ if i & 31 == 0 { (0x769 * 4) ^ 0x769 } else { 0 }
    })
}

/// Reads the blocks a picture shows whole into `card`: finds the round marks, reads the number
/// under the left one, then the dots between.
fn decode(picture: &[u8], first: u32, card: &mut [Option<Vec<u8>>]) {
    let black = |x: usize, y: usize| picture[y * 40 + 39 - x / 8] >> (x % 8) & 1 == 0;
    // The first line with anything black on it is the marks' top; their middle is two dots down.
    let Some(top) = (0..LINES as usize).find(|y| (0..320).any(|x| black(x, *y))) else { return };
    let mut marks = Vec::new();
    let mut run = 0;
    for x in 0..=320 {
        if x < 320 && black(x, top + 7) {
            run += 1;
        } else {
            if run == 15 {
                marks.push(x - 15);
            }
            run = 0;
        }
    }
    for left in marks {
        if left + 40 * 3 > 320 {
            continue;
        }
        let dot = |x: usize, y: usize| black(left + x * 3 + 1, top + y * 3 + 1);
        let n = (16..32).fold(0, |a, y| a << 1 | u32::from(dot(2, y)));
        let Some(b) = (0..card.len()).find(|b| number(first + *b as u32) & 0xFFFF == n) else { continue };
        let mut bits = Vec::new();
        for y in 4..36 {
            let (from, n) = if (7..33).contains(&y) { (3, 34) } else { (7, 26) };
            bits.extend((from..from + n).map(|x| dot(x, y)));
        }
        let five = [0x00, 0x01, 0x02, 0x12, 0x04, 0x05, 0x06, 0x16, 0x08, 0x09, 0x0A, 0x14, 0x0C, 0x0D, 0x11, 0x10];
        let fours: Vec<u8> = bits
            .chunks(5)
            .map(|c| c.iter().fold(0u8, |a, b| a << 1 | u8::from(*b)))
            .map(|v| five.iter().position(|f| *f == v).expect("a printed value") as u8)
            .collect();
        let bytes: Vec<u8> = fours.chunks(2).map(|p| p[0] << 4 | p[1]).collect();
        assert!(card[b].as_ref().is_none_or(|was| *was == bytes), "block {b} reads the same every time");
        card[b] = Some(bytes);
    }
}

fn long_strip() -> Vec<u8> {
    let mut raw: Vec<u8> = (0..2912u32).map(|i| (i * 7 + i / 104 * 13 + i / 9) as u8).collect();
    raw[1] = 3;
    raw
}

#[test]
fn a_card_is_read_dot_for_dot() {
    for raw in [long_strip(), { let mut s = long_strip()[..1872].to_vec(); s[1] = 2; s }] {
        let blocks = raw.len() / 104;
        let mut g = reader();
        switch_on(&mut g);
        // Nothing in the slot: white paper.
        assert!(picture(&mut g).iter().all(|b| *b == 0xFF));
        assert_eq!(g.bus.read16(0x0DFC_0088), g.bus.read16(0x0DFC_0028), "as dark as it is bright");
        let strips = ereader::strips(&raw).expect("a card file");
        g.bus.ereader.as_mut().unwrap().swipe(strips[0].clone());
        let mut card = vec![None; blocks];
        let mut pictures = 0;
        while g.bus.ereader.as_ref().unwrap().busy() {
            decode(&picture(&mut g), if blocks == 28 { 25 } else { 1 }, &mut card);
            pictures += 1;
            assert!(pictures < 100);
        }
        let read: Vec<u8> = card.into_iter().flat_map(|b| b.expect("every block was seen")).collect();
        assert!(read == raw, "the card's bytes");
        // Without the lights it is black in there.
        let off = g.bus.read8(CONTROL) as u8;
        g.bus.write8(0x0E00_FFB2, 0);
        g.bus.write8(0x0E00_FFB3, 0);
        assert!(picture(&mut g).iter().all(|b| *b == 0));
        g.bus.write8(CONTROL, off & !0x50);
        wait(&mut g, 300_000);
        assert!(g.bus.read8(FLAG) & 2 == 0, "off: no more lines");
    }
}

/// A `.bin` file holds the data without what is printed around it. Read off the card and put
/// back in order, it is the same data.
#[test]
fn a_data_file_becomes_a_card() {
    let mut data: Vec<u8> = (0..0x2C * 48u32).map(|i| (i * 31 + i / 48) as u8).collect();
    data[..2].copy_from_slice(&[0, 0x30]);
    let twice = [data.clone(), data.clone()].concat();
    let strips = ereader::strips(&twice).expect("two strips in one file");
    assert_eq!(strips.len(), 2);
    let raw = &strips[1];
    assert_eq!(raw.len(), 2912);
    let printed: Vec<u8> = raw.chunks(104).flat_map(|b| b[2..].to_vec()).collect();
    let back: Vec<u8> = (0..0x2C).flat_map(|f| (0..48).map(move |i| f + i * 0x2C)).map(|at| printed[at]).collect();
    assert!(back == data);
}

/// The factory's settings are in a new save, a game's own survive, and a state made half way
/// through a card carries on with it.
#[test]
fn saves_and_states_keep_the_reader() {
    let mut g = reader();
    assert_eq!(&g.bus.save.data[0xD000..0xD012], b"Card-E Reader 2001");
    assert!(g.bus.save.data[0xD000..0xE000] == g.bus.save.data[0xE000..0xF000]);
    let half = |i: usize| u32::from(g.bus.save.data[0xD000 + i]) | u32::from(g.bus.save.data[0xD001 + i]) << 8;
    let sum: u32 = (0..0x1000).step_by(2).filter(|i| *i != 0x14).map(half).sum();
    assert_eq!(half(0x14), !(sum + (sum >> 16)) & 0xFFFF);
    // The program writes a card's game into the second half of the flash chip.
    let cmd = |g: &mut Gba, c: u8| {
        g.bus.write8(0x0E00_5555, 0xAA);
        g.bus.write8(0x0E00_2AAA, 0x55);
        g.bus.write8(0x0E00_5555, c);
    };
    cmd(&mut g, 0xB0);
    g.bus.write8(0x0E00_0000, 1);
    cmd(&mut g, 0xA0);
    g.bus.write8(0x0E00_1234, 0x5A);
    assert_eq!(g.bus.save.data[0x1_1234], 0x5A);
    let save = g.bus.save.data.clone();
    let mut again = reader();
    again.bus.save.data.copy_from_slice(&save);
    again.run_frame();
    assert!(again.bus.save.data == save, "and it is there the next time");

    cmd(&mut g, 0xB0);
    g.bus.write8(0x0E00_0000, 0);
    switch_on(&mut g);
    g.bus.ereader.as_mut().unwrap().swipe(long_strip());
    for _ in 0..20 {
        picture(&mut g);
    }
    let state = g.save_state();
    let want: Vec<_> = (0..5).map(|_| picture(&mut g)).collect();
    assert!(want[0].iter().any(|b| *b != 0xFF));
    let mut other = reader();
    assert_eq!(other.save_state().len(), state.len(), "a state is as long with a card in as without");
    other.load_state(&state).unwrap();
    assert!((0..5).all(|i| picture(&mut other) == want[i]));
}

/// Run-ahead goes back a few frames all the time; a card put in is not lost in them.
#[test]
fn a_card_survives_going_back_a_few_frames() {
    let mut g = reader();
    switch_on(&mut g);
    let before = g.save_state();
    g.bus.ereader.as_mut().unwrap().swipe(long_strip());
    picture(&mut g);
    picture(&mut g);
    g.load_state(&before).unwrap();
    assert!(g.bus.ereader.as_ref().unwrap().busy());
    for _ in 0..40 {
        picture(&mut g);
    }
    // Much later the card has been used up.
    g.load_state(&before).unwrap();
    assert!(!g.bus.ereader.as_ref().unwrap().busy());
}
