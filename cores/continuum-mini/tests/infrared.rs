//! The infrared between two phones: two consoles, each on its own phone, with a connection that
//! takes its time between them. The game here waits for light with the infrared interrupt, and
//! times how long its own flash takes to be answered, which is what the console's own games do as
//! they meet: an answer a frame late is no answer.

use std::collections::VecDeque;

#[path = "common/flash.rs"]
mod flash;
#[path = "common/coloured.rs"]
mod coloured;

use continuum_mini::colour::ColourMap;
use continuum_mini::link::{Pad, Phones};
use continuum_mini::machine::Machine;
use continuum_mini::{bios, ports};
use flash::{game, NO_ANSWER, SEEN, SENT, WAITED};

/// One phone: its console, its end of the connection, and what is on its way to it.
struct Phone {
    m: Machine,
    link: Phones,
    arriving: VecDeque<(u32, Vec<u8>)>,
    held: u8,
    ran: u32,
}

impl Phone {
    fn new(solo_frames: u32) -> Phone {
        Self::timed(solo_frames, false)
    }

    /// `exact`: in the console's own timing.
    fn timed(solo_frames: u32, exact: bool) -> Phone {
        let mut m = Machine::new(&game(), bios::image()).unwrap();
        m.set_exact(exact);
        for _ in 0..solo_frames {
            m.run_frame();
        }
        Phone { m, link: Phones::new(), arriving: VecDeque::new(), held: 0, ran: 0 }
    }

    fn ram(&self, at: usize) -> u8 {
        self.m.mem[at]
    }
}

/// `calls` pictures' time on both phones, every block taking `late` of them to cross.
fn play(a: &mut Phone, b: &mut Phone, now: &mut u32, calls: u32, late: u32) {
    for _ in 0..calls {
        *now += 1;
        for p in [&mut *a, &mut *b] {
            while p.arriving.front().is_some_and(|(at, _)| at <= now) {
                let block = p.arriving.pop_front().unwrap().1;
                p.link.deliver(&block);
            }
            if p.link.advance(&mut p.m, Pad { held: p.held, shake: false }) {
                p.ran += 1;
            }
        }
        while let Some(block) = a.link.take_out() {
            b.arriving.push_back((*now + late, block));
        }
        while let Some(block) = b.link.take_out() {
            a.arriving.push_back((*now + late, block));
        }
    }
}

fn joined(late: u32) -> (Phone, Phone, u32) {
    met(late, false, false)
}

fn met(late: u32, a_exact: bool, b_exact: bool) -> (Phone, Phone, u32) {
    // The two games are at different places when the phones meet.
    let (mut a, mut b) = (Phone::timed(30, a_exact), Phone::timed(67, b_exact));
    a.link.start(true);
    b.link.start(false);
    let mut now = 0;
    play(&mut a, &mut b, &mut now, 60, late);
    assert!(a.ran > 30 && b.ran > 30, "the two run: {} {}", a.ran, b.ran);
    (a, b, now)
}

#[test]
fn with_nobody_there_a_flash_gets_no_answer() {
    let mut p = Phone::new(30);
    p.m.set_buttons(ports::A, false);
    for _ in 0..5 {
        p.m.run_frame();
    }
    assert_eq!((p.ram(SENT), p.ram(WAITED), p.ram(SEEN)), (1, NO_ANSWER, 0));
}

#[test]
fn a_flash_is_seen_by_the_other_phone_s_console_and_answered_at_once() {
    for (late, a_exact, b_exact) in [(0, false, false), (1, false, false), (4, false, false), (1, true, true), (4, true, false), (1, false, true)] {
        let (mut a, mut b, mut now) = met(late, a_exact, b_exact);
        assert_eq!((a.m.exact(), b.m.exact()), (a_exact, b_exact));
        a.held = ports::A;
        play(&mut a, &mut b, &mut now, 30, late);
        assert_eq!((a.ram(SENT), b.ram(SEEN)), (1, 1), "late {late}");
        assert!((1..=10).contains(&a.ram(WAITED)), "answered after {} turns, late {late}", a.ram(WAITED));
        // And the other way.
        a.held = 0;
        b.held = ports::A;
        play(&mut a, &mut b, &mut now, 30, late);
        assert_eq!((b.ram(SENT), a.ram(SEEN)), (1, 1), "late {late}");
        assert!((1..=10).contains(&b.ram(WAITED)), "answered after {} turns, late {late}", b.ram(WAITED));
        // Each phone runs the other's console in that phone's timing.
        play(&mut a, &mut b, &mut now, 200, late);
        assert!(a.link.checks() > 1);
        assert_eq!((a.link.mismatches(), b.link.mismatches()), (0, 0));
    }
}

#[test]
fn both_phones_run_the_same_two_consoles_and_a_byte_the_app_writes_reaches_both() {
    let (mut a, mut b, mut now) = joined(2);
    // The app holds a byte of this phone's game at a value, as its memory search does.
    for k in 0..300u32 {
        a.m.mem[0x700] = 0x5A;
        b.held = if k % 20 < 10 { ports::A } else { 0 };
        play(&mut a, &mut b, &mut now, 1, 2);
    }
    let kept = b.link.other_console().expect("the other phone's console runs here too");
    assert_eq!(kept.mem[0x700], 0x5A);
    assert!(b.ram(SENT) > 10);
    assert_eq!((a.link.mismatches(), b.link.mismatches()), (0, 0));
    assert!(a.link.checks() > 2 && b.link.checks() > 2);
}

/// One player has the game's colour file and the other doesn't: the colours are only that phone's
/// picture, and the consoles stay the same two on both.
#[test]
fn colours_on_one_phone_only_change_nothing_between_them() {
    let (mut a, mut b, mut now) = joined(2);
    a.m.set_colours(Some(ColourMap::read(&coloured::colours()).unwrap().into()));
    a.link.meet_again();
    a.held = ports::A;
    play(&mut a, &mut b, &mut now, 300, 2);
    assert!(a.m.colours.is_some() && b.m.colours.is_none());
    assert!(b.link.other_console().is_some_and(|m| m.colours.is_none()));
    assert_eq!((a.link.mismatches(), b.link.mismatches()), (0, 0));
    assert!(a.link.checks() > 2);
    assert_eq!((a.ram(SENT), b.ram(SEEN)), (1, 1));
}

/// The two copies of a console come apart (which nothing here should do): the phones notice and
/// start again from each phone's own console.
#[test]
fn consoles_that_come_apart_are_joined_again() {
    let (mut a, mut b, mut now) = joined(1);
    b.link.other_console_mut().unwrap().mem[0x700] ^= 0xFF;
    play(&mut a, &mut b, &mut now, 200, 1);
    assert!(a.link.mismatches() + b.link.mismatches() > 0);
    let before = a.link.mismatches() + b.link.mismatches();
    a.held = ports::A;
    play(&mut a, &mut b, &mut now, 200, 1);
    assert_eq!(a.link.mismatches() + b.link.mismatches(), before, "once was enough");
    assert_eq!((a.ram(SENT), b.ram(SEEN)), (1, 1));
}

#[test]
fn a_phone_that_goes_quiet_is_waited_for_and_one_that_leaves_is_not() {
    let (mut a, mut b, _) = joined(1);
    let ran = a.ran;
    // The other phone sends nothing more.
    for _ in 0..50 {
        if a.link.advance(&mut a.m, Pad::default()) {
            a.ran += 1;
        }
    }
    assert!(a.ran - ran < 12, "ran {} frames without the other phone", a.ran - ran);
    b.link.stop(&mut b.m);
    a.link.stop(&mut a.m);
    assert!(a.link.take_out().is_none());
    let count = a.m.cycles;
    a.m.set_buttons(ports::A, false);
    for _ in 0..5 {
        a.m.run_frame();
    }
    assert!(a.m.cycles > count);
    assert_eq!((a.ram(SENT), a.ram(WAITED)), (1, NO_ANSWER), "nothing on the other end again");
}

#[test]
fn blocks_that_make_no_sense_change_nothing() {
    let (mut a, mut b, mut now) = joined(1);
    for bad in [&[][..], &[b'S'], &[b'I', 0, 1], &[b'Z'; 40], &[b'S', 9, 0xFF, 0xFF, 0xFF, 0xFF, 0, 0, 0, 0, 1], &[b'I', 0, 0, 0, 0, 0, 0, 0, 0xFF, 0xFF], &[b'H', 0, 0]] {
        a.link.deliver(bad);
    }
    a.held = ports::A;
    play(&mut a, &mut b, &mut now, 60, 1);
    assert_eq!((a.ram(SENT), b.ram(SEEN)), (1, 1));
}

/// A connection that keeps being late: each phone sends its buttons further ahead until the
/// games stop waiting.
#[test]
fn a_slow_connection_is_given_more_room() {
    let (mut a, mut b, mut now) = joined(6);
    play(&mut a, &mut b, &mut now, 1500, 6);
    let before = (a.ran, b.ran);
    play(&mut a, &mut b, &mut now, 200, 6);
    assert_eq!((a.ran - before.0, b.ran - before.1), (200, 200), "no picture waits any more");
}

/// Cheat codes on one phone, in the game and in memory, are on for its console on both phones and
/// for nobody else's.
#[test]
fn one_phone_s_cheat_codes_hold_on_both() {
    let (mut a, mut b) = (Phone::new(30), Phone::new(30));
    // The answer's count goes to $1510 instead of $1500 on this phone's console.
    a.m.set_cheats(["2304:10", "1700:77"]);
    a.link.start(true);
    b.link.start(false);
    let mut now = 0;
    for k in 0..300 {
        a.m.write_cheats();
        b.held = if k % 20 < 10 { ports::A } else { 0 };
        a.held = if k % 30 < 10 { ports::A } else { 0 };
        play(&mut a, &mut b, &mut now, 1, 1);
    }
    assert!(a.ram(0x510) > 5 && a.ram(SEEN) == 0);
    assert!(b.ram(SEEN) > 3 && b.ram(0x510) == 0);
    assert_eq!((a.ram(0x700), b.ram(0x700)), (0x77, 0));
    assert_eq!((a.link.mismatches(), b.link.mismatches()), (0, 0));
}

/// Whatever a phone sends as its console, the other one doesn't fall over: it is refused, or runs.
#[test]
fn a_damaged_console_never_stops_the_app() {
    let mut p = Phone::new(20);
    let mut from = Phones::new();
    from.start(false);
    from.advance(&mut p.m, Pad::default());
    let blocks: Vec<Vec<u8>> = std::iter::from_fn(|| from.take_out()).collect();
    let mut seed = 1u32;
    let mut random = move || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed as usize
    };
    for _ in 0..400 {
        let mut a = Phone { m: p.m.clone(), link: Phones::new(), arriving: VecDeque::new(), held: 0, ran: 0 };
        a.link.start(true);
        let mut sent = blocks.clone();
        let pieces = sent.iter().filter(|b| b[0] == b'S').count();
        for _ in 0..1 + random() % 40 {
            // The parts that aren't plain memory are at the start and the end.
            let which = [0, pieces - 1][random() % 2];
            let at = 6 + random() % (sent[which].len() - 6).min(if which == 0 { 90 } else { usize::MAX });
            sent[which][at] = random() as u8;
        }
        for b in &sent {
            a.link.deliver(b);
        }
        for frame in 0..8u32 {
            let mut block = vec![b'I', 0];
            block.extend_from_slice(&(frame + 4).to_le_bytes());
            block.extend_from_slice(&[random() as u8, 0]);
            a.link.deliver(&block);
            a.link.advance(&mut a.m, Pad::default());
        }
    }
}
