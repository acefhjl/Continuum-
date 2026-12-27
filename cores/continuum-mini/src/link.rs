//! Infrared: the console's own line, and two phones' consoles facing each other.
//!
//! **The line** ([`Infrared`]). The transmitter is a plain lamp: lit while its bit is driven high.
//! The receiver reads 1 while it sees light, and light arriving raises the infrared interrupt
//! ($0F). The $20 line, driven high, switches the whole port off. (Pins and polarity:
//! pokemon-mini.net's I/O port and interrupt pages, and its PokeRemote, which works real
//! televisions this way.) With nobody there the receiver reads dark, as on PokeMini.
//!
//! **Two phones** ([`Phones`]). The console's games expect their light answered within a few
//! dozen cycles of the processor, some hundred-thousandths of a second. No connection between
//! two phones is that quick, so the light itself never crosses. Each phone runs both consoles
//! instead, side by side to within an instruction or so ([`run_together`]), and what crosses is
//! what the players press. As the phones meet, each sends its console as it stands (without the
//! game: both have the same one, which the engine checks). After that a frame runs only once both
//! players' buttons for it are known, on both phones alike, so both hold the same two consoles.
//! Buttons are sent a few frames ahead to give them time to arrive; a phone that keeps having to
//! wait asks the other to send them further ahead.
//!
//! Each phone shows, plays and saves its own console only. When the other phone goes, its console
//! goes, and this phone's carries on from where it is.
//!
//! What the app writes into this phone's memory (its memory search, cheat codes) is found before
//! each frame, taken back, and sent along with the buttons, so it lands in both copies at once.
//! Once a second the two phones compare what they have; should it ever differ, they start again
//! from each phone's own console.

use crate::machine::{Machine, MEMORY};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Infrared {
    /// A second console is on the other end.
    pub connected: bool,
    /// The port is switched on, and its lamp is lit.
    pub tx_on: bool,
    pub tx: bool,
    /// The receiver sees the other console's light.
    pub rx: bool,
}

impl Infrared {
    pub fn transmit(&mut self, on: bool, bit: bool) {
        self.tx_on = on;
        self.tx = on && bit;
    }

    pub fn receiving(&self) -> bool {
        self.connected && self.rx
    }

    /// Nobody there any more.
    pub fn alone(&mut self) {
        self.connected = false;
        self.rx = false;
    }
}

/// The cycles of one frame (the picture chip's 65 steps of 855), and of one in the console's own
/// timing, when either console is in it.
const FRAME: i64 = 65 * 855;
const FRAME_EXACT: i64 = 55_638;

/// Runs two consoles facing each other for one frame's time. `clocks` is how far past the last
/// frame's time each one is, kept from call to call. Always the one that is behind runs next, a
/// few cycles at a time, so each sees the other's light when it happens. The order of the two
/// matters: every phone must give them the same way round.
pub fn run_together(first: &mut Machine, second: &mut Machine, clocks: &mut [i64; 2]) {
    first.audio.samples.clear();
    second.audio.samples.clear();
    let frame = if first.exact() || second.exact() { FRAME_EXACT } else { FRAME };
    while clocks[0] < frame || clocks[1] < frame {
        if clocks[0] <= clocks[1] {
            first.see_light(second.ports.infrared.tx);
            clocks[0] += i64::from(first.slice());
        } else {
            second.see_light(first.ports.infrared.tx);
            clocks[1] += i64::from(second.slice());
        }
    }
    clocks[0] -= frame;
    clocks[1] -= frame;
}

/// What a player holds for a frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pad {
    pub held: u8,
    pub shake: bool,
}

/// One frame's input: the buttons, and the bytes the app wrote into memory.
#[derive(Clone, Debug, Default)]
struct Input {
    pad: Pad,
    writes: Vec<(u16, u8)>,
}

impl Input {
    fn give(&self, m: &mut Machine) {
        for &(at, v) in &self.writes {
            m.mem[usize::from(at)] = v;
        }
        m.set_buttons(self.pad.held, self.pad.shake);
    }
}

/// A console on its way to the other phone.
#[derive(Serialize, Deserialize)]
struct Console {
    machine: Machine,
    /// The cartridge's bytes its cheat codes have changed.
    cart: Vec<(u32, u8)>,
    /// It runs in the console's own timing, whatever this phone's is.
    exact: bool,
}

/// The blocks that cross. The second byte is always the meeting's number: phones that start
/// again count up, and anything from an earlier meeting is dropped.
const TAG_CONSOLE: u8 = b'S';
const TAG_INPUT: u8 = b'I';
const TAG_CHECK: u8 = b'H';
const TAG_EARLIER: u8 = b'E';
/// A console is sent in pieces this big, and is never bigger than `CONSOLE_MAX`.
const PIECE: usize = 16 * 1024;
const CONSOLE_MAX: usize = 256 * 1024;

/// How many frames ahead the buttons are sent, to start with and at most.
pub const AHEAD: u32 = 3;
pub const AHEAD_MAX: u32 = 12;
/// This many waits within `WAITS_OVER` frames, and the other phone is asked to send earlier.
const WAITS: u32 = 4;
const WAITS_OVER: u32 = 144;
/// The phones compare their consoles every so many frames.
const CHECK: u32 = 72;
/// Frames of the other phone's input held at most. It never has more to send than `AHEAD_MAX`
/// past a frame this phone has reached.
const INPUTS_MAX: usize = 64;

/// This phone's half of two consoles facing each other.
pub struct Phones {
    connected: bool,
    /// This phone hosted: its console is the first of the two, on both phones.
    host: bool,
    /// The number of this meeting, and whether this phone's console is still to be sent for it.
    meeting: u8,
    to_send: bool,
    other: Option<Machine>,
    /// The other console's pieces so far.
    pieces: Vec<u8>,
    clocks: [i64; 2],
    frame: u32,
    mine: VecDeque<Input>,
    theirs: VecDeque<Input>,
    /// This console's memory as the last frame left it, and what the app has written since that
    /// is still to be sent.
    memory: Vec<u8>,
    writes: BTreeMap<u16, u8>,
    ahead: u32,
    /// Set by the player: always this many frames ahead.
    fixed: Option<u32>,
    waiting: bool,
    waits: u32,
    waits_since: u32,
    my_checks: VecDeque<(u32, u64)>,
    their_checks: VecDeque<(u32, u64)>,
    checks: u32,
    mismatches: u32,
    inbox: VecDeque<Vec<u8>>,
    out: VecDeque<Vec<u8>>,
}

impl Default for Phones {
    fn default() -> Self {
        Self::new()
    }
}

impl Phones {
    /// Nobody there. `const` so the core can hold one from the start.
    pub const fn new() -> Phones {
        Phones {
            connected: false,
            host: false,
            meeting: 0,
            to_send: false,
            other: None,
            pieces: Vec::new(),
            clocks: [0; 2],
            frame: 0,
            mine: VecDeque::new(),
            theirs: VecDeque::new(),
            memory: Vec::new(),
            writes: BTreeMap::new(),
            ahead: AHEAD,
            fixed: None,
            waiting: false,
            waits: 0,
            waits_since: 0,
            my_checks: VecDeque::new(),
            their_checks: VecDeque::new(),
            checks: 0,
            mismatches: 0,
            inbox: VecDeque::new(),
            out: VecDeque::new(),
        }
    }

    pub fn connected(&self) -> bool {
        self.connected
    }

    /// How many frames ahead the buttons go: the player's choice, or `None` for as many as the
    /// connection turns out to need.
    pub fn set_ahead(&mut self, frames: Option<u32>) {
        self.fixed = frames.map(|f| f.min(AHEAD_MAX));
    }

    /// The app has joined this phone to another; exactly one of the two is the host.
    pub fn start(&mut self, host: bool) {
        *self = Phones { connected: true, host, to_send: true, fixed: self.fixed, ..Phones::new() };
    }

    /// The other phone has gone: this phone's console carries on by itself.
    pub fn stop(&mut self, m: &mut Machine) {
        self.leave();
        m.ports.infrared.alone();
    }

    /// The same, for a caller that has no console at hand; the console is told as it next runs.
    pub fn leave(&mut self) {
        *self = Phones { fixed: self.fixed, ..Phones::new() };
    }

    /// This phone's console was changed as a whole (a state loaded, a reset, other cheat codes):
    /// the phones meet again with it as it is.
    pub fn meet_again(&mut self) {
        if self.connected {
            self.new_meeting(self.meeting.wrapping_add(1));
        }
    }

    fn new_meeting(&mut self, number: u8) {
        self.meeting = number;
        self.to_send = true;
        self.other = None;
        self.pieces.clear();
        self.theirs.clear();
        self.their_checks.clear();
    }

    /// A block the app has carried over from the other phone; looked at before the next frame.
    pub fn deliver(&mut self, block: &[u8]) {
        if self.connected && block.len() >= 2 {
            self.inbox.push_back(block.to_vec());
        }
    }

    /// The next block for the app to carry to the other phone.
    pub fn take_out(&mut self) -> Option<Vec<u8>> {
        self.out.pop_front()
    }

    /// The other phone's console as it runs here.
    pub fn other_console(&self) -> Option<&Machine> {
        self.other.as_ref()
    }

    pub fn other_console_mut(&mut self) -> Option<&mut Machine> {
        self.other.as_mut()
    }

    /// Times the two phones have compared their consoles, and times they differed.
    pub fn checks(&self) -> u32 {
        self.checks
    }

    pub fn mismatches(&self) -> u32 {
        self.mismatches
    }

    /// Runs `m`, this phone's console, for a frame facing the other phone's. False when the frame
    /// has to wait: the other phone's console or its buttons are not here yet.
    pub fn advance(&mut self, m: &mut Machine, pad: Pad) -> bool {
        self.read_inbox(m);
        if self.to_send {
            self.send_console(m);
        }
        self.take_back_writes(m);
        let ahead = self.fixed.unwrap_or(self.ahead);
        while self.mine.len() <= ahead as usize {
            let input = Input { pad, writes: std::mem::take(&mut self.writes).into_iter().collect() };
            self.send_input(self.frame + self.mine.len() as u32, &input);
            self.mine.push_back(input);
        }
        let Some(other) = self.other.as_mut() else { return false };
        let Some(theirs) = self.theirs.pop_front() else {
            self.waited();
            return false;
        };
        self.waiting = false;
        let mine = self.mine.pop_front().unwrap_or_default();
        mine.give(m);
        theirs.give(other);
        if self.host {
            run_together(m, other, &mut self.clocks);
        } else {
            run_together(other, m, &mut self.clocks);
        }
        self.memory.copy_from_slice(&m.mem);
        self.frame += 1;
        if self.frame % CHECK == 0 {
            let sum = if self.host { fingerprint(m, other) } else { fingerprint(other, m) };
            self.my_checks.push_back((self.frame, sum));
            let mut block = vec![TAG_CHECK, self.meeting];
            block.extend_from_slice(&self.frame.to_le_bytes());
            block.extend_from_slice(&sum.to_le_bytes());
            self.out.push_back(block);
        }
        self.compare();
        true
    }

    /// The frame waits for the other phone. A connection that makes it do so often is given more
    /// room.
    fn waited(&mut self) {
        if self.waiting {
            return;
        }
        self.waiting = true;
        if self.frame.wrapping_sub(self.waits_since) > WAITS_OVER {
            self.waits_since = self.frame;
            self.waits = 0;
        }
        self.waits += 1;
        if self.waits >= WAITS {
            self.waits = 0;
            self.waits_since = self.frame;
            self.out.push_back(vec![TAG_EARLIER, self.meeting]);
        }
    }

    /// What the app wrote into this console's memory since the last frame, put back as it was
    /// and kept to be sent.
    fn take_back_writes(&mut self, m: &mut Machine) {
        if self.memory == m.mem {
            return;
        }
        for (at, (now, was)) in m.mem.iter_mut().zip(&self.memory).enumerate() {
            if now != was {
                self.writes.insert(at as u16, *now);
                *now = *was;
            }
        }
    }

    fn send_console(&mut self, m: &mut Machine) {
        self.to_send = false;
        m.ports.infrared.alone();
        m.ports.infrared.connected = true;
        self.memory = m.mem.clone();
        self.writes.clear();
        self.clocks = [0; 2];
        self.frame = 0;
        self.mine.clear();
        self.my_checks.clear();
        self.waiting = false;
        self.waits = 0;
        self.waits_since = 0;
        let console = Console { machine: m.clone(), cart: m.cheats.cart_changes(), exact: m.exact() };
        let Ok(bytes) = bincode::serialize(&console) else { return };
        for piece in bytes.chunks(PIECE) {
            let mut block = vec![TAG_CONSOLE, self.meeting];
            block.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
            block.extend_from_slice(piece);
            self.out.push_back(block);
        }
    }

    fn send_input(&mut self, frame: u32, input: &Input) {
        let mut block = vec![TAG_INPUT, self.meeting];
        block.extend_from_slice(&frame.to_le_bytes());
        block.extend_from_slice(&[input.pad.held, u8::from(input.pad.shake)]);
        for &(at, v) in &input.writes {
            block.extend_from_slice(&at.to_le_bytes());
            block.push(v);
        }
        self.out.push_back(block);
    }

    fn read_inbox(&mut self, m: &Machine) {
        while let Some(block) = self.inbox.pop_front() {
            let (tag, meeting, body) = (block[0], block[1], &block[2..]);
            // The other phone has started again: so does this one.
            if tag == TAG_CONSOLE && meeting != self.meeting && meeting.wrapping_sub(self.meeting) < 0x80 {
                self.new_meeting(meeting);
            }
            if meeting != self.meeting {
                continue;
            }
            match tag {
                TAG_CONSOLE => self.read_console(body, m),
                TAG_INPUT => self.read_input(body),
                TAG_CHECK => {
                    if let (Some(frame), Some(sum)) = (word(body, 0), body.get(4..12)) {
                        if self.their_checks.len() < INPUTS_MAX {
                            self.their_checks.push_back((frame, u64::from_le_bytes(sum.try_into().unwrap_or_default())));
                        }
                    }
                }
                TAG_EARLIER => self.ahead = (self.ahead + 1).min(AHEAD_MAX),
                _ => {}
            }
        }
    }

    fn read_console(&mut self, body: &[u8], m: &Machine) {
        let Some(whole) = word(body, 0).map(|n| n as usize) else { return };
        if self.other.is_some() || whole > CONSOLE_MAX || self.pieces.len() + body.len() - 4 > whole {
            return;
        }
        self.pieces.extend_from_slice(&body[4..]);
        if self.pieces.len() < whole {
            return;
        }
        let read = bincode::deserialize::<Console>(&std::mem::take(&mut self.pieces));
        let Ok(Console { machine: mut other, cart, exact }) = read else { return };
        if !other.consistent() || cart.iter().any(|&(at, _)| at as usize >= m.cart.len()) {
            return;
        }
        other.bios = m.bios.clone();
        // The same game, without this phone's cheat codes and with the other's.
        other.cart = m.cart.clone();
        m.cheats.clone().give_back(&mut other.cart);
        for (at, v) in cart {
            other.cart[at as usize] = v;
        }
        other.lcd_mode = m.lcd_mode;
        other.set_exact(exact);
        self.other = Some(other);
    }

    fn read_input(&mut self, body: &[u8]) {
        let (Some(frame), Some(&held), Some(&shake)) = (word(body, 0), body.get(4), body.get(5)) else { return };
        // They come in order, one for each frame. Anything else is not from this meeting.
        let expected = self.their_frame() + self.theirs.len() as u32;
        if frame != expected || self.theirs.len() >= INPUTS_MAX || (body.len() - 6) % 3 != 0 {
            return;
        }
        let writes: Vec<(u16, u8)> = body[6..].chunks_exact(3).map(|w| (u16::from_le_bytes([w[0], w[1]]), w[2])).collect();
        if writes.iter().any(|&(at, _)| usize::from(at) >= MEMORY) {
            return;
        }
        self.theirs.push_back(Input { pad: Pad { held, shake: shake != 0 }, writes });
    }

    /// The frame the first of the other phone's inputs held here is for. Until this phone's own
    /// console has been sent for this meeting, its frame count is still the last meeting's.
    fn their_frame(&self) -> u32 {
        if self.to_send {
            0
        } else {
            self.frame
        }
    }

    fn compare(&mut self) {
        while let (Some(&(frame, mine)), Some(&(other, theirs))) = (self.my_checks.front(), self.their_checks.front()) {
            if frame <= other {
                self.my_checks.pop_front();
            }
            if other <= frame {
                self.their_checks.pop_front();
            }
            if frame != other {
                continue;
            }
            self.checks += 1;
            if mine != theirs {
                self.mismatches += 1;
                self.meet_again();
                return;
            }
        }
    }
}

fn word(body: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(body.get(at..at + 4)?.try_into().ok()?))
}

/// The two consoles in one number: everything a game can tell, leaving out what each phone's own
/// settings change (the picture's fading, the speaker's tone).
fn fingerprint(first: &Machine, second: &Machine) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for m in [first, second] {
        let bytes = bincode::serialize(&(&m.cpu, &m.mem, &m.irq, &m.timers, &m.prc, &m.ports.eeprom)).unwrap_or_default();
        for b in bytes {
            h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
        }
    }
    h
}
