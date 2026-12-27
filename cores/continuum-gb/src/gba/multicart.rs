//! Boards of unlicensed Advance cartridges that switch banks.
//!
//! Two kinds are known here:
//! - Many games on one cartridge, bigger than the 32 MiB the console can see. A menu picks a game
//!   by writing to four addresses of the save space: 2 which 32 MiB of the chip, 3 where in them
//!   the game starts (in steps of 512 KiB, with the top bit locking the choice until the power
//!   goes off), 4 how much of it there is.
//! - One game on a copied board, its 128 KiB save kept in plain battery memory. The game was
//!   patched to choose the half it wants with a write to the cartridge's $09000000.

use serde::{Deserialize, Serialize};

/// What the console can see of a cartridge at once.
pub const WINDOW: usize = 0x200_0000;
/// The steps a game's start and size are given in.
const STEP: usize = 0x8_0000;
/// The registers take effect together, this long after the last was written.
const SETTLE: u64 = 512;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Board {
    /// Many games, more than 32 MiB together.
    Games,
    /// A patched game whose save memory has two halves.
    SaveHalves,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Multicart {
    pub board: Board,
    bank: u8,
    start: u8,
    size: u8,
    lock: bool,
    locked: bool,
    /// When what was written takes effect (`u64::MAX`: nothing was).
    due: u64,
    half: u8,
    /// The whole chip; the machine's own `rom` is the part it sees now.
    #[serde(skip)]
    chip: std::sync::Arc<Vec<u8>>,
}

/// The board a cartridge needs, from its size or from the patch in its save routine.
pub fn detect(rom: &[u8]) -> Option<Board> {
    // The two-films-in-one video cartridges are as big, and have a chip of their own.
    if rom.len() > WINDOW {
        return (rom[0xAC] != b'M').then_some(Board::Games);
    }
    // mov r1, #$90 / lsl r1, r1, #20 / (nop / nop) / strb r0, [r1] / bx lr
    const HEAD: [u8; 4] = [0x90, 0x21, 0x09, 0x05];
    const TAIL: [u8; 4] = [0x08, 0x70, 0x70, 0x47];
    let patched = rom.windows(12).step_by(2).any(|w| {
        w[..4] == HEAD && (w[4..8] == TAIL || w[4..8] == [0; 4] && w[8..] == TAIL)
    });
    (patched && rom.windows(9).any(|w| w == b"FLASH1M_V")).then_some(Board::SaveHalves)
}

impl Multicart {
    /// The board with its power just switched on, and `rom` cut down to what the console sees.
    pub fn new(board: Board, rom: &mut Vec<u8>) -> Multicart {
        let mut m = Multicart {
            board, bank: 0, start: 0, size: 0, lock: false, locked: false, due: u64::MAX, half: 0, chip: Default::default(),
        };
        if board == Board::Games {
            m.chip = std::sync::Arc::new(std::mem::take(rom));
            m.show(rom);
        }
        m
    }

    /// The same board just switched on.
    pub fn reset(&self) -> Multicart {
        Multicart { bank: 0, start: 0, size: 0, lock: false, locked: false, due: u64::MAX, half: 0, ..self.clone() }
    }

    /// The whole cartridge, for a machine that starts over.
    pub fn whole(&self, rom: &[u8]) -> Vec<u8> {
        if self.board == Board::Games { self.chip.to_vec() } else { rom.to_vec() }
    }

    /// After a state was loaded: the chip comes from the cartridge, and the part it showed is
    /// in place again.
    pub fn take_over(&mut self, before: &Multicart, rom: &mut Vec<u8>) {
        self.chip = before.chip.clone();
        if self.board == Board::Games && self.part() != before.part() {
            self.show(rom);
        }
    }

    /// The part of the chip on show. Nothing written yet, or a place past its end: the start.
    fn part(&self) -> std::ops::Range<usize> {
        let from = usize::from(self.bank) * WINDOW + usize::from(self.start) * STEP;
        let size = (0x40 - usize::from(self.size)) * STEP;
        let len = self.chip.len();
        if from >= len {
            return 0..len.min(WINDOW);
        }
        from..(from + size).min(len)
    }

    fn show(&self, rom: &mut Vec<u8>) {
        // Its memory stays where it is: the app may hold on to it.
        rom.clear();
        rom.reserve_exact(WINDOW);
        rom.extend_from_slice(&self.chip[self.part()]);
    }

    pub fn next_event(&self) -> u64 {
        self.due
    }

    pub fn tick(&mut self, now: u64, rom: &mut Vec<u8>) {
        if now >= self.due {
            self.due = u64::MAX;
            self.locked = self.lock;
            self.show(rom);
        }
    }

    /// A byte written to the save space. `true` when it was for the board.
    pub fn write_save(&mut self, addr: u32, v: u8, now: u64, save: &mut [u8]) -> bool {
        match self.board {
            Board::Games => {
                if self.locked {
                    return false;
                }
                match addr & 0xFFFF {
                    2 => self.bank = v >> 4,
                    3 => {
                        self.start = v & 0x3F;
                        self.lock = v & 0x80 != 0;
                    }
                    4 => self.size = v & 0x3F,
                    _ => return false,
                }
                self.due = now + SETTLE;
                true
            }
            Board::SaveHalves => {
                if let Some(b) = save.get_mut(self.place(addr)) {
                    *b = v;
                }
                true
            }
        }
    }

    pub fn read_save(&self, addr: u32, save: &[u8]) -> Option<u8> {
        (self.board == Board::SaveHalves).then(|| save.get(self.place(addr)).copied().unwrap_or(0xFF))
    }

    /// A write to the cartridge's own space.
    pub fn write_rom(&mut self, addr: u32, v: u8) {
        if self.board == Board::SaveHalves && addr & 0x1FF_FFFF == 0x100_0000 {
            self.half = v & 1;
        }
    }

    fn place(&self, addr: u32) -> usize {
        usize::from(self.half) * 0x10000 + (addr & 0xFFFF) as usize
    }
}
