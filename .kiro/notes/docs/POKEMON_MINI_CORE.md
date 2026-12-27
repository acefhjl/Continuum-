# cMini: Continuum's Pokémon Mini emulator

cMini is the standalone Rust crate `cores/continuum-mini`, core ID `continuum_mini`, library
`continuum_mini_libretro_ios.dylib`, setting prefix `cmini_`. It is Continuum's own emulator. Its
yardstick is PokeMini, the emulator it replaces (libretro's PokeMini is the app's default
Pokémon Mini core and stays first until cMini has been played on the phone).

## The machine (29 October 2026)

Every part follows what PokeMini does, PokeMini's timings having been measured on the console by
Team Pokeme. Nothing of PokeMini's code is in cMini; PokeMini was read for behaviour and is run
next to cMini in the tests.

- `minx.rs`: the MINX processor, all 768 opcodes with their cycles, U's one-instruction delay, and
  the points where it asks the interrupt controller again (F's level or U changing).
- `irq.rs`: the interrupt controller, its fixed order of sources, the one accepted interrupt
  waiting for the processor.
- `timers.rs`: the seconds counter, the 256 Hz timer and its 32/8/2/1 Hz interrupts, the three
  programmable timers on both oscillators, 8- and 16-bit, timer 3's pivot.
- `prc.rs`: the picture chip, its 855-cycle steps, drawing at $18, copying at $39, the frame's end at
  $42, the rate divider, the processor waiting while it works, the background map and 24 sprites.
- `lcd.rs`: the LCD controller (its 9 pages, every command, the contrast and its levels) and the
  panel: analog fading over four frames, three shades or two.
- `ports.rs`: the buttons and their interrupts, the shock sensor, the battery sensor, the I/O port,
  the save chip's two-wire protocol (8 KiB), the motor.
- `audio.rs`: timer 3's pulse sampled at 44100 Hz as PokeMini's "direct PWM", through PokeMini's
  piezo model; the libretro low-pass softening.
- `machine.rs`: the memory map and the clocking: the processor runs at least 8 cycles (or gives 32
  to a working picture chip), then everything catches up, as PokeMini's libretro core runs it.
- `bios.rs`: cMini's own start-up program (below).
- `libretro.rs`: 96×64 at 72 Hz (60 Hz runs six frames to every five), stereo sound, the same
  buttons and turbo as PokeMini's core, the screen shake and rumble from the motor, the clock set
  from the phone's local time at every start, reset and loaded state, 8 KiB save RAM (the same
  payload as PokeMini's `.eep`, which the app imports), 8 KiB system RAM laid out as PokeMini's
  (RAM, then the I/O registers) for achievements, states of format 2 without the cartridge in them.

## The start-up program

With `cmini_bios` off, or with no whole `bios.min`, cMini runs its own start-up program, written
for cMini: it sets the console up, clears RAM and the LCD and enters the game at $2102 with exactly
the state PokeMini's free program hands over (every register, every I/O register but the picture
chip's frame count, RAM, the LCD's memory). Interrupts go to the cartridge's table or to a handler
the game put in RAM, and the services games call with CINT (suspend, shut down, the contrast,
the LCD, the RAM handler, the cartridge's power, the picture chip's rate, a pulse, the structure
test) give the same answers. With `cmini_bios` on and the player's `bios.min`, that runs instead.

## Games that save when they are switched off

PokeMini holds the power button for up to 72 frames as a game closes. cMini does it on a copy, each
time the app keeps the save (every so often, on leaving the game, on leaving the app): a copy of the
machine runs 72 frames with the power button pressed, and its save memory is what goes in the file
(memory id 0x5C02, `Machine::save_after_power_off`, engine `persist_battery_save`). The game being
played carries on untouched. Proved with a program of our own that saves only then
(`tests/libretro.rs`) and in the engine (`a_pokemon_mini_save_is_kept_as_switching_off_would_leave_it`).

## Infrared between two phones (27 December 2026)

A console's game expects its light answered within a few dozen processor cycles, which no connection
between phones can do. So the light never crosses: each phone runs BOTH consoles side by side
(`link.rs`, `run_together`, within an instruction or so of each other), and what crosses is the
buttons, a few frames ahead. `Phones` is one phone's half; its header explains the rest.

- It goes over the app's link session (the one cBoy's cable uses, libretro's packet interface), named
  `cmini-infrared-1:<game>:<start-up program>`. The engine refuses two phones whose names differ and
  says why (`netplay/session.rs`), and calls it "Infrared" instead of "Link cable". **Raise the 1
  whenever `Machine`'s saved form or the blocks change.**
- Both phones need the same game file: nothing of the game itself is ever sent. So a European and a
  Japanese copy can't face each other, though the real consoles could. Two phones, not the six
  players a few games allow in turns.
- `cmini_infrared` (on by default, read as a game starts; off gives the shared-game online play
  instead) and `cmini_infrared_delay` (Automatic starts at 3 frames and grows to 12 if it has to).
- Pins: bit 0 of $2061 receives, bit 1 sends (1 = lit), bit 5 high switches the port off; light
  arriving raises interrupt $0F. From pokemon-mini.net's I/O port and interrupt pages and from
  PokeRemote, which works televisions. PokeMini's own document has bits 0 and 1 the wrong way round.
- Whether a console sees its own light isn't known; here it doesn't.
- **Tried only with a program of our own** (`tests/common/flash.rs`), never with a real game or two
  real phones.

## Cheat codes (27 December 2026)

Nobody made a cheat device for this console, so codes are plain addresses (`cheats.rs`): `14E0:63`
in memory or in the cartridge, `14E0?05:63` only while the byte is 05, several joined with `+`.

## The console's own timing (27 December 2026)

`cmini_timing`, read as a game starts: **Console** (the default) or **PokeMini** (all as described
above, and what every comparison with PokeMini runs). `Machine::set_exact`. What Console changes, from
the measurements written down by Team Pokeme (pokemon-mini/pm-dev-docs) and read for behaviour in the
MiSTer core, which plays the official games this way:

- **A frame** is 55,638 cycles, 71.89 a second (PokeMini's: 55,575). The picture chip lets the
  processor go and raises its interrupt at count 3 of the next frame, not at the turn, so a game that
  draws gets 21 of the 65 counts to itself where PokeMini gives it about 23.
- **Timers** last their preset plus one, whatever happens meanwhile. PokeMini starts a count over at
  the end of the 8 or 32 cycles it ran out in, so notes were a little flat and moved while the
  picture chip drew (a 6,666.7 Hz test tone came out at 6,578.9; now it is right to 0.01%).
- **Sound** is the pulse's average over each sample, not a look at one moment of it. Quiet notes are
  thin pulses, and a single look caught or missed them by chance, which was the hiss in them.
- Everything is caught up after each instruction (PokeMini: each 8 cycles or more, 32 while the chip
  works). A frame takes about twice as long to work out, a fiftieth of the time there is on the test
  machine.
- States are the same either way: one from PokeMini's timing or an older build carries on. What the
  sound needs comes after the console in the state, with the colours. On infrared each phone's console
  keeps its own timing, on both phones.

`tests/console_timing.rs` checks these against the measurements, and that PokeMini's five programs
show the same pictures either way.

## Unofficial colour (27 December 2026)

The console has no colour. PokeMini's author gave it some with a file beside the game, `Game.min` and
`Game.minc` (made with PokeMini's Color Mapper): the colours of each tile's light and dark dots, one
pair for the tile or one for each quarter of it. `colour.rs` draws the picture chip's work a second
time with them, and the made-up colour chip at $20F0-$20F7 works with it (its two pages, the colours
for dots drawn straight into the frame buffer or the LCD, its switches).

- The game can't tell: its frame buffer, LCD and timing stay the console's. A saved state keeps the
  colours after the console, so states with and without them open either way, and on infrared only
  one phone needs the file.
- `cmini_colour`: On (each picture mixed with the one before, as PokeMini's desktop versions show it),
  On without mixing, Off. Without a `.minc` nothing changes. The file is importable, backed up and
  shared with its game (`CoreCatalog.companionExtensions`, `GameShare.parts`).
- The 256 colours come from a rule (hue in the low four bits, light to dark in the high four), and are
  PokeMini's to the last digit.
- Checked against PokeMini on its five programs and 16 made-up ones, with both kinds of file: every
  colour of every frame. **A real one, too:** Deathtrap, Gameblabla's free game, comes with its colour file
  (github.com/gameblabla/deathtrap-pm; not kept here). Played with random buttons for 12,000 frames,
  every colour was PokeMini's.

## How it is proved

`tests/console_pokemini.rs` runs PokeMini itself (`pmharness`, built by
`.kiro/notes/wip/tools/pokemini/build.sh`, kept in scratch) next to cMini, both started as
PokeMini's libretro core starts:

- instruction by instruction: registers, cycles and the processor's state at every step;
- frame by frame with buttons and the shake: RAM, the I/O registers, the LCD's memory, the panel's
  shades, every sound sample and every pixel at every frame;
- over PokeMini's five GPL example programs and 24 made-up programs that write and read every
  register at random, draw with the picture chip, talk to the save chip and take interrupts (a
  bug planted in the sprites, a timer's prescaler, the piezo model or the save chip is caught);
- the start-up program's hand-over and its services against PokeMini's free one.

On 29 October all agree: 300,000 instructions and 1,200 frames per program. `tests/cpu_pokemini.rs`
checks every opcode on 42,768 random states, interrupt check points included.
`tests/libretro.rs` drives the core as the app does (frames, sound counts, memory sizes, states
played back exactly in either timing, reset, 60 Hz). `tests/infrared.rs` joins two consoles over a slow connection.
Run them all, PokeMini set up first (without it the comparisons fail, they never pass unrun):

    cores/continuum-mini/scripts/test-all.sh

In the app's engine, `crates/emulator-bridge/tests/cmini_frontend.rs` builds cMini and runs it through
the real loader: picture, state, memory, cheats, a colour file, and two phones on infrared. It runs with every build's
Linux checks and never skips.

## Where cMini does what PokeMini meant, not what it does

- $2053-$2055 are three registers. PokeMini's writes to them run on into the I/O direction
  register's (missing `return`s); MAME keeps them apart. The test build of PokeMini is corrected
  the same way.
- The colour add-on's address and the LCD's column stay inside their memories (PokeMini's can
  run past them).
- The sound of each frame goes out with that frame. PokeMini's buffer holds it back about 80 ms.
- The start-up program's suspend gives back the interrupt priorities it changed (PokeMini's clears
  $2021), and its structure test returns properly (PokeMini's leaves a byte on the stack, so its
  return lands in the start-up program and the game starts over).
- With the player's `bios.min`, cMini starts at that program's own reset address. PokeMini's
  libretro core takes the address from its free program and runs the player's from there.

- In colour, a mirrored or turned-over sprite takes its quarters' colours with it (PokeMini leaves
  them where they were; its test build is corrected). And the colour picture follows what the game
  does to the LCD: off, moved up, turned over, all dark, inverted. PokeMini's stays as it was.

## Known gaps

- Infrared has not been tried with a real game or on two real phones.
- The console's own timing has been tried with six free programs, not with a commercial game. If one
  misbehaves, "PokeMini" is there.
- Not yet played on a phone: Built, untested.
