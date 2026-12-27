//! What a program reads from lines nothing drives. The data bus isn't pulled anywhere, so it keeps
//! the last byte that was on it: for `lda $0C` that is the instruction's own $0C. The TIA drives
//! bit 7 of what it answers (and bit 6 for the collision registers), MARIA's status bit 7, and some
//! addresses have nothing at all. The 7800 homebrew makers' list of emulator problems says M.I.A.
//! hangs in its second level and Choplifter! draws a stray line without this. Which bits each chip
//! drives is as the chips' schematics have it (the MiSTer project's 7800 is built from them).

use continuum_atari::cart::Cart;
use continuum_atari::machine::{Atari7800, Region};

/// Runs `code` at $C000 of a 16 KB cartridge until it reaches its end, and returns the accumulator.
/// $40-$FF starts as $FF, and X as $C0.
fn run(code: &[u8], set: impl Fn(&mut Atari7800)) -> u8 {
    let mut rom = vec![0xEAu8; 0x4000];
    rom[..code.len()].copy_from_slice(code);
    rom[code.len()..code.len() + 3].copy_from_slice(&[0x4C, code.len() as u8, 0xC0]); // jmp *
    rom[0x3FFA..].copy_from_slice(&[0x00, 0xC0, 0x00, 0xC0, 0x00, 0xC0]);
    let mut m = Atari7800::new(Cart::load(&rom).unwrap(), Region::Ntsc, None);
    m.sys.ram[0x840..0x900].fill(0xFF);
    m.cpu.x = 0xC0;
    set(&mut m);
    for _ in 0..200 {
        m.cpu.step(&mut m.sys);
    }
    m.cpu.a
}

#[test]
fn the_tia_drives_its_top_bits_and_the_rest_is_the_last_byte_on_the_bus() {
    let fire = |m: &mut Atari7800| m.sys.input.buttons[0] = [true, true];
    for (what, code, up, down) in [
        ("INPT4", &[0xA5u8, 0x0C][..], 0x8Cu8, 0x0Cu8),
        ("INPT4 at $010C: the address's high byte came last", &[0xAD, 0x0C, 0x01], 0x81, 0x01),
        ("INPT4 at $001C", &[0xA5, 0x1C], 0x9C, 0x1C),
        ("INPT0, high when pressed", &[0xA5, 0x08], 0x08, 0x88),
        // `lda $4C,x` with X = $C0 reads $4C on its way to $0C, and $FF is there.
        ("INPT4, after a byte of RAM", &[0xB5, 0x4C], 0xFF, 0x7F),
        ("a collision register, after a byte of RAM", &[0xB5, 0x47], 0x3F, 0x3F),
        ("CXBLPF, whose bit 6 isn't driven", &[0xB5, 0x46], 0x7F, 0x7F),
        ("$0E, which is no register", &[0xA5, 0x0E], 0x0E, 0x0E),
        ("$0F, after a byte of RAM", &[0xB5, 0x4F], 0xFF, 0xFF),
    ] {
        assert_eq!(run(code, |_| ()), up, "{what}, nothing pressed");
        assert_eq!(run(code, fire), down, "{what}, both buttons");
    }
}

#[test]
fn maria_drives_only_the_status_registers_bit_7() {
    // The console starts just after the picture, before VBLANK's bit goes high.
    assert_eq!(run(&[0xA5, 0x28], |_| ()), 0x28 | 0x80 & run(&[0xA5, 0x28], |_| ()));
    assert_eq!(run(&[0xA5, 0x28], |m| m.sys.maria.vblank = 0x80), 0xA8);
    assert_eq!(run(&[0xA5, 0x28], |m| m.sys.maria.vblank = 0x00), 0x28);
    assert_eq!(run(&[0xA5, 0x3C], |_| ()), 0x3C, "CTRL can only be written");
}

#[test]
fn an_address_with_nothing_there_reads_as_the_last_byte() {
    for (code, want) in [
        (&[0xADu8, 0x34, 0x05][..], 0x05), // lda $0534
        (&[0xAD, 0x00, 0x28], 0x28),
        (&[0xAD, 0x50, 0x02], 0x02),
        (&[0xAD, 0x00, 0x40], 0x40), // below a 16 KB cartridge's ROM
        (&[0xAD, 0x00, 0xC0], 0xAD), // and its first byte
    ] {
        assert_eq!(run(code, |_| ()), want, "{code:02x?}");
    }
}

#[test]
fn a_press_is_remembered_while_vblank_s_bit_6_is_set() {
    // lda #$40, sta VBLANK, lda INPT4 (the button is let go between the two reads).
    let mut m = {
        let mut rom = vec![0xEAu8; 0x4000];
        let code = [0xA9u8, 0x40, 0x85, 0x01, 0xA5, 0x0C, 0x4C, 0x04, 0xC0];
        rom[..code.len()].copy_from_slice(&code);
        rom[0x3FFA..].copy_from_slice(&[0x00, 0xC0, 0x00, 0xC0, 0x00, 0xC0]);
        Atari7800::new(Cart::load(&rom).unwrap(), Region::Ntsc, None)
    };
    let mut read = |on: bool| {
        m.sys.input.buttons[0][0] = on;
        for _ in 0..30 {
            m.cpu.step(&mut m.sys);
        }
        m.cpu.a & 0x80
    };
    assert_eq!([read(false), read(true), read(false)], [0x80, 0x00, 0x00]);
    // Without the bit, the line is what it is now.
    assert_eq!(run(&[0xA9, 0x00, 0x85, 0x01, 0xA5, 0x0C], |_| ()), 0x8C);
}
