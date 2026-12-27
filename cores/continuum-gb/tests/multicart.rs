//! Unlicensed Advance cartridges that switch banks, with made-up cartridges.

use continuum_gb::gba::multicart::{detect, Board};
use continuum_gb::gba::Gba;

const MIB: usize = 1 << 20;

/// 64 MiB with every half MiB's number at its start, and `B .` to run.
fn many_games() -> Vec<u8> {
    let mut rom = vec![0u8; 64 * MIB];
    for (i, part) in rom.chunks_mut(MIB / 2).enumerate() {
        part[..4].copy_from_slice(&0xEAFF_FFFEu32.to_le_bytes());
        part[0x200..0x204].copy_from_slice(&(i as u32).to_le_bytes());
    }
    rom[0xB2] = 0x96;
    rom
}

fn wait(g: &mut Gba) {
    for _ in 0..10 {
        g.bus.idle(200);
        g.bus.run_pending();
    }
}

fn pick(g: &mut Gba, bank: u8, start: u8, size: u8, lock: bool) {
    g.bus.write8(0x0E00_0002, bank << 4);
    g.bus.write8(0x0E00_0003, 0x40 | start | u8::from(lock) << 7);
    g.bus.write8(0x0E00_0004, 0x40 - size);
    wait(g);
}

#[test]
fn the_menu_picks_a_game() {
    let rom = many_games();
    assert_eq!(detect(&rom), Some(Board::Games));
    assert_eq!(detect(&rom[..32 * MIB]), None);
    let mut g = Gba::new(rom);
    let shown = |g: &mut Gba, at: u32| g.bus.read32(0x0800_0200 + at);
    assert_eq!((shown(&mut g, 0), shown(&mut g, 0x8_0000), shown(&mut g, 0x1F8_0000)), (0, 1, 63));
    assert_eq!(g.bus.rom.len(), 32 * MIB);
    // The menu's own save memory works beside the registers.
    g.bus.write8(0x0E00_0100, 0x77);
    assert_eq!(g.bus.read8(0x0E00_0100), 0x77);

    // 4 MiB in the second 32: half-MiB number 64 + 10.
    pick(&mut g, 1, 10, 8, false);
    assert_eq!((shown(&mut g, 0), shown(&mut g, 0x38_0000)), (74, 81));
    assert_eq!(g.bus.rom.len(), 4 * MIB, "and nothing past its end");
    // The other mirrors of the cartridge follow.
    assert_eq!(g.bus.read32(0x0A00_0200), 74);

    // Locked: the game's saves go to the save memory, the registers are gone.
    pick(&mut g, 0, 20, 16, true);
    assert_eq!(shown(&mut g, 0), 20);
    pick(&mut g, 1, 0, 16, false);
    assert_eq!(shown(&mut g, 0), 20);
    assert_eq!(g.bus.read8(0x0E00_0002), 0x10);
}

#[test]
fn a_state_brings_its_game_back() {
    let mut g = Gba::new(many_games());
    pick(&mut g, 1, 4, 8, true);
    g.run_frame();
    let state = g.save_state();
    let mut other = Gba::new(many_games());
    let at_menu = other.save_state();
    other.load_state(&state).unwrap();
    assert_eq!(other.bus.read32(0x0800_0200), 68);
    pick(&mut other, 0, 0, 0x40, false);
    assert_eq!(other.bus.read32(0x0800_0200), 68, "and it is still locked");
    other.load_state(&at_menu).unwrap();
    assert_eq!(other.bus.read32(0x0800_0200), 0);
    pick(&mut other, 0, 3, 8, false);
    assert_eq!(other.bus.read32(0x0800_0200), 3);
    // One made half way through a choice finishes it.
    other.bus.write8(0x0E00_0003, 0x45);
    let choosing = other.save_state();
    let mut third = Gba::new(many_games());
    third.load_state(&choosing).unwrap();
    wait(&mut third);
    assert_eq!(third.bus.read32(0x0800_0200), 5);
}

#[test]
fn a_place_past_the_chip_shows_the_start() {
    let mut g = Gba::new(many_games());
    pick(&mut g, 9, 0, 8, false);
    assert_eq!(g.bus.read32(0x0800_0200), 0);
}

/// A real program picks its own bank: it runs from work RAM, as a menu does, and then starts the
/// game, which writes its number down.
#[test]
fn a_program_starts_a_game() {
    let mut rom = many_games();
    let menu: [u32; 16] = [
        0xE28F_0018, // ADR R0, the part to copy
        0xE3A0_1402, // MOV R1, #$02000000
        0xE3A0_2008, // MOV R2, #8
        0xE490_3004, // LDR R3, [R0], #4
        0xE481_3004, // STR R3, [R1], #4
        0xE252_2001, // SUBS R2, R2, #1
        0x1AFF_FFFB, // BNE back
        0xE3A0_F402, // MOV PC, #$02000000
        0xE3A0_040E, // MOV R0, #$0E000000
        0xE3A0_1010, // MOV R1, #$10
        0xE5C0_1002, // STRB R1, [R0, #2]
        0xE3A0_10C6, // MOV R1, #$C6            locked, half-MiB number 6
        0xE5C0_1003, // STRB R1, [R0, #3]
        0xE251_1001, // SUBS R1, R1, #1
        0x1AFF_FFFD, // BNE back
        0xE3A0_F302, // MOV PC, #$08000000
    ];
    let game: [u32; 5] = [
        0xE3A0_0302, // MOV R0, #$08000000
        0xE590_1200, // LDR R1, [R0, #$200]
        0xE3A0_2403, // MOV R2, #$03000000
        0xE582_1000, // STR R1, [R2]
        0xEAFF_FFFE, // B .
    ];
    let mut put = |at: usize, code: &[u32]| {
        code.iter().enumerate().for_each(|(i, w)| rom[at + i * 4..at + i * 4 + 4].copy_from_slice(&w.to_le_bytes()));
    };
    put(0, &menu);
    put((64 + 6) * MIB / 2, &game);
    let mut g = Gba::new(rom);
    g.run_frame();
    g.run_frame();
    assert_eq!(g.bus.iwram[0], 70);
}

/// A game whose save routine was patched to pick a half of the battery memory at $09000000.
#[test]
fn a_patched_game_has_two_halves_of_save() {
    let mut rom = vec![0u8; MIB];
    rom[..4].copy_from_slice(&0xEAFF_FFFEu32.to_le_bytes());
    rom[0xB2] = 0x96;
    rom[0x400..0x40C].copy_from_slice(b"FLASH1M_V103");
    assert_eq!(detect(&rom), None, "an ordinary game with that chip");
    rom[0x500..0x50C].copy_from_slice(&[0x90, 0x21, 0x09, 0x05, 0, 0, 0, 0, 0x08, 0x70, 0x70, 0x47]);
    assert_eq!(detect(&rom), Some(Board::SaveHalves));
    let mut g = Gba::new(rom.clone());
    g.bus.write8(0x0E00_5555, 0xAA);
    g.bus.write8(0x0900_0000, 1);
    g.bus.write8(0x0E00_5555, 0x55);
    assert_eq!((g.bus.save.data[0x5555], g.bus.save.data[0x1_5555]), (0xAA, 0x55), "plain memory, no flash commands");
    let state = g.save_state();
    let mut other = Gba::new(rom);
    other.load_state(&state).unwrap();
    assert_eq!(other.bus.read8(0x0E00_5555), 0x55, "a state remembers which half");
    other.bus.write8(0x0900_0000, 0);
    assert_eq!(other.bus.read8(0x0E00_5555), 0xAA);
}
