//! The Advance's link port, and the cable that carries it to other phones, up to four in all.
//!
//! Three of the port's modes go over the cable (GBATEK, "GBA Communication Ports"):
//! - **normal**, 8 or 32 bits: the console on its own clock drives the other, as on a Game Boy;
//! - **multi-player**, 16 bits: the parent (this phone when it hosted the session) starts every
//!   transfer, and each console ends up with everybody's words: the parent's in SIOMULTI0 and
//!   the children's in SIOMULTI1 to 3, in the order they joined (a player who is not there reads
//!   $FFFF).
//! UART mode and the general-purpose and JOY Bus modes are not carried; a transfer started in
//! them is left to the game, as before.
//!
//! The cable keeps the two ends in step the way the Game Boy one does (`crate::link`): the
//! driving console sends a **clock** with its word the moment its transfer starts, the other
//! console takes it and sends back an **answer** with its own word, and the driving console's
//! transfer stays open (busy) until that answer comes, however long the trip between the phones
//! takes, or gives up after [`ANSWER_FRAMES`] and reads all 1s, as with the cable pulled out. With
//! nothing plugged in at all, a transfer finishes after its own length reading all 1s, which is
//! what a game checking for a partner expects to see.
//!
//! Who is who, with more than one child: every phone that joins says **hello** with the number
//! the app gave it, and the parent answers all of them with the **roll**, which says who is
//! player 1, 2 and 3 and who has the port in multi-player mode (that is what a game sees as
//! everybody being ready). A child that leaves gives its place up, and so does one that misses
//! three words in a row; the others keep theirs. With two consoles a child has both words as
//! soon as the parent's arrives. With more, the parent gathers the children's answers and sends
//! everybody the **result**, and until it comes a child's port is busy, as on the real cable.

use std::collections::VecDeque;

use serde::{Deserialize, Serialize};

use super::bus::Bus;

/// The Advance's serial interrupt (IF bit 7).
pub const IRQ_SERIAL: u16 = 0x80;

/// What travels: a tag, the byte's number, the mode it was sent in, the word (little-endian).
pub const PACKET_LEN: usize = 7;
const TAG_CLOCK: u8 = b'c';
const TAG_ANSWER: u8 = b'a';
const TAG_RESULT: u8 = b'r';
const TAG_ROLL: u8 = b'p';
const TAG_HELLO: u8 = b'h';
/// The longest of them, a result.
const PACKET_MAX: usize = 10;
pub const ANSWER_FRAMES: u32 = 6;
const QUEUE_MAX: usize = 256;
/// Frames between two hellos of a phone that is not on the roll yet.
const HELLO_FRAMES: u32 = 30;
/// Words in a row a child may miss before its place is given up.
const MISSES_MAX: u8 = 3;

/// Port modes that go over the cable.
pub const MODE_NORMAL8: u8 = 0;
pub const MODE_NORMAL32: u8 = 1;
pub const MODE_MULTI: u8 = 2;

/// The port's side of a transfer. Not in a save state (a state loaded mid-transfer finishes that
/// transfer reading all 1s on its next line), so states from before it still load.
/// Cycles a multi-player word takes, at each baud rate (0 = 9600) and for one console or two.
/// Measured on a real console, the same numbers the other Advance emulators use.
const MULTI_CYCLES: [[u32; 4]; 4] = [
    [31976, 63427, 94884, 125829],
    [8378, 16241, 24104, 31457],
    [5750, 10998, 16241, 20972],
    [3140, 5755, 8376, 10486],
];

/// Cycles the port takes to show a word as finished beyond the bits themselves. The shift clock
/// is exact — 512 cycles for a byte at 256 KHz, 64 at 2 MHz, which is what the Advance's timing
/// test programs measure — and this is the last stage of the port handing the word over, which
/// those same programs pin to the cycle.
const SIO_LATENCY: u64 = 6;

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Sio {
    /// The cycle the transfer in progress has all its bits out (None: none in progress). The
    /// bit clock runs off the display timing, so this is an exact cycle, not a number of lines:
    /// an 8-bit word at 256 KHz is 512 cycles, at 2 MHz 64. Getting this exactly right is what
    /// the Advance's own timing test programs measure, to the cycle.
    due: Option<u64>,
    /// All bits are out and the transfer is held open for the partner's answer.
    waiting: bool,
    /// The answer, when it came before the bits were all out.
    early: Option<u32>,
    /// The app has a session with another phone going.
    pub connected: bool,
    /// This phone hosted that session, so it is the parent in multi-player mode.
    pub parent: bool,
    /// Words this console has put on the cable, as (mode, word), for the cable to carry over.
    pub out: VecDeque<(u8, u32)>,
    /// Which player this console is, how many there are, and whether they all have the port in
    /// multi-player mode. The cable says so before every frame.
    #[serde(skip)]
    pub player: u8,
    #[serde(skip)]
    pub players: u8,
    #[serde(skip)]
    pub all_ready: bool,
    /// Everybody's words, when they came before the bits were all out.
    #[serde(skip)]
    early_words: Option<[u16; 4]>,
    /// A child of three or more: its word has gone and the result has not come.
    #[serde(skip)]
    child_waiting: bool,
}

impl Bus {
    /// The port's mode, when it is one the cable carries.
    fn sio_mode(&self) -> Option<u8> {
        if self.io16(0x134) & 0x8000 != 0 {
            return None;
        }
        match (self.io16(0x128) >> 12) & 3 {
            0 => Some(MODE_NORMAL8),
            1 => Some(MODE_NORMAL32),
            2 => Some(MODE_MULTI),
            _ => None,
        }
    }

    pub(super) fn in_multi(&self) -> bool {
        self.sio_mode() == Some(MODE_MULTI)
    }

    /// The port's registers as a game reads them. A register the mode does not use reads zero,
    /// and so does a bit nothing is behind. Measured on a console with nothing plugged in: the
    /// mGBA suite's "SIO register R/W tests", where the port's lines are pulled high.
    pub(super) fn sio_read(&self, a: usize) -> u16 {
        let gpio = self.io16(0x134) & 0x8000 != 0;
        let uart = !gpio && (self.io16(0x128) >> 12) & 3 == 3;
        match a {
            0x120 | 0x122 if !matches!(self.sio_mode(), Some(MODE_NORMAL32 | MODE_MULTI)) => 0,
            0x124 | 0x126 if !self.in_multi() => 0,
            0x128 => {
                // On a cable, a console in multi-player mode finds its number in bits 4 and 5.
                let numbered = self.sio.connected && self.in_multi();
                self.siocnt_read() & if uart { 0x7FAF } else if numbered { 0x7FBF } else { 0x7F8F }
            }
            0x12A if uart => 0,
            0x134 => {
                let v = self.io16(a) & 0xC1FF;
                // Outside general-purpose mode the low four are the port's own lines
                // (SC, SD, SI, SO from the bottom).
                let lines = match self.sio_mode() {
                    Some(MODE_MULTI) if self.sio.connected => {
                        // SI is low on the parent, SD on everybody until they are all ready.
                        0x9 | if self.sio.all_ready { 2 } else { 0 } | if self.sio.parent { 0 } else { 4 }
                    }
                    Some(MODE_MULTI) => 0xF,
                    Some(_) => 0x5 | (self.io16(0x128) & 8),
                    None if uart => 0xF,
                    None if v & 0x4000 != 0 => 0xC,
                    None => v & 0xF,
                };
                (v & !0xF) | lines
            }
            0x140 | 0x158 | 0x120..=0x12B => self.io16(a),
            _ => 0,
        }
    }

    /// SIOCNT as a game reads it. In multi-player mode the console reports what is on the cable:
    /// SI low on the parent and high on a child, and SD high when every console there is ready.
    pub(super) fn siocnt_read(&self) -> u16 {
        let v = self.io16(0x128);
        if self.rfu.active && self.sio_mode() == Some(MODE_NORMAL32) {
            // The adapter's ready signal on SI, answering what the game puts on SO.
            let si = self.rfu.si(v & 0x08 != 0, v & 0x01 != 0);
            return (v & !0x04) | if si { 0x04 } else { 0 };
        }
        if !self.in_multi() {
            // SI is pulled high with nothing plugged in.
            return if self.sio.connected || self.gbp { v } else { v | 0x0004 };
        }
        // SD, and SI except on the parent. With no cable both are pulled high.
        let parent = self.sio.connected && self.sio.parent;
        let ready = !self.sio.connected || self.sio.all_ready;
        (v & !0x004C) | if parent { 0 } else { 4 } | if ready { 8 } else { 0 }
    }

    /// A write to SIOCNT that sets the start bit.
    pub(super) fn sio_start(&mut self) {
        let Some(mode) = self.sio_mode() else { return };
        let cnt = self.io16(0x128);
        let drives = match mode {
            MODE_MULTI => self.sio.parent || !self.sio.connected,
            _ => cnt & 1 != 0,
        };
        if self.rfu.active && mode == MODE_NORMAL32 {
            // The Wireless Adapter: the game's word goes to it and its answer comes back once
            // the bits have gone; or, on the adapter's clock, the game waits for an event.
            if drives {
                let word = self.sio_word(mode);
                let parent = self.sio.parent;
                self.sio.waiting = false;
                self.sio.early = Some(self.rfu.exchange(word, parent));
                self.sio.due = Some(self.now() + u64::from(self.sio_cycles(mode, cnt)) + SIO_LATENCY);
            } else {
                self.rfu_clock_in();
            }
            return;
        }
        if !drives {
            // On the other console's clock: armed, waiting to be clocked (normal mode). A child
            // in multi-player mode cannot start a transfer at all.
            if mode == MODE_MULTI && !self.sio.child_waiting {
                self.set_io16(0x128, cnt & !0x80);
            }
            return;
        }
        self.sio.waiting = false;
        self.sio.early = None;
        self.sio.early_words = None;
        self.sio.due = Some(self.now() + u64::from(self.sio_cycles(mode, cnt)) + SIO_LATENCY);
        if self.sio.connected && self.sio.out.len() < QUEUE_MAX {
            let word = self.sio_word(mode);
            self.sio.out.push_back((mode, word));
        }
    }

    /// How many cycles a transfer takes: 8 or 32 bits at 256 KHz or 2 MHz, or a multi-player
    /// word (18 bits a console) at its baud rate.
    fn sio_cycles(&self, mode: u8, cnt: u16) -> u32 {
        match mode {
            MODE_MULTI => {
                let baud = usize::from(cnt & 3);
                let others = if self.sio.connected { usize::from(self.sio.players.clamp(2, 4)) - 1 } else { 0 };
                MULTI_CYCLES[baud][others]
            }
            _ => {
                let bits = if mode == MODE_NORMAL32 { 32 } else { 8 };
                bits * 16_777_216 / if cnt & 2 != 0 { 2_048 } else { 256 } / 1024
            }
        }
    }

    /// The word this console sends in `mode`.
    fn sio_word(&self, mode: u8) -> u32 {
        match mode {
            MODE_NORMAL8 => u32::from(self.io[0x12A]),
            MODE_NORMAL32 => u32::from(self.io16(0x120)) | u32::from(self.io16(0x122)) << 16,
            _ => u32::from(self.io16(0x12A)),
        }
    }

    /// The adapter clocks an event into a game waiting on its clock, if it has one.
    fn rfu_clock_in(&mut self) {
        let cnt = self.io16(0x128);
        if cnt & 0x81 != 0x80 || self.sio_mode() != Some(MODE_NORMAL32) || !self.rfu.has_event() {
            return;
        }
        let Some(event) = self.rfu.clock_out() else { return };
        self.rfu.game_word = self.sio_word(MODE_NORMAL32);
        self.set_io16(0x120, event as u16);
        self.set_io16(0x122, (event >> 16) as u16);
        self.sio_done();
    }

    /// Once a line: the transfer in progress gets its bits out (a single transfer can finish
    /// part way through a line, so this is only a fallback for callers that tick by line; the
    /// clock itself calls `sio_tick`).
    pub(super) fn sio_line(&mut self) {
        if self.rfu.active {
            self.rfu_clock_in();
        }
        self.sio_tick();
    }

    /// The transfer in progress, if its bits are all out by now: what comes back goes where the
    /// mode puts it. Reads the clock rather than counting lines, so a word ends on the exact
    /// cycle the link port ends it on the real console.
    pub(super) fn sio_tick(&mut self) {
        let Some(due) = self.sio.due else { return };
        if self.now() < due {
            return;
        }
        self.sio.due = None;
        if let Some(words) = self.sio.early_words.take() {
            self.sio_finish_multi(words);
        } else if let Some(word) = self.sio.early.take() {
            self.sio_finish(word);
        } else if self.sio.connected {
            self.sio.waiting = true;
        } else {
            self.sio_finish(0xFFFF_FFFF);
        }
    }

    /// Cycles until the transfer in progress ends, if one is running: a halted machine wakes
    /// for it instead of jumping past it.
    pub(super) fn cycles_to_sio(&self) -> Option<u64> {
        self.sio.due.map(|due| due.saturating_sub(self.now()))
    }

    /// The driving console's transfer is over: what came back goes where the mode puts it, the
    /// busy bit falls and the interrupt is asked for.
    fn sio_finish(&mut self, theirs: u32) {
        self.sio.due = None;
        self.sio.waiting = false;
        self.sio.early = None;
        let Some(mode) = self.sio_mode() else { return };
        match mode {
            MODE_NORMAL8 => self.io[0x12A] = theirs as u8,
            MODE_NORMAL32 => {
                self.set_io16(0x120, theirs as u16);
                self.set_io16(0x122, (theirs >> 16) as u16);
            }
            _ => {
                let mine = self.io16(0x12A);
                self.sio_multi([mine, theirs as u16, 0xFFFF, 0xFFFF]);
            }
        }
        self.sio_done();
    }

    fn sio_finish_multi(&mut self, words: [u16; 4]) {
        self.sio.due = None;
        self.sio.waiting = false;
        self.sio.child_waiting = false;
        self.sio.early = None;
        if self.in_multi() {
            self.sio_multi(words);
            self.sio_done();
        }
    }

    /// SIOMULTI0-3 after a multi-player word, and this console's number.
    fn sio_multi(&mut self, words: [u16; 4]) {
        for (i, w) in words.into_iter().enumerate() {
            self.set_io16(0x120 + 2 * i, w);
        }
        let cnt = self.io16(0x128);
        let player = if self.sio.connected { u16::from(self.sio.player & 3) } else { 0 };
        self.set_io16(0x128, (cnt & !0x0030) | player << 4);
    }

    fn sio_done(&mut self) {
        let cnt = self.io16(0x128);
        self.set_io16(0x128, cnt & !0x80);
        if cnt & 0x4000 != 0 {
            self.request_irq(IRQ_SERIAL);
        }
    }

    /// The partner drove the cable with `word` in `mode`. Returns this console's word when it was
    /// set to take one (armed on the other console's clock in normal mode, or any child in
    /// multi-player mode), and nothing otherwise, leaving the game's own registers alone.
    pub fn sio_clock(&mut self, mode: u8, word: u32) -> Option<u32> {
        if self.sio_mode() != Some(mode) {
            return None;
        }
        let cnt = self.io16(0x128);
        match mode {
            MODE_MULTI => {
                if self.sio.parent {
                    return None;
                }
                let mine = self.io16(0x12A);
                if self.sio.players > 2 {
                    self.sio.child_waiting = true;
                    self.set_io16(0x128, cnt | 0x80);
                } else {
                    self.sio_multi([word as u16, mine, 0xFFFF, 0xFFFF]);
                    self.sio_done();
                }
                Some(u32::from(mine))
            }
            _ => {
                if cnt & 0x81 != 0x80 {
                    return None;
                }
                let mine = self.sio_word(mode);
                match mode {
                    MODE_NORMAL8 => self.io[0x12A] = word as u8,
                    _ => {
                        self.set_io16(0x120, word as u16);
                        self.set_io16(0x122, (word >> 16) as u16);
                    }
                }
                self.sio_done();
                Some(mine)
            }
        }
    }

    /// The partner's answer to a word this console clocked out. Ignored when no transfer of
    /// this console's is open, so a late answer cannot land in the next one.
    pub fn sio_answer(&mut self, word: u32) {
        if self.sio.waiting {
            self.sio_finish(word);
        } else if self.sio.due.is_some() {
            self.sio.early = Some(word);
        }
    }

    /// Everybody's words, for the parent's open transfer or a child waiting for them.
    pub fn sio_result(&mut self, words: [u16; 4]) {
        if self.sio.waiting || self.sio.child_waiting {
            self.sio_finish_multi(words);
        } else if self.sio.due.is_some() {
            self.sio.early_words = Some(words);
        }
    }

    /// No answer is coming: the transfer finishes reading all 1s.
    pub fn sio_give_up(&mut self) {
        if self.sio.waiting {
            self.sio_finish(0xFFFF_FFFF);
        }
        if self.sio.child_waiting {
            self.sio_finish_multi([0xFFFF; 4]);
        }
    }

    /// A transfer is open: shifting, or waiting for the others.
    pub fn sio_busy(&self) -> bool {
        self.sio.due.is_some() || self.sio.waiting || self.sio.child_waiting
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Packet {
    /// `from` (a player) drove the cable in `mode` and sent `word`.
    Clock { seq: u8, mode: u8, from: u8, word: u32 },
    Answer { seq: u8, from: u8, word: u32 },
    /// Everybody's words, from the parent, when there are more than two.
    Result { seq: u8, words: [u16; 4] },
    /// Players 1 to 3 by the app's numbers (0: nobody), and who is ready, a bit each.
    Roll { phones: [u16; 3], ready: u8 },
    /// A phone that has joined, or whose port has changed mode.
    Hello { phone: u16, ready: bool },
}

impl Packet {
    pub fn encode(&self) -> Vec<u8> {
        let word = |tag: u8, seq: u8, third: u8, word: u32| {
            let w = word.to_le_bytes();
            vec![tag, seq, third, w[0], w[1], w[2], w[3]]
        };
        match *self {
            Packet::Clock { seq, mode, from, word: w } => word(TAG_CLOCK, seq, mode | from << 4, w),
            Packet::Answer { seq, from, word: w } => word(TAG_ANSWER, seq, from, w),
            Packet::Result { seq, words } => {
                [TAG_RESULT, seq].into_iter().chain(words.iter().flat_map(|w| w.to_le_bytes())).collect()
            }
            Packet::Roll { phones, ready } => {
                [TAG_ROLL, ready].into_iter().chain(phones.iter().flat_map(|p| p.to_le_bytes())).collect()
            }
            Packet::Hello { phone, ready } => {
                let [low, high] = phone.to_le_bytes();
                vec![TAG_HELLO, u8::from(ready), low, high]
            }
        }
    }

    /// Anything that is not exactly one of these is not ours (a Game Boy cable's packets
    /// included).
    pub fn decode(bytes: &[u8]) -> Option<Packet> {
        let half = |i: usize| u16::from_le_bytes([bytes[i], bytes[i + 1]]);
        match (*bytes.first()?, bytes.len()) {
            (TAG_CLOCK, PACKET_LEN) if bytes[2] & 0xF <= MODE_MULTI && bytes[2] >> 4 < 4 => {
                Some(Packet::Clock { seq: bytes[1], mode: bytes[2] & 0xF, from: bytes[2] >> 4, word: u32::from(half(3)) | u32::from(half(5)) << 16 })
            }
            (TAG_ANSWER, PACKET_LEN) if bytes[2] < 4 => {
                Some(Packet::Answer { seq: bytes[1], from: bytes[2], word: u32::from(half(3)) | u32::from(half(5)) << 16 })
            }
            (TAG_RESULT, PACKET_MAX) => Some(Packet::Result { seq: bytes[1], words: [half(2), half(4), half(6), half(8)] }),
            (TAG_ROLL, 8) => Some(Packet::Roll { phones: [half(2), half(4), half(6)], ready: bytes[1] & 0xF }),
            (TAG_HELLO, 4) => Some(Packet::Hello { phone: half(2), ready: bytes[1] & 1 != 0 }),
            _ => None,
        }
    }
}

/// A word this end has sent and wants answers to.
struct Asked {
    seq: u8,
    mode: u8,
    /// Everybody's words as they come in, and whose are still missing, a bit each.
    words: [u16; 4],
    missing: u8,
    /// There were more than two players when it went.
    share: bool,
}

/// This phone's end of the Advance cable.
pub struct Cable {
    pub connected: bool,
    /// The app's number for this phone. The one that hosted the session is 0, and is the parent
    /// in multi-player mode.
    phone: u16,
    /// Who is player 1, 2 and 3 (0: nobody), and who is ready.
    phones: [u16; 3],
    ready: u8,
    /// Words in a row each of them has missed.
    misses: [u8; 3],
    /// The parent has a new roll to send.
    roll_changed: bool,
    /// What this phone last said about being ready, and frames until it says hello again.
    said_ready: bool,
    hello_in: u32,
    out: VecDeque<Vec<u8>>,
    inbox: VecDeque<Packet>,
    /// The Wireless Adapter's radio messages each way (`rfu.rs`), which share the cable.
    radio_in: VecDeque<Vec<u8>>,
    next_seq: u8,
    asked: Option<Asked>,
    waited: u32,
    /// Frames a child has waited for a result.
    child_waited: u32,
}

impl Default for Cable {
    fn default() -> Cable {
        Cable::new()
    }
}

impl Cable {
    pub const fn new() -> Cable {
        Cable {
            connected: false, phone: 0, phones: [0; 3], ready: 0, misses: [0; 3], roll_changed: false, said_ready: false,
            hello_in: 0, out: VecDeque::new(), inbox: VecDeque::new(), radio_in: VecDeque::new(), next_seq: 0, asked: None,
            waited: 0, child_waited: 0,
        }
    }

    /// The app has joined this phone to others, under this number.
    pub fn start(&mut self, phone: u16) {
        *self = Cable { connected: true, phone, ..Cable::new() };
    }

    pub fn stop(&mut self) {
        *self = Cable::new();
    }

    /// The app says a phone has left. The others keep their places.
    pub fn gone(&mut self, phone: u16) {
        if self.parent() && phone != 0 {
            for i in 0..3 {
                if self.phones[i] == phone {
                    self.drop_player(i);
                }
            }
        }
    }

    fn drop_player(&mut self, i: usize) {
        self.phones[i] = 0;
        self.misses[i] = 0;
        self.ready &= !(2 << i);
        self.roll_changed = true;
        if let Some(a) = self.asked.as_mut() {
            a.missing &= !(2 << i);
        }
    }

    fn parent(&self) -> bool {
        self.phone == 0
    }

    /// Which player this phone is, once the parent has said.
    pub fn player(&self) -> Option<u8> {
        if self.parent() {
            return Some(0);
        }
        self.phones.iter().position(|p| *p == self.phone).map(|i| i as u8 + 1)
    }

    /// The players there are, a bit each.
    fn there(&self) -> u8 {
        (0..3).filter(|i| self.phones[*i] != 0).fold(1, |v, i| v | 2 << i)
    }

    /// Before a frame: who has come by now, and what this console's port has plugged in.
    pub fn attach(&mut self, bus: &mut Bus) {
        while let Some(p @ (Packet::Hello { .. } | Packet::Roll { .. })) = self.inbox.front().copied() {
            self.inbox.pop_front();
            self.take(p, bus);
        }
        self.plug(bus);
    }

    fn plug(&self, bus: &mut Bus) {
        let there = self.there();
        let sio = &mut bus.sio;
        // A parent nobody has joined yet, and a child without a place, have nothing plugged in.
        sio.connected = self.connected && there != 1 && self.player().is_some();
        sio.parent = self.connected && self.parent();
        sio.player = self.player().unwrap_or(0);
        sio.players = there.count_ones() as u8;
        sio.all_ready = self.ready & there == there;
    }

    pub fn deliver(&mut self, bytes: &[u8]) {
        if bytes.first() == Some(&super::rfu::RADIO_TAG) {
            if self.radio_in.len() < QUEUE_MAX {
                self.radio_in.push_back(bytes.to_vec());
            }
            return;
        }
        if let Some(p) = Packet::decode(bytes) {
            if self.inbox.len() < QUEUE_MAX {
                self.inbox.push_back(p);
            }
        }
    }

    pub fn take_out(&mut self) -> Option<Vec<u8>> {
        self.out.pop_front()
    }

    fn send(&mut self, p: Packet) {
        if self.out.len() < QUEUE_MAX {
            self.out.push_back(p.encode());
        }
    }

    /// One frame's worth of cable, as `crate::link::Cable::pump`.
    pub fn pump(&mut self, bus: &mut Bus) {
        self.attach(bus);
        if bus.rfu.active {
            bus.rfu.frame();
            while let Some(m) = self.radio_in.pop_front() {
                bus.rfu.hear(&m);
            }
            // With no second phone the radio has nobody to talk to, and its messages go nowhere.
            while let Some(m) = bus.rfu.radio_out.pop_front() {
                if self.connected && self.out.len() < QUEUE_MAX {
                    self.out.push_back(m);
                }
            }
        }
        if !self.connected {
            bus.sio_give_up();
            bus.sio.out.clear();
            return;
        }
        self.say_hello(bus);
        let mut ended = false;
        while let Some(p) = self.inbox.front().copied() {
            // A child's game puts its next word up when the last one ends, so it gets its turn
            // before the next one is taken.
            if ended && matches!(p, Packet::Clock { .. }) {
                break;
            }
            self.inbox.pop_front();
            ended |= self.take(p, bus);
        }
        self.call_roll(bus);
        while let Some((mode, word)) = bus.sio.out.pop_front() {
            let (seq, from) = (self.next_seq, self.player().unwrap_or(0));
            self.next_seq = self.next_seq.wrapping_add(1);
            self.send(Packet::Clock { seq, mode, from, word });
            let mut words = [0xFFFF; 4];
            words[0] = word as u16;
            // One word at a time in the normal modes, to the console at the other end.
            let there = self.there();
            let missing = if mode == MODE_MULTI { there & !1 } else { 1 << (from ^ 1) };
            self.asked = Some(Asked { seq, mode, words, missing, share: there.count_ones() > 2 });
            self.waited = 0;
        }
        if self.asked.is_some() {
            self.waited += 1;
            if self.waited > ANSWER_FRAMES {
                self.give_up(bus);
            }
        }
        // The parent has gone quiet with this child's port held.
        if bus.sio.child_waiting {
            self.child_waited += 1;
            if self.child_waited > 2 * ANSWER_FRAMES {
                bus.sio_give_up();
            }
        } else {
            self.child_waited = 0;
        }
    }

    fn say_hello(&mut self, bus: &Bus) {
        if self.parent() {
            return;
        }
        let ready = bus.in_multi();
        self.hello_in = self.hello_in.saturating_sub(1);
        if ready != self.said_ready || (self.player().is_none() && self.hello_in == 0) {
            self.said_ready = ready;
            self.hello_in = HELLO_FRAMES;
            self.send(Packet::Hello { phone: self.phone, ready });
        }
    }

    /// The parent tells everybody who is there when that has changed.
    fn call_roll(&mut self, bus: &mut Bus) {
        if !self.parent() {
            return;
        }
        let ready = self.ready & !1 | u8::from(bus.in_multi());
        if ready != self.ready || self.roll_changed {
            self.ready = ready;
            self.roll_changed = false;
            self.send(Packet::Roll { phones: self.phones, ready });
            self.plug(bus);
        }
    }

    /// Something that came over the cable. True when it ended a transfer of this console's.
    fn take(&mut self, p: Packet, bus: &mut Bus) -> bool {
        match p {
            Packet::Clock { seq, mode, from, word } => {
                let Some(me) = self.player() else { return false };
                // The normal modes join two consoles, the first two.
                let mine = if mode == MODE_MULTI { me != 0 && from == 0 } else { me < 2 && from == me ^ 1 };
                if mine {
                    let word = bus.sio_clock(mode, word).unwrap_or(match mode {
                        MODE_NORMAL8 => 0xFF,
                        MODE_MULTI => 0xFFFF,
                        _ => 0xFFFF_FFFF,
                    });
                    self.send(Packet::Answer { seq, from: me, word });
                    return !bus.sio.child_waiting;
                }
            }
            Packet::Answer { seq, from, word } => {
                let Some(a) = self.asked.as_mut().filter(|a| a.seq == seq && a.missing >> from & 1 != 0) else { return false };
                a.missing &= !(1 << from);
                a.words[usize::from(from)] = word as u16;
                if let 1..=3 = from {
                    self.misses[usize::from(from) - 1] = 0;
                }
                if a.mode != MODE_MULTI {
                    self.asked = None;
                    bus.sio_answer(word);
                } else if a.missing == 0 {
                    self.finish(bus);
                }
                return self.asked.is_none();
            }
            Packet::Result { words, .. } => {
                bus.sio_result(words);
                return true;
            }
            Packet::Roll { phones, ready } => {
                if !self.parent() {
                    (self.phones, self.ready) = (phones, ready);
                    self.plug(bus);
                }
            }
            Packet::Hello { phone, ready } => {
                if self.parent() && phone != 0 {
                    let place = |p: u16| self.phones.iter().position(|q| *q == p);
                    if let Some(i) = place(phone).or_else(|| place(0)) {
                        self.phones[i] = phone;
                        self.ready = self.ready & !(2 << i) | u8::from(ready) << (i + 1);
                        self.roll_changed = true;
                    }
                }
            }
        }
        false
    }

    /// Everybody who is going to has answered the parent's word.
    fn finish(&mut self, bus: &mut Bus) {
        if let Some(a) = self.asked.take() {
            if a.share {
                self.send(Packet::Result { seq: a.seq, words: a.words });
            }
            bus.sio_result(a.words);
        }
    }

    /// Somebody has not answered in time.
    fn give_up(&mut self, bus: &mut Bus) {
        self.waited = 0;
        let Some(a) = &self.asked else { return };
        if a.mode != MODE_MULTI {
            self.asked = None;
            bus.sio_give_up();
            return;
        }
        let missing = a.missing;
        for i in 0..3 {
            if missing & 2 << i != 0 {
                self.misses[i] += 1;
                if self.misses[i] >= MISSES_MAX {
                    self.drop_player(i);
                }
            }
        }
        self.finish(bus);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bus() -> Bus {
        Bus::new(vec![0; 0x200])
    }

    /// Runs `n` scanlines of the machine's own clock, which is what a transfer's length is
    /// measured against.
    fn lines(b: &mut Bus, n: u32) {
        for _ in 0..n {
            b.idle(super::super::bus::LINE);
            b.run_pending();
        }
    }

    /// Carries everything both ways, as the app's session does, and gives both a frame of cable.
    fn carry(a: (&mut Cable, &mut Bus), b: (&mut Cable, &mut Bus)) {
        let (ca, ba) = a;
        let (cb, bb) = b;
        while let Some(p) = ca.take_out() {
            cb.deliver(&p);
        }
        while let Some(p) = cb.take_out() {
            ca.deliver(&p);
        }
        ca.pump(ba);
        cb.pump(bb);
    }

    fn pair() -> ((Cable, Bus), (Cable, Bus)) {
        let (mut ca, mut cb) = (Cable::new(), Cable::new());
        ca.start(0);
        cb.start(1);
        let (mut a, mut b) = (bus(), bus());
        for _ in 0..3 {
            carry((&mut ca, &mut a), (&mut cb, &mut b));
        }
        ((ca, a), (cb, b))
    }

    #[test]
    fn a_packet_survives_the_trip_and_rubbish_is_refused() {
        for p in [
            Packet::Clock { seq: 3, mode: MODE_MULTI, from: 0, word: 0x1234 },
            Packet::Answer { seq: 255, from: 3, word: 0xDEAD_BEEF },
            Packet::Result { seq: 9, words: [1, 2, 3, 0xFFFF] },
            Packet::Roll { phones: [1, 0, 0x1234], ready: 0xB },
            Packet::Hello { phone: 0x1234, ready: true },
        ] {
            assert_eq!(Packet::decode(&p.encode()), Some(p));
        }
        assert_eq!(Packet::decode(&[b'C', 0, 0x55]), None, "a Game Boy cable's packet");
        assert_eq!(Packet::decode(&[b'c', 0, 3, 0, 0, 0, 0]), None, "a mode the cable does not carry");
        assert_eq!(Packet::decode(&[]), None);
    }

    /// Multi-player: the parent starts, both end up with both words, and both get the interrupt.
    #[test]
    fn two_advances_swap_words_in_multi_player_mode() {
        let ((mut ca, mut a), (mut cb, mut b)) = pair();
        for x in [&mut a, &mut b] {
            x.io_write16(0x134, 0);
            x.io_write16(0x128, 0x6003); // multi-player, 115200 baud, interrupt on
            x.set_io16(0x202, 0);
        }
        assert_eq!(a.siocnt_read() & 0x0C, 0, "parent: SI low, and SD until everybody is ready");
        for _ in 0..3 {
            carry((&mut ca, &mut a), (&mut cb, &mut b));
        }
        assert_eq!(a.siocnt_read() & 0x0C, 0x08, "parent: SI low, SD high");
        assert_eq!(b.siocnt_read() & 0x0C, 0x0C, "child: SI high");
        a.io_write16(0x12A, 0xAAAA);
        b.io_write16(0x12A, 0xBBBB);
        a.io_write16(0x128, 0x6083);
        assert!(a.sio_busy());
        lines(&mut a, 10);
        assert!(a.sio_busy(), "waiting for the other phone");
        for _ in 0..3 {
            carry((&mut ca, &mut a), (&mut cb, &mut b));
        }
        for (name, x, id) in [("parent", &a, 0), ("child", &b, 1)] {
            assert_eq!((x.io16(0x120), x.io16(0x122), x.io16(0x124), x.io16(0x126)), (0xAAAA, 0xBBBB, 0xFFFF, 0xFFFF), "{name}");
            assert_eq!(x.io16(0x128) & 0x80, 0, "{name}: no longer busy");
            assert_eq!((x.io16(0x128) >> 4) & 3, id, "{name}: its player number");
            assert_ne!(x.io16(0x202) & IRQ_SERIAL, 0, "{name}: interrupt");
        }
        assert!(!a.sio_busy());
    }

    /// Normal 32-bit mode: the console on its own clock drives the other, as on a Game Boy.
    #[test]
    fn normal_mode_drives_the_other_console() {
        let ((mut ca, mut a), (mut cb, mut b)) = pair();
        for x in [&mut a, &mut b] {
            x.io_write16(0x134, 0);
        }
        b.io_write16(0x120, 0x2222);
        b.io_write16(0x122, 0x2222);
        b.io_write16(0x128, 0x1080); // 32-bit, the other console's clock, start: armed
        a.io_write16(0x120, 0x1111);
        a.io_write16(0x122, 0x1111);
        a.io_write16(0x128, 0x1081); // 32-bit, own clock, start
        lines(&mut a, 3);
        for _ in 0..3 {
            carry((&mut ca, &mut a), (&mut cb, &mut b));
        }
        assert_eq!((a.io16(0x120), a.io16(0x122)), (0x2222, 0x2222));
        assert_eq!((b.io16(0x120), b.io16(0x122)), (0x1111, 0x1111));
        assert_eq!((a.io16(0x128) & 0x80, b.io16(0x128) & 0x80), (0, 0));
    }

    /// With nothing plugged in, a transfer finishes on its own reading all 1s, instead of
    /// staying busy for ever.
    #[test]
    fn a_lone_console_reads_all_ones() {
        let mut a = bus();
        a.io_write16(0x134, 0);
        a.io_write16(0x12A, 0x1234);
        a.io_write16(0x128, 0x2083);
        assert_eq!(a.siocnt_read() & 0x0C, 0x0C, "no partner: both lines pulled high");
        lines(&mut a, 255);
        assert_eq!(a.io16(0x128) & 0x80, 0);
        assert_eq!((a.io16(0x120), a.io16(0x122)), (0x1234, 0xFFFF));
    }

    #[test]
    fn a_partner_that_stops_answering_is_given_up_on() {
        let ((mut ca, mut a), _) = pair();
        a.io_write16(0x134, 0);
        a.io_write16(0x128, 0x2083);
        lines(&mut a, 255);
        for _ in 0..ANSWER_FRAMES {
            ca.pump(&mut a);
            assert!(a.sio_busy());
        }
        ca.pump(&mut a);
        assert!(!a.sio_busy());
        assert_eq!(a.io16(0x122), 0xFFFF);
    }
}
