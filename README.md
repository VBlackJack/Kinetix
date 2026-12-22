# KINETIX

> [Lire en français](README.fr.md)

![A comet breaking an arc of crystal bricks in front of a cyan and magenta portal](web/og.jpg)

**Play in the browser:** https://vblackjack.github.io/Kinetix/

**KINETIX** is a modern, high-velocity brick breaker written in Rust: an 800-sector campaign across 8 worlds, each with its own look and bosses, medals to collect, a daily board, and a level editor whose boards can be shared with a link. It runs in the browser (computer and phone) and on Windows. The Linux build is compiled and tested in CI, but nobody has played it yet.

## Architecture

- [`crates/kinetix-core`](crates/kinetix-core): Pure Rust physics engine (same seed and same time steps, same run), sub-stepped collision detection, power-up synergies, JSON configuration, and i18n catalog (`en` / `fr`).
- [`crates/kinetix-app`](crates/kinetix-app): Hardware-accelerated game client (`macroquad`, WebGL and desktop): menus, visual themes, painted backdrops, particles, touch controls, records and daily board.
- [`crates/kinetix-levelforge`](crates/kinetix-levelforge): Headless campaign generator, structural validator, and seeded bot simulator (`good` and `casual` presets).
- [`assets/`](assets): Externalized configuration (`game_config.json`, `themes.json`, `worlds.json`, `trails.json`, `levels.json`, `satisfaction.json`, `satisfaction_fine.json`), artwork (`art/`) and localization catalogs (`locales/en.json`, `locales/fr.json`).

## Campaign Worlds (800 Sectors)

The campaign spans 800 sectors across 8 worlds of 100 sectors each, with mid-world boss arenas at sector 50 of each world and world-finale boss arenas at sector 100 of each world:

1. **World 1: Ignition Grid** (Sectors 1-100) - includes the 15 legacy prologue sectors and generated thermal reactor sectors.
2. **World 2: Quantum Warp** (Sectors 101-200) - ghost silhouettes (`G`) and phase corridors.
3. **World 3: Omega Forge** (Sectors 201-300) - moving conveyor lanes (`M`) and steel anvil bastions (`#`).
4. **World 4: Cryo Matrix** (Sectors 301-400) - paired portal shortcuts (`T`) and frost lattices.
5. **World 5: Solar Citadel** (Sectors 401-500) - bumper pinball bays (`B`) and explosive caldera chains (`E`).
6. **World 6: Prism Labyrinth** (Sectors 501-600) - regenerating crystal shields (`R`) and prism facets.
7. **World 7: Void Horizon** (Sectors 601-700) - multi-mechanic synthesis across asymmetric void arenas.
8. **World 8: Singularity Throne** (Sectors 701-800) - endgame gauntlet culminating in `APEX ARCHON [FINAL BOSS]` at Sector 800.

Generated sectors are composed, not scattered. Each one is a hand-authored motif (48 icons, glyphs, mandalas, checkerboards, diagonals, arrows, staircases and spirals) carrying one whole mechanic feature: steel flanks, explosive cages, domino fuses, ghost bands, conveyor lanes, portal pairs, bumpers or regenerating shields. About 40% of the regular sectors are mirror-symmetric by construction, the others are structured asymmetric offsets, and the last sector of each block that does not end on a boss is a showcase set piece. Mechanics debut in order (ghost bricks in world 2, moving bricks in 3, portals in 4, bumpers in 5, regenerating bricks in 6). `levelforge simulate` plays every sector 8 times with a skilled bot on fixed seeds, and refuses a pack where a generated sector is cleared fewer than twice. On other seeds, measured in December 2026, that bot clears about 34% of the attempts in world 1 and 25% in world 8.

The 19 bosses (sectors 5, 10 and 15, then every 50 sectors) fight in the style of their world: each world has its own movement and attacks, such as aimed shots, volleys or phases during which the boss cannot be hit.

## Visual Renderers

The game ships 8 renderers. By default (`Auto`) each world uses its own, with its own painted backdrop. `F1` or the options page forces one of them everywhere:

1. **Cyber-Neon**: Synthwave glow.
2. **Industrial Forge**: Heavy metal.
3. **Classic 98**: Beveled arcade.
4. **Hologram Matrix**: Wireframe data.
5. **Crystal Prism**: Faceted gems.
6. **Solar Magma**: Volcanic core.
7. **Arctic Cryo**: Frosted glass.
8. **Synth Sunset**: Outrun horizon.

## Menu and Game Modes

The game opens on a menu driven by mouse, keyboard or touch:

- **Continue**: resumes the run in progress, or starts the next sector to clear.
- **Campaign**: pick a chapter (world), then any unlocked sector. Best time, best score and medals are kept for each sector.
- **Medals**: three per sector: cleared, flawless (no life lost) and fast (under the target time). They unlock ball trails, chosen in the options.
- **Daily board**: one sector a day, the same for everybody. It keeps a streak, and the result can be shared as text. The day changes at midnight UTC.
- **Satisfaction mode**: relaxed boards with no sudden death and no saved progress. Five steel-chamber boards on the regular 15-column grid, then three mini-brick boards (`RINGED PLANET`, `TIDE`, `SPIRAL`): about 1,500 small bricks drawing a picture inside a steel frame with a single entrance, so the ball gets in and clears the field from the inside.
- **Editor**: paint a 15 x 10 board, test it, export it as a share link, or press `S` to save it into **My levels** (up to 50 levels), from where it can be replayed or deleted. Opening a share link offers to play or save the level, and never starts it alone.
- **Options**: language, renderer, volume of the effects and of the music, reduced motion, ball trail and controls.
- **Pause** (`P` or `Esc`): resume, restart, options or back to the menu.

### Fine-grid levels

A level definition may carry an optional `cell` object, for example `"cell": { "h": 13, "gap": 2 }`, which sets the row height and the gap between bricks in pixels. The column count still comes from the row length. Without `cell`, a level keeps the original 26 px rows and 5 px gaps, so the campaign is unchanged. Fine boards accept only empty cells (`0`), coloured bricks (`1`-`9`) and steel (`#`), and are checked by `validate_fine_level` in the test suite. The editor and share codes stay on the 15 x 10 grid.

## Prerequisites

- Rust stable.
- Windows: the MSVC toolchain (`rustup default stable-msvc`). The GNU toolchain fails to link natively.
- Web build: `rustup target add wasm32-unknown-unknown`.
- Python, only for `-Serve`.

## Quick Start (PowerShell)

```powershell
# Run native desktop version
cargo run -p kinetix-app

# Run test suite
cargo test

# Validate and simulate the campaign level pack
cargo run --release -p kinetix-levelforge -- validate
cargo run --release -p kinetix-levelforge -- simulate

# Build and serve WebAssembly version on http://localhost:8080
.\scripts\Build-Web.ps1 -Serve
```

## Sound, Save Data, and Campaign Migration

The web and Windows builds have the same effects and music; the macOS and Linux builds stay silent. The sound is synthesized by the game: there is no audio file. On Windows it stops while the window is not in front, and it follows the default output of Windows, for instance a headset plugged in during a run.

No sound? Press `M` (effects) and `B` (music), or look at the volumes in the options: a choice made in an earlier, silent version was saved. Set the environment variable `KINETIX_NO_SOUND=1` to start the game without opening the audio output. On a PC whose Windows audio is damaged, if the game closes by itself at start, this variable lets it start.

Progress (high score, unlocked sectors, theme, language, sound settings) is saved on every platform: in the browser storage on the web (16-bit sector unlock packing), and in a `progress.json` file on native builds:

- Windows: `%APPDATA%\Kinetix\progress.json`
- macOS: `$HOME/Library/Application Support/Kinetix/progress.json`
- Linux and others: `$XDG_DATA_HOME/kinetix/progress.json`, or `$HOME/.local/share/kinetix/progress.json` when `XDG_DATA_HOME` is unset

A missing file starts from the defaults. A file that cannot be read (corrupt, or written by a newer version) is kept as `progress.json.bak` before the first save of the session, and the game starts from the defaults. If no user data directory can be resolved, progress is not saved. Delete the file to reset your progress.

Levels saved from the editor live next to it in `library.json` on native builds (with the same `.bak` rule), and in one browser storage key on the web. Records (`records.json`), daily results (`daily.json`), the chosen trail (`trail.json`) and the volumes (`prefs.json`) follow the same pattern. Saves from version 0.1.0 are read as they are: every sector before the last unlocked one counts as cleared.

**Save compatibility and legacy boss re-tiering**: The original 15 sectors (1-15) preserve their exact brick layouts and boss flags inside **World 1: Ignition Grid** (Sectors 1-100). Legacy bosses at sectors 5 (`IGNITION WARDEN`), 10 (`CHRONO ARCHON`), and 15 (`OMEGA EMPEROR`) are re-tiered to World 1 (`HP = 16`). Existing saves that had unlocked any sector in 1-15 keep that exact sector unlocked in World 1; Worlds 2 (Sectors 101-200) and 3 (Sectors 201-300) now start at sectors 101 and 201, so saves that had only reached sectors 6-15 will see Worlds 2 and 3 locked until sector 101 / 201 is reached.

## Licenses

- Code: Apache License 2.0 ([`LICENSE`](LICENSE)) - Copyright 2026 Julien Bombled.
- Bundled `vendor/macroquad`: macroquad 0.4.16 (MIT OR Apache-2.0) with the upstream fix for its glyph atlas overflow on WebAssembly, applied through `[patch.crates-io]` until a fixed release ships. See [`vendor/macroquad/PATCH.md`](vendor/macroquad/PATCH.md).
- Audio output of the Windows build: [`cpal`](https://github.com/RustAudio/cpal) (Apache-2.0).
- UI font: Barlow, under the SIL Open Font License 1.1 ([`assets/fonts/OFL.txt`](assets/fonts/OFL.txt)).
