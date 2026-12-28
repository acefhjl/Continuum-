# Have any of the emulators been updated?

Checked automatically, weekly. **Last checked: 28 December 2026, 17:18 UTC.**

Written by `scripts/check-core-updates.sh`. Do not edit by hand; it is overwritten.

## What this page is, and is not

Each emulator in Continuum is locked to one exact version. That is deliberate: if the build
took whatever was newest, somebody else's change overnight could break the app with nothing
on this side having changed. The cost is that nothing announces when an emulator has
genuinely improved. This page is that announcement.

It covers every emulator: the ones built here from their author's code, and the ones
downloaded ready-made from the libretro buildbot. For the ones built here it also checks
whether our own patches still fit the author's newest code, so taking an update would not
start with a broken build.

**Nothing here has been taken.** Reading this page changes nothing about the app. Moving a
core to a newer version is a deliberate edit to `scripts/build-core.sh` (or
`scripts/fetch-buildbot-cores.sh` for a downloaded one), then a build, then a test on a
phone. A number in the tables below is an invitation to look, not a problem.

## 26 of 32 have newer code available

Built here. "New changes" counts every commit the author has made since our locked
version. A big number is not automatically important — it can be one real fix among a
hundred tidy-ups.

| Console | New changes since ours | Newest change | Our patches still fit | Our locked version |
| --- | --- | --- | --- | --- |
| **NES** | 104 | 2026-12-28 | — | `ac0d00a7` |
| **NES and SNES, Mesen 2 with Continuum patches** | 22 | 2026-12-20 | no (mesen2) | `4c4e069f` |
| **GBA + GB/GBC** | 3 | 2026-12-08 | — | `7a12d6d4` |
| **SNES, bsnes with a Continuum patch** | 16 | 2026-12-28 | yes | `05439f96` |
| **Master System, Game Gear and SG-1000, Gearsystem with a Continuum patch** (skipped `426d4eb6` on 16 October 2026: only the desktop app and the file-based save code changed; the emulator Continuum builds is the same; newer code since) | 136 | 2026-12-28 | yes | `4a801d22` |
| **Mega Drive, Sega CD and 32X, BlastEm with a Continuum patch** (skipped `2230addc` on 27 October 2026: only its makers' web-browser build changed (a new build job, and two network functions renamed for it, which Continuum never uses); the emulator Continuum builds runs the same code; newer code since) | 8 | 2026-12-24 | no (blastem) | `ab743653` |
| **PS1, interpreter only** | 65 | 2026-12-14 | yes | `c8816799` |
| **PlayStation, Beetle PSX HW (Vulkan) — step 4 proof core** (skipped `e57860d8` on 12 October 2026: 3-7% slower on the software renderer the app uses; newer code since) | 778 | 2026-12-28 | — | `5ec9909f` |
| **Nintendo DS, software renderer** | 13 | 2026-12-24 | — | `66b5d263` |
| **TurboGrafx-16 / PC Engine, software renderer** (skipped `4eee99c4` on 27 October 2026: only the Spanish and Swedish translations of its settings changed, and Continuum always shows them in English; the emulator Continuum builds is the same; newer code since) | 4 | 2026-11-27 | — | `3f946f27` |
| **Atari 2600, software renderer** | 66 | 2026-12-28 | — | `ba52c43b` |
| **Nintendo 64, software rasteriser and interpreter** | 865 | 2026-12-28 | no (parallel_n64, parallel_n64_jit) | `a8280501` |
| **Nintendo 3DS, Vulkan, interpreter CPU (no JIT)** | 165 | 2026-12-28 | no (azahar) | `6daa07ab` |
| **PSP, Vulkan, IR interpreter (no JIT, no dynarec)** | 3166 | 2026-12-28 | no (ppsspp) | `a838053e` |
| **Dreamcast, interpreter only (TARGET_NO_REC), optional** | 342 | 2026-12-27 | yes | `80471d57` |

Downloaded. The buildbot's build is a different file from ours; that alone does not say
what changed in it.

| Console | What the buildbot has | Our locked build |
| --- | --- | --- |
| **WonderSwan** | newer build (`157c0077`) | `0f3a7249` |
| **PC Engine CD** | newer build (`5b74e7ab`) | `aa2f4dd3` |
| **Amiga** (skipped `49ef1cd2` on 27 October 2026: same code as ours (5.3.1, 7387937); only rebuilt by the buildbot; newer code since) | newer build (`283fc97a`) | `6b07a207` |
| **Commodore 64** | newer build (`2e7cf58b`) | `4aa92357` |
| **DOS** | newer build (`ee17e574`) | `26d8a1c0` |
| **DOOM** (skipped `b5bed4d7` on 28 October 2026: turns the default sound and music volume to max, so DOOM’s sound clips; newer code since) | newer build (`20d0333f`) | `e7d16803` |
| **Atari Jaguar** (skipped `024c4337` on 12 October 2026: about 13% slower; newer code since) | newer build (`5929b760`) | `00356c5c` |
| **Atari 5200** | newer build (`65c586af`) | `3c166167` |
| **Virtual Boy** (skipped `2ee0c2c8` on 12 October 2026: about 19% slower; newer code since) | newer build (`4bb38d9c`) | `929bf667` |
| **Saturn** | newer build (`32746d18`) | `0f4c457f` |
| **Saturn Beetle** | newer build (`62c4293d`) | `43b790bd` |

The newest changes, as their authors describe them:

- **NES**
  - Sprite 0 hit and overflow by the dot
  - Length counters and writes in the same cycle
  - The frame counter of PAL consoles
  - Where in a line $2004 is read
  - Kid Dracula (World)
- **NES and SNES, Mesen 2 with Continuum patches**
  - libretro: don't override SNES high-res blend mode on load
  - libretro: report NES system RAM size
  - libretro: crop 8 lines top and bottom on NES by default
  - libretro: default the sample rate to the frontend's output rate
  - Merge pull request #16 from paperweightorder/libretro-overscan-aspect-cheats
- **GBA + GB/GBC**
  - libretro: add Switch 2 (libounce)
  - fix(gba/audio): rescale the FIFO DMA source offset to 32-bit width
  - Merge pull request #342 from hunterk/master
- **SNES, bsnes with a Continuum patch**
  - Merge remote-tracking branch 'bsnes/master'
  - libretro: fix webOS packaging
  - Merge pull request #64 from libretro/webos-fix
  - libretro: webOS CI fixes
  - libretro: webOS CI fix take 2
- **Master System, Game Gear and SG-1000, Gearsystem with a Continuum patch**
  - Open debugger entry dialogs near the pointer
  - Improve SG-1000 pattern table visualization and resizing. Fix #219
  - Disable pause when inactive by default
  - Remove Intel macOS builds and downloads
  - Remove the Libretro macOS build from GitHub Actions
- **Mega Drive, Sega CD and 32X, BlastEm with a Continuum patch**
  - libretro: load, format and save Sega CD backup RAM (#87)
  - libretro: Sega CD backup RAM options as in Genesis Plus GX (#88)
  - libretro: disc swap for the Sega CD (disk control interface, m3u playlists, the 
  - megawifi: answer the module commands games use for setup (#80)
  - megawifi: connect without stalling the 68000
- **PS1, interpreter only**
  - tests: cdrom: Pause resent during a SeekL until it is accepted
  - cdrom: fix seek getting stuck
  - cdrom: lessen effects of reset/init
  - Merge branch 'master' (Dec 07 2026) into libretro
  - cheats: DuckStation 90/A7 code types, code patches reach the dynarec
- **PlayStation, Beetle PSX HW (Vulkan) — step 4 proof core**
  - Patches: lists are read where they lie, and the lane check is inline
  - Shaded and blended polygons, sprites and lines cost less
  - GPU: dots are counted without dividing, commands taken out at once
  - CPU: RAM a patch's section changed is put back by blocks
  - Lightrec: a jump to nowhere ends there, and the same way each time
- **Nintendo DS, software renderer**
  - ci: skip optional Qt OpenGL runtime deployment
  - Merge pull request #220 from libretro/codex/fix-build-ci
  - Merge pull request #219 from sunlollyking/load-from-path
  - Merge pull request #218 from veralvx/master
  - ARMJIT_Linkage.S: emit .note.GNU-stack on ELF targets only
- **TurboGrafx-16 / PC Engine, software renderer**
  - Fetch translations & Recreate libretro_core_options_intl.h
  - Fetch translations & Recreate libretro_core_options_intl.h
  - Fetch translations & Recreate libretro_core_options_intl.h
  - Fetch translations & Recreate libretro_core_options_intl.h
- **Atari 2600, software renderer**
  - Options with categories and descriptions
  - Hide the options that do nothing for a game
  - Name the buttons of the controllers that a game has
  - A memory map with the RAM of the cartridge
  - ARM cartridges on every big endian console
- **Nintendo 64, software rasteriser and interpreter**
  - GLideN64: a picture of fewer lines stays in the middle of the screen
  - GLideN64: a picture drawn over several interrupts keeps its render modes
  - glN64, Rice: the shade and the fog evenly along the screen, as the RDP
  - glN64: the microcodes it knows by their checksum, and DKR's triangles
  - glN64: what a list says of textures, lights and sprites, bounded
- **Nintendo 3DS, Vulkan, interpreter CPU (no JIT)**
  - android: Cache the resolved user directory (#2839)
  - video_core: Fix unsupported texture filtering for shadow-textures (#3026)
  - core: Expose current renderer ID to the guest (#3042)
  - libretro: Only enable supported custom border color features (#3047)
  - video_core: Several shader JIT improvements (#3063)
- **PSP, Vulkan, IR interpreter (no JIT, no dynarec)**
  - RetroAchievements: Don't hide status messages when "Notification screen position
  - GameScreen: Rename the "Game info" link to "Compatibility reports"
  - Translate "Compatibility reports"
  - Merge pull request #23649 from hrydgard/fix-ds4-bluetooth-reports
  - Merge pull request #23660 from hrydgard/xmb-boot-no-spinner
- **Dreamcast, interpreter only (TARGET_NO_REC), optional**
  - dynarec: partial revert of 332fdd15
  - lua, audio: address the review comments on #2704 and #2705 (#2712)
  - New translations flycast.pot (Swedish) (#2714)
  - tests: run the SH4 op tests on the recompiler (#2713)
  - Merge remote-tracking branch 'origin/master' into dev

## Already on the newest code

| Console | Comes from | Our locked version |
| --- | --- | --- |
| Symbian / N-Gage, Continuum Symbian on EKA2L1 (dyncom interpreter, no JIT), optional | built here | `661031f9` |
| Neo Geo Pocket | downloaded | `0d9932e1` |
| SuperGrafx | downloaded | `19e3804e` |
| Atari Lynx | downloaded | `b2d2c86e` |
| Atari 7800 | downloaded | `69ff2105` |
| Pokemon Mini | downloaded | `ea44fd3e` |

