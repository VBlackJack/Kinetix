/*
 * Copyright 2026 Julien Bombled
 *
 * Licensed under the Apache License, Version 2.0 (the "License");
 * you may not use this file except in compliance with the License.
 * You may obtain a copy of the License at
 *
 *     http://www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing, software
 * distributed under the License is distributed on an "AS IS" BASIS,
 * WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 * See the License for the specific language governing permissions and
 * limitations under the License.
 */

//! Named layout anchors and game-feel tuning values. Layout values are in arena units
//! (the 1920x1080 reference space); text inside a panel is positioned as `PANEL_X + offset`.

use macroquad::prelude::{Color, KeyCode};

// ---- Window ----
pub const WINDOW_TITLE: &str = "KINETIX";
pub const WINDOW_WIDTH: i32 = 1920;
pub const WINDOW_HEIGHT: i32 = 1080;
pub const WINDOW_SAMPLE_COUNT: i32 = 8;
pub use kinetix_core::physics::MAX_FRAME_DT;
pub const MIN_RENDER_W: f32 = 640.0;
pub const MIN_RENDER_H: f32 = 360.0;
pub const MS_PER_SEC: f64 = 1000.0;

// ---- Background ----
/// Colour of the bars around the arena when the window is not 16:9 is black; this is the dim
/// opacity drawn over the backdrop outside the arena viewport.
pub const LETTERBOX_DIM_ALPHA: f32 = 0.35;
/// Starfield extent relative to the arena on each axis (covers extreme window aspect ratios).
pub const STARFIELD_EXTENT_FACTOR: f32 = 3.5;
/// Star count for the arena area alone.
pub const STARFIELD_BASE_COUNT: usize = 260;
/// Warp grid cell size.
pub const WARP_GRID_STEP: f32 = 48.0;

// ---- VFX caps: the oldest entries are dropped past these limits ----
pub const MAX_PARTICLES: usize = 2048;
pub const MAX_SHARDS: usize = 256;
pub const MAX_SHOCKWAVES: usize = 32;
pub const MAX_ARCS: usize = 32;
pub const MAX_POPUPS: usize = 48;
pub const MAX_EVENTS: usize = 64;

// ---- End screens and restart ----
/// Time an end screen stays up before a click, a key or a tap may leave it.
pub const END_SCREEN_LOCK_SEC: f64 = 0.5;
/// Time within which a second [R] confirms the restart of a live run.
pub const RESTART_CONFIRM_SEC: f64 = 2.0;

// ---- Menu data ----
/// Start of the bracketed marker the level data appends to boss sector names ("[BOSS]",
/// "[FINAL BOSS]"); the menu draws its own marker instead.
pub const BOSS_MARKER_OPEN: &str = " [";

// ---- Menu wheel ----
/// Wheel travel that turns one list page, in the unit of the platform: a mouse notch is 120 on
/// Windows, about 100 pixels in a browser (a trackpad sends many small steps), 1 elsewhere.
pub const WHEEL_PAGE_THRESHOLD: f32 = if cfg!(target_arch = "wasm32") {
    50.0
} else if cfg!(target_os = "windows") {
    120.0
} else {
    1.0
};

// ---- Persistence ----
/// Minimum delay between two automatic saves triggered by a new high score.
pub const HIGH_SCORE_SAVE_INTERVAL_SEC: f64 = 5.0;

// ---- Score popups ----
pub const POPUP_POINTS_PREFIX: &str = "+";
pub const POPUP_MULTIPLIER_OPEN: &str = " (x";
pub const POPUP_MULTIPLIER_CLOSE: &str = ")";
/// Combo multiplier at or below which the popup shows the points only.
pub const POPUP_MULTIPLIER_HIDDEN_MAX: u32 = 1;

// ---- Menu placeholders ----
/// Placeholders replaced by the first and last sector ids of a world in `menu.sector_range`.
pub const FIRST_PLACEHOLDER: &str = "{first}";
pub const LAST_PLACEHOLDER: &str = "{last}";
/// Placeholder replaced by the new entry id in `menu.library.label.default_name`.
pub const LIBRARY_NAME_PLACEHOLDER: &str = "{n}";

// ---- Game feel ----
/// Multiplier applied to the raw mouse delta while the native cursor grab is active.
pub const NATIVE_RAW_MOUSE_SENSITIVITY: f32 = 1.0;
/// Keyboard paddle speed, in arena units per second.
pub const KEYBOARD_PADDLE_SPEED: f32 = 1350.0;
/// Upper bound of the screen shake amplitude. Also the margin the backdrop extends past the
/// window on each side so the shaking camera never reveals the clear colour.
pub const SCREEN_SHAKE_MAX: f32 = 24.0;
pub const SCREEN_SHAKE_MINOR_MAX: f32 = 16.0;
pub const SCREEN_SHAKE_DECAY_PER_SEC: f32 = 28.0;
pub const SHAKE_BRICK_DESTROYED: f32 = 4.2;
pub const SHAKE_EXPLOSION: f32 = 14.0;
pub const SHAKE_LIGHTNING: f32 = 7.0;
pub const CHROMATIC_DECAY_PER_SEC: f32 = 3.2;
pub const CHROMATIC_EXPLOSION: f32 = 1.0;
pub const CHROMATIC_LIGHTNING: f32 = 0.65;
/// Hit-stop duration after an explosion, and the time scale applied while it lasts.
pub const HIT_STOP_SEC: f32 = 0.045;
pub const HIT_STOP_TIME_SCALE: f32 = 0.15;

// ---- Particle recipes ----
pub const BRICK_PARTICLES_HIT: usize = 12;
pub const BRICK_PARTICLES_DESTROYED: usize = 30;
pub const BRICK_PARTICLE_LIFE: f32 = 0.52;
pub const BRICK_PARTICLE_SPEED: (f32, f32) = (120.0, 520.0);
pub const BRICK_PARTICLE_SIZE: (f32, f32) = (3.0, 8.0);
pub const BRICK_PARTICLE_ANGLE_JITTER: f32 = 0.25;
pub const GRAVITY_INDUSTRIAL: f32 = 580.0;
pub const GRAVITY_DEFAULT: f32 = 140.0;
pub const SHARDS_PER_BRICK: usize = 6;
/// Particles per hit on a fine grid, where bricks are small and hits come in bursts.
pub const FINE_BRICK_PARTICLES_HIT: usize = 3;
pub const FINE_BRICK_PARTICLES_DESTROYED: usize = 7;
/// Brick sounds and warp-grid impulses played per frame; only a burst of hits reaches them.
pub const MAX_BRICK_SFX_PER_FRAME: u32 = 4;
pub const MAX_BRICK_WARP_PER_FRAME: u32 = 6;
/// Bricks lower than this (arena units) are drawn as a single flat rectangle.
pub const FLAT_BRICK_MAX_H: f32 = 20.0;
/// Largest hit-flash growth of a flat brick, in arena units.
pub const FLAT_BRICK_POP_MAX: f32 = 2.0;
/// Colour multiplier for a damaged multi-hit mini-brick (hp below max_hp).
pub const FLAT_BRICK_DAMAGED_SHADE: f32 = 0.6;
pub const SHARD_LIFE: f32 = 0.78;
pub const SHARD_GRAVITY: f32 = 650.0;
pub const SHARD_SPREAD_X: f32 = 26.0;
pub const SHARD_SPREAD_Y: f32 = 10.0;
pub const SHARD_SPEED_X: f32 = 240.0;
pub const SHARD_SPEED_Y: (f32, f32) = (-280.0, 80.0);
pub const SHARD_WIDTH: (f32, f32) = (12.0, 22.0);
pub const SHARD_SPIN: f32 = 12.0;
pub const EXPLOSION_PARTICLES: usize = 65;
pub const EXPLOSION_PARTICLE_LIFE: f32 = 0.65;
pub const EXPLOSION_PARTICLE_SPEED: (f32, f32) = (160.0, 680.0);
pub const EXPLOSION_PARTICLE_SIZE: (f32, f32) = (4.5, 10.0);
pub const EXPLOSION_GRAVITY: f32 = 190.0;
pub const EXPLOSION_WAVE_START_RADIUS: f32 = 10.0;
pub const EXPLOSION_WAVE_RADIUS_FACTOR: f32 = 1.4;
pub const EXPLOSION_WAVE_LIFE: f32 = 0.40;
pub const PADDLE_PARTICLES: usize = 14;
pub const PADDLE_PARTICLE_LIFE: f32 = 0.28;
pub const PADDLE_PARTICLE_SPEED: (f32, f32) = (80.0, 260.0);
pub const PADDLE_PARTICLE_SIZE: f32 = 4.5;
pub const WALL_PARTICLES: usize = 8;
pub const WALL_PARTICLE_LIFE: f32 = 0.22;
pub const WALL_PARTICLE_SPEED: (f32, f32) = (50.0, 180.0);
pub const WALL_PARTICLE_SIZE: f32 = 3.5;
pub const LASER_PARTICLE_LIFE: f32 = 0.12;
pub const LASER_PARTICLE_SIZE: f32 = 5.5;
pub const LASER_PARTICLE_VY: f32 = -120.0;
pub const LIGHTNING_ARC_LIFE: f32 = 0.25;
pub const LIGHTNING_SEGMENTS: usize = 6;
pub const LIGHTNING_JITTER: f32 = 22.0;
pub const PORTAL_WAVE_START_RADIUS: f32 = 6.0;
/// (max radius, life in seconds) of the shockwave at the portal entry and exit.
pub const PORTAL_WAVE_FROM: (f32, f32) = (75.0, 0.32);
pub const PORTAL_WAVE_TO: (f32, f32) = (85.0, 0.36);
pub const POWERUP_WAVE_START_RADIUS: f32 = 8.0;
pub const POWERUP_WAVE_RADIUS: f32 = 105.0;
pub const POWERUP_WAVE_LIFE: f32 = 0.35;

// ---- Popups ----
pub const POPUP_X: f32 = 680.0;
pub const POPUP_Y: f32 = 540.0;
pub const POPUP_LIFE_SEC: f32 = 1.8;
pub const POPUP_RISE_SPEED: f32 = 55.0;
pub const POPUP_FONT_SIZE: u16 = 26;
/// Life used to normalise the popup fade-out: longer popups stay opaque until they near the end.
pub const POPUP_FADE_REF_SEC: f32 = 0.70;
pub const BRICK_POPUP_LIFE: f32 = 0.70;
pub const BRICK_POPUP_DX: f32 = -24.0;
pub const PORTAL_POPUP_LIFE: f32 = 0.75;
pub const PORTAL_POPUP_DX: f32 = -40.0;
pub const PORTAL_POPUP_DY: f32 = -16.0;
pub const POWERUP_POPUP_LIFE: f32 = 1.15;
pub const POWERUP_POPUP_DX: f32 = -120.0;
pub const POWERUP_POPUP_DY: f32 = -28.0;
/// Horizontal clamp of power-up popups so long labels stay on screen.
pub const POPUP_MIN_X: f32 = 80.0;
pub const POPUP_MAX_X: f32 = 1560.0;

// ---- HUD ----
pub const HUD_BAR_X: f32 = 48.0;
pub const HUD_BAR_Y: f32 = 8.0;
pub const HUD_BAR_W: f32 = 1824.0;
pub const HUD_BAR_H: f32 = 58.0;
pub const HUD_BAR_RADIUS: f32 = 12.0;
pub const HUD_BAR_INSET: f32 = 1.5;
pub const HUD_BAR_BORDER_ALPHA: f32 = 0.40;
pub const HUD_BAR_COLOR: [u8; 4] = [10, 12, 26, 225];
/// Left text margin inside the bar.
pub const HUD_TEXT_DX: f32 = 24.0;
pub const HUD_SUB_TEXT_SIZE: u16 = 16;
/// Start of the right-hand block of the bar, as an offset from its left edge.
pub const HUD_RIGHT_DX: f32 = 1507.0;
/// Baselines of the two rows of the bar, and of the sector name.
pub const HUD_ROW1_Y: f32 = 30.0;
pub const HUD_ROW2_Y: f32 = 58.0;
pub const HUD_NAME_Y: f32 = 58.0;
pub const HUD_LABEL_SIZE: u16 = 17;
pub const HUD_LABEL_GAP: f32 = 14.0;
/// Share of the text colour mixed into the bar colour for labels.
pub const HUD_LABEL_MIX: f32 = 0.66;
pub const HUD_SCORE_SIZE: u16 = 32;
/// Drop of the large score baseline below the first row.
pub const HUD_SCORE_DY: f32 = 8.0;
pub const HUD_COMBO_X: f32 = 520.0;
pub const HUD_COMBO_Y: f32 = 39.0;
/// Duration and extra size of the combo pulse.
pub const HUD_COMBO_PULSE_SEC: f32 = 0.35;
pub const HUD_COMBO_PULSE_SCALE: f32 = 0.45;
pub const HUD_NAME_SIZE: u16 = 26;
pub const HUD_NAME_MAX_W: f32 = 600.0;
pub const HUD_LIVES_X: f32 = 1340.0;
pub const HUD_LIVES_Y: f32 = 42.0;
pub const HUD_LIFE_W: f32 = 34.0;
pub const HUD_LIFE_H: f32 = 12.0;
pub const HUD_LIFE_GAP_RATIO: f32 = 0.25;
/// Most paddle icons drawn before the count is written instead.
pub const HUD_LIFE_ICONS_MAX: u32 = 5;
pub const HUD_VORTEX_X: f32 = 1620.0;
pub const HUD_VORTEX_BAR_Y: f32 = 40.0;
pub const HUD_VORTEX_BAR_W: f32 = 228.0;
pub const HUD_VORTEX_BAR_H: f32 = 16.0;
/// Developer frame rate badge, under the bar.
pub const HUD_PERF_Y: f32 = 94.0;
pub const HUD_VORTEX_BAR_COLOR: [u8; 4] = [28, 32, 52, 240];
/// Free space kept between the hint text and the right-hand block.
pub const HUD_SUB_BAR_GAP: f32 = 16.0;
/// Widest the hotkey and launch lines may be before their font shrinks.
pub const HUD_SUB_BAR_MAX_W: f32 = HUD_RIGHT_DX - HUD_TEXT_DX - HUD_SUB_BAR_GAP;
pub const HUD_SUB_BAR_SEPARATOR: &str = "    ";
pub const HUD_BANNER_X: f32 = 72.0;
/// Baseline of the editor title, under the lowest brick row and above the paddle.
pub const HUD_BANNER_Y: f32 = 944.0;
pub const HUD_BANNER_SIZE: u16 = 28;
/// Vertical gap between the editor banner and the hint about saving the board to the library.
pub const HUD_EDITOR_SAVE_HINT_DY: f32 = 32.0;
/// Editor hint about saving the board to the library, drawn under the title.
pub const HUD_EDITOR_SAVE_HINT_Y: f32 = HUD_BANNER_Y + HUD_EDITOR_SAVE_HINT_DY;
pub const HUD_FOOTER_Y: f32 = 1058.0;
/// Baseline area of the launch hint and of the hotkey line, above the paddle.
pub const HUD_HINT_Y: f32 = 942.0;
pub const HUD_HOTKEYS_Y: f32 = 974.0;
pub const HUD_HINT_PAD_X: f32 = 18.0;
pub const HUD_HINT_PAD_Y: f32 = 10.0;
pub const HUD_HINT_BG_COLOR: [u8; 4] = [8, 10, 22, 205];
pub const HUD_FOOTER_SIZE: u16 = 22;
/// Arena width the editor help line is laid out in (the footer is centred on `HUD_BANNER_X`).
pub const HUD_FOOTER_ARENA_W: f32 = 1920.0;
/// Widest the editor help line may be: the arena width minus the banner margin on both sides.
pub const HUD_FOOTER_MAX_W: f32 = HUD_FOOTER_ARENA_W - 2.0 * HUD_BANNER_X;
/// Separator between the sector label, id and name on the title menu sector line.
pub const MENU_SECTOR_ID_PREFIX: &str = " #";
pub const MENU_SECTOR_NAME_SEPARATOR: &str = " - ";
pub const TOAST_Y: f32 = 82.0;
pub const TOAST_H: f32 = 38.0;
pub const TOAST_BORDER: f32 = 2.5;
pub const TOAST_PAD_X: f32 = 22.0;
pub const TOAST_FONT_SIZE: u16 = 24;
pub const TOAST_BG_COLOR: [u8; 4] = [8, 12, 24, 240];
/// Body colour of the result card.
pub const OVERLAY_COLOR: [u8; 4] = [10, 12, 26, 242];
/// Vertical gap between banners, as a multiple of their height.
pub const BANNER_STACK_STEP: f32 = 1.2;

// ---- Result card ----
pub const CARD_W: f32 = 920.0;
pub const TOUCH_CARD_W: f32 = 430.0;
pub const CARD_RADIUS: f32 = 16.0;
/// Least total horizontal room left around the card.
pub const CARD_MARGIN: f32 = 16.0;
/// Line height as a multiple of the font size.
pub const CARD_LINE_RATIO: f32 = 1.3;
/// Veil over the screen behind the card.
pub const CARD_DIM_ALPHA: f32 = 0.6;
pub const CARD_MUTED_ALPHA: f32 = 0.7;
pub const MEDAL_GOLD_COLOR: [u8; 4] = [255, 205, 70, 255];
pub const MEDAL_MISSING_COLOR: [u8; 4] = [95, 102, 130, 255];
/// Card rim after a lost run.
pub const MALUS_EDGE_COLOR: [u8; 4] = [255, 65, 75, 255];
/// Shield glow opacity at full charge.
pub const SHIELD_MAX_ALPHA: f32 = 0.85;

// ---- Boss ----
/// Distance from the boss hitbox up to the top of its health bar, and the bar height.
pub const BOSS_BAR_GAP: f32 = 16.0;
/// Width of a boss sprite relative to the hitbox.
pub const BOSS_SPRITE_SCALE: f32 = 1.15;
/// Positions of the guns (across) and of the core and muzzles (down) within a sprite.
pub const BOSS_GUN_LEFT: f32 = 0.283;
pub const BOSS_GUN_RIGHT: f32 = 0.717;
pub const BOSS_SPRITE_CORE_Y: f32 = 0.47;
pub const BOSS_SPRITE_GUN_Y: f32 = 0.86;
pub const BOSS_GLOW_CORE_RADIUS: f32 = 30.0;
pub const BOSS_GLOW_GUN_RADIUS: f32 = 16.0;
pub const BOSS_BAR_H: f32 = 10.0;
/// Room the health bar keeps from the arena frame, border and quarter marks included.
pub const BOSS_BAR_WALL_MARGIN: f32 = 8.0;
pub const BOSS_BAR_BG_COLOR: [u8; 4] = [30, 32, 48, 235];
pub const BOSS_EDGE_W: f32 = 2.5;
/// Opacity of a boss that is barely present.
pub const BOSS_MIN_ALPHA: f32 = 0.25;
/// Growth of the warning halo of a telegraphed attack.
pub const BOSS_TELEGRAPH_GROW: f32 = 16.0;
/// Extra brightness of the body just before a volley.
pub const BOSS_TELEGRAPH_FLASH: f32 = 0.45;
/// Extra fade of a boss that cannot be hit.
pub const BOSS_GHOST_ALPHA_SCALE: f32 = 0.55;

// ---- Armoured bricks ----
pub const ARMOUR_INK: Color = Color::new(0.03, 0.03, 0.08, 1.0);
pub const ARMOUR_INSET_RATIO: f32 = 0.16;
pub const ARMOUR_NOTCH: f32 = 9.0;

// ---- Painted backgrounds ----
/// Zoom that gives the background room to slide with the paddle.
pub const ART_PARALLAX_ZOOM: f32 = 1.06;
/// Only one star in this many is drawn over a painted background.
pub const ART_STAR_STRIDE: usize = 3;
pub const ART_GRID_ALPHA_SCALE: f32 = 0.3;
pub const HAZARD_RIM_COLOR: Color = Color::new(0.0, 0.0, 0.0, 0.6);

// ---- Font atlas pre-warm ----
/// Every UI font size used by `txt` and `measure_text` (badge shrink sizes are added separately,
/// and the menu title size, `SIZE_HOME_TITLE`, is only warmed for the title string).
pub const UI_FONT_SIZES: [u16; 14] = [14, 16, 17, 21, 22, 23, 24, 26, 28, 29, 30, 32, 34, 48];

// ---- Cosmetic ball trails ----
pub const TRAIL_ALPHA: f32 = 0.9;
/// Widths and sizes below are shares of the ball radius.
pub const TRAIL_WIDTH: f32 = 1.4;
pub const TRAIL_COMET_CORE: f32 = 0.35;
pub const TRAIL_SPARK_SIZE: f32 = 0.7;
pub const TRAIL_SPARK_SPREAD: f32 = 1.8;
pub const TRAIL_COMET_WIDTH: f32 = 1.9;
pub const TRAIL_SPARKS_PER_POINT: usize = 3;
pub const TRAIL_SPARK_SPEED: f32 = 30.0;
pub const TRAIL_PRISM_SPEED: f32 = 12.0;
pub const TRAIL_JITTER_STEP: f32 = 12.9898;
pub const TRAIL_JITTER_SCALE: f32 = 43758.547;

// ---- Announcements of unlocks ----
pub const ANNOUNCE_MAX_SHOWN: usize = 2;
pub const ANNOUNCE_LIFE_SEC: f32 = 3.5;
pub const ANNOUNCE_FADE_SEC: f32 = 0.5;
pub const ANNOUNCE_TOP_SHARE: f32 = 0.015;
pub const ANNOUNCE_FONT_SIZE: u16 = 22;
pub const ANNOUNCE_SMALL_FONT_SIZE: u16 = 16;
/// Narrower screens use the small size.
pub const ANNOUNCE_SMALL_BELOW_W: f32 = 700.0;
pub const ANNOUNCE_PAD_X: f32 = 14.0;
pub const ANNOUNCE_GAP: f32 = 6.0;

/// Between the board, the streak and the best time on the daily page.
pub const DAILY_SUMMARY_SEPARATOR: &str = "  |  ";

// ---- Pointer lock resume gestures (must match RESUME_* in web/index.html) ----
pub const RESUME_CLICK: u32 = 1;
pub const RESUME_SPACE: u32 = 2;
pub const RESUME_ENTER: u32 = 4;
pub const RESUME_P: u32 = 8;
pub const RESUME_R: u32 = 16;
pub const RESUME_F3: u32 = 32;
pub const RESUME_F4: u32 = 64;
pub const RESUME_TAB: u32 = 128;
pub use kinetix_app::menu::LEVEL_CHEAT_ENABLED;
/// Resume gestures contributed by the F3 cheat: none when the cheat is compiled out.
pub const RESUME_CHEAT_MASK: u32 = if LEVEL_CHEAT_ENABLED { RESUME_F3 } else { 0 };

// ---- Special brick drawing ----
/// Decorative glyphs drawn on moving, bumper and regenerating bricks (not translatable text).
pub const MOVING_GLYPH: &str = "<>";
pub const BUMPER_GLYPH: &str = ">>";
pub const REGEN_GLYPH: &str = "+";
/// Glyph offsets from the brick centre (x) and shared baseline offset (y).
pub const MOVING_GLYPH_DX: f32 = -12.0;
pub const BUMPER_GLYPH_DX: f32 = -12.0;
pub const REGEN_GLYPH_DX: f32 = -7.0;
pub const BRICK_GLYPH_DY: f32 = 8.0;
/// Font sizes of the brick glyphs.
pub const BRICK_GLYPH_SIZE: u16 = 22;
pub const REGEN_GLYPH_SIZE: u16 = 24;
/// Bumper pulsing ring: base radius, pulse amplitude, pulse rate (rad/s) and line thickness.
pub const BUMPER_RING_RADIUS: f32 = 9.0;
pub const BUMPER_RING_PULSE_AMP: f32 = 3.5;
pub const BUMPER_RING_PULSE_RATE: f32 = 11.0;
pub const BUMPER_RING_THICKNESS: f32 = 2.5;

// ---- Hidden developer mode ----
/// Letter key of the Ctrl+Shift toggle chord.
pub const DEV_TOGGLE_KEY: KeyCode = KeyCode::D;
/// Key that shows or hides the developer key help.
pub const DEV_HELP_KEY: KeyCode = KeyCode::F9;
/// Keys that select the previous / next power-up.
pub const DEV_POWERUP_PREV_KEYS: [KeyCode; 2] = [KeyCode::LeftBracket, KeyCode::Up];
pub const DEV_POWERUP_NEXT_KEYS: [KeyCode; 2] = [KeyCode::RightBracket, KeyCode::Down];
/// Applies the selected power-up immediately, as a real pickup would.
pub const DEV_APPLY_KEY: KeyCode = KeyCode::G;
/// Drops the selected power-up as a falling capsule above the paddle.
pub const DEV_DROP_KEY: KeyCode = KeyCode::H;
/// Toggles the invulnerable ball loss.
pub const DEV_INVULNERABLE_KEY: KeyCode = KeyCode::L;
/// Clears the level instantly (counts as a developer win).
pub const DEV_CLEAR_KEY: KeyCode = KeyCode::K;
/// Level navigation while the mode is on (outside the title menu).
pub const DEV_PREV_LEVEL_KEY: KeyCode = KeyCode::PageUp;
pub const DEV_NEXT_LEVEL_KEY: KeyCode = KeyCode::PageDown;
/// Digit keys of the sector number entry, with the character each one types.
pub const DEV_DIGIT_KEYS: [(KeyCode, char); 10] = [
    (KeyCode::Key0, '0'),
    (KeyCode::Key1, '1'),
    (KeyCode::Key2, '2'),
    (KeyCode::Key3, '3'),
    (KeyCode::Key4, '4'),
    (KeyCode::Key5, '5'),
    (KeyCode::Key6, '6'),
    (KeyCode::Key7, '7'),
    (KeyCode::Key8, '8'),
    (KeyCode::Key9, '9'),
];
/// Maximum number of digits accepted in the sector number entry.
pub const DEV_SECTOR_DIGITS_MAX: usize = 4;
/// Placeholders of the developer locale strings.
pub const DEV_NAME_PLACEHOLDER: &str = "{name}";
pub const DEV_VALUE_PLACEHOLDER: &str = "{value}";
pub const DEV_MAX_PLACEHOLDER: &str = "{max}";
/// Vertical distance above the paddle at which a dropped capsule appears.
pub const DEV_DROP_OFFSET_Y: f32 = 360.0;
/// Developer panel layout (arena units): position, width, text sizes and line height.
pub const DEV_PANEL_X: f32 = 48.0;
pub const DEV_PANEL_Y: f32 = 150.0;
pub const DEV_PANEL_W: f32 = 820.0;
pub const DEV_PANEL_PAD: f32 = 16.0;
pub const DEV_PANEL_RADIUS: f32 = 10.0;
pub const DEV_PANEL_COLOR: [u8; 4] = [8, 10, 22, 215];
pub const DEV_BADGE_SIZE: u16 = 30;
pub const DEV_TEXT_SIZE: u16 = 22;
pub const DEV_TEXT_SIZE_MIN: u16 = 14;
pub const DEV_LINE_H: f32 = 30.0;
/// Widest developer text line allowed inside the panel.
pub const DEV_TEXT_MAX_W: f32 = DEV_PANEL_W - 2.0 * DEV_PANEL_PAD;
/// Locale keys of the help lines, in display order.
pub const DEV_HELP_KEYS: [&str; 7] = [
    "dev.help.level",
    "dev.help.step",
    "dev.help.powerup_select",
    "dev.help.powerup_apply",
    "dev.help.helpers",
    "dev.help.panel",
    "dev.help.toggle",
];

// ---- Pointer, Touch & Accessibility ----
/// Minimum pointer movement (logical pixels) required to override keyboard paddle control.
pub const POINTER_MOVE_EPSILON: f32 = 0.05;
/// Bottom margin reserved below the arena on portrait touch screens so controls never overlap gameplay.
pub const TOUCH_DECK_PORTRAIT_RESERVE_H: f32 = 156.0;
/// Bottom margin reserved below the arena on landscape touch screens so the control bar never hides the paddle.
pub const TOUCH_DECK_LANDSCAPE_RESERVE_H: f32 = 76.0;
/// Minimum free vertical space below the arena before stacking trackpad and buttons into two rows.
pub const TOUCH_TWO_ROW_MIN_H: f32 = 140.0;
/// Outer margin of the touch deck and action buttons in logical pixels.
pub const TOUCH_UI_PAD: f32 = 10.0;
pub const TOUCH_BTN_H: f32 = 50.0;
pub const TOUCH_BTN_RADIUS: f32 = 12.0;
pub const TOUCH_BTN_GAP: f32 = 8.0;
/// Gain applied to horizontal touch-deck drags so a swipe comfortably spans the arena.
pub const TOUCH_DRAG_GAIN: f32 = 1.35;
/// Minimum top letterbox height required before showing a compact portrait status bar.
pub const MOBILE_TOP_BAR_MIN_H: f32 = 44.0;
pub const MOBILE_FONT_SIZE: u16 = 16;
/// Particle emission thinning stride when reduced motion is enabled.
pub const REDUCED_MOTION_PARTICLE_STEP: usize = 3;

// ---- Touch HUD (logical pixels) ----
pub const TOUCH_HUD_PAD: f32 = 6.0;
pub const TOUCH_HUD_INNER: f32 = 10.0;
/// Square kept free at the top right for the fullscreen button of the page.
pub const TOUCH_KEEPOUT: f32 = 56.0;
/// Narrowest letterbox side that can hold a HUD column.
pub const TOUCH_SIDE_MIN_W: f32 = 90.0;
/// Height reserved above the arena of a narrow landscape window.
pub const TOUCH_STRIP_H: f32 = 40.0;
pub const TOUCH_TOP_BAR_MAX_H: f32 = 72.0;
/// Least top bar height that holds two rows.
pub const TOUCH_TWO_ROWS_H: f32 = 56.0;
pub const TOUCH_TEXT_MIN_SIZE: u16 = 14;
pub const TOUCH_VALUE_SIZE: u16 = 22;
/// Baselines of a label and its value in a column block, and the block height.
pub const TOUCH_LABEL_DY: f32 = 17.0;
pub const TOUCH_VALUE_DY: f32 = 41.0;
pub const TOUCH_BLOCK_H: f32 = 56.0;
pub const TOUCH_LIFE_W: f32 = 20.0;
pub const TOUCH_LIFE_H: f32 = 8.0;
pub const TOUCH_GAUGE_H: f32 = 10.0;
/// Vortex gauge width as a share of the top bar.
pub const TOUCH_GAUGE_RATIO: f32 = 0.32;
pub const TOUCH_COMBO_ROOM: f32 = 30.0;
pub const TOUCH_BANNER_H: f32 = 30.0;
pub const TOUCH_BANNER_PAD_X: f32 = 12.0;
pub const TOUCH_BANNER_BORDER: f32 = 2.0;
/// Height of the landscape launch hint, as a share of the arena.
pub const TOUCH_HINT_LANDSCAPE_RATIO: f32 = 0.7;
/// Narrowest single row that also holds the gauge, and the width of that gauge.
pub const TOUCH_WIDE_STRIP_W: f32 = 600.0;
pub const TOUCH_STRIP_GAUGE_W: f32 = 150.0;
pub const TOUCH_ROTATE_H: f32 = 48.0;
pub const TOUCH_CLOSE_ARM: f32 = 7.0;
/// Time the rotate hint stays without being closed.
pub const ROTATE_HINT_SEC: f32 = 12.0;
