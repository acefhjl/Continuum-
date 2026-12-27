# cMini: Pokémon Mini settings inventory

Compared on 28 October 2026 with PokeMini libretro's 13 current settings. PokeMini stays the default. cMini uses the `cmini_` prefix and gives every setting a real effect.

| PokeMini setting | cMini | Effect |
|---|---|---|
| Video Scale | `cmini_video_scale` | Draws the 96×64 LCD at 1× through 6× before the app fits it. |
| 60Hz Mode | `cmini_60hz` | Drops each sixth 72 Hz picture, while machine and sound timing remain native. |
| LCD Filter | `cmini_lcd_filter` | None, scanlines, or visible dot-cell gaps. |
| LCD Mode | `cmini_lcd_mode` | Analog persistence, three shades, or two shades. |
| LCD Contrast | `cmini_contrast` | Changes the dark/light separation. |
| LCD Brightness | `cmini_brightness` | Moves the whole LCD range lighter or darker. |
| Palette | `cmini_palette` | Original yellow-green, monochrome, green, blue, red, sepia, or pink LCD. |
| Piezo Filter | `cmini_piezo` | Applies the measured AC-coupled piezo response. |
| Low Pass Filter | `cmini_lowpass` | Switches high-frequency softening on. |
| Low Pass Level | `cmini_lowpass_level` | Changes the filter cutoff. |
| Screen Shake | `cmini_shake` | Sets the amount associated with the hardware motor signal. |
| Controller Rumble | `cmini_rumble` | Scales the hardware motor signal sent through libretro rumble. |
| Turbo Button Period | `cmini_turbo` | Changes the Turbo A pulse period. |

## Hardware-backed extras

- `cmini_bios`: starts through the player's exact 4 KiB `bios.min`; off starts the cartridge directly at its documented entry point. cMini contains no replacement logo or made-up startup picture.
- `cmini_timing`: Console (the default) keeps time as measured on the real one, with truer notes; PokeMini keeps PokeMini's. Read as a game starts.
- `cmini_infrared` (on by default): two phones with the same game face each other over infrared, from the game menu. Off, the game menu offers shared online play instead. Read as a game starts. With nobody there the receiver stays dark.
- `cmini_infrared_delay`: how many frames the buttons wait for the other phone. Automatic starts at 3 and grows if the connection needs it.

## PokeMini's own, not in its libretro version

- `cmini_colour`: unofficial colours, for a game with its `.minc` file beside it. On mixes each picture with the one before; "On, no blending" doesn't; Off is the console's own picture.

The app already owns screen sizing, screen effects, fast-forward, rewind, controller remapping, achievements, and save-state slots, so cMini does not duplicate those controls.
