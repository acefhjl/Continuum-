//! cArcade (crate continuum_arcade): Continuum's own arcade emulator, written from scratch. The
//! plan, the boards in the order they come, and how each is proved are in .kiro/notes/docs/ARCADE_CORE.md.
//!
//! Modules: `z80` (the Zilog Z80 the boards run on), `mcs48` (the Intel 8035 that plays
//! Donkey Kong's music), `ay8910` (the AY-3-8910 sound chip on Konami's Scramble boards),
//! `namco_wsg` (Namco's three-voice waveform sound), `sn76496` (Texas Instruments' tone chip), `pacman`
//! (Namco's Pac-Man board) and `pacman_family` (the machines built on it or like it); and the
//! libretro core around them: `zip` (reading a set's zip, and through `sevenz` its 7z), `sets` (the sets it knows, and how a zip
//! is recognised as one), `board` (what every board does for the core), `options` (the DIP
//! switches as settings), `cheats` (cheat codes), `shared` (the game's memory, for achievements and memory search) and
//! `libretro` (the entry points).

pub mod ay8910;
pub mod board;
pub mod cheats;
pub mod dkong;
pub mod dkong_sound;
pub mod galaga;
pub mod galaxian;
pub mod galaxian_sound;
pub mod i8255;
pub mod konami_sound;
pub mod libretro;
pub mod mb88;
pub mod mcs48;
pub mod namco_52xx;
pub mod namco_54xx;
pub mod namco_io;
pub mod namco_wsg;
pub mod options;
pub mod pacman;
pub mod pacman_family;
pub mod radarscp;
mod set_list;
pub mod sets;
pub mod sevenz;
pub mod shared;
pub mod sn76496;
pub mod z80;
pub mod z80_pair;
pub mod z80_pair_sound;
pub mod zip;
