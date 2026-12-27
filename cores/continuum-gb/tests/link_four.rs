//! The Advance's link cable with two, three and four consoles, each running a real program: it
//! waits until everybody is ready, then swaps eight words and writes down what each of the four
//! said. The cable between them goes a frame at a time, as between phones.

use continuum_gb::gba::sio::Cable;
use continuum_gb::gba::Gba;

const ROUNDS: usize = 8;

fn cartridge(name: u8) -> Vec<u8> {
    let code: [u32; 46] = [
        0xE3A0_0301, // MOV R0, #$04000000
        0xE280_2C01, // ADD R2, R0, #$100
        0xE3A0_5802, // MOV R5, #$20000       some frames for the phones to join
        0xE255_5001, // SUBS R5, R5, #1
        0x1AFF_FFFD, // BNE back
        0xE3A0_1000, // MOV R1, #0
        0xE1C2_13B4, // STRH R1, [R2, #$34]   RCNT: the serial modes
        0xE3A0_3A02, // MOV R3, #$2000
        0xE383_3003, // ORR R3, R3, #3        multi-player, 115200 baud
        0xE1C2_32B8, // STRH R3, [R2, #$28]   SIOCNT
        0xE3A0_7402, // MOV R7, #$02000000
        0xE3A0_8001, // MOV R8, #1            which word
        0xE3A0_9C00 | name as u32, // MOV R9, #name << 8
        0xE189_4008, // ORR R4, R9, R8        <- round
        0xE1C2_42BA, // STRH R4, [R2, #$2A]   SIOMLT_SEND
        0xE1D2_52B8, // LDRH R5, [R2, #$28]
        0xE315_0004, // TST R5, #4            SI: high on a child
        0x1A00_0008, // BNE child
        0xE1D2_52B8, // LDRH R5, [R2, #$28]   <- parent: until everybody is ready
        0xE315_0008, // TST R5, #8
        0x0AFF_FFFC, // BEQ parent
        0xE383_A080, // ORR R10, R3, #$80
        0xE1C2_A2B8, // STRH R10, [R2, #$28]  start
        0xE1D2_52B8, // LDRH R5, [R2, #$28]   <- until it is done
        0xE315_0080, // TST R5, #$80
        0x1AFF_FFFC, // BNE back
        0xEA00_0006, // B keep
        0xE1D2_52B8, // LDRH R5, [R2, #$28]   <- child: until it is not busy
        0xE315_0080, // TST R5, #$80
        0x1AFF_FFFC, // BNE child
        0xE1D2_62B0, // LDRH R6, [R2, #$20]   and the parent's word is this round's
        0xE206_60FF, // AND R6, R6, #$FF
        0xE156_0008, // CMP R6, R8
        0x1AFF_FFF8, // BNE child
        0xE1D2_62B0, // LDRH R6, [R2, #$20]   <- keep: SIOMULTI0 to 3
        0xE0C7_60B2, // STRH R6, [R7], #2
        0xE1D2_62B2, // LDRH R6, [R2, #$22]
        0xE0C7_60B2, // STRH R6, [R7], #2
        0xE1D2_62B4, // LDRH R6, [R2, #$24]
        0xE0C7_60B2, // STRH R6, [R7], #2
        0xE1D2_62B6, // LDRH R6, [R2, #$26]
        0xE0C7_60B2, // STRH R6, [R7], #2
        0xE288_8001, // ADD R8, R8, #1
        0xE358_0009, // CMP R8, #9
        0x1AFF_FFDF, // BNE round
        0xEAFF_FFFE, // B .
    ];
    let mut rom = vec![0u8; 0x400];
    rom[..4].copy_from_slice(&0xEA00_002Eu32.to_le_bytes()); // B $080000C0, over the header
    rom[0xB2] = 0x96;
    for (i, w) in code.iter().enumerate() {
        rom[0xC0 + i * 4..0xC4 + i * 4].copy_from_slice(&w.to_le_bytes());
    }
    rom
}

struct Table {
    seats: Vec<(Cable, Gba)>,
}

impl Table {
    /// `n` consoles, the first the parent. The app numbers its phones as they join.
    fn new(n: usize) -> Table {
        let seats = (0..n)
            .map(|i| {
                let mut cable = Cable::new();
                cable.start(i as u16);
                (cable, Gba::new(cartridge(0xA0 + i as u8)))
            })
            .collect();
        Table { seats }
    }

    fn frame(&mut self) {
        for (cable, gba) in &mut self.seats {
            cable.attach(&mut gba.bus);
            gba.run_frame();
            cable.pump(&mut gba.bus);
        }
        // What one phone sends, every other one gets.
        for from in 0..self.seats.len() {
            while let Some(p) = self.seats[from].0.take_out() {
                for (to, seat) in self.seats.iter_mut().enumerate() {
                    if to != from {
                        seat.0.deliver(&p);
                    }
                }
            }
        }
    }

    /// What console `i` wrote down in `round`.
    fn heard(&self, i: usize, round: usize) -> [u16; 4] {
        [0, 1, 2, 3].map(|k| {
            let at = (round * 4 + k) * 2;
            u16::from_le_bytes([self.seats[i].1.bus.ewram[at], self.seats[i].1.bus.ewram[at + 1]])
        })
    }

    fn siocnt(&mut self, i: usize) -> u16 {
        self.seats[i].1.bus.read16(0x0400_0128) as u16
    }
}

fn said(name: usize, round: usize) -> u16 {
    ((0xA0 + name) << 8 | (round + 1)) as u16
}

#[test]
fn two_three_and_four_consoles_hear_each_other() {
    for n in 2..=4 {
        let mut t = Table::new(n);
        for _ in 0..80 {
            t.frame();
        }
        for round in 0..ROUNDS {
            let all = [0, 1, 2, 3].map(|k| if k < n { said(k, round) } else { 0xFFFF });
            for i in 0..n {
                assert_eq!(t.heard(i, round), all, "{n} consoles, console {i}, round {round}");
            }
        }
        for i in 0..n {
            let cnt = t.siocnt(i);
            assert_eq!(usize::from(cnt >> 4 & 3), i, "its own number");
            assert_eq!(cnt & 0x04 != 0, i != 0, "SI is low on the parent alone");
            assert_ne!(cnt & 0x08, 0, "everybody ready");
            assert_eq!(cnt & 0x80, 0, "nobody busy");
        }
    }
}

/// Not everybody has the port in multi-player mode: the parent sees that, and waits.
#[test]
fn nothing_starts_until_everybody_is_ready() {
    let mut t = Table::new(3);
    let mut late = cartridge(0xA2);
    // The third one's program stays put for now.
    late[0xC0..0xC4].copy_from_slice(&0xEAFF_FFFEu32.to_le_bytes());
    t.seats[2].1 = Gba::new(late);
    for _ in 0..40 {
        t.frame();
    }
    assert_eq!(t.siocnt(0) & 0x08, 0, "somebody is not ready");
    assert_eq!(t.heard(0, 0), [0; 4]);
    t.seats[2].1 = Gba::new(cartridge(0xA2));
    for _ in 0..80 {
        t.frame();
    }
    assert_eq!(t.heard(1, ROUNDS - 1), [said(0, 7), said(1, 7), said(2, 7), 0xFFFF]);
}

/// One leaves in the middle, first saying nothing and then with the app's word for it. The ones
/// left keep their numbers and go on.
#[test]
fn the_others_go_on_when_one_leaves() {
    for told in [false, true] {
        let mut t = Table::new(4);
        while t.heard(0, 1)[0] == 0 {
            t.frame();
        }
        // Console 1's phone goes away: nothing more from it or to it.
        let (mut cable, gba) = t.seats.remove(1);
        cable.stop();
        drop(gba);
        if told {
            t.seats[0].0.gone(1);
        }
        for _ in 0..120 {
            t.frame();
        }
        let last = ROUNDS - 1;
        let all = [said(0, last), 0xFFFF, said(2, last), said(3, last)];
        for i in 0..3 {
            assert_eq!(t.heard(i, last), all, "console {i}, told {told}");
        }
        assert_eq!([0, 1, 2].map(|i| t.siocnt(i) >> 4 & 3), [0, 2, 3]);
        // Its place is free for the next one to join.
        let mut cable = Cable::new();
        cable.start(9);
        t.seats.push((cable, Gba::new(cartridge(0xB0))));
        for _ in 0..10 {
            t.frame();
        }
        assert_eq!(t.seats[3].0.player(), Some(1));
    }
}

/// A fifth has nothing plugged in, and does the four no harm.
#[test]
fn there_is_room_for_four() {
    let mut t = Table::new(5);
    for _ in 0..80 {
        t.frame();
    }
    assert_eq!(t.seats[4].0.player(), None);
    let last = ROUNDS - 1;
    for i in 0..4 {
        assert_eq!(t.heard(i, last), [0, 1, 2, 3].map(|k| said(k, last)));
    }
}
