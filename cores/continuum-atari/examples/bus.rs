//! Writes every bus cycle of a cartridge's first frames, for comparing with another 7800's.
//!
//!     cargo run --release --example bus -- cart.bin frames out.trace [line clock [pal]]
//!
//! A record is the MARIA clock (8 bytes), the line, the clock in it and the address (2 each), then
//! 1 for a read or 0 for a write, and the byte. With a line and a clock, the console starts with
//! the beam there. Beside the trace goes a file with each frame's 320 dots by 263 lines, a colour a
//! byte.

use continuum_atari::cart::Cart;
use continuum_atari::machine::{Atari7800, Region};
use std::io::Write;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let cart = Cart::load(&std::fs::read(&args[1]).unwrap()).unwrap();
    let region = if args.len() > 6 { Region::Pal } else { Region::Ntsc };
    let mut m = Atari7800::new(cart, region, None);
    m.sys.slow_io = true;
    if let [_, _, _, _, line, clock, ..] = &args[..] {
        // Switched on with the beam there.
        m.sys.set_beam(line.parse().unwrap(), clock.parse().unwrap());
        m.sys.bus_log = Some(Vec::new());
        m.cpu = Default::default();
        m.reset();
    }
    m.sys.bus_log.get_or_insert_default();
    let mut pictures = Vec::new();
    for _ in 0..args[2].parse::<u32>().unwrap() {
        m.run_frame();
        while m.sys.line != 0 {
            m.cpu.step(&mut m.sys);
        }
        pictures.extend_from_slice(&m.sys.screen);
    }
    std::fs::write(format!("{}.pictures", args[3]), pictures).unwrap();
    let mut out = std::io::BufWriter::new(std::fs::File::create(&args[3]).unwrap());
    for (at, line, clock, addr, read, v) in m.sys.bus_log.take().unwrap() {
        out.write_all(&at.to_le_bytes()).unwrap();
        for x in [line, clock, addr] {
            out.write_all(&x.to_le_bytes()).unwrap();
        }
        out.write_all(&[read as u8, v]).unwrap();
    }
}
