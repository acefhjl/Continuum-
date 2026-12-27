//! Cheat codes. The 7800 never had a Game Genie or a Pro Action Replay, so its codes are a plain
//! address and value, in hex, as cheat lists for it give them:
//!
//! - `2085:09` (or `2085=09`): the byte 09 at $2085. An address in the console's memory ($0040-
//!   $00FF, $0140-$01FF, the RIOT's $0480-$04FF and $0580-$05FF, $1800-$27FF) is written before
//!   every frame. One in the cartridge ($4000 and up) changes what the processor reads there, as
//!   a cheat device between the cartridge and the console would.
//! - `A123:EA:C6`: the same, only while the byte there is C6. On a cartridge that switches banks
//!   it leaves the other banks alone.
//!
//! Several codes can be joined with `+`. Anything else is left out: the chips' own registers are
//! never written.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Code {
    pub addr: u16,
    pub value: u8,
    /// Only while the byte there is this one.
    pub compare: Option<u8>,
}

/// Every code switched on, ready for the console to use.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Cheats {
    /// Written to the console's memory before each frame.
    pub ram: Vec<Code>,
    /// Put in place of what the cartridge answers.
    pub rom: Vec<Code>,
}

/// Whether `addr` is memory a code may write.
fn is_ram(addr: u16) -> bool {
    matches!(addr, 0x0040..=0x00FF | 0x0140..=0x01FF | 0x0480..=0x04FF | 0x0580..=0x05FF | 0x1800..=0x27FF)
}

fn hex(s: &str, digits: usize) -> Option<u16> {
    let ok = !s.is_empty() && s.len() <= digits && s.chars().all(|c| c.is_ascii_hexdigit());
    ok.then(|| u16::from_str_radix(s, 16).ok()).flatten()
}

/// One code as typed: spaces, a `$` and capitals don't matter. `None` when it isn't one.
pub fn parse(code: &str) -> Option<Code> {
    let s: String = code.chars().filter(|c| !c.is_whitespace() && *c != '$').collect();
    let mut parts = s.split([':', '=']);
    let addr = hex(parts.next()?, 4)?;
    let value = hex(parts.next()?, 2)? as u8;
    let compare = match parts.next() {
        Some(c) => Some(hex(c, 2)? as u8),
        None => None,
    };
    (parts.next().is_none() && (is_ram(addr) || addr >= 0x4000)).then_some(Code { addr, value, compare })
}

impl Cheats {
    /// The codes switched on (each may join several with `+`), in order.
    pub fn from_codes<'a>(codes: impl IntoIterator<Item = &'a str>) -> Cheats {
        let (rom, ram) =
            codes.into_iter().flat_map(|c| c.split('+')).filter_map(parse).partition(|c| c.addr >= 0x4000);
        Cheats { ram, rom }
    }

    /// The byte the processor gets when the cartridge answers `v` at `addr`.
    #[inline]
    pub fn read(&self, addr: u16, v: u8) -> u8 {
        self.rom.iter().find(|c| c.addr == addr && c.compare.is_none_or(|x| x == v)).map_or(v, |c| c.value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_and_a_value_are_read_with_or_without_a_compare_byte() {
        assert_eq!(parse("2085:09"), Some(Code { addr: 0x2085, value: 9, compare: None }));
        assert_eq!(parse(" $a123 = ea : C6 "), Some(Code { addr: 0xA123, value: 0xEA, compare: Some(0xC6) }));
        assert_eq!(parse("40:1"), Some(Code { addr: 0x0040, value: 1, compare: None }));
    }

    #[test]
    fn anything_else_and_the_chips_registers_are_left_out() {
        for bad in ["", "2085", "2085:", ":09", "20850:09", "2085:109", "2085:09:", "2085:09:01:02", "ABC-DEF", "+5:1",
            "0020:01", "0019:0F", "0282:00", "2800:01"] {
            assert_eq!(parse(bad), None, "{bad:?}");
        }
        let c = Cheats::from_codes(["nonsense", "2085:09+A123:EA", ""]);
        assert_eq!((c.ram.len(), c.rom.len()), (1, 1));
    }

    #[test]
    fn a_cartridge_code_with_a_compare_byte_waits_for_that_byte() {
        let c = Cheats::from_codes(["A123:EA:C6"]);
        assert_eq!((c.read(0xA123, 0xC6), c.read(0xA123, 0xC7), c.read(0xA124, 0xC6)), (0xEA, 0xC7, 0xC6));
    }
}
