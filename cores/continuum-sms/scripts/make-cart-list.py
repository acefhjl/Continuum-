#!/usr/bin/env python3
"""Writes src/cart_list.rs, cGear's list of cartridges a file alone can't describe, from MAME's
software lists for these consoles (hash/sms.xml, gamegear.xml and sg1000.xml, which MAME publishes
under CC0-1.0: free of any licence).

Only the unusual ones: a cartridge wired some other way than Sega's own (extra RAM, a save chip,
its own banking), and Game Gear cartridges that switch the console to its Master System mode. Then
the Master System games made for Europe alone, whose consoles run at 50 Hz.

    python3 scripts/make-cart-list.py /path/to/mame/hash
"""

import os
import re
import sys
import xml.etree.ElementTree as ET

# MAME's board name: cGear's Mapper. None: hardware cGear doesn't have.
SLOTS = {
    "codemasters": "Codemasters",
    "eeprom": "Eeprom",
    "korean": "Korean",
    "korean_nb": "Flat",
    "korean_188in1": "Korean188",
    "zemina": "Msx",
    "nemesis": "Nemesis",
    "janggun": "Janggun",
    "hicom": "HiCom",
    "4pak": "FourPak",
    "dahjee_typea": "DahjeeA",
    "dahjee_typeb": "DahjeeB",
    "castle": "CartRam8",
    "othello": "CartRam2",
    "level3": None,
    "seojin": "SeoJin",
    "terebi": None,
    "cardcatcher": None,
    "xterminator": None,
    "mgear": None,
}

# Korean collections MAME's list doesn't have: the CRC-32 and board of each dump on SMS Power, as
# Gearsystem's list gives them.
COLLECTIONS = [
    (0xE6C9C046, "Zemina8000", "Zemina Best 25 (Korea)"),
    (0xD8169FE2, "Zemina8000", "Zemina Best 39 (Korea)"),
    (0x3C339D9E, "Zemina8000", "Zemina Best 88 (Korea)"),
    (0x7CD51467, "Zemina4in1", "Zemina 4-in-1 (Korea)"),
    (0x4342DB9D, "Sms32k", "11 Hap Gam-Boy (Korea)"),
    (0x1B3E032E, "Msx32k", "2 Hap in 1 (Korea)"),
    (0xBA5EC0E3, "Korean188", "128 Hap (Korea)"),
    (0xC76601E0, "Korean188", "Game Mo-eumjip 188 Hap (Korea, v1)"),
    (0x38B3A72F, "Msx8k0300", "Game Chongjiphap 200 (Korea)"),
    (0xD3056492, "Msx8k0300", "Super Game 270 Hap (Korea)"),
    (0xAB07ECD4, "Msx8k0300", "Super Game World 260 Hap (Korea)"),
    (0x0CDE0938, "Msx8k0300", "Super Game World 30 Hap (Korea, v0)"),
    (0xE6AD4D4B, "Msx8k0300", "Super Game World 30 Hap (Korea, v1)"),
    (0xC29BB8CD, "Msx8k0300", "Super Game World 75 Hap (Korea)"),
    (0x660BF6EC, "Msx8k0300", "Super Multi Game - Super 75 in 1 (Korea)"),
    (0xEB7790DE, "Msx8k0300", "Super Multi Game - Super 125 in 1 (Korea)"),
    (0xEDB13847, "SuperFffe", "Super Game 45 (Korea)"),
    (0x4E202AA2, "SuperBffc", "Super Game 180 (Korea)"),
    (0xBA5D2776, "SuperBffc", "Super Game 200 (Korea)"),
    (0xA841C0B7, "SuperBffc", "Super Game 52 Hap (Korea)"),
    (0x1B8956D1, "SuperFff3", "Super Game 150 (Korea)"),
    (0xD9EF7D69, "SuperFff3", "Super Game 270 (Korea)"),
    (0xF60E71EC, "MegaFff5", "Jaemiissneun Game Mo-eumjip 42 Hap (Korea)"),
    (0x53904167, "MegaFff5", "Jaemiissneun Game Mo-eumjip 65 Hap (Korea)"),
    (0x7F667485, "MegaFff5", "Mega Mode Super Game 138 (Korea)"),
    (0xC0AC6956, "MegaFff5", "Pigu-Wang 7 Hap (Korea)"),
    (0x919B4B6E, "MegaFff0", "Mega Mode Super Game 30 (Korea)"),
]


def europe_only(title):
    """The brackets in a title name Europe (or Australia, 50 Hz too) and nowhere with 60 Hz that
    the game was made for (Brazil and Korea got Europe's cartridges as they were)."""
    places = set(re.findall(r"\w+", " ".join(re.findall(r"\(([^)]*)\)", title))))
    return bool(places & {"Europe", "Australia"}) and not places & {"USA", "Japan", "World"}


def main():
    rows = {}
    europe = {}
    for name in ("sms", "gamegear", "sg1000"):
        for sw in ET.parse(os.path.join(sys.argv[1], name + ".xml")).getroot().findall("software"):
            title = sw.findtext("description")
            if name == "sms" and europe_only(title):
                europe.update((int(r.get("crc"), 16), title) for r in sw.iter("rom") if r.get("crc"))
            for part in sw.findall("part"):
                feats = {f.get("name"): f.get("value") for f in part.findall("feature")}
                slot = feats.get("slot")
                if slot is not None and slot not in SLOTS:
                    raise SystemExit(f"{title}: unknown slot {slot}")
                sms_mode = feats.get("pin_42") == "sms_mode"
                if slot is None and not sms_mode:
                    continue
                if slot is not None and SLOTS[slot] is None:
                    continue
                roms = [r for a in part.findall("dataarea") if a.get("name") == "rom" for r in a.findall("rom") if r.get("crc")]
                if len(roms) != 1:
                    raise SystemExit(f"{title}: {len(roms)} ROMs")
                crc = int(roms[0].get("crc"), 16)
                mapper = SLOTS[slot] if slot else "Sega"
                old = rows.get(crc)
                if old and old[0] != mapper:
                    raise SystemExit(f"{title}: two boards for one file")
                rows[crc] = (mapper, sms_mode or bool(old and old[1]), title)
    for crc, mapper, title in COLLECTIONS:
        if crc in rows:
            raise SystemExit(f"{title}: MAME has it now")
        rows[crc] = (mapper, False, title)
    out = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "src", "cart_list.rs")
    with open(out, "w", encoding="utf-8") as f:
        f.write("""// Generated by scripts/make-cart-list.py from MAME 0.289's hash/sms.xml, gamegear.xml and
// sg1000.xml (CC0-1.0), and its own list of Korean collections. Do not edit by hand: run the script again.

use crate::bus::Mapper;

/// A cartridge its file can't describe: the CRC-32 of its contents, how it is wired, whether it is
/// a Game Gear cartridge that puts the console in its Master System mode, and its title.
pub struct Known {
    pub crc: u32,
    pub mapper: Mapper,
    pub sms_mode: bool,
    pub title: &'static str,
}

pub static KNOWN: &[Known] = &[
""")
        for crc, (mapper, sms_mode, title) in sorted(rows.items()):
            title = title.replace("\\", "\\\\").replace('"', '\\"')
            f.write(f'    Known {{ crc: 0x{crc:08x}, mapper: Mapper::{mapper}, sms_mode: {str(sms_mode).lower()}, title: "{title}" }},\n')
        f.write("""];

/// The CRC-32s of the Master System games made for Europe alone.
static EUROPEAN: &[u32] = &[
""")
        for crc, title in sorted(europe.items()):
            f.write(f"    0x{crc:08x}, // {title}\n")
        f.write("""];

/// Whether a cartridge of this CRC-32 was made for Europe's 50 Hz consoles alone.
pub fn european(crc: u32) -> bool {
    EUROPEAN.binary_search(&crc).is_ok()
}

/// The list's entry for this cartridge, if it has one.
pub fn find(rom: &[u8]) -> Option<&'static Known> {
    let crc = crc32(rom);
    KNOWN.binary_search_by_key(&crc, |k| k.crc).ok().map(|i| &KNOWN[i])
}

/// CRC-32 as zip files use it.
pub fn crc32(data: &[u8]) -> u32 {
    let mut c = !0u32;
    for b in data {
        c ^= u32::from(*b);
        for _ in 0..8 {
            c = (c >> 1) ^ (0xEDB8_8320 & (c & 1).wrapping_neg());
        }
    }
    !c
}
""")
    print(len(rows), "cartridges,", len(europe), "European games")


main()
