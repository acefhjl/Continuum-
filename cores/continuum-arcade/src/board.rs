//! What every board does, as the libretro core sees it: run a frame with the cabinet's controls and
//! switches, hand over the picture (upright, 0x00RRGGBB) and the sound (mono, 48 kHz), and save
//! and restore its state. One implementation per board; `Image` builds one from a recognised set.

use crate::dkong::{self, Dkong};
use crate::galaga::{self, Galaga};
use crate::galaxian::{self, Galaxian};
use crate::pacman::{self, Pacman, Ports, Variant};
use crate::pacman_family::Family;
use crate::sets::{Board, Control, Found, SetSpec};
use crate::z80_pair::{self, Z80Pair};

/// One player's side of the control panel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Player {
    pub up: bool,
    pub down: bool,
    pub left: bool,
    pub right: bool,
    /// The panel's buttons, first to sixth.
    pub buttons: [bool; 6],
    pub coin: bool,
    pub start: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Controls {
    pub players: [Player; 2],
}

/// The cabinet's switches as the board's input ports see them before any control is pressed: one
/// byte per port, the board's own order (the Pac-Man board: IN0, IN1, DSW1, DSW2);
/// a board with four has nothing in the fifth.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Switches {
    pub ports: [u8; 5],
}

pub trait Machine: Send {
    /// Runs one frame, with the controls and switches as they are for all of it.
    fn run_frame(&mut self, controls: &Controls, switches: &Switches);
    /// The last frame, upright: pixels, width, height.
    fn picture(&self) -> (&[u32], usize, usize);
    /// The last frame's sound, mono, 48 kHz.
    fn sound(&self) -> &[i16];
    fn frames_per_second(&self) -> f64;
    /// The cabinet's stick only goes four ways (up, down, left, right, never a diagonal).
    fn four_way(&self) -> bool;
    fn save_state(&self) -> Vec<u8>;
    /// Battery-backed bytes the frontend keeps beside the game, if this board has any.
    fn save_ram(&mut self) -> Option<&mut [u8]> {
        None
    }
    /// How much memory the game shares with the app (`shared`).
    fn memory_size(&self) -> usize;
    /// The board's memories, each with where it sits in the shared memory.
    fn memory(&mut self) -> Vec<(usize, &mut [u8])>;
    /// Bytes that sit in the shared memory a second time, filled in from the first.
    fn memory_copies(&self, _shared: &mut [u8]) {}
    /// Restores `save_state`'s bytes; on an error the board is unchanged.
    fn load_state(&mut self, data: &[u8]) -> Result<(), String>;
    /// The byte of memory the main Z80 has at `addr`, if memory is what's there, for cheat codes.
    fn memory_byte(&mut self, addr: u16) -> Option<&mut u8>;
    /// The byte the main Z80 reads at `addr` of its program, in each of the programs the board can
    /// show there (none where there's no program).
    fn program_bytes(&mut self, addr: u16) -> Vec<&mut u8>;
}

/// A four-way stick's gate: it can only lean one way at a time. Pressing a diagonal on a pad keeps
/// the direction that was just added (moving from left to up through up-left turns up at once, as
/// leaning a real four-way stick round its gate does); straight into a diagonal from the middle,
/// the stick goes sideways.
#[derive(Clone, Copy, Debug, Default)]
pub struct FourWay {
    held: [bool; 4],
    out: [bool; 4],
}

impl FourWay {
    /// Up, down, left, right as pressed; returns them as the stick passes them on.
    pub fn update(&mut self, mut dirs: [bool; 4]) -> [bool; 4] {
        // A pad can't press both ways of one axis on a stick; neither counts.
        if dirs[0] && dirs[1] {
            dirs[0] = false;
            dirs[1] = false;
        }
        if dirs[2] && dirs[3] {
            dirs[2] = false;
            dirs[3] = false;
        }
        if dirs != self.held {
            let mut out = dirs;
            let vertical = out[0] || out[1];
            let horizontal = out[2] || out[3];
            if vertical && horizontal {
                // Keep only what changed since the last frame.
                for (o, h) in out.iter_mut().zip(self.held) {
                    *o &= !h;
                }
                if (out[0] || out[1]) && (out[2] || out[3]) {
                    out[0] = false;
                    out[1] = false;
                }
            }
            self.out = out;
            self.held = dirs;
        }
        self.out
    }
}

/// What a recognised set's chips make: everything needed to switch the board on, again and again
/// (the app's Restart is the power switch).
pub enum Image {
    Pacman(Variant, pacman::Roms, &'static SetSpec),
    Galaxian(galaxian::Variant, galaxian::Rotation, galaxian::Roms, &'static SetSpec),
    Dkong(dkong::Variant, dkong::Roms, &'static SetSpec),
    Galaga(galaga::Variant, galaga::Roms, &'static SetSpec),
    Pair(z80_pair::Variant, z80_pair::Roms, &'static SetSpec),
}

/// The Galaxian family's picture as the core hands it out: the board's 224 x 768 (three dots a
/// pixel along the raster, for the stars) averaged three by three into 224 x 256, shown at 3:4.
pub const GALAXIAN_HEIGHT: usize = galaxian::HEIGHT / 3;

impl Image {
    pub fn from_found(found: &Found) -> Result<Image, String> {
        let regions = found.regions()?;
        Ok(match found.spec.board {
            Board::Pacman(v, _) => Image::Pacman(v, found.pacman_roms(&regions), found.spec),
            Board::Galaxian(v, r, protection) => {
                Image::Galaxian(v, r, found.galaxian_roms(&regions, protection), found.spec)
            }
            Board::Dkong(v) => Image::Dkong(v, found.dkong_roms(&regions), found.spec),
            Board::Galaga(v, crossed) => Image::Galaga(v, found.galaga_roms(&regions, crossed), found.spec),
            Board::Pair(v) => Image::Pair(v, found.pair_roms(&regions, v), found.spec),
        })
    }

    /// The board, switched on.
    pub fn power_on(&self) -> Result<Box<dyn Machine>, String> {
        match self {
            Image::Pacman(v, roms, set) => Ok(Box::new(PacmanBoard { board: Pacman::new(*v, roms)?, set, coins: [0; 2], ball: [0; 2] })),
            Image::Galaxian(v, r, roms, set) => Ok(Box::new(GalaxianBoard {
                board: Galaxian::new(*v, *r, roms)?,
                set,
                picture: vec![0; galaxian::WIDTH * GALAXIAN_HEIGHT],
            })),
            Image::Dkong(v, roms, set) => Ok(Box::new(DkongBoard { board: Dkong::new(*v, roms)?, set })),
            Image::Galaga(v, roms, set) => Ok(Box::new(GalagaBoard { board: Galaga::new(*v, roms)?, set })),
            Image::Pair(v, roms, set) => Ok(Box::new(PairBoard { board: Z80Pair::new(*v, roms)?, set })),
        }
    }

    /// The picture's size, upright.
    pub fn size(&self) -> (usize, usize) {
        match self {
            Image::Pacman(_, roms, _) if roms.mods.turn == pacman::Turn::None => (pacman::HEIGHT, pacman::WIDTH),
            Image::Pacman(Variant::Other(Family::VanVan), ..) => (pacman::WIDTH, pacman::HEIGHT - 32),
            Image::Pacman(..) => (pacman::WIDTH, pacman::HEIGHT),
            Image::Galaxian(..) => (galaxian::WIDTH, GALAXIAN_HEIGHT),
            Image::Dkong(..) => (dkong::WIDTH, dkong::HEIGHT),
            Image::Galaga(v, ..) => v.size(),
            Image::Pair(..) => (z80_pair::WIDTH, z80_pair::HEIGHT),
        }
    }
}

/// A board of the Galaxian family in its cabinet: the controls go to the input bits MAME's port
/// list gives for the set, each active high or low as wired.
pub struct GalaxianBoard {
    pub board: Galaxian,
    set: &'static SetSpec,
    picture: Vec<u32>,
}

/// A generated set's ports for these controls and switches: each control sets or clears the
/// bit MAME's port list gives it.
pub fn generated_ports(set: &SetSpec, controls: &Controls, switches: &Switches) -> [u8; 5] {
    let mut p = switches.ports;
    for bit in set.inputs {
        let pl = |n: u8| &controls.players[usize::from(n).min(1)];
        let pressed = match bit.control {
            Control::Up(n) => pl(n).up,
            Control::Down(n) => pl(n).down,
            Control::Left(n) => pl(n).left,
            Control::Right(n) => pl(n).right,
            Control::Button(n, b) => pl(n).buttons.get(usize::from(b)).copied().unwrap_or(false),
            // A third slot is the service one.
            Control::Coin(n) => n < 2 && pl(n).coin,
            Control::Start(n) => pl(n).start,
            // `PacmanBoard` rolls it.
            Control::BallX(_) | Control::BallY(_) => false,
        };
        if pressed {
            let r = &mut p[usize::from(bit.port)];
            if bit.active_high {
                *r |= bit.mask;
            } else {
                *r &= !bit.mask;
            }
        }
    }
    p
}

impl GalaxianBoard {
    /// The ports for these controls and switches.
    pub fn ports(set: &SetSpec, controls: &Controls, switches: &Switches) -> galaxian::Ports {
        let p = generated_ports(set, controls, switches);
        galaxian::Ports { in0: p[0], in1: p[1], in2: p[2], in3: p[3] }
    }
}

/// Averages each three rows of the board's picture (three dots of one raster pixel) into one.
pub fn galaxian_picture(video: &[u32], out: &mut [u32]) {
    let w = galaxian::WIDTH;
    for (y, row) in out.chunks_exact_mut(w).enumerate() {
        for (x, o) in row.iter_mut().enumerate() {
            let mut sum = [0u32; 3];
            for k in 0..3 {
                let p = video[(y * 3 + k) * w + x];
                sum[0] += p >> 16 & 0xFF;
                sum[1] += p >> 8 & 0xFF;
                sum[2] += p & 0xFF;
            }
            *o = ((sum[0] + 1) / 3) << 16 | ((sum[1] + 1) / 3) << 8 | ((sum[2] + 1) / 3);
        }
    }
}

impl Machine for GalaxianBoard {
    fn run_frame(&mut self, controls: &Controls, switches: &Switches) {
        self.board.set_ports(Self::ports(self.set, controls, switches));
        self.board.run_frame();
        galaxian_picture(self.board.video(), &mut self.picture);
    }

    fn picture(&self) -> (&[u32], usize, usize) {
        (&self.picture, galaxian::WIDTH, GALAXIAN_HEIGHT)
    }

    fn sound(&self) -> &[i16] {
        self.board.audio()
    }

    fn frames_per_second(&self) -> f64 {
        galaxian::FPS
    }

    fn four_way(&self) -> bool {
        self.set.four_way
    }

    fn save_state(&self) -> Vec<u8> {
        self.board.save_state()
    }

    fn memory_size(&self) -> usize {
        self.board.shared_size()
    }

    fn memory(&mut self) -> Vec<(usize, &mut [u8])> {
        self.board.memory()
    }

    fn memory_byte(&mut self, addr: u16) -> Option<&mut u8> {
        self.board.memory_byte(addr)
    }

    fn program_bytes(&mut self, addr: u16) -> Vec<&mut u8> {
        self.board.program_bytes(addr)
    }

    fn memory_copies(&self, shared: &mut [u8]) {
        self.board.scroll_copies(shared);
    }

    fn load_state(&mut self, data: &[u8]) -> Result<(), String> {
        self.board.load_state(data)?;
        galaxian_picture(self.board.video(), &mut self.picture);
        Ok(())
    }
}

/// The Donkey Kong board in its cabinet: the controls go to IN0, IN1 and IN2 as MAME's port list
/// wires them (all active high), the switches to DSW0. The picture is already upright, 224 x 256.
pub struct DkongBoard {
    pub board: Dkong,
    set: &'static SetSpec,
}

impl DkongBoard {
    /// The ports for these controls and switches.
    pub fn ports(set: &SetSpec, controls: &Controls, switches: &Switches) -> dkong::Ports {
        let p = generated_ports(set, controls, switches);
        dkong::Ports { in0: p[0], in1: p[1], in2: p[2], dsw0: p[3] }
    }
}

impl Machine for DkongBoard {
    fn run_frame(&mut self, controls: &Controls, switches: &Switches) {
        self.board.set_ports(Self::ports(self.set, controls, switches));
        self.board.run_frame();
    }

    fn picture(&self) -> (&[u32], usize, usize) {
        (self.board.video(), dkong::WIDTH, dkong::HEIGHT)
    }

    fn sound(&self) -> &[i16] {
        self.board.audio()
    }

    fn frames_per_second(&self) -> f64 {
        dkong::FPS
    }

    fn four_way(&self) -> bool {
        self.set.four_way
    }

    fn save_state(&self) -> Vec<u8> {
        self.board.save_state()
    }

    fn save_ram(&mut self) -> Option<&mut [u8]> {
        self.board.save_ram()
    }

    fn memory_size(&self) -> usize {
        dkong::SHARED_SIZE
    }

    fn memory(&mut self) -> Vec<(usize, &mut [u8])> {
        self.board.memory()
    }

    fn memory_byte(&mut self, addr: u16) -> Option<&mut u8> {
        self.board.memory_byte(addr)
    }

    fn program_bytes(&mut self, addr: u16) -> Vec<&mut u8> {
        self.board.program_bytes(addr)
    }

    fn load_state(&mut self, data: &[u8]) -> Result<(), String> {
        self.board.load_state(data)
    }
}

/// Galaga, Bosconian, Dig Dug or Xevious in its cabinet: the controls go to IN0 and IN1, which the 51xx reads (all active
/// low), the switches to DSWA and DSWB, where Xevious has its bomb buttons too.
pub struct GalagaBoard {
    pub board: Galaga,
    set: &'static SetSpec,
}

impl GalagaBoard {
    /// The ports for these controls and switches.
    pub fn ports(set: &SetSpec, controls: &Controls, switches: &Switches) -> galaga::Ports {
        let [in0, in1, dsw_a, dsw_b, _] = generated_ports(set, controls, switches);
        galaga::Ports { in0, in1, dsw_a, dsw_b }
    }
}

impl Machine for GalagaBoard {
    fn run_frame(&mut self, controls: &Controls, switches: &Switches) {
        self.board.set_ports(Self::ports(self.set, controls, switches));
        self.board.run_frame();
    }

    fn picture(&self) -> (&[u32], usize, usize) {
        let (width, height) = self.board.variant().size();
        (self.board.video(), width, height)
    }

    fn sound(&self) -> &[i16] {
        self.board.audio()
    }

    fn frames_per_second(&self) -> f64 {
        galaga::FPS
    }

    fn four_way(&self) -> bool {
        self.set.four_way
    }

    fn save_state(&self) -> Vec<u8> {
        self.board.save_state()
    }

    fn save_ram(&mut self) -> Option<&mut [u8]> {
        self.board.save_ram()
    }

    fn memory_size(&self) -> usize {
        self.board.shared_size()
    }

    fn memory(&mut self) -> Vec<(usize, &mut [u8])> {
        self.board.memory()
    }

    fn memory_byte(&mut self, addr: u16) -> Option<&mut u8> {
        self.board.memory_byte(addr)
    }

    fn program_bytes(&mut self, addr: u16) -> Vec<&mut u8> {
        self.board.program_bytes(addr)
    }

    fn load_state(&mut self, data: &[u8]) -> Result<(), String> {
        self.board.load_state(data)
    }
}

/// A board of two Z80s in its cabinet: every control and switch is on the bit of the five ports that MAME's port
/// list gives it.
struct PairBoard {
    board: Z80Pair,
    set: &'static SetSpec,
}

impl Machine for PairBoard {
    fn run_frame(&mut self, controls: &Controls, switches: &Switches) {
        self.board.set_ports(generated_ports(self.set, controls, switches));
        self.board.run_frame();
    }

    fn picture(&self) -> (&[u32], usize, usize) {
        (self.board.video(), z80_pair::WIDTH, z80_pair::HEIGHT)
    }

    fn sound(&self) -> &[i16] {
        self.board.audio()
    }

    fn frames_per_second(&self) -> f64 {
        self.board.variant().frames_per_second()
    }

    fn four_way(&self) -> bool {
        self.set.four_way
    }

    fn save_state(&self) -> Vec<u8> {
        self.board.save_state()
    }

    fn memory_size(&self) -> usize {
        self.board.shared_size()
    }

    fn memory(&mut self) -> Vec<(usize, &mut [u8])> {
        self.board.memory()
    }

    fn memory_byte(&mut self, addr: u16) -> Option<&mut u8> {
        self.board.memory_byte(addr)
    }

    fn program_bytes(&mut self, addr: u16) -> Vec<&mut u8> {
        self.board.program_bytes(addr)
    }

    fn load_state(&mut self, data: &[u8]) -> Result<(), String> {
        self.board.load_state(data)
    }
}

/// The Pac-Man board in its cabinet: the controls go to its input ports, active low as wired, or
/// for a set whose inputs are generated from MAME's port lists, where that list puts them.
struct PacmanBoard {
    board: Pacman,
    set: &'static SetSpec,
    /// Pengo's coin slots: how long each has been pressed.
    coins: [u8; 2],
    /// Shoot the Bull's trackball, as far as the direction pad has rolled it, across and up.
    ball: [u8; 2],
}

/// How far the direction pad rolls the trackball in a frame, of the 16 steps its lines count.
const ROLL: u8 = 3;

impl PacmanBoard {
    /// The ports for these controls and switches.
    pub fn ports(set: &SetSpec, controls: &Controls, switches: &Switches) -> Ports {
        if !set.inputs.is_empty() {
            let p = generated_ports(set, controls, switches);
            return Ports { in0: p[0], in1: p[1], dsw1: p[2], dsw2: p[3] };
        }
        let [p1, p2] = controls.players;
        let bit = |on: bool, b: u8| if on { b } else { 0 };
        // IN0: player 1's stick, coin 1 and coin 2 (player 2's coin slot).
        let in0 = switches.ports[0]
            & !(bit(p1.up, 0x01) | bit(p1.left, 0x02) | bit(p1.right, 0x04) | bit(p1.down, 0x08))
            & !(bit(p1.coin, 0x20) | bit(p2.coin, 0x40));
        // IN1: player 2's stick (a cocktail table's other side), start 1 and start 2.
        let in1 = switches.ports[1]
            & !(bit(p2.up, 0x01) | bit(p2.left, 0x02) | bit(p2.right, 0x04) | bit(p2.down, 0x08))
            & !(bit(p1.start, 0x20) | bit(p2.start, 0x40));
        Ports { in0, in1, dsw1: switches.ports[2], dsw2: switches.ports[3] }
    }
}

impl Machine for PacmanBoard {
    fn run_frame(&mut self, controls: &Controls, switches: &Switches) {
        let mut controls = *controls;
        if self.board.variant() == Variant::Other(Family::Pengo) {
            // Pengo wants a coin to pass its switch in a few frames, as a real one does, and stops until
            // it has: a held button is one short coin.
            for (player, held) in controls.players.iter_mut().zip(&mut self.coins) {
                *held = if player.coin { held.saturating_add(1) } else { 0 };
                player.coin = matches!(*held, 1..=2);
            }
        }
        let mut ports = Self::ports(self.set, &controls, switches);
        for bit in self.set.inputs {
            let p = &controls.players[0];
            let (axis, forward, back, port) = match bit.control {
                Control::BallX(_) => (0, p.right, p.left, &mut ports.in0),
                Control::BallY(_) => (1, p.up, p.down, &mut ports.in1),
                _ => continue,
            };
            let ball = &mut self.ball[axis];
            *ball = ball.wrapping_add(if forward { ROLL } else { 0 }).wrapping_sub(if back { ROLL } else { 0 });
            *port = *port & !bit.mask | *ball & bit.mask;
        }
        self.board.set_ports(ports);
        self.board.run_frame();
    }

    fn picture(&self) -> (&[u32], usize, usize) {
        let (w, h) = self.board.size();
        (self.board.video(), w, h)
    }

    fn sound(&self) -> &[i16] {
        self.board.audio()
    }

    fn frames_per_second(&self) -> f64 {
        pacman::FPS
    }

    fn four_way(&self) -> bool {
        self.set.inputs.is_empty() || self.set.four_way
    }

    fn save_ram(&mut self) -> Option<&mut [u8]> {
        self.board.save_ram()
    }

    fn save_state(&self) -> Vec<u8> {
        self.board.save_state()
    }

    fn memory_size(&self) -> usize {
        self.board.shared_size()
    }

    fn memory(&mut self) -> Vec<(usize, &mut [u8])> {
        self.board.memory()
    }

    fn memory_byte(&mut self, addr: u16) -> Option<&mut u8> {
        self.board.memory_byte(addr)
    }

    fn program_bytes(&mut self, addr: u16) -> Vec<&mut u8> {
        self.board.program_bytes(addr)
    }

    fn load_state(&mut self, data: &[u8]) -> Result<(), String> {
        self.board.load_state(data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const U: [bool; 4] = [true, false, false, false];
    const D: [bool; 4] = [false, true, false, false];
    const L: [bool; 4] = [false, false, true, false];
    const R: [bool; 4] = [false, false, false, true];
    const UL: [bool; 4] = [true, false, true, false];
    const UR: [bool; 4] = [true, false, false, true];
    const NONE: [bool; 4] = [false; 4];

    /// The controls reach each set's input bits as MAME's port list wires them: Galaxian's are
    /// active high, Scramble's active low.
    #[test]
    fn the_controls_reach_the_generated_input_bits() {
        let rest = |set: &SetSpec| Switches { ports: set.rest };
        let galaxian = crate::sets::find("galaxian").unwrap();
        let mut c = Controls::default();
        c.players[0].left = true;
        c.players[0].coin = true;
        c.players[1].buttons[0] = true;
        let p = GalaxianBoard::ports(galaxian, &c, &rest(galaxian));
        assert_eq!((p.in0, p.in1, p.in2), (0x05, 0x10, 0x04));
        let scramble = crate::sets::find("scramble").unwrap();
        let mut c = Controls::default();
        c.players[0].buttons[0] = true;
        c.players[1].start = true;
        c.players[0].up = true;
        let p = GalaxianBoard::ports(scramble, &c, &rest(scramble));
        assert_eq!((p.in0, p.in1, p.in2), (0xF7, 0xBC, 0xE1));
        // Donkey Kong: the stick and jump in IN0 (IN1 for the cocktail side), start and coin in
        // IN2, the switches in DSW0, all active high.
        for name in ["dkong", "dkongjr"] {
            let dk = crate::sets::find(name).unwrap();
            let mut c = Controls::default();
            c.players[0].right = true;
            c.players[0].buttons[0] = true;
            c.players[0].coin = true;
            c.players[1].up = true;
            c.players[1].start = true;
            let p = DkongBoard::ports(dk, &c, &rest(dk));
            assert_eq!((p.in0, p.in1, p.in2, p.dsw0), (0x11, 0x04, 0xC8, 0x80), "{name}");
            c.players[0] = Player { left: true, down: true, start: true, ..Player::default() };
            c.players[1] = Player { down: true, buttons: [true; 6], ..Player::default() };
            let p = DkongBoard::ports(dk, &c, &rest(dk));
            assert_eq!((p.in0, p.in1, p.in2, p.dsw0), (0x0A, 0x18, 0x44, 0x80), "{name}");
            assert!(dk.four_way, "{name}");
        }
        // Galaga, Bosconian, Dig Dug and Xevious: the sticks in IN0, the buttons, starts and coins in IN1, all active
        // low; Xevious's bombs are in with its switches.
        let mut c = Controls::default();
        c.players[0] = Player { left: true, buttons: [true, true, false, false, false, false], coin: true, ..Player::default() };
        c.players[1] = Player { right: true, start: true, ..Player::default() };
        for (name, want) in [
            ("galaga", (0xD7, 0xE6, 0xF7, 0x97)),
            ("bosco", (0xD7, 0xE6, 0xF7, 0xA7)),
            ("digdug", (0xD7, 0xE6, 0x99, 0x24)),
            ("xevious", (0xD7, 0xE6, 0xFF, 0xFE)),
        ] {
            let set = crate::sets::find(name).unwrap();
            let p = GalagaBoard::ports(set, &c, &rest(set));
            assert_eq!((p.in0, p.in1, p.dsw_a, p.dsw_b), want, "{name}");
            assert_eq!(set.four_way, name == "digdug", "{name}");
        }
        // The boards of two Z80s: Pooyan's stick goes up and down only, 1942 has two buttons, Bomb Jack is active high.
        let mut c = Controls::default();
        c.players[0] = Player { up: true, left: true, buttons: [true; 6], coin: true, ..Player::default() };
        c.players[1] = Player { down: true, buttons: [true; 6], start: true, ..Player::default() };
        for (name, want) in [
            ("timeplt", [0xEE, 0xEA, 0xE7, 0xFF, 0x4B]),
            ("psurge", [0xEE, 0xEA, 0xE7, 0xFF, 0x7F]),
            ("pooyan", [0xEE, 0xEB, 0xE7, 0xFF, 0x7B]),
            ("bombjack", [0x16, 0x18, 0xF9, 0xC0, 0x50]),
            ("1942", [0x7D, 0xC5, 0xCB, 0xF7, 0xFF]),
        ] {
            let set = crate::sets::find(name).unwrap();
            assert_eq!(generated_ports(set, &c, &rest(set)), want, "{name}");
            assert!(!set.four_way, "{name}");
        }
        // Radar Scope: the same ports as Donkey Kong, with a stick that only goes left and right.
        let rs = crate::sets::find("radarscp").unwrap();
        let mut c = Controls::default();
        c.players[0] = Player { up: true, left: true, buttons: [true; 6], coin: true, ..Player::default() };
        let p = DkongBoard::ports(rs, &c, &rest(rs));
        assert_eq!((p.in0, p.in1, p.in2, p.dsw0), (0x12, 0x00, 0xC0, 0x80));
    }

    #[test]
    fn a_four_way_stick_takes_the_newer_direction() {
        let mut s = FourWay::default();
        assert_eq!(s.update(L), L);
        // Left, then up is added: up.
        assert_eq!(s.update(UL), U);
        assert_eq!(s.update(UL), U, "held, it stays up");
        assert_eq!(s.update(U), U);
        // Up, then left is added again: left.
        assert_eq!(s.update(UL), L);
        // Straight from the middle into a diagonal: sideways.
        assert_eq!(s.update(NONE), NONE);
        assert_eq!(s.update(UR), R);
        // Both ways of an axis count as neither.
        assert_eq!(s.update([true, true, false, false]), NONE);
        assert_eq!(s.update(D), D);
    }
}
