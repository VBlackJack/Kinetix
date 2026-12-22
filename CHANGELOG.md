# Changelog

All notable changes to this project are documented in this file. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow
[Semantic Versioning](https://semver.org/).

## [0.3.0] - 2026-12-22

### Added
- Sound in the Windows build: the same effects and music as the web build, synthesized by the game with no audio file. The macOS and Linux builds stay silent.
- On Windows, the sound stops while the window is not in front and follows the default output of Windows.
- `KINETIX_NO_SOUND=1` starts the game without opening the audio output.

### Changed
- A sound or volume choice saved by an earlier, silent Windows version now applies: if there is no sound, press `M` (effects) and `B` (music), or look at the volumes in the options.

## [0.2.0] - 2026-12-22

### Added
- Redesigned menus and in-game display for computer, tablet and phone, in portrait and landscape.
- A look for each world: painted backdrop, renderer and boss drawing. The `Auto` renderer picks them; `F1` or the options page still forces one renderer everywhere.
- One boss behaviour per world, with its own movement and attacks.
- Best time, best score and three medals per sector (cleared, flawless, fast). The sector pages show the medals and the best time; the result card also announces a new best score.
- `Continue` button on the home page.
- Daily board: the same sector and the same starting seed for everybody (the drops still depend on the order the bricks are broken in), with a streak and a result to share.
- Touch controls: slide to move the paddle, with buttons to launch, use the vortex and pause.
- Share links for levels: opening one offers to play or save the level.
- Eight ball trails, seven of them unlocked by medals, and six achievements.
- Volume settings for the effects and the music, and a reduced motion setting.
- Link preview image and home screen icons on the web.
- Loading bar on the web page, automatic retry of an interrupted download, and a readable error screen with a retry button when the game cannot start.
- Sounds for a lost life, a cleared sector and a game over.
- Level codes can be imported and exported through the clipboard on native builds.
- Page icon, description and web app manifest.
- Smoke test that starts the real web bundle in headless Chrome, and a Linux CI job.

### Changed
- Bosses have fewer hit points, take damage from lasers and drop bonus capsules as they lose health.
- Sudden death strikes no longer score, and they can hit the boss.
- `M` mutes the sound effects only; `B` controls the music.
- The level editor is hidden on touch screens; saved and shared levels can still be played there.
- A ball that touches neither the paddle, a boss nor a breakable brick for ten seconds is nudged out of its loop.
- `R` asks for a second press before it restarts a run in progress.
- Victory and game over screens stay up for at least half a second.
- Winning the last campaign sector leads back to the chapters page.
- `F4` no longer ends a campaign run from the game screen; go back to the menu first.
- On the web, the high score and the unlocked sector only go up: a second tab cannot lower them.
- The web bundle grows from 1.3 MB to 4.5 MB with the artwork, which loads after the start.
- `main.rs` is split into rendering, effects, hotkeys, editor input and resume modules.

### Fixed
- Lasers could pass through mini-bricks at low frame rates.
- Testing a level from the editor damaged the drawn board.
- Two tabs or windows could erase each other's saved levels.
- The paddle could not be moved with the keyboard: it kept returning to the mouse pointer.
- The Windows program needed the Visual C++ runtime to be installed; the C runtime is now linked into it.
- The paddle jumped to the pointer when a run was resumed.
- Clearing a board on the tick the last ball leaves now counts as a win.
- The combo no longer carries over from one board to the next.
- Sound kept playing when the page was hidden.
- Trackpad scrolling turned several menu pages at once.
- Only in the browser version published on 2026-11-12: paste did not work in the level import field, the paddle could stop answering on touch screens after a pause, and the page could sit under the notch of a phone.

## [0.1.0] - 2026-11-10

First public release.

### Added
- Deterministic brick breaker engine in Rust with sub-stepped collisions, power-ups, bosses and sudden death.
- 800-sector campaign across 8 worlds, with boss arenas at sectors 50 and 100 of each world.
- 8 visual renderers, switchable at any time with `F1`.
- Main menu driven by mouse, keyboard or touch: campaign chapters and sectors, options, controls, and a pause menu.
- Satisfaction mode: relaxed boards with no sudden death and no saved progress, including three mini-brick boards of about 1,500 bricks each.
- Optional `cell` field in level definitions for fine brick grids (row height and gap).
- Level editor with share codes, and a saved level library of up to 50 levels.
- English and French interface.
- Saved progress, settings and level library in the browser on the web and in a data folder on desktop.
- Web (WebAssembly) and Windows builds.

### Fixed
- Web startup crash caused by a glyph atlas overflow in macroquad 0.4.16, fixed with the upstream patch in `vendor/macroquad`.
