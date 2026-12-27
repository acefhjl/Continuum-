//! Two consoles signalling to each other by infrared, end to end: machine code on both sides
//! sends a byte as pulses of the lamp, the other side times the darkness between them, turns the
//! byte over and answers the same way. The Color's own port ($FF56) and the ones inside HuC1 and
//! HuC3 cartridges run the same program with a different way of reaching the port.

use continuum_gb::dual;
use continuum_gb::gb::GameBoy;
use continuum_gb::link::Cable;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Port {
    Color,
    HuC1,
    HuC3,
}

/// The byte the first console sends, and what the second one makes of it.
const SENT: u8 = 0x5A;
const MASK: u8 = 0x37;

fn back(from: usize, to: usize) -> u8 {
    (to as i64 - from as i64) as i8 as u8
}

/// Machine code for one side. Whatever it receives ends up at $C000.
fn game(port: Port, first: bool) -> Vec<u8> {
    let lamp = |on: bool| -> Vec<u8> {
        match port {
            Port::Color => vec![0x3E, 0xC0 | u8::from(on), 0xE0, 0x56], // LDH ($56),A
            _ => vec![0x3E, u8::from(on), 0xEA, 0x00, 0xA0],            // LD ($A000),A
        }
    };
    // Z when light is seen.
    let look: Vec<u8> = match port {
        Port::Color => vec![0xF0, 0x56, 0xCB, 0x4F], // LDH A,($56) / BIT 1,A
        _ => vec![0xFA, 0x00, 0xA0, 0xE6, 0x01, 0xEE, 0x01], // LD A,($A000) / AND 1 / XOR 1
    };
    // About 25 ms: long enough for any eye to be awake.
    let pause: &[u8] = &[0x11, 0x00, 0x0E, 0x1B, 0x7A, 0xB3, 0x20, 0xFB]; // LD DE / DEC DE / OR / JR NZ
    let wait = |c: &mut Vec<u8>| {
        c.extend([0x15, 0x20, 0xFD]); // DEC D / JR NZ
    };
    let send = |c: &mut Vec<u8>| {
        c.extend(pause);
        c.extend([0x06, 0x08]); // LD B,8
        let bit = c.len();
        c.extend(lamp(true));
        c.extend([0x16, 20]);
        wait(c);
        c.extend(lamp(false));
        c.extend([0xCB, 0x01, 0x16, 20, 0x30, 0x02, 0x16, 100]); // RLC C / LD D,20 / JR NC / LD D,100
        wait(c);
        c.push(0x05); // DEC B
        c.push(0x20);
        c.push(back(c.len() + 1, bit));
        c.extend(lamp(true)); // the pulse that ends the last gap
        c.extend([0x16, 20]);
        wait(c);
        c.extend(lamp(false));
    };
    let receive = |c: &mut Vec<u8>| {
        c.extend([0x06, 0x08]); // LD B,8
        let light = c.len();
        c.extend(&look);
        c.push(0x20); // until there is light
        c.push(back(c.len() + 1, light));
        let bit = c.len();
        c.extend(&look);
        c.push(0x28); // until it is dark
        c.push(back(c.len() + 1, bit));
        c.extend([0x16, 0x00]); // LD D,0
        let dark = c.len();
        c.push(0x14); // INC D
        c.extend(&look);
        c.push(0x20);
        c.push(back(c.len() + 1, dark));
        c.extend([0x7A, 0xFE, 20, 0x3F, 0xCB, 0x11, 0x05]); // D of 20 or more is a 1, into C
        c.push(0x20);
        c.push(back(c.len() + 1, bit));
        c.extend([0x79, 0xEA, 0x00, 0xC0]); // LD ($C000),A
    };
    let mut c = Vec::new();
    match port {
        Port::Color => {}
        _ => c.extend([0x3E, 0x0E, 0xEA, 0x00, 0x00]), // the cartridge's port in
    }
    c.extend(lamp(false));
    if first {
        c.extend([0x0E, SENT]);
        send(&mut c);
        receive(&mut c);
    } else {
        receive(&mut c);
        c.extend([0x79, 0xEE, MASK, 0x4F]); // LD A,C / XOR MASK / LD C,A
        send(&mut c);
    }
    c.extend([0x18, 0xFE]);
    let mut rom = vec![0u8; 0x8000];
    rom[0x100..0x103].copy_from_slice(&[0xC3, 0x50, 0x01]);
    rom[0x150..0x150 + c.len()].copy_from_slice(&c);
    rom[0x143] = if port == Port::Color { 0x80 } else { 0 };
    rom[0x147] = match port {
        Port::Color => 0,
        Port::HuC1 => 0xFF,
        Port::HuC3 => 0xFE,
    };
    rom[0x149] = if port == Port::Color { 0 } else { 3 };
    rom
}

fn pair(port: Port) -> (GameBoy, GameBoy) {
    let make = |first| {
        let mut gb = GameBoy::new(game(port, first)).unwrap();
        gb.bus.wram[0] = 0;
        gb
    };
    (make(true), make(false))
}

#[test]
fn a_byte_crosses_by_infrared_and_an_answer_comes_back() {
    for port in [Port::Color, Port::HuC1, Port::HuC3] {
        let (mut a, mut b) = pair(port);
        for _ in 0..20 {
            dual::run_frame(&mut a, &mut b, |_| {});
        }
        assert_eq!((b.bus.wram[0], a.bus.wram[0]), (SENT, SENT ^ MASK), "{port:?}");
    }
}

/// The same with a phone's connection between them, which carries a frame's pulses at a time.
#[test]
fn infrared_reaches_another_phone() {
    for port in [Port::Color, Port::HuC1, Port::HuC3] {
        let (mut a, mut b) = pair(port);
        let (mut ca, mut cb) = (Cable::new(), Cable::new());
        ca.start();
        cb.start();
        for frame in 0..40 {
            ca.attach(&mut a.bus);
            cb.attach(&mut b.bus);
            a.run_frame();
            b.run_frame();
            // Some frames nothing gets through, and the next brings two frames' worth.
            if frame % 5 != 3 {
                while let Some(p) = ca.take_out() {
                    cb.deliver(&p);
                }
                while let Some(p) = cb.take_out() {
                    ca.deliver(&p);
                }
            }
            ca.pump(&mut a.bus);
            cb.pump(&mut b.bus);
        }
        assert_eq!((b.bus.wram[0], a.bus.wram[0]), (SENT, SENT ^ MASK), "{port:?}");
    }
}

/// Nobody there: the listener hears nothing, and a console alone sees only its own lamp.
#[test]
fn alone_there_is_no_light() {
    let mut b = GameBoy::new(game(Port::Color, false)).unwrap();
    b.bus.wram[0] = 0;
    for _ in 0..20 {
        b.run_frame();
    }
    assert_eq!(b.bus.wram[0], 0);
    assert_eq!(b.bus.read(0xFF56) & 2, 2);
    b.bus.write(0xFF56, 0xC1);
    assert_eq!(b.bus.read(0xFF56) & 2, 0, "its own lamp");
    // A state taken now comes back with the lamp lit and the eye as awake as it was.
    let state = b.save_state();
    let mut c = GameBoy::new(game(Port::Color, false)).unwrap();
    c.load_state(&state).unwrap();
    assert_eq!(c.bus.read(0xFF56) & 3, 1);
    assert_eq!(c.save_state().len(), state.len());
}

/// A Game Boy, and a Game Boy game on a Color, have no such register.
#[test]
fn only_colour_mode_has_the_port() {
    let mut gb = GameBoy::new_mode(vec![0; 0x8000], false).unwrap();
    gb.bus.write(0xFF56, 0xC1);
    assert_eq!(gb.bus.read(0xFF56), 0xFF);
}
