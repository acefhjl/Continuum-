//! A Pokémon Mini program for the infrared tests (cMini's own and the engine's): holding A flashes
//! the lamp and times the answer, and light from another console is counted and answered at once.
//! The places below are offsets into the console's memory.

/// Flashes of the other console's this console's interrupt has seen (each is answered).
pub const SEEN: usize = 0x500;
/// How many turns of a loop of about 50 cycles this console's own flash waited for its answer.
pub const WAITED: usize = 0x501;
/// Flashes this console has sent.
pub const SENT: usize = 0x502;
/// What `WAITED` holds when no answer came.
pub const NO_ANSWER: u8 = 0xFF;

pub fn game() -> Vec<u8> {
    let mut b = vec![0xFFu8; 0x8000];
    b[0x2100..0x2102].copy_from_slice(b"MN");
    let jrl = |b: &mut Vec<u8>, at: usize, to: usize| {
        let off = (to as i64 - at as i64 - 2) as u16;
        b[at..at + 3].copy_from_slice(&[0xF3, off as u8, (off >> 8) as u8]);
    };
    jrl(&mut b, 0x2102, 0x2400);
    jrl(&mut b, 0x2150, 0x2300);
    // Light arrived: acknowledged, counted, and answered with a flash of about 100 cycles.
    let handler: &[u8] = &[
        0xDD, 0x2A, 0x80, 0xC5, 0x00, 0x15, 0x86, 0xDD, 0x61, 0x02, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xDD, 0x61, 0x00, 0xF9,
    ];
    b[0x2300..0x2300 + handler.len()].copy_from_slice(handler);
    #[rustfmt::skip]
    let code: &[u8] = &[
        0xB4, 0x20,
        // The infrared on, its transmitter dark; its interrupt let in.
        0xDD, 0x61, 0x00, 0xDD, 0x60, 0x22, 0xDD, 0x22, 0x03, 0xDD, 0x26, 0x80, 0x9C, 0x3F,
        // main: until A is held.
        0xDC, 0x52, 0x01, 0xE7, 0xFC,
        // A flash, then count until light comes back or the count runs out.
        0xDD, 0x26, 0x00, 0xDD, 0x61, 0x02, 0xDD, 0x61, 0x00, 0xB0, 0x00,
        0x80, 0xDC, 0x61, 0x01, 0xE7, 0x05, 0x32, 0xFF, 0xE7, 0xF7,
        0xC5, 0x01, 0x15, 0x68, 0xC5, 0x02, 0x15, 0x86,
        // Until A is let go; the interrupt again; main.
        0xDC, 0x52, 0x01, 0xE6, 0xFC, 0xDD, 0x2A, 0x80, 0xDD, 0x26, 0x80, 0xF1, 0xD3,
    ];
    b[0x2400..0x2400 + code.len()].copy_from_slice(code);
    b
}
