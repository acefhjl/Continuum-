//! A small game of our own and a colour file for it, for cMini's tests and the engine's.

#![allow(dead_code)]

pub const BLUE: u32 = 0x0000FF;
pub const RED: u32 = 0xFF0000;

/// The background of tile 0, all light, and in front a sprite whose tiles are dark, moving a dot
/// every frame it is drawn. After $1500 has counted 60 frames the LCD goes off.
pub fn game() -> Vec<u8> {
    let mut b = vec![0xFFu8; 0x8000];
    b[0x2100..0x2102].copy_from_slice(b"MN");
    let jrl = |b: &mut Vec<u8>, at: usize, to: usize| {
        let off = (to as i64 - at as i64 - 2) as u16;
        b[at..at + 3].copy_from_slice(&[0xF3, off as u8, (off >> 8) as u8]);
    };
    jrl(&mut b, 0x2102, 0x2400);
    b[0x2300..0x2304].copy_from_slice(&[0xDD, 0x27, 0xFF, 0xF9]);
    jrl(&mut b, 0x210E, 0x2300);
    let mut code = vec![0xB4, 0x20];
    for (reg, v) in [(0x80, 0x0E), (0x81, 0x08), (0x82, 0x00), (0x83, 0x34), (0x84, 0x00), (0x87, 0x00), (0x88, 0x30), (0x89, 0x00), (0x20, 0xC0), (0x23, 0x40)] {
        code.extend_from_slice(&[0xDD, reg, v]);
    }
    code.extend_from_slice(&[0xC7, 0x00, 0x13, 0xB7, 20, 0xC7, 0x01, 0x13, 0xB7, 30, 0xC7, 0x02, 0x13, 0xB7, 0, 0xC7, 0x03, 0x13, 0xB7, 0x08]);
    code.extend_from_slice(&[0x9C, 0x3F]);
    let top = code.len();
    // HALT; INC [$1500]; INC [$1300]; again.
    code.extend_from_slice(&[0xCE, 0xAE, 0xC5, 0x00, 0x15, 0x86, 0xC5, 0x00, 0x13, 0x86]);
    // A = [$1500]; CP A,#60; JRS NZ over; LCD off.
    code.extend_from_slice(&[0xC5, 0x00, 0x15, 0x45, 0x32, 60, 0xE7, 0x04, 0xDD, 0xFE, 0xAE]);
    let at = 0x2400 + code.len();
    jrl(&mut b, at, 0x2400 + top);
    b[0x2400..0x2400 + code.len()].copy_from_slice(&code);
    // The sprite's masks (all drawn) and dots (all dark); the background's 256 tiles, all light.
    for k in 0..64 {
        b[0x3000 + k] = if (16..32).contains(&k) || k >= 48 { 0xFF } else { 0x00 };
    }
    b[0x3400..0x3C00].fill(0);
    b
}

/// The light dots blue ($71, 0x0000FF), the dark ones red ($7B, 0xFF0000).
pub fn colours() -> Vec<u8> {
    let tiles = 0x8000u32 / 8;
    let mut f = b"MINc\x01\x00\x01\x00".to_vec();
    f.extend_from_slice(&tiles.to_le_bytes());
    f.extend_from_slice(&[0; 20]);
    f.extend((0..tiles).flat_map(|_| [0x71, 0x7B]));
    f
}
