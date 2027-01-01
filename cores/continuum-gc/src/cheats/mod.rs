//! Cheat codes, as people share them for the GameCube:
//!
//! - **Gecko codes** (`04123456 00000063`, any number of lines): gecko.rs.
//! - **Action Replay codes**, as printed (`ABCD-EFGH-JKLMN`) or already turned into plain numbers
//!   (`04123456 00000063` again): action_replay.rs.
//! - **`80123456:63`** (or `=`): a plain address and a value of 1, 2 or 4 bytes, both in hex. It is
//!   written again before every picture. **`80123456?05:63`** only while the memory there holds 05.
//!
//! The app hands a code over as one line of text, so lines may be joined by spaces, `+` or line
//! breaks. Plain numbers are read as Gecko codes, unless they can't be: then they are Action
//! Replay's. The few that could be either can be settled with `AR:` or `Gecko:` in front.
//!
//! A code that is not understood whole does nothing: half a code could do anything.
//!
//! Codes run just before each picture (`Machine::run_one_field`). What they changed in the game's
//! program is put back when they are switched off; what they changed in its data is not (the
//! lives you have stay the lives you have), as on the real devices.

pub mod action_replay;
pub mod gecko;

use crate::bus::Bus;
use crate::cpu::Cpu;
use crate::hw::{Hw, MEM1_SIZE};
use std::collections::BTreeMap;

/// One line of a Gecko or Action Replay code.
pub type Line = (u32, u32);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plain {
    pub addr: u32,
    /// 1, 2 or 4 bytes.
    pub size: u32,
    pub value: u32,
    /// Only while the memory there holds this.
    pub compare: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Code {
    Plain(Vec<Plain>),
    Gecko(Vec<Line>),
    ActionReplay(Vec<Line>),
}

/// Main memory at an address as a program has it, cached or not (0x80000000 and 0xC0000000):
/// where `n` bytes there are in it.
fn place(addr: u32, n: u32) -> Option<u32> {
    let pa = addr & 0x0FFF_FFFF;
    (matches!(addr >> 28, 0x8 | 0xC) && (pa + n) as usize <= MEM1_SIZE).then_some(pa)
}

fn hex(s: &str) -> Option<u32> {
    let plain = (1..=8).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_hexdigit());
    plain.then(|| u32::from_str_radix(s, 16).ok()).flatten()
}

/// `80123456:63`, `80123456?05:0063`.
fn plain(token: &str) -> Option<Plain> {
    let (at, value) = token.split_once([':', '='])?;
    let (at, compare) = match at.split_once('?') {
        Some((a, c)) => (a, Some(hex(c)?)),
        None => (at, None),
    };
    let bare = |s: &str| s.strip_prefix("0X").map(str::to_owned).unwrap_or(s.to_owned());
    let (at, value) = (bare(at.trim_start_matches('$')), bare(value));
    let size = match value.len() {
        1 | 2 => 1,
        3 | 4 => 2,
        _ => 4,
    };
    let (mut addr, value) = (hex(&at)?, hex(&value)?);
    if addr >> 28 == 0 {
        addr |= 0x8000_0000;
    }
    place(addr, size)?;
    Some(Plain { addr, size, value, compare })
}

/// Reads a code as typed. None when any of it is not understood.
pub fn parse(text: &str) -> Option<Code> {
    let text = text.trim().to_ascii_uppercase();
    let (mut text, mut kind) = (text.as_str(), None);
    for (name, k) in [("AR:", 'A'), ("ACTION REPLAY:", 'A'), ("GECKO:", 'G')] {
        if let Some(rest) = text.strip_prefix(name) {
            (text, kind) = (rest, Some(k));
        }
    }
    let tokens: Vec<&str> = text.split(|c: char| c.is_whitespace() || matches!(c, '+' | ',' | ';')).filter(|t| !t.is_empty()).collect();
    if tokens.is_empty() {
        return None;
    }
    if kind.is_none() && tokens.iter().any(|t| t.contains([':', '='])) {
        return tokens.iter().map(|t| plain(t)).collect::<Option<Vec<_>>>().map(Code::Plain);
    }
    if kind != Some('G') {
        if let Some(letters) = tokens.iter().map(|t| action_replay::letters(t)).collect::<Option<Vec<_>>>() {
            return action_replay::decrypt(&letters).map(Code::ActionReplay);
        }
    }
    let mut words = Vec::new();
    for t in tokens {
        match t.len() {
            8 => words.push(hex(t)?),
            16 if t.is_ascii() => words.extend([hex(&t[..8])?, hex(&t[8..])?]),
            _ => return None,
        }
    }
    if words.len() % 2 != 0 {
        return None;
    }
    let lines: Vec<Line> = words.chunks(2).map(|w| (w[0], w[1])).collect();
    match kind {
        Some('A') => Some(Code::ActionReplay(lines)),
        Some(_) => Some(Code::Gecko(lines)),
        None if gecko::reads_as_gecko(&lines) => Some(Code::Gecko(lines)),
        None => Some(Code::ActionReplay(lines)),
    }
}

/// A word a code changed: what was there, what the code put there, and whether it is a hook (it
/// leads into the code list, so it must never outlive it).
#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
struct Changed {
    own: u32,
    put: u32,
    hook: bool,
}

/// How many changed words are remembered: a code that goes on to change more is filling data.
const MOST_CHANGED: usize = 8192;

/// What the codes changed, by physical address.
#[derive(Default)]
struct Changes(BTreeMap<u32, Changed>);

/// The game's memory as the codes see it: what isn't main memory reads 0 and ignores writes.
struct Memory<'a> {
    hw: &'a mut Hw,
    changes: &'a mut Changes,
}

impl Memory<'_> {
    fn read(&mut self, addr: u32, n: u32) -> u32 {
        let Some(pa) = place(addr, n) else { return 0 };
        self.hw.mem1[pa as usize..(pa + n) as usize].iter().fold(0, |v, b| v << 8 | *b as u32)
    }

    fn write(&mut self, addr: u32, n: u32, v: u32) {
        self.put(addr, n, v, false);
    }

    /// An instruction that leads into the code list.
    fn write_hook(&mut self, addr: u32, v: u32) {
        self.put(addr, 4, v, true);
    }

    /// A word of the handler's own (the code list, the registers): nothing to put back.
    fn put_own(&mut self, addr: u32, v: u32) {
        if place(addr, 4).is_some() && self.read(addr, 4) != v {
            self.hw.dma_write(addr, &v.to_be_bytes());
        }
    }

    fn put(&mut self, addr: u32, n: u32, v: u32, hook: bool) {
        let Some(pa) = place(addr, n) else { return };
        let bytes = &v.to_be_bytes()[4 - n as usize..];
        // Nothing new: cached code there stays good.
        if self.hw.mem1[pa as usize..(pa + n) as usize] == *bytes {
            return;
        }
        let words = [pa & !3, (pa + n - 1) & !3];
        let words = &words[..if words[0] == words[1] { 1 } else { 2 }];
        for &w in words {
            let own = self.hw.read32(w);
            if self.changes.0.len() < MOST_CHANGED || hook {
                let c = self.changes.0.entry(w).or_insert(Changed { own, put: own, hook });
                c.hook |= hook;
            }
        }
        self.hw.dma_write(pa, bytes);
        for w in words {
            if let Some(c) = self.changes.0.get_mut(w) {
                c.put = self.hw.read32(*w);
            }
        }
    }
}

/// The codes switched on, and what they have done to the game.
#[derive(Default)]
pub struct Cheats {
    codes: Vec<Code>,
    /// The codes changed, or the game's memory was replaced: start over at the next picture.
    fresh: bool,
    changes: Changes,
    gecko: gecko::List,
    /// Things the player should be able to find in the log.
    pub log: Vec<String>,
}

impl Cheats {
    /// Switches `codes` on, in place of the ones there were.
    pub fn set<'a>(&mut self, codes: impl IntoIterator<Item = &'a str>) {
        self.codes.clear();
        for text in codes.into_iter().filter(|t| !t.trim().is_empty()) {
            match parse(text) {
                Some(c) => self.codes.push(c),
                // The frontend hands the codes over one by one, so each is read again and again.
                None => {
                    let line = format!("cheat code not understood: {text}");
                    if !self.log.contains(&line) {
                        self.log.push(line);
                    }
                }
            }
        }
        self.fresh = true;
    }

    /// Runs the codes: once before every picture. Returns the processor time they took.
    pub fn run(&mut self, cpu: &mut Cpu, hw: &mut Hw) -> u64 {
        if self.codes.is_empty() && !self.fresh {
            return 0;
        }
        if self.fresh || self.gecko.lost(hw) {
            if self.gecko.in_use(cpu) {
                // The game is inside one of the codes' own instructions: change them later.
                return 0;
            }
            self.fresh = false;
            self.undo(hw);
            self.gecko = gecko::List::write(hw, self.codes.iter().filter_map(|c| if let Code::Gecko(l) = c { Some(l.as_slice()) } else { None }), &mut self.log);
        }
        let mut mem = Memory { hw, changes: &mut self.changes };
        for code in &self.codes {
            match code {
                Code::Plain(writes) => {
                    for w in writes {
                        if w.compare.is_none_or(|c| mem.read(w.addr, w.size) == c) {
                            mem.write(w.addr, w.size, w.value);
                        }
                    }
                }
                Code::ActionReplay(lines) => action_replay::run(lines, &mut mem),
                Code::Gecko(_) => {}
            }
        }
        self.gecko.run(cpu, &mut mem, &mut self.log)
    }

    /// Puts back what the codes changed in the program, where it still is what they put there.
    fn undo(&mut self, hw: &mut Hw) {
        for (pa, c) in std::mem::take(&mut self.changes.0) {
            if (c.hook || hw.holds_code(pa)) && hw.read32(pa) == c.put {
                hw.write32(pa, c.own);
            }
        }
    }

    /// What a save state needs to keep: what the codes changed in the memory it holds.
    pub fn save(&self) -> Option<Vec<u8>> {
        let changed: Vec<(u32, Changed)> = self.changes.0.iter().map(|(a, c)| (*a, *c)).collect();
        (!changed.is_empty()).then(|| bincode::serialize(&changed).expect("serialises"))
    }

    /// The game's memory was replaced by a save state's, with what `save` gave for it.
    pub fn load(&mut self, saved: Option<&[u8]>) {
        let changed: Vec<(u32, Changed)> = saved.and_then(|s| bincode::deserialize(s).ok()).unwrap_or_default();
        self.changes.0 = changed.into_iter().filter(|(pa, _)| pa & 3 == 0 && *pa as usize + 4 <= MEM1_SIZE).collect();
        self.fresh = true;
    }
}

#[cfg(test)]
mod tests;
