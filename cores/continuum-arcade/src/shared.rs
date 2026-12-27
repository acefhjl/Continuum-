//! The game's working memory as the app sees it (libretro's system RAM), for achievements and
//! memory search.
//!
//! A libretro core hands out one buffer, at one place for as long as a game is open, and the app
//! reads and writes it between frames. The boards keep their memories apart, so this is a copy: a
//! frame's end refreshes it, and before anything runs or is saved, the bytes the app changed go
//! back to the board.
//!
//! What sits where is FinalBurn Neo's libretro layout, because RetroAchievements numbers an arcade
//! game's memory by it. Each board's was measured with a program of ours that fills its memories
//! with their own addresses (tests/shared_memory.rs), and is in the board's `memory`. Bytes
//! no board memory answers for read 0.

use crate::board::Machine;

pub struct Shared {
    /// What the app sees. Never resized, so it never moves.
    bytes: Box<[u8]>,
    /// The same as the last refresh left it: a byte that differs is one the app wrote.
    seen: Box<[u8]>,
}

impl Shared {
    pub fn new(machine: &mut dyn Machine) -> Shared {
        let size = machine.memory_size();
        let mut s = Shared { bytes: vec![0; size].into(), seen: vec![0; size].into() };
        s.refresh(machine);
        s
    }

    pub fn bytes(&mut self) -> &mut [u8] {
        &mut self.bytes
    }

    /// The board's memories as they are now.
    pub fn refresh(&mut self, machine: &mut dyn Machine) {
        for (at, piece) in machine.memory() {
            self.bytes[at..at + piece.len()].copy_from_slice(piece);
        }
        machine.memory_copies(&mut self.bytes);
        self.seen.copy_from_slice(&self.bytes);
    }

    /// Hands the bytes the app has written since the last refresh to the board.
    pub fn apply(&mut self, machine: &mut dyn Machine) {
        if self.bytes == self.seen {
            return;
        }
        for (at, piece) in machine.memory() {
            for (i, b) in piece.iter_mut().enumerate() {
                if self.bytes[at + i] != self.seen[at + i] {
                    *b = self.bytes[at + i];
                }
            }
        }
        self.seen.copy_from_slice(&self.bytes);
    }
}
