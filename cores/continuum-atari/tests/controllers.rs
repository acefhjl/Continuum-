//! The controllers beyond the joystick, read the way 7800 programs read them. Each reader here
//! does the bus accesses of a published driver, in its order:
//!   - the SNES pad: Danjovic's snes2atari driver (CC0, 7800.8bitdev.org) and 7800basic's (CC0);
//!   - the Mega 7800: RetroHQ's own mega7800.s (the adapter's maker) and 7800basic's (CC0);
//!   - trak-ball, mice, driving controller, keypad: 7800basic's (CC0).

use continuum_atari::cart::Cart;
use continuum_atari::controllers::{mega, Motion};
use continuum_atari::m6502::Bus;
use continuum_atari::machine::{Atari7800, PortKind, Region};

const SWCHA: u16 = 0x280;
const CTLSWA: u16 = 0x281;
const SWCHB: u16 = 0x282;
const CTLSWB: u16 = 0x283;
const INPT: [u16; 2] = [0x0C, 0x0D];

fn console(port: usize, kind: PortKind) -> Atari7800 {
    let mut m = Atari7800::new(Cart::load(&vec![0xEA; 0x8000]).unwrap(), Region::Ntsc, None);
    m.sys.ports[port] = kind;
    m
}

fn two_button_mode(m: &mut Atari7800) {
    m.sys.write(CTLSWB, 0x14);
    m.sys.write(SWCHB, 0x00);
}

/// Danjovic's SAMPLESNES, for either port: sixteen bits in the order they come, then the 17th.
fn snes_danjovic(m: &mut Atari7800, port: usize) -> (u16, bool) {
    let s = &mut m.sys;
    let (clock, both) = if port == 0 { (0x10, 0x30) } else { (0x01, 0x03) };
    s.write(CTLSWA, both);
    s.write(SWCHA, both);
    s.write(SWCHA, 0);
    let mut bits = 0u16;
    for i in 0..16 {
        bits |= u16::from(s.read(INPT[port]) >> 7) << i;
        s.write(SWCHA, clock);
        s.write(SWCHA, 0);
    }
    s.write(SWCHA, clock);
    let last = s.read(INPT[port]) & 0x80 != 0;
    s.write(SWCHA, both);
    (bits, last)
}

/// 7800basic's SNES_READ: it leaves the clock high and the latch pin undriven between reads.
fn snes_7800basic(m: &mut Atari7800, port: usize) -> (u16, bool) {
    let s = &mut m.sys;
    let (clock, both) = if port == 0 { (0x10, 0x30) } else { (0x01, 0x03) };
    s.write(CTLSWA, both);
    s.write(SWCHA, 0);
    let mut bits = 0u16;
    for i in 0..16 {
        bits |= u16::from(s.read(INPT[port]) >> 7) << i;
        s.write(SWCHA, clock);
        s.write(SWCHA, 0);
    }
    let last = s.read(INPT[port]) & 0x80 != 0;
    s.write(SWCHA, clock);
    s.write(CTLSWA, clock);
    (bits, last)
}

#[test]
fn a_snes_pad_clocks_its_twelve_buttons_out_on_either_port() {
    for port in 0..2 {
        for read in [snes_danjovic, snes_7800basic] {
            let mut m = console(port, PortKind::Snes);
            // Nothing pressed: sixteen highs, and the low 17th bit that says a pad is there.
            assert_eq!(read(&mut m, port), (0xFFFF, false));
            for b in 0..12 {
                m.sys.pads[port].buttons = 1 << b;
                assert_eq!(read(&mut m, port), (!(1 << b), false), "button {b}, port {port}");
            }
            m.sys.pads[port].buttons = 0x0FFF;
            assert_eq!(read(&mut m, port), (0xF000, false));
        }
    }
}

#[test]
fn an_ordinary_joystick_is_not_taken_for_a_snes_pad() {
    let mut m = console(0, PortKind::Joystick);
    assert_eq!(snes_danjovic(&mut m, 0), (0xFFFF, true));
}

/// RetroHQ's Mega7800ReadControllers: (JOYDIR, JOYMODE, JOYBTN0, JOYBTN1), both ports in each.
fn mega_retrohq(m: &mut Atari7800) -> [u8; 4] {
    let s = &mut m.sys;
    let dirs = s.read(SWCHA);
    s.write(SWCHA, 0);
    s.write(CTLSWA, 0x33);
    let mut two = |a: u8| {
        s.write(SWCHA, 0x00);
        let v = a | s.read(SWCHA);
        s.write(SWCHA, 0x22);
        v
    };
    let mut four = || {
        let low = two(0) >> 2;
        two(low)
    };
    let (mode, sacb, mxyz) = (four(), four(), four());
    s.write(CTLSWA, 0);
    [dirs, mode, sacb, mxyz]
}

/// 7800basic's mega7800handler for one port: its state byte and its data byte.
fn mega_7800basic(m: &mut Atari7800, port: usize) -> (u8, u8) {
    let s = &mut m.sys;
    let (init, other, next) = if port == 0 { (0x30, 0x0F, 0x20) } else { (0x03, 0xF0, 0x02) };
    s.write(CTLSWA, init);
    let v = s.read(SWCHA) & other;
    s.write(SWCHA, v);
    let mut out = 0u16;
    for _ in 0..6 {
        let v = s.read(SWCHA) & other;
        s.write(SWCHA, v);
        let v = s.read(SWCHA);
        let v = if port == 1 { v << 4 } else { v };
        out = out << 2 | u16::from(v >> 6);
        let v = (s.read(SWCHA) & other) | next;
        s.write(SWCHA, v);
    }
    s.write(CTLSWA, 0);
    ((out >> 8) as u8, out as u8)
}

#[test]
fn a_mega_7800_gives_every_button_of_a_six_button_pad() {
    use mega::*;
    for port in 0..2usize {
        let nib = |v: u8| if port == 0 { v >> 4 } else { v & 0x0F };
        for (b, sacb, mxyz, data) in [
            (0, 0xF, 0xF, 0xFF),
            (B, 0xE, 0xF, 0xBF),
            (C, 0xD, 0xF, 0x7F),
            (A, 0xB, 0xF, 0xEF),
            (START, 0x7, 0xF, 0xDF),
            (Z, 0xF, 0xE, 0xFB),
            (Y, 0xF, 0xD, 0xF7),
            (X, 0xF, 0xB, 0xFE),
            (MODE, 0xF, 0x7, 0xFD),
        ] {
            let mut m = console(port, PortKind::Mega7800);
            m.sys.pads[port].buttons = b;
            m.sys.input.dirs[port] = [true, false, false, false];
            for _ in 0..2 {
                let r = mega_retrohq(&mut m).map(nib);
                assert_eq!(r, [0xE, 0x0, sacb, mxyz], "button {b:03x}, port {port}");
                let (state, got) = mega_7800basic(&mut m, port);
                assert_eq!((state & 0x0F, got), (0, data), "button {b:03x}, port {port}, 7800basic");
            }
        }
    }
}

#[test]
fn a_mega_7800_plays_ordinary_games_as_a_two_button_stick() {
    let mut m = console(0, PortKind::Mega7800);
    two_button_mode(&mut m);
    m.sys.input.dirs[0] = [false, true, true, false];
    m.sys.pads[0].buttons = mega::A;
    assert_eq!(m.sys.read(SWCHA), 0x9F);
    let mut fires = || (m.sys.read(0x08) >> 7, m.sys.read(0x09) >> 7);
    assert_eq!(fires(), (0, 1), "A is the left button");
    m.sys.pads[0].buttons = mega::B;
    assert_eq!((m.sys.read(0x08) >> 7, m.sys.read(0x09) >> 7), (1, 0), "B is the right button");
}

#[test]
fn without_a_mega_7800_its_reader_finds_none() {
    let mut m = console(0, PortKind::Joystick);
    assert_eq!(mega_retrohq(&mut m)[1] & 0xCC, 0xCC);
}

/// Polls SWCHA for one whole frame, counting steps as 7800basic does: `step` gives an axis's move
/// from its old and new two bits.
fn poll(m: &mut Atari7800, port: usize, step: impl Fn(u8, u8) -> (i32, i32)) -> (i32, i32) {
    let nib = |m: &mut Atari7800| m.sys.read(SWCHA) >> (4 * (1 - port)) & 0x0F;
    let (mut x, mut y) = (0, 0);
    let mut old = nib(m);
    let end = m.sys.now + 454 * 263;
    while m.sys.now < end {
        let new = nib(m);
        let (dx, dy) = step(old, new);
        (x, y) = (x + dx, y + dy);
        old = new;
    }
    (x, y)
}

fn trakball(old: u8, new: u8) -> (i32, i32) {
    let axis = |o: u8, n: u8| if o == n { 0 } else if n & 1 != 0 { 1 } else { -1 };
    (axis(old & 3, new & 3), axis(old >> 2, new >> 2))
}

/// 7800basic's rotationalcompare table.
fn quadrature(old: u8, new: u8) -> i32 {
    [[0, 1, -1, 0], [-1, 0, 0, 1], [1, 0, 0, -1], [0, -1, 1, 0]][new as usize][old as usize]
}

fn st_mouse(old: u8, new: u8) -> (i32, i32) {
    (quadrature(old & 3, new & 3), quadrature(old >> 2, new >> 2))
}

fn amiga_mouse(old: u8, new: u8) -> (i32, i32) {
    // 7800basic's amigatoataribits: the four lines put in the ST mouse's order.
    let st = |v: u8| v >> 3 & 1 | v & 2 | (v >> 2 & 1) << 2 | (v & 1) << 3;
    st_mouse(st(old), st(new))
}

#[test]
fn the_trak_ball_and_the_mice_move_as_far_as_they_are_rolled() {
    type Step = fn(u8, u8) -> (i32, i32);
    let kinds: [(PortKind, Step); 3] =
        [(PortKind::TrakBall, trakball), (PortKind::StMouse, st_mouse), (PortKind::AmigaMouse, amiga_mouse)];
    for (kind, step) in kinds {
        for port in 0..2 {
            let mut m = console(port, kind);
            for (x, y) in [(5, 0), (-7, 0), (0, 3), (0, -9), (40, -31), (0, 0), (1, 1)] {
                m.sys.roll(port, x, y);
                assert_eq!(poll(&mut m, port, step), (x, y), "{kind:?} on port {port}");
            }
        }
    }
}

#[test]
fn the_driving_controller_turns_both_ways() {
    let mut m = console(0, PortKind::Driving);
    for x in [1, -1, 6, -13, 0] {
        m.sys.roll(0, x, 0);
        assert_eq!(poll(&mut m, 0, |o, n| (quadrature(o & 3, n & 3), 0)).0, x);
        assert_eq!(m.sys.read(SWCHA) & 0xC0, 0xC0, "its other two lines are not connected");
    }
}

#[test]
fn a_roll_too_fast_for_one_frame_is_held_to_what_a_program_can_follow() {
    let mut w = Motion::default();
    w.roll(10_000, 0, 454 * 263);
    assert_eq!(w.position(454 * 263), i64::from(Motion::MOST));
}

#[test]
fn rolling_controllers_have_one_button_and_the_mice_a_second() {
    for kind in [PortKind::TrakBall, PortKind::Driving, PortKind::StMouse, PortKind::AmigaMouse] {
        for port in 0..2usize {
            let mut m = console(port, kind);
            two_button_mode(&mut m);
            let mouse = matches!(kind, PortKind::StMouse | PortKind::AmigaMouse);
            let pot = 0x08 + 2 * port as u16;
            assert_eq!(m.sys.read(INPT[port]) & 0x80, 0x80);
            // 7800basic reads a mouse's right button on INPT1 or INPT3, low when pressed; a line
            // nothing is wired to reads low, which is "not pressed" to a two-button program.
            assert_eq!(m.sys.read(pot + 1), if mouse { 0x80 } else { 0 }, "{kind:?}");
            m.sys.input.buttons[port] = [true, false];
            assert_eq!(m.sys.read(INPT[port]) & 0x80, 0, "{kind:?}");
            m.sys.input.buttons[port] = [false, true];
            assert_eq!((m.sys.read(INPT[port]) & 0x80, m.sys.read(pot + 1)), (0x80, 0), "{kind:?}");
        }
    }
}

#[test]
fn the_keypad_answers_the_row_the_program_picks() {
    for port in 0..2usize {
        let mut m = console(port, PortKind::Keypad);
        m.sys.write(CTLSWA, if port == 0 { 0xF0 } else { 0x0F });
        for key in 0..12u32 {
            m.sys.pads[port].keys = 1 << key;
            let mut seen = Vec::new();
            for (row, select) in [0xEE, 0xDD, 0xBB, 0x77].into_iter().enumerate() {
                m.sys.write(SWCHA, select);
                let pot = 0x08 + 2 * port as u16;
                for (col, at) in [pot, pot + 1, INPT[port]].into_iter().enumerate() {
                    if m.sys.read(at) & 0x80 == 0 {
                        seen.push((row * 3 + col) as u32);
                    }
                }
            }
            assert_eq!(seen, [key], "port {port}");
        }
        // No row picked: nothing reads as pressed.
        m.sys.write(SWCHA, 0xFF);
        assert_eq!(m.sys.read(INPT[port]) & 0x80, 0x80);
    }
}

#[test]
fn a_program_that_sets_nothing_has_one_fire_button_and_one_that_sets_the_direction_alone_has_two() {
    // Port B's register starts at 0, so making bits 2 and 4 outputs is enough (One-on-One Basketball
    // and Worm! count on it). Until then either button is the fire line and their own lines stay low.
    for port in 0..2 {
        let mut m = console(port, PortKind::Joystick);
        let pot = 8 + 2 * port as u16;
        for (button, own) in [(0, pot + 1), (1, pot)] {
            m.sys.input.buttons[port][button] = true;
            m.sys.write(CTLSWB, 0x00);
            let lines = |m: &mut Atari7800| [pot, pot + 1, INPT[port]].map(|a| m.sys.read(a) & 0x80);
            assert_eq!(lines(&mut m), [0, 0, 0], "port {port}, button {button}: one-button mode");
            m.sys.write(CTLSWB, 0x14);
            let want = [pot, pot + 1].map(|a| if a == own { 0x80 } else { 0 });
            assert_eq!(lines(&mut m), [want[0], want[1], 0x80], "port {port}, button {button}: two-button mode");
            m.sys.input.buttons[port][button] = false;
        }
    }
}

#[test]
fn a_stick_pulls_its_line_low_even_where_the_program_drives_it() {
    let mut m = console(0, PortKind::Joystick);
    m.sys.write(SWCHA, 0xF0);
    m.sys.write(CTLSWA, 0xFF); // all outputs: $F0 on the pins
    assert_eq!(m.sys.read(SWCHA), 0xF0);
    m.sys.input.dirs[0][0] = true; // up, bit 4
    assert_eq!(m.sys.read(SWCHA), 0xE0);
}
