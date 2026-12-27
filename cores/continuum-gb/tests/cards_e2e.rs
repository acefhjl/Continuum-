//! An e-Reader card from a file to the save memory, through the interface the app uses: the cards
//! are listed like discs, one is put in, the program in the cartridge sees its dots and writes to
//! its flash chip.

use std::ffi::{c_char, c_void, CStr, CString};
use std::sync::Mutex;

use continuum_gb::cards::DiskControl;
use continuum_gb::libretro::*;

static TABLE: Mutex<Option<DiskControl>> = Mutex::new(None);

unsafe extern "C" fn env(cmd: u32, d: *mut c_void) -> bool {
    match cmd {
        10 => true,
        58 => {
            *TABLE.lock().unwrap() = Some(std::ptr::read(d as *const DiskControl));
            true
        }
        _ => false,
    }
}
unsafe extern "C" fn video(_: *const c_void, _: u32, _: u32, _: usize) {}
unsafe extern "C" fn audio(_: *const i16, n: usize) -> usize {
    n
}
unsafe extern "C" fn poll() {}
unsafe extern "C" fn input(_: u32, _: u32, _: u32, _: u32) -> i16 {
    0
}

fn cartridge() -> Vec<u8> {
    let code: [u32; 36] = [
        0xE3A0_040E, // MOV R0, #$0E000000
        0xE280_0CFF, // ADD R0, R0, #$FF00
        0xE280_00B0, // ADD R0, R0, #$B0       the reader's controls
        0xE3A0_1028, // MOV R1, #$28
        0xE540_1024, // STRB R1, [R0, #-$24]   what counts as white in the middle
        0xE3A0_1008, // MOV R1, #8
        0xE5C0_1003, // STRB R1, [R0, #3]      the lights' strength
        0xE3A0_1078, // MOV R1, #$78           power, clock, scan, lights
        0xE5C0_1000, // STRB R1, [R0]
        0xE3A0_240D, // MOV R2, #$0D000000
        0xE282_28FC, // ADD R2, R2, #$FC0000   the picture's line
        0xE5D0_1001, // LDRB R1, [R0, #1]      <- wait for a line
        0xE311_0002, // TST R1, #2
        0x0AFF_FFFC, // BEQ wait
        0xE3A0_1000, // MOV R1, #0
        0xE5C0_1001, // STRB R1, [R0, #1]
        0xE1D2_31B4, // LDRH R3, [R2, #$14]    its middle
        0xE353_0000, // CMP R3, #0
        0x0AFF_FFF7, // BEQ wait               (dark, before the first picture)
        0xE293_3001, // ADDS R3, R3, #1
        0xE353_0801, // CMP R3, #$10000        all white?
        0x0AFF_FFF4, // BEQ wait
        0xE3A0_440E, // MOV R4, #$0E000000     something black: into the flash chip
        0xE284_5C55, // ADD R5, R4, #$5500
        0xE285_5055, // ADD R5, R5, #$55
        0xE284_6C2A, // ADD R6, R4, #$2A00
        0xE286_60AA, // ADD R6, R6, #$AA
        0xE3A0_10AA, // MOV R1, #$AA
        0xE5C5_1000, // STRB R1, [R5]
        0xE3A0_1055, // MOV R1, #$55
        0xE5C6_1000, // STRB R1, [R6]
        0xE3A0_10A0, // MOV R1, #$A0
        0xE5C5_1000, // STRB R1, [R5]
        0xE3A0_1042, // MOV R1, #$42
        0xE5C4_1123, // STRB R1, [R4, #$123]
        0xEAFF_FFFE, // B .
    ];
    let mut rom = vec![0u8; 0x400];
    rom[..4].copy_from_slice(&0xEA00_002Eu32.to_le_bytes()); // B $080000C0, over the header
    rom[0xAC..0xB0].copy_from_slice(b"PSAE");
    rom[0xB2] = 0x96;
    for (i, w) in code.iter().enumerate() {
        rom[0xC0 + i * 4..0xC4 + i * 4].copy_from_slice(&w.to_le_bytes());
    }
    rom
}

fn label(t: &DiskControl, i: u32) -> String {
    let mut buf = [0 as c_char; 64];
    assert!(unsafe { (t.get_image_label)(i, buf.as_mut_ptr(), buf.len()) });
    unsafe { CStr::from_ptr(buf.as_ptr()) }.to_string_lossy().into_owned()
}

fn save() -> Vec<u8> {
    let n = retro_get_memory_size(0);
    assert_eq!(n, 0x20000);
    unsafe { std::slice::from_raw_parts(retro_get_memory_data(0) as *const u8, n) }.to_vec()
}

fn insert(t: &DiskControl, i: u32) {
    unsafe {
        assert!((t.set_eject_state)(true));
        assert!((t.set_image_index)(i));
        assert!((t.set_eject_state)(false));
        assert_eq!((t.get_image_index)(), i);
    }
}

#[test]
fn a_card_file_reaches_the_program() {
    let dir = std::env::temp_dir().join(format!("cboy-cards-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("Cards")).unwrap();
    let mut short = vec![0u8; 0x1C * 48];
    short[1] = 0x30;
    std::fs::write(dir.join("Cards/Berry.bin"), &short).unwrap();
    let mut long = vec![0u8; 2912 * 2];
    (long[1], long[2913]) = (3, 3);
    std::fs::write(dir.join("Cards/Balloon.raw"), &long).unwrap();
    // A game with the same ending, and something of a card's size that is none.
    std::fs::write(dir.join("Sonic.bin"), vec![1u8; 0x20000]).unwrap();
    std::fs::write(dir.join("Other.bin"), vec![1u8; 1344]).unwrap();

    let rom = cartridge();
    let path = CString::new(dir.join("reader.gba").to_str().unwrap()).unwrap();
    let info = RetroGameInfo { path: path.as_ptr(), data: rom.as_ptr().cast(), size: rom.len(), meta: std::ptr::null() };
    let frames = |n| (0..n).for_each(|_| unsafe { retro_run() });
    retro_set_environment(env);
    retro_set_video_refresh(video);
    retro_set_audio_sample_batch(audio);
    retro_set_input_poll(poll);
    retro_set_input_state(input);
    retro_init();
    assert!(unsafe { retro_load_game(&info) });
    {
        let table = TABLE.lock().unwrap();
        let t = table.as_ref().expect("the reader offers its cards");
        assert_eq!(unsafe { (t.get_num_images)() }, 3);
        assert_eq!([0, 1, 2].map(|i| label(t, i)), ["Balloon (1 of 2)", "Balloon (2 of 2)", "Berry"]);
        assert_eq!(unsafe { (t.get_image_index)() }, 3, "none is in yet");
        frames(60);
        assert_eq!(save()[0x123], 0xFF, "no card, nothing seen");
        insert(t, 2);
        frames(60);
        let kept = save();
        assert_eq!(kept[0x123], 0x42, "the program saw the card and wrote it down");
        assert_eq!(&kept[0xD000..0xD012], b"Card-E Reader 2001");
        // A card added while the game runs is offered too, and the chosen one stays chosen.
        std::fs::write(dir.join("Cards/Apple.bin"), &short).unwrap();
        assert_eq!(unsafe { (t.get_num_images)() }, 4);
        assert_eq!(label(t, unsafe { (t.get_image_index)() }), "Berry");
        insert(t, 0);
    }
    retro_unload_game();
    retro_deinit();
    // Another game has no cards to offer.
    *TABLE.lock().unwrap() = None;
    let mut plain = rom.clone();
    plain[0xAC..0xB0].copy_from_slice(b"AAAE");
    let info = RetroGameInfo { path: path.as_ptr(), data: plain.as_ptr().cast(), size: plain.len(), meta: std::ptr::null() };
    assert!(unsafe { retro_load_game(&info) });
    assert!(TABLE.lock().unwrap().is_none());
    retro_unload_game();
    retro_deinit();
    let _ = std::fs::remove_dir_all(&dir);
}
