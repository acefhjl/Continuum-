//! Cheat codes, as the arcade cheat lists write them: an address of the game's main Z80 and a byte, both in
//! hex.
//!
//! - **`4E14:05`** (or `4E14=05`): the byte `05` at `4E14`. In the board's memory it is written again before
//!   every frame. In the program the game reads it instead of its own byte.
//! - **`4E14?03:05`**: the same, only while the byte there is `03`.
//! - **`maincpu.pb@4E14=05`**: the same as `4E14:05`, as MAME's cheat files write it (`pw` for two bytes, low
//!   one first; `mb` and `mw`, which name the program chips, are taken the same way).
//!
//! Several codes can be joined with `+`. Anything else is left out, and so is an address that is neither
//! memory nor program (the controls, the switches, the sound chips).
//!
//! On a board that swaps programs at one address (Ms. Pac-Man's daughterboard, Champion Edition, Donkey Kong
//! II) a program code changes every one of them; one with a compare byte only those that hold it.

use crate::board::Machine;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Code {
    pub addr: u16,
    pub value: u8,
    /// Only while the byte there is this one.
    pub compare: Option<u8>,
}

/// The codes switched on.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Cheats {
    /// In the board's memory.
    memory: Vec<Code>,
    /// The program's changed bytes: where, which of the programs there, and its own byte.
    program: Vec<(u16, usize, u8)>,
}

fn hex(s: &str, digits: usize) -> Option<u16> {
    let s = s.strip_prefix("0X").unwrap_or(s);
    let plain = !s.is_empty() && s.len() <= digits && s.bytes().all(|b| b.is_ascii_hexdigit());
    plain.then(|| u16::from_str_radix(s, 16).ok()).flatten()
}

/// One code as typed (spaces and capitals don't matter), or nothing if it isn't one. MAME's two-byte ones make
/// two.
pub fn parse(code: &str) -> Vec<Code> {
    read(code).unwrap_or_default()
}

fn read(code: &str) -> Option<Vec<Code>> {
    let s: String = code.chars().filter(|c| !c.is_whitespace() && *c != '$').collect::<String>().to_ascii_uppercase();
    let (place, value) = s.split_once([':', '='])?;
    let (place, wide) = match place.strip_prefix("MAINCPU.") {
        Some(rest) => {
            let (kind, at) = rest.split_once('@')?;
            match kind {
                "PB" | "MB" => (at, false),
                "PW" | "MW" => (at, true),
                _ => return None,
            }
        }
        None => (place, false),
    };
    if wide {
        let (addr, value) = (hex(place, 4)?, hex(value, 4)?);
        let [low, high] = value.to_le_bytes();
        let byte = |addr, value| Code { addr, value, compare: None };
        return Some(vec![byte(addr, low), byte(addr.wrapping_add(1), high)]);
    }
    let (addr, compare) = match place.split_once('?') {
        Some((a, c)) => (a, Some(hex(c, 2)? as u8)),
        None => (place, None),
    };
    Some(vec![Code { addr: hex(addr, 4)?, value: hex(value, 2)? as u8, compare }])
}

impl Cheats {
    /// Switches `codes` on (each may join several with `+`) in place of the ones there were, on `machine`,
    /// which holds the ones there were.
    pub fn install<'a>(&mut self, machine: &mut dyn Machine, codes: impl IntoIterator<Item = &'a str>) {
        // The last first, so a byte changed twice ends as its own.
        for (addr, which, own) in self.program.drain(..).rev() {
            if let Some(b) = machine.program_bytes(addr).into_iter().nth(which) {
                *b = own;
            }
        }
        self.memory.clear();
        for code in codes.into_iter().flat_map(|c| c.split('+')).flat_map(parse) {
            if machine.memory_byte(code.addr).is_some() {
                self.memory.push(code);
                continue;
            }
            for (which, b) in machine.program_bytes(code.addr).into_iter().enumerate() {
                if code.compare.is_none_or(|c| c == *b) {
                    self.program.push((code.addr, which, *b));
                    *b = code.value;
                }
            }
        }
    }

    /// The same codes on a machine that was just switched on in place of the last one.
    pub fn reinstall<'a>(&mut self, machine: &mut dyn Machine, codes: impl IntoIterator<Item = &'a str>) {
        self.program.clear();
        self.install(machine, codes);
    }

    /// Writes the codes in the board's memory, before a frame.
    pub fn write(&self, machine: &mut dyn Machine) {
        for code in &self.memory {
            if let Some(b) = machine.memory_byte(code.addr) {
                if code.compare.is_none_or(|c| c == *b) {
                    *b = code.value;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_read_as_typed_and_anything_else_is_left_out() {
        let one = |addr, value, compare| vec![Code { addr, value, compare }];
        assert_eq!(parse("4E14:05"), one(0x4E14, 5, None));
        assert_eq!(parse(" 4e14 = 5 "), one(0x4E14, 5, None));
        assert_eq!(parse("$070D:0D"), one(0x070D, 0x0D, None));
        assert_eq!(parse("0x4E14:0x05"), one(0x4E14, 5, None));
        assert_eq!(parse("4E14?03:05"), one(0x4E14, 5, Some(3)));
        assert_eq!(parse("maincpu.pb@4E14=05"), one(0x4E14, 5, None));
        assert_eq!(parse("maincpu.mb@70d=0d"), one(0x070D, 0x0D, None));
        assert_eq!(parse("maincpu.pw@4E80=1234"), [one(0x4E80, 0x34, None), one(0x4E81, 0x12, None)].concat());
        for bad in ["", "4E14", "4E14:", ":05", "14E14:05", "4E14:105", "4E14?:05", "4G14:05", "ABC-DEF", "4E14:+5",
            "audiocpu.pb@4000=01", "maincpu.pd@4E14=05", "maincpu.pb@4E14=0105", "4E14:05:06"] {
            assert_eq!(parse(bad), vec![], "{bad:?}");
        }
    }
}
