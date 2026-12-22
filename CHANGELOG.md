# Changelog

All notable changes to this project are documented in this file. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow
[Semantic Versioning](https://semver.org/).

## [Unreleased]

### Added
- Redesigned menus and in-game display for computer, tablet and phone, in portrait and landscape.
- A look for each world: painted backdrop, renderer and boss drawing. The `Auto` renderer picks them; `F1` or the options page still forces one renderer everywhere.
- One boss behaviour per world, with its own movement and attacks.
- Best time, best score and three medals per sector (cleared, flawless, fast), shown on the result card and on the sector pages.
- `Continue` button on the home page.
- Daily board: the same sector and the same capsule draw for everybody, with a streak and a result to share.
- Share links for levels: opening one offers to play or save the level.
- Eight ball trails unlocked by medals, and six achievements.
- Volume settings for the effects and the music, and a reduced motion setting.
- Link preview image and home screen icons on the web.
- Loading bar on the web page, and a readable error screen with a retry button when the game cannot start.
- Sounds for a lost life, a cleared sector and a game over.
- Level codes can be imported and exported through the clipboard on native builds.
- Page icon, description and web app manifest.
- Smoke test that starts the real web bundle in headless Chrome, and a Linux CI job.

### Changed
- Boss fights are shorter: bosses have fewer hit points.
- A ball that touches neither the paddle, a boss nor a breakable brick for ten seconds is nudged out of its loop.
- `R` asks for a second press before it restarts a run in progress.
- Victory and game over screens stay up for at least half a second.
- Winning the last campaign sector leads back to the chapters page.
- `F4` no longer ends a campaign run in progress.
- On the web, the high score and the unlocked sector only go up: a second tab cannot lower them.
- `main.rs` is split into rendering, effects, hotkeys, editor input and resume modules.

### Fixed
- Lasers could pass through mini-bricks at low frame rates.
- Testing a level from the editor damaged the drawn board.
- Two tabs or windows could erase each other's saved levels.
- On touch screens the paddle could stop answering after a pause.
- The paddle jumped to the pointer when a run was resumed.
- Clearing a board on the tick the last ball leaves now counts as a win.
- The combo no longer carries over from one board to the next.
- Paste did not work in the level import field.
- Sound kept playing when the page was hidden.
- The game could sit under the notch or the home indicator of a phone.
- Trackpad scrolling turned several menu pages at once.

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
