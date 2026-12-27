//! Super Game Boy sound through the whole machine: the command packets go in at the joypad
//! register, the score off the screen, and what comes out is what the player hears.

use continuum_gb::gb::{GameBoy, Model};

fn console(model: Model) -> GameBoy {
    let mut rom = vec![0u8; 0x8000];
    rom[0x100..0x102].copy_from_slice(&[0x18, 0xFE]); // JR to itself
    (rom[0x146], rom[0x14B]) = (3, 0x33);
    let mut gb = GameBoy::with_model(rom, model, None).unwrap();
    gb.bus.apu.out_hz = 48_000;
    gb.bus.write(0xFF26, 0); // the console's own channels off
    settle(&mut gb);
    gb
}

fn settle(gb: &mut GameBoy) {
    for _ in 0..20 {
        gb.run_frame();
    }
    gb.bus.apu.samples.clear();
}

/// A packet, a bit at a time, as a game sends it.
fn send(gb: &mut GameBoy, bytes: &[u8]) {
    let mut packet = [0u8; 16];
    packet[..bytes.len()].copy_from_slice(bytes);
    for v in [0x00, 0x30] {
        gb.bus.write(0xFF00, v);
    }
    for bit in packet.iter().flat_map(|b| (0..8).map(move |i| b >> i & 1)).chain([0]) {
        gb.bus.write(0xFF00, if bit == 1 { 0x10 } else { 0x20 });
        gb.bus.write(0xFF00, 0x30);
    }
}

fn loudest(gb: &mut GameBoy, frames: usize) -> u16 {
    gb.bus.apu.samples.clear();
    for _ in 0..frames {
        gb.run_frame();
    }
    gb.bus.apu.samples.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0)
}

#[test]
fn the_sound_command_is_heard() {
    for model in [Model::Sgb, Model::Sgb2] {
        let mut gb = console(model);
        assert!(loudest(&mut gb, 10) < 10, "nothing yet");
        send(&mut gb, &[0x08 << 3 | 1, 0x0E, 0, 0x03, 0]); // a large explosion
        assert!(loudest(&mut gb, 20) > 3000);
        // The option off.
        gb.bus.sgb.as_mut().unwrap().mute = true;
        assert!(loudest(&mut gb, 5) < 10);
    }
    // A Game Boy has nobody to tell.
    let mut gb = console(Model::Dmg);
    send(&mut gb, &[0x08 << 3 | 1, 0x0E, 0, 0x03, 0]);
    assert!(loudest(&mut gb, 20) < 10);
}

#[test]
fn a_score_sent_off_the_screen_plays_and_a_state_keeps_it() {
    let mut gb = console(Model::Sgb);
    // One song, one pattern, one track: a long middle C on a sine.
    let mut score = vec![0u8; 0x40];
    score[0x00..0x02].copy_from_slice(&[0x10, 0x2B]);
    score[0x10..0x12].copy_from_slice(&[0x20, 0x2B]);
    score[0x20..0x22].copy_from_slice(&[0x30, 0x2B]);
    score[0x30..0x37].copy_from_slice(&[0xE0, 0x03, 0x7F, 0x7F, 0xA4, 0xA4, 0x00]);
    let mut data = vec![score.len() as u8, 0, 0x00, 0x2B];
    data.extend(&score);
    data.extend([0, 0, 0x00, 0x04]);
    // On the screen: the first 256 tiles, in order.
    gb.bus.write(0xFF40, 0);
    for i in 0..4096u16 {
        gb.bus.write(0x8000 + i, data.get(usize::from(i)).copied().unwrap_or(0));
    }
    for i in 0..256u16 {
        gb.bus.write(0x9800 + i / 20 * 32 + i % 20, i as u8);
    }
    gb.bus.write(0xFF47, 0xE4);
    gb.bus.write(0xFF40, 0x91);
    send(&mut gb, &[0x09 << 3 | 1]);
    settle(&mut gb);
    assert!(loudest(&mut gb, 5) < 10, "sent, and not asked for yet");
    send(&mut gb, &[0x08 << 3 | 1, 0, 0, 0, 1]);
    assert!(loudest(&mut gb, 30) > 2000);

    let state = gb.save_state();
    let mut other = console(Model::Sgb);
    other.load_state(&state).unwrap();
    gb.bus.apu.samples.clear();
    other.bus.apu.samples.clear();
    for _ in 0..10 {
        gb.run_frame();
        other.run_frame();
    }
    assert!(gb.bus.apu.samples == other.bus.apu.samples, "the same from the state on");
    assert_eq!(state.len(), other.save_state().len(), "an SGB's states are one size");
}
