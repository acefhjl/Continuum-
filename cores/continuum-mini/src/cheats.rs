//! Cheat codes. No cheat device was ever made for the Pokémon Mini and PokeMini has no codes, so
//! there is no format to follow: these are plain addresses and values, as the console sees them.
//!
//! - **`14E0:63`** (or `14E0=63`): the byte `63` at `14E0`. In the console's memory (`1000` to
//!   `1FFF`) it is written again after every frame. In the cartridge (`2100` and up) the game
//!   reads it instead of its own byte.
//! - **`14E0?05:63`**: the same, only while the byte there is `05`.
//!
//! Several codes can be joined with `+`. Anything else, and any other address (the start-up
//! program, the console's registers), is left out.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Code {
    pub addr: u32,
    pub value: u8,
    /// Only while the byte there is this one.
    pub compare: Option<u8>,
}

/// The codes switched on.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Cheats {
    /// In the console's memory.
    memory: Vec<Code>,
    /// In the cartridge: the bytes changed, each with its place, its new value and its own.
    cart: Vec<(u32, u8, u8)>,
}

/// One code as typed: spaces ignored, any case.
pub fn parse(code: &str) -> Option<Code> {
    let s: String = code.chars().filter(|c| !c.is_whitespace()).collect();
    let (place, value) = s.split_once([':', '='])?;
    let (addr, compare) = match place.split_once('?') {
        Some((a, c)) => (a, Some(hex(c, 2)? as u8)),
        None => (place, None),
    };
    let addr = hex(addr, 6)?;
    let value = hex(value, 2)? as u8;
    matches!(addr, 0x1000..=0x1FFF | 0x2100..=0x1F_FFFF).then_some(Code { addr, value, compare })
}

fn hex(s: &str, digits: usize) -> Option<u32> {
    let plain = !s.is_empty() && s.len() <= digits && s.bytes().all(|b| b.is_ascii_hexdigit());
    plain.then(|| u32::from_str_radix(s, 16).ok()).flatten()
}

impl Cheats {
    /// Switches `codes` on (each may join several with `+`) in place of the ones there were.
    /// `cart` is the cartridge, a power of two long.
    pub fn install<'a>(&mut self, cart: &mut [u8], codes: impl IntoIterator<Item = &'a str>) {
        self.give_back(cart);
        self.memory.clear();
        for code in codes.into_iter().flat_map(|c| c.split('+')).filter_map(parse) {
            if code.addr < 0x2000 {
                self.memory.push(code);
                continue;
            }
            let at = code.addr as usize & (cart.len() - 1);
            let own = cart[at];
            if code.compare.is_none_or(|c| c == own) {
                self.cart.push((at as u32, code.value, own));
                cart[at] = code.value;
            }
        }
    }

    /// The cartridge as it was.
    pub fn give_back(&mut self, cart: &mut [u8]) {
        // Last first: a place changed twice ends as it started.
        for (at, _, own) in self.cart.drain(..).rev() {
            cart[at as usize] = own;
        }
    }

    /// The codes in the console's memory, after a frame. `ram` starts at $1000.
    pub fn write(&self, ram: &mut [u8]) {
        for code in &self.memory {
            let byte = &mut ram[code.addr as usize - 0x1000];
            if code.compare.is_none_or(|c| c == *byte) {
                *byte = code.value;
            }
        }
    }

    /// The cartridge's changed bytes.
    pub fn cart_changes(&self) -> Vec<(u32, u8)> {
        self.cart.iter().map(|&(at, value, _)| (at, value)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_read_as_typed_and_anything_else_is_left_out() {
        let code = |addr, value, compare| Some(Code { addr, value, compare });
        assert_eq!(parse("14E0:63"), code(0x14E0, 0x63, None));
        assert_eq!(parse(" 14e0 = 6 "), code(0x14E0, 0x06, None));
        assert_eq!(parse("14E0?05:63"), code(0x14E0, 0x63, Some(5)));
        assert_eq!(parse("02A1F0?C9:FF"), code(0x2A1F0, 0xFF, Some(0xC9)));
        for bad in ["", "14E0", "14E0:", ":63", "14E0:163", "14E0?:63", "14G0:63", "0FFF:01", "2061:02", "200000:01", "1234567:01", "+14E0:63", "14E0:+3"] {
            assert_eq!(parse(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn a_memory_code_holds_its_byte_and_one_with_a_compare_waits_for_it() {
        let (mut cart, mut ram, mut c) = (vec![0u8; 0x4000], vec![0u8; 0x1000], Cheats::default());
        c.install(&mut cart, ["1500:63+1501?05:09", "nonsense"]);
        c.write(&mut ram);
        assert_eq!(ram[0x500..0x502], [0x63, 0x00]);
        ram[0x501] = 5;
        c.write(&mut ram);
        assert_eq!(ram[0x501], 9);
    }

    #[test]
    fn a_cartridge_code_is_undone_when_it_is_switched_off() {
        let own: Vec<u8> = (0..0x4000u32).map(|k| (k * 7) as u8).collect();
        let (mut cart, mut c) = (own.clone(), Cheats::default());
        let there = own[0x3000];
        c.install(&mut cart, [format!("3000:AA+3000:BB+3001?{:02X}:CC+3002?{there:02X}:DD", own[0x3001])].iter().map(String::as_str));
        assert_eq!(cart[0x3000..0x3003], [0xBB, 0xCC, own[0x3002]]);
        c.install(&mut cart, []);
        assert_eq!(cart, own);
        assert!(c.cart_changes().is_empty());
    }
}
