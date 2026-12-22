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

mod audio;
mod dev;
mod input;
mod session;
mod title;
mod tuning;
mod vfx;

use audio::{
    is_touch_device, pointer_lock_active, poll_imported_level_code, request_import_level_code,
    set_document_lang, set_pointer_bounds, set_resume_mask, share_level_code, sync_pointer_x,
    SoundBank,
};
use dev::{push_sector_digit, resolve_sector, step_level, DevState, ProgressGuard};
#[cfg(not(target_arch = "wasm32"))]
use input::set_native_cursor_grab;
use input::{
    is_end_status, logical_touches, pointer_drives_paddle, touch_deck_layout, EndScreenGate,
    NativeGrabState, PaintGate, RestartConfirm, TouchDeckLayout, TouchDeckState,
};
use kinetix_app::frame_budget::take_budget;
use kinetix_app::library::{
    load_library, read_stored_library, reload_library_if_unloaded, save_library,
};
use kinetix_app::menu::{draw_menu, Menu, MenuAction, MENU_FONT_SIZES, SIZE_HOME_TITLE};
use kinetix_app::persistence::{load_progress, load_settings, save_settings, Settings};
use kinetix_app::play_source::PlaySource;
use kinetix_app::satisfaction::{level_names, satisfaction_levels as combined_satisfaction_levels};
use kinetix_core::config::{GameConfig, LevelDef, LevelPack, RenderStyle, ThemeDef, ThemeRegistry};
use kinetix_core::i18n::{I18nCatalog, Language};
use kinetix_core::level_code::LevelCodeError;
use kinetix_core::physics::{
    BrickKind, GameEvent, GameWorld, PowerUpCapsule, SessionStatus, BUMPER_BRICK_HP,
    BUMPER_COLOR_IDX, MAX_CAPSULES, MOVING_BRICK_COLOR_IDX, MOVING_BRICK_HP, REGEN_BRICK_COLOR_IDX,
    REGEN_BRICK_HP,
};
use macroquad::prelude::*;
use session::{
    advance_after_victory, apply_session_pause_action, delete_library_level, enter_editor,
    level_label, restart_current, resume_play_from_title, save_board_to_library, start_editor_test,
    start_library_level, start_run_from_title, start_satisfaction, sync_progress,
    victory_continues, victory_outcome, LibraryOutcome, PauseOutcome, RestartOutcome, SaveTracker,
    Session, VictoryOutcome,
};
use std::collections::BTreeSet;
use title::{
    build_menu_model, build_worlds, is_sector_unlocked, open_menu_page, pointer_frame,
    read_menu_input, MenuModelCache, MenuModelKey, MenuModelSource, WheelPager,
};
use tuning::*;
use vfx::{
    additive_material, cap_oldest, draw_modern_capsule_brick, draw_powerup_capsule,
    draw_ribbon_trail, draw_rounded_rect, fit_font_size, nebula_material, DebrisShard, Starfield,
    WarpGrid, BADGE_FONT_SIZE_MAX, BADGE_FONT_SIZE_MIN,
};

const RAW_GAME_CONFIG: &str = include_str!("../../../assets/config/game_config.json");
const RAW_THEMES: &str = include_str!("../../../assets/config/themes.json");
const RAW_LEVELS: &str = include_str!("../../../assets/config/levels.json");
const RAW_EN: &str = include_str!("../../../assets/locales/en.json");
const RAW_FR: &str = include_str!("../../../assets/locales/fr.json");
const RAW_FONT: &[u8] = include_bytes!("../../../assets/fonts/ui_font.ttf");

/// Malus power-ups and error popups.
const MALUS_COLOR: [u8; 4] = [255, 65, 75, 255];
/// Bonus power-ups (popups and HUD toast).
const BONUS_COLOR: [u8; 4] = [30, 250, 165, 255];
/// Colour of the bars around the arena when the window is not 16:9.
const LETTERBOX_COLOR: Color = BLACK;

struct Particle {
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    size: f32,
    life: f32,
    max_life: f32,
    color: Color,
    gravity: f32,
}

struct Shockwave {
    x: f32,
    y: f32,
    radius: f32,
    max_radius: f32,
    life: f32,
    max_life: f32,
    color: Color,
}

struct LightningArc {
    from: (f32, f32),
    to: (f32, f32),
    life: f32,
}

struct FloatingPopup {
    x: f32,
    y: f32,
    text: String,
    life: f32,
    color: Color,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum AppScreen {
    TitleMenu,
    InGame,
    Editor,
}

fn rgba(c: [u8; 4]) -> Color {
    Color::from_rgba(c[0], c[1], c[2], c[3])
}

/// Fits an arena of `arena_w` x `arena_h` into a `sw` x `sh` window, keeping the aspect ratio.
/// Returns the uniform scale and the offsets of the arena inside the window.
fn letterbox(sw: f32, sh: f32, arena_w: f32, arena_h: f32) -> (f32, f32, f32) {
    let scale = (sw / arena_w).min(sh / arena_h).max(f32::EPSILON);
    (
        scale,
        (sw - arena_w * scale) * 0.5,
        (sh - arena_h * scale) * 0.5,
    )
}

/// Computes arena scale and placement while reserving top/bottom bars on touch screens so controls never overlap gameplay.
fn in_game_letterbox(
    sw: f32,
    sh: f32,
    arena_w: f32,
    arena_h: f32,
    touch_mode: bool,
) -> (f32, f32, f32) {
    if !touch_mode {
        return letterbox(sw, sh, arena_w, arena_h);
    }
    let portrait = sh > sw;
    let reserve_top = if portrait { MOBILE_TOP_BAR_MIN_H } else { 0.0 };
    let reserve_bottom = if portrait {
        TOUCH_DECK_PORTRAIT_RESERVE_H
    } else {
        TOUCH_DECK_LANDSCAPE_RESERVE_H
    };
    let usable_h = (sh - reserve_top - reserve_bottom).max(120.0);
    let scale = (sw / arena_w).min(usable_h / arena_h).max(f32::EPSILON);
    let scaled_h = arena_h * scale;
    let ox = (sw - arena_w * scale) * 0.5;
    let oy = if portrait {
        reserve_top + (usable_h - scaled_h).max(0.0) * 0.35
    } else {
        (usable_h - scaled_h).max(0.0) * 0.5
    };
    (scale, ox, oy)
}

/// Maps a window position (logical pixels) to arena coordinates.
fn screen_to_arena(mx: f32, my: f32, scale: f32, ox: f32, oy: f32) -> (f32, f32) {
    ((mx - ox) / scale, (my - oy) / scale)
}

/// Window rectangle expressed in arena units for an explicit scale and offset.
fn backdrop_rect_for_layout(sw: f32, sh: f32, scale: f32, ox: f32, oy: f32) -> Rect {
    Rect::new(-ox / scale, -oy / scale, sw / scale, sh / scale)
}

/// Window rectangle expressed in arena units: the arena extended symmetrically to the window aspect.
#[cfg_attr(not(test), allow(dead_code))]
fn backdrop_rect(sw: f32, sh: f32, arena_w: f32, arena_h: f32) -> Rect {
    let (scale, ox, oy) = letterbox(sw, sh, arena_w, arena_h);
    backdrop_rect_for_layout(sw, sh, scale, ox, oy)
}

/// Camera target of the backdrop pass: the centre of the backdrop rect, which is off the arena
/// centre when the arena is not centred in the window (touch layouts), plus the shake.
fn backdrop_camera_target(backdrop: Rect, shake: Vec2) -> Vec2 {
    vec2(backdrop.x + backdrop.w * 0.5, backdrop.y + backdrop.h * 0.5) + shake
}

/// Physical-pixel viewport rectangle of the arena for `Camera2D::viewport` (OpenGL bottom-up Y).
fn arena_viewport_for_screen(
    scale: f32,
    ox: f32,
    oy: f32,
    arena_w: f32,
    arena_h: f32,
    sh: f32,
    dpi: f32,
) -> (i32, i32, i32, i32) {
    let gl_y = (sh - (oy + arena_h * scale)).max(0.0);
    (
        (ox * dpi).round() as i32,
        (gl_y * dpi).round() as i32,
        (arena_w * scale * dpi).round() as i32,
        (arena_h * scale * dpi).round() as i32,
    )
}

/// Physical-pixel viewport rectangle of a centred arena for `Camera2D::viewport`.
#[cfg_attr(not(test), allow(dead_code))]
fn arena_viewport(
    scale: f32,
    ox: f32,
    oy: f32,
    arena_w: f32,
    arena_h: f32,
    dpi: f32,
) -> (i32, i32, i32, i32) {
    (
        (ox * dpi).round() as i32,
        (oy * dpi).round() as i32,
        (arena_w * scale * dpi).round() as i32,
        (arena_h * scale * dpi).round() as i32,
    )
}

fn error_popup(i18n: &I18nCatalog, err: &LevelCodeError) -> FloatingPopup {
    FloatingPopup {
        x: POPUP_X,
        y: POPUP_Y,
        text: i18n.t(err.i18n_key()).to_string(),
        life: POPUP_LIFE_SEC,
        color: rgba(MALUS_COLOR),
    }
}

/// Shows the toast that follows a library change (nothing for a change that did not happen).
fn push_library_toast(
    popups: &mut Vec<FloatingPopup>,
    i18n: &I18nCatalog,
    theme: &ThemeDef,
    outcome: &LibraryOutcome,
) {
    let Some(key) = outcome.toast_key() else {
        return;
    };
    let color = if outcome.is_failure() {
        MALUS_COLOR
    } else {
        theme.text_accent
    };
    popups.push(FloatingPopup {
        x: POPUP_X,
        y: POPUP_Y,
        text: i18n.t(key).to_string(),
        life: POPUP_LIFE_SEC,
        color: rgba(color),
    });
}

/// Where the mouse is, in arena coordinates.
fn current_arena_pointer(arena_w: f32, arena_h: f32) -> Option<(f32, f32)> {
    let (mx, my) = mouse_position();
    let (scale, ox, oy) = letterbox(screen_width(), screen_height(), arena_w, arena_h);
    Some(screen_to_arena(mx, my, scale, ox, oy))
}

fn rand_in(range: (f32, f32)) -> f32 {
    rand::gen_range(range.0, range.1)
}

/// Text of a brick score popup: the points, plus the combo multiplier when it exceeds 1.
fn format_score_popup(points: u64, multiplier: u32) -> String {
    if multiplier > POPUP_MULTIPLIER_HIDDEN_MAX {
        format!(
            "{POPUP_POINTS_PREFIX}{points}{POPUP_MULTIPLIER_OPEN}{multiplier}{POPUP_MULTIPLIER_CLOSE}"
        )
    } else {
        format!("{POPUP_POINTS_PREFIX}{points}")
    }
}

/// True when the window lost focus while the game is being played, so it must pause.
fn focus_loss_pauses(in_game: bool, playing: bool, focus_lost: bool) -> bool {
    in_game && playing && focus_lost
}

/// Records window focus loss events forwarded by macroquad (on the web, the page reports lost
/// focus and hidden tabs through them).
#[derive(Default)]
struct FocusWatcher {
    lost: bool,
}

impl miniquad::EventHandler for FocusWatcher {
    fn update(&mut self) {}
    fn draw(&mut self) {}
    fn window_minimized_event(&mut self) {
        self.lost = true;
    }
}

/// Persists the sound, music and reduced-motion switches (single path for hotkeys and menu).
fn persist_audio_settings(sfx: &SoundBank, reduce_motion: bool) {
    save_settings(Settings {
        sfx_on: !sfx.muted,
        music_on: sfx.music_enabled,
        reduce_motion,
    });
}

/// What the settings actions of the menu change, shared by the title and the pause menu.
struct SettingsContext<'a> {
    lang: &'a mut Language,
    theme_idx: &'a mut usize,
    theme_count: usize,
    sfx: &'a mut SoundBank,
    reduce_motion: bool,
    save_tracker: &'a mut SaveTracker,
    world: &'a GameWorld,
    now_sec: f64,
}

/// Performs the settings actions (language, renderer, sound, music). Returns false when
/// `action` is not a settings action, so the caller handles it.
fn apply_settings_action(action: MenuAction, ctx: &mut SettingsContext) -> bool {
    match action {
        MenuAction::SetLanguage(language) => {
            *ctx.lang = language;
            set_document_lang(language == Language::Fr);
            ctx.save_tracker.persist(
                ctx.world,
                *ctx.theme_idx,
                language == Language::Fr,
                ctx.now_sec,
            );
        }
        MenuAction::CycleRenderer => {
            *ctx.theme_idx = (*ctx.theme_idx + 1) % ctx.theme_count;
        }
        MenuAction::PersistRenderer => {
            ctx.save_tracker.persist(
                ctx.world,
                *ctx.theme_idx,
                *ctx.lang == Language::Fr,
                ctx.now_sec,
            );
        }
        MenuAction::ToggleSfx => {
            ctx.sfx.muted = !ctx.sfx.muted;
            persist_audio_settings(ctx.sfx, ctx.reduce_motion);
        }
        MenuAction::ToggleMusic => {
            ctx.sfx.music_enabled = !ctx.sfx.music_enabled;
            persist_audio_settings(ctx.sfx, ctx.reduce_motion);
        }
        _ => return false,
    }
    true
}

/// True when the menu is on screen: the title, or the pause page over a paused run.
fn menu_is_visible(screen: AppScreen, status: SessionStatus) -> bool {
    screen == AppScreen::TitleMenu
        || (screen == AppScreen::InGame && status == SessionStatus::Paused)
}

/// Opens the editor on an empty board with fresh lives and score (the library "New" entry).
fn enter_empty_editor(screen: &mut AppScreen, session: &mut Session, world: &mut GameWorld) {
    world.clear_bricks();
    world.boss = None;
    world.lives = world.config.gameplay.initial_lives;
    world.score = 0;
    session.editor_snapshot = None;
    *screen = AppScreen::Editor;
    enter_editor(session, world);
}

/// The F4 key: from the editor it starts a test play of the board, from anywhere else it opens
/// the editor. Either way the board belongs to an editor test, never to the campaign. Returns
/// why a test play was refused; the editor then stays open.
fn toggle_editor(
    screen: &mut AppScreen,
    session: &mut Session,
    world: &mut GameWorld,
) -> Option<LevelCodeError> {
    if *screen == AppScreen::Editor {
        if let Err(err) = start_editor_test(session, world) {
            return Some(err);
        }
        *screen = AppScreen::InGame;
    } else {
        *screen = AppScreen::Editor;
        enter_editor(session, world);
    }
    None
}

/// True when the editor key would throw away a campaign run that is still going on.
fn editor_would_end_run(screen: AppScreen, source: PlaySource, status: SessionStatus) -> bool {
    screen == AppScreen::InGame && source == PlaySource::Campaign && !is_end_status(status)
}

/// Removes the restart bit while one [R] press does not restart yet.
fn mask_restart_confirm(mask: u32, restarts_at_once: bool) -> u32 {
    if restarts_at_once {
        mask
    } else {
        mask & !RESUME_R
    }
}

/// True when the sudden death banner is due: the board has sudden death and its timer ran out.
fn sudden_death_banner_due(world: &GameWorld) -> bool {
    world.sudden_death_enabled()
        && world.level_elapsed >= world.config.gameplay.sudden_death_time_sec
}

/// False for the Up / Down keys while a menu is shown: they move the menu focus there, they do not
/// select a developer power-up.
fn dev_key_cycles_powerup(key: KeyCode, menu_shown: bool) -> bool {
    !(menu_shown && matches!(key, KeyCode::Up | KeyCode::Down))
}

/// True when any of `keys` was pressed this frame and may cycle the developer power-up.
fn dev_powerup_pressed(keys: &[KeyCode], menu_shown: bool) -> bool {
    keys.iter()
        .any(|&key| dev_key_cycles_powerup(key, menu_shown) && is_key_pressed(key))
}

/// Which menu gestures start play (from the title or the pause menu): a click on the widget
/// under the pointer, and Enter / Space on the focused widget.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
struct MenuPlay {
    click: bool,
    key: bool,
}

/// Input gestures that will make the pointer lock wanted from the given state (see
/// `lock_wanted` in the main loop); the page uses it to request the lock inside the gesture.
/// `victory_continues` is true when a win goes on to another board: only then does a click or a
/// Space press after the win start play again.
fn resume_mask_for(
    screen: AppScreen,
    status: SessionStatus,
    menu_play: MenuPlay,
    victory_continues: bool,
) -> u32 {
    match screen {
        AppScreen::TitleMenu => {
            let mut base = RESUME_CHEAT_MASK;
            // A click or a key only counts when it would start play from the menu.
            if menu_play.click {
                base |= RESUME_CLICK;
            }
            if menu_play.key {
                base |= RESUME_SPACE | RESUME_ENTER;
            }
            // Tab from the title enters the game and wants the lock when the world is playing.
            if status == SessionStatus::Playing {
                base | RESUME_TAB
            } else {
                base
            }
        }
        AppScreen::Editor => RESUME_F4 | RESUME_CHEAT_MASK,
        AppScreen::InGame => match status {
            SessionStatus::Playing => 0,
            // Escape is never listed: the browser uses it to release the pointer lock. A click
            // or a key only counts when it hits Resume or Restart in the pause menu.
            SessionStatus::Paused => {
                let mut base = RESUME_P | RESUME_R | RESUME_CHEAT_MASK;
                if menu_play.click {
                    base |= RESUME_CLICK;
                }
                if menu_play.key {
                    base |= RESUME_SPACE | RESUME_ENTER;
                }
                base
            }
            SessionStatus::Victory if !victory_continues => RESUME_R | RESUME_CHEAT_MASK,
            SessionStatus::Victory | SessionStatus::GameOver => {
                RESUME_CLICK | RESUME_SPACE | RESUME_R | RESUME_CHEAT_MASK
            }
        },
    }
}

/// Fills the glyph atlas with every glyph and size the UI uses, before the first frame, so the
/// atlas is never grown (and its texture recreated) in the middle of a frame.
fn prewarm_font(
    font: &Font,
    raw_locales: &[&str],
    levels: &[LevelDef],
    titles: &[&str],
    extra_names: &[&str],
) {
    let mut chars: BTreeSet<char> = Font::ascii_character_list()
        .into_iter()
        .filter(|c| !c.is_control())
        .collect();
    let printable = |c: &char| !c.is_control();
    for raw in raw_locales {
        chars.extend(raw.chars().filter(printable));
    }
    for level in levels {
        chars.extend(level.name.chars().filter(printable));
    }
    for name in extra_names {
        chars.extend(name.chars().filter(printable));
    }
    let chars: Vec<char> = chars.into_iter().collect();

    // Glyphs are cached per physical pixel size (font size times the DPI scale, rounded up).
    let dpi = miniquad::window::dpi_scale();
    for size in full_charset_sizes(dpi) {
        font.populate_font_cache(&chars, size);
    }

    let title_chars: Vec<char> = titles
        .iter()
        .flat_map(|t| t.chars())
        .filter(printable)
        .collect::<BTreeSet<char>>()
        .into_iter()
        .collect();
    font.populate_font_cache(&title_chars, physical_font_size(SIZE_HOME_TITLE, dpi));
}

/// Glyph cache size of a font size at the given DPI scale (rounded up).
fn physical_font_size(size: u16, dpi: f32) -> u16 {
    (size as f32 * dpi).ceil() as u16
}

/// Physical glyph sizes preloaded for the full character set. The menu title size is not part of
/// it: the title is only a few characters, warmed separately.
fn full_charset_sizes(dpi: f32) -> BTreeSet<u16> {
    UI_FONT_SIZES
        .iter()
        .copied()
        .chain(BADGE_FONT_SIZE_MIN..=BADGE_FONT_SIZE_MAX)
        .chain(MENU_FONT_SIZES.iter().copied())
        .map(|size| physical_font_size(size, dpi))
        .collect()
}

/// Locale key of the line under the victory title, which names where the next input leads.
fn victory_sub_key(outcome: VictoryOutcome, touch_mode: bool) -> &'static str {
    match (outcome, touch_mode) {
        (VictoryOutcome::NextLevel, false) => "status.victory_sub",
        (VictoryOutcome::NextLevel, true) => "status.victory_sub_touch",
        (VictoryOutcome::ToTitle(_), false) => "status.victory_sub_list",
        (VictoryOutcome::ToTitle(_), true) => "status.victory_sub_list_touch",
        (VictoryOutcome::ToEditor, false) => "status.victory_sub_editor",
        (VictoryOutcome::ToEditor, true) => "status.victory_sub_editor_touch",
    }
}

/// Locale key of the line under the game over title.
fn game_over_sub_key(touch_mode: bool) -> &'static str {
    if touch_mode {
        "status.game_over_sub_touch"
    } else {
        "status.game_over_sub"
    }
}

/// Sound of what a world update did to the run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RunSound {
    LifeLost,
    SectorCleared,
    GameOver,
}

/// The one sound owed after a world update; a game over replaces the lost life.
fn run_sound(
    before: SessionStatus,
    after: SessionStatus,
    lives_before: u32,
    lives: u32,
) -> Option<RunSound> {
    match after {
        SessionStatus::GameOver if before != after => Some(RunSound::GameOver),
        SessionStatus::Victory if before != after => Some(RunSound::SectorCleared),
        _ if lives < lives_before => Some(RunSound::LifeLost),
        _ => None,
    }
}

struct HudContext<'a> {
    /// Where a victory on this board leads.
    victory_outcome: VictoryOutcome,
    touch_mode: bool,
    world: &'a GameWorld,
    /// One-based number and name of the board being played.
    level_number: usize,
    level_name: &'a str,
    theme: &'a ThemeDef,
    i18n: &'a I18nCatalog,
    lang: Language,
    font: &'a Font,
    editor_mode: bool,
    rt_w: u32,
    rt_h: u32,
}

fn txt(font: &Font, text: &str, x: f32, y: f32, size: u16, color: Color) {
    draw_text_ex(
        text,
        x + 2.0,
        y + 2.0,
        TextParams {
            font: Some(font),
            font_size: size,
            color: Color::new(0.0, 0.0, 0.0, 0.65 * color.a),
            ..Default::default()
        },
    );
    draw_text_ex(
        text,
        x,
        y,
        TextParams {
            font: Some(font),
            font_size: size,
            color,
            ..Default::default()
        },
    );
}

fn window_conf() -> Conf {
    Conf {
        window_title: WINDOW_TITLE.to_owned(),
        window_width: WINDOW_WIDTH,
        window_height: WINDOW_HEIGHT,
        window_resizable: true,
        high_dpi: true,
        sample_count: WINDOW_SAMPLE_COUNT,
        ..Default::default()
    }
}

#[macroquad::main(window_conf)]
async fn main() {
    let config: GameConfig =
        serde_json::from_str(RAW_GAME_CONFIG).expect("Invalid game_config.json");
    let theme_reg: ThemeRegistry = serde_json::from_str(RAW_THEMES).expect("Invalid themes.json");
    let level_pack: LevelPack = serde_json::from_str(RAW_LEVELS).expect("Invalid levels.json");
    let catalog_en = I18nCatalog::from_json_str(RAW_EN).expect("Invalid en.json");
    let catalog_fr = I18nCatalog::from_json_str(RAW_FR).expect("Invalid fr.json");
    let ui_font = load_ttf_font_from_bytes(RAW_FONT).expect("Failed to load embedded UI font");
    let satisfaction_levels = combined_satisfaction_levels();
    let satisfaction_names: Vec<String> = level_names(&satisfaction_levels)
        .into_iter()
        .map(str::to_owned)
        .collect();
    let mut library = load_library();
    let extra_names: Vec<&str> = satisfaction_names
        .iter()
        .map(String::as_str)
        .chain(library.entries.iter().map(|entry| entry.name.as_str()))
        .collect();
    prewarm_font(
        &ui_font,
        &[RAW_EN, RAW_FR],
        &level_pack.levels,
        &[catalog_en.t("app.title"), catalog_fr.t("app.title")],
        &extra_names,
    );

    let add_mat = additive_material();
    let neb_mat = nebula_material();

    let starfield = Starfield::new(
        config.arena.width,
        config.arena.height,
        STARFIELD_BASE_COUNT,
        STARFIELD_EXTENT_FACTOR,
    );
    let mut warp_grid = WarpGrid::new(
        config.arena.wall_side,
        config.arena.wall_top,
        config.arena.width - config.arena.wall_side,
        config.arena.height,
        WARP_GRID_STEP,
    );

    let (saved_hs, saved_unlocked, saved_theme, saved_fr) = load_progress();
    let mut sfx = SoundBank::init().await;
    let saved_settings = load_settings();
    sfx.muted = !saved_settings.sfx_on;
    sfx.music_enabled = saved_settings.music_on;
    // Applies the saved music preference before the first frame (web: kinetix_set_music).
    sfx.update_music(false, 0, true);
    let mut lang = if saved_fr { Language::Fr } else { Language::En };
    set_document_lang(lang == Language::Fr);
    let mut theme_idx: usize = saved_theme % theme_reg.themes.len();
    let mut world = GameWorld::new(config.clone(), &level_pack.levels);
    let seed = (miniquad::date::now() * MS_PER_SEC) as u64;
    world.reseed(seed);
    macroquad::rand::srand(seed);
    world.high_score = saved_hs;
    world.max_unlocked_level = saved_unlocked.min(level_pack.levels.len().saturating_sub(1));

    #[cfg(not(target_arch = "wasm32"))]
    prevent_quit();
    let mut session = Session::campaign();
    let mut save_tracker = SaveTracker::new(saved_hs);
    let mut dev_state = DevState::default();
    let mut progress_guard = ProgressGuard::new(world.high_score, world.max_unlocked_level);
    let mut reduce_motion = saved_settings.reduce_motion;
    let mut grab_state = NativeGrabState::default();
    let mut touch_deck = TouchDeckState::default();
    let mut touch_override_active = false;
    let focus_subscriber = macroquad::input::utils::register_input_subscriber();
    let mut focus_watcher = FocusWatcher::default();

    let mut screen = AppScreen::TitleMenu;
    let worlds = build_worlds(&level_pack.levels);
    let mut menu = Menu::new();
    let mut menu_model = MenuModelCache::new();
    // Sector started last from the menu, focused first when its world is opened again.
    let mut last_started_sector: Option<usize> = None;
    // Arena position of the pointer over the menu (title or pause), for the resume mask.
    let mut menu_pointer: Option<(f32, f32)> = None;
    // True while the menu shows the pause page for the current pause.
    let mut pause_menu_open = false;

    let mut events: Vec<GameEvent> = Vec::with_capacity(MAX_EVENTS);
    let mut particles: Vec<Particle> = Vec::with_capacity(MAX_PARTICLES);
    let mut shards: Vec<DebrisShard> = Vec::with_capacity(MAX_SHARDS);
    let mut shockwaves: Vec<Shockwave> = Vec::with_capacity(MAX_SHOCKWAVES);
    let mut arcs: Vec<LightningArc> = Vec::with_capacity(MAX_ARCS);
    let mut popups: Vec<FloatingPopup> = Vec::with_capacity(MAX_POPUPS);
    let mut screen_shake: f32 = 0.0;
    let mut chromatic_pulse: f32 = 0.0;
    let mut hit_stop_timer: f32 = 0.0;

    let mut last_lock_wanted = false;
    let mut last_resume_mask: Option<u32> = None;
    let mut lock_was_active = false;
    // True when the previous frame ended on a paused game.
    let mut was_paused = false;
    let mut end_gate = EndScreenGate::default();
    let mut restart_confirm = RestartConfirm::default();
    let mut paint_gate = PaintGate::default();
    let mut last_pointer_bounds: Option<(f32, f32)> = None;
    let mut wheel_pager = WheelPager::default();
    let mut editor_brush = BrickKind::Standard {
        hp: 1,
        max_hp: 1,
        color_idx: 0,
    };

    loop {
        let now_sec = get_time();
        let time = now_sec as f32;
        #[cfg(not(target_arch = "wasm32"))]
        if is_quit_requested() {
            set_native_cursor_grab(false);
            save_tracker.persist(&world, theme_idx, lang == Language::Fr, now_sec);
            break;
        }
        let raw_dt = get_frame_time().min(MAX_FRAME_DT);
        if hit_stop_timer > 0.0 {
            hit_stop_timer = (hit_stop_timer - raw_dt).max(0.0);
        }
        let dt = if hit_stop_timer > 0.0 {
            raw_dt * HIT_STOP_TIME_SCALE
        } else {
            raw_dt
        };

        let i18n = match lang {
            Language::En => &catalog_en,
            Language::Fr => &catalog_fr,
        };
        let theme = &theme_reg.themes[theme_idx % theme_reg.themes.len()];
        let arena_pointer =
            current_arena_pointer(world.config.arena.width, world.config.arena.height);

        let wheel_step = wheel_pager.feed(mouse_wheel().1);

        sfx.update_music(
            world.boss.is_some(),
            world.combo,
            screen == AppScreen::TitleMenu,
        );

        // Global hotkeys
        if is_key_pressed(KeyCode::F1) {
            theme_idx = (theme_idx + 1) % theme_reg.themes.len();
            save_tracker.persist(&world, theme_idx, lang == Language::Fr, now_sec);
        }
        if is_key_pressed(KeyCode::F2) {
            lang = lang.next();
            set_document_lang(lang == Language::Fr);
            save_tracker.persist(&world, theme_idx, lang == Language::Fr, now_sec);
        }
        if LEVEL_CHEAT_ENABLED && is_key_pressed(KeyCode::F3) {
            let next_lvl = (world.current_level_idx + 1) % level_pack.levels.len();
            world.load_level(next_lvl, &level_pack.levels);
            session.source = PlaySource::Campaign;
            screen = AppScreen::InGame;
        }
        if is_key_pressed(KeyCode::F4) {
            if editor_would_end_run(screen, session.source, world.status) {
                popups.push(FloatingPopup {
                    x: POPUP_X,
                    y: POPUP_Y,
                    text: i18n.t("editor.run_in_progress").to_string(),
                    life: POPUP_LIFE_SEC,
                    color: rgba(MALUS_COLOR),
                });
            } else if let Some(err) = toggle_editor(&mut screen, &mut session, &mut world) {
                popups.push(error_popup(i18n, &err));
            }
        }
        if is_key_pressed(KeyCode::Tab) {
            if menu.renderer_dirty() {
                save_tracker.persist(&world, theme_idx, lang == Language::Fr, now_sec);
            }
            screen = match screen {
                AppScreen::TitleMenu => AppScreen::InGame,
                _ => AppScreen::TitleMenu,
            };
            if screen == AppScreen::TitleMenu {
                menu.open_home(arena_pointer);
            } else if screen == AppScreen::InGame {
                resume_play_from_title(&mut session, &world);
                // Play comes back by keyboard: the paddle waits for the pointer to move.
                touch_override_active = true;
                grab_state.grab_session_live = true;
            }
        }
        // Key codes are physical: [M] sits where QWERTY has [;] on an AZERTY keyboard.
        if is_key_pressed(KeyCode::M) || is_key_pressed(KeyCode::Semicolon) {
            sfx.muted = !sfx.muted;
            persist_audio_settings(&sfx, reduce_motion);
        }
        if is_key_pressed(KeyCode::B) {
            sfx.music_enabled = !sfx.music_enabled;
            persist_audio_settings(&sfx, reduce_motion);
        }
        if is_key_pressed(KeyCode::F6) {
            reduce_motion = !reduce_motion;
            if reduce_motion {
                screen_shake = 0.0;
                chromatic_pulse = 0.0;
                hit_stop_timer = 0.0;
            }
            persist_audio_settings(&sfx, reduce_motion);
        }

        // Hidden developer mode (Ctrl+Shift+D): never persisted, never advertised.
        let chord_held = (is_key_down(KeyCode::LeftControl) || is_key_down(KeyCode::RightControl))
            && (is_key_down(KeyCode::LeftShift) || is_key_down(KeyCode::RightShift));
        let dev_toggled = chord_held && is_key_pressed(DEV_TOGGLE_KEY);
        if dev_toggled {
            dev_state.toggle();
            let toast_key = if dev_state.active {
                "dev.toast.on"
            } else {
                "dev.toast.off"
            };
            popups.push(FloatingPopup {
                x: POPUP_X,
                y: POPUP_Y,
                text: i18n.t(toast_key).to_string(),
                life: POPUP_LIFE_SEC,
                color: rgba(theme.text_accent),
            });
        }
        let mut dev_enter_consumed = false;
        let mut dev_esc_consumed = false;
        if dev_state.active {
            let level_count = level_pack.levels.len();
            let mut jump_to: Option<usize> = None;
            // A jump would discard the editor board, so number entry is limited to the title and the game.
            let entry_screen = screen != AppScreen::Editor;
            if is_key_pressed(DEV_HELP_KEY) {
                dev_state.help_visible = !dev_state.help_visible;
            }
            if entry_screen {
                for (key, digit) in DEV_DIGIT_KEYS {
                    if is_key_pressed(key) {
                        push_sector_digit(&mut dev_state.buffer, digit);
                    }
                }
            } else {
                dev_state.buffer.clear();
            }
            if is_key_pressed(KeyCode::Backspace) {
                dev_state.buffer.pop();
            }
            if is_key_pressed(KeyCode::Escape) && !dev_state.buffer.is_empty() {
                dev_state.buffer.clear();
                dev_esc_consumed = true;
            }
            if is_key_pressed(KeyCode::Enter) && !dev_state.buffer.is_empty() {
                dev_enter_consumed = true;
                jump_to = resolve_sector(&dev_state.buffer, level_count);
                dev_state.buffer.clear();
            }
            if screen == AppScreen::InGame {
                if is_key_pressed(DEV_PREV_LEVEL_KEY) {
                    jump_to = Some(step_level(world.current_level_idx, level_count, false));
                }
                if is_key_pressed(DEV_NEXT_LEVEL_KEY) {
                    jump_to = Some(step_level(world.current_level_idx, level_count, true));
                }
            }
            if let Some(idx) = jump_to {
                if world.lives == 0 {
                    world.lives = world.config.gameplay.initial_lives;
                }
                world.load_level(idx, &level_pack.levels);
                session.source = PlaySource::Campaign;
                screen = AppScreen::InGame;
            }
            if screen == AppScreen::InGame {
                let menu_shown = menu_is_visible(screen, world.status);
                if dev_powerup_pressed(&DEV_POWERUP_PREV_KEYS, menu_shown) {
                    dev_state.cycle_powerup(false);
                }
                if dev_powerup_pressed(&DEV_POWERUP_NEXT_KEYS, menu_shown) {
                    dev_state.cycle_powerup(true);
                }
                if is_key_pressed(DEV_APPLY_KEY) {
                    // Same path as a caught capsule: apply, then raise the pickup event.
                    let kind = dev_state.selected_kind();
                    world.apply_powerup(kind);
                    events.push(GameEvent::PowerUpCollected {
                        kind,
                        x: world.paddle_x,
                        y: world.config.arena.paddle_y,
                    });
                }
                if is_key_pressed(DEV_DROP_KEY) && world.capsules.len() < MAX_CAPSULES {
                    let (min_cx, max_cx) = world.capsule_x_bounds();
                    world.capsules.push(PowerUpCapsule {
                        x: world.paddle_x.clamp(min_cx, max_cx),
                        y: world.config.arena.paddle_y - DEV_DROP_OFFSET_Y,
                        radius: world.config.gameplay.powerup_radius,
                        kind: dev_state.selected_kind(),
                    });
                }
                if is_key_pressed(DEV_INVULNERABLE_KEY) {
                    dev_state.invulnerable = !dev_state.invulnerable;
                }
                if is_key_pressed(DEV_CLEAR_KEY) {
                    world.bricks.clear();
                    world.boss = None;
                }
            }
        }
        sync_progress(&mut progress_guard, &dev_state, &mut world, session.source);

        let rt_w = (screen_width() * miniquad::window::dpi_scale()).max(MIN_RENDER_W) as u32;
        let rt_h = (screen_height() * miniquad::window::dpi_scale()).max(MIN_RENDER_H) as u32;

        let arena_w = world.config.arena.width;
        let arena_h = world.config.arena.height;
        let (sw, sh) = (screen_width(), screen_height());
        let (mx, my) = mouse_position();
        let logical_touch_list = logical_touches();
        let host_touch = is_touch_device();
        let provisional_scale = (sw / arena_w).min(sh / arena_h).max(f32::EPSILON);
        let provisional_ox = (sw - arena_w * provisional_scale) * 0.5;
        let cursor_min_x = provisional_ox;
        let cursor_max_x = provisional_ox + arena_w * provisional_scale;
        let native_grab_active =
            cfg!(not(target_arch = "wasm32")) && last_lock_wanted && !grab_state.grab_disabled;
        let (paddle_screen_x, pointer_moved) =
            grab_state.resolve_pointer_x(mx, sw, cursor_min_x, cursor_max_x, native_grab_active);
        if !logical_touch_list.is_empty() {
            touch_deck.touch_seen = true;
        } else if !host_touch && (pointer_moved || is_mouse_button_pressed(MouseButton::Left)) {
            touch_deck.touch_seen = false;
            touch_override_active = false;
        }
        let touch_mode = host_touch || touch_deck.touch_seen;
        let (view_scale, view_ox, view_oy) = in_game_letterbox(
            sw,
            sh,
            arena_w,
            arena_h,
            touch_mode && screen == AppScreen::InGame,
        );
        let cursor_min_x = view_ox;
        let cursor_max_x = view_ox + arena_w * view_scale;
        let (world_mx, world_my) = screen_to_arena(mx, my, view_scale, view_ox, view_oy);
        let (paddle_mx, _) = screen_to_arena(paddle_screen_x, my, view_scale, view_ox, view_oy);
        let arena_bottom_y = view_oy + arena_h * view_scale;
        let touch_layout = touch_deck_layout(sw, sh, arena_bottom_y);
        let arena_rect = Rect::new(view_ox, view_oy, arena_w * view_scale, arena_h * view_scale);

        // The browser can release the lock on its own (Esc, Alt-Tab, focus loss): pause then.
        // Only an active -> inactive transition counts (lock_was_active is false during the async
        // gap after a request), and only while the game is still being played.
        if lock_was_active
            && !pointer_lock_active()
            && screen == AppScreen::InGame
            && world.status == SessionStatus::Playing
        {
            world.status = SessionStatus::Paused;
        }

        // Keep the browser-side virtual cursor inside the letterboxed arena.
        let bounds = (view_ox, view_ox + arena_w * view_scale);
        if last_pointer_bounds != Some(bounds) {
            set_pointer_bounds(bounds.0, bounds.1);
            last_pointer_bounds = Some(bounds);
        }

        // Pause when the window loses focus: native builds have no pointer-lock release that
        // would tell, and on the web the lock may not be held at all.
        {
            macroquad::input::utils::repeat_all_miniquad_input(
                &mut focus_watcher,
                focus_subscriber,
            );
            let focus_lost = std::mem::take(&mut focus_watcher.lost);
            if focus_loss_pauses(
                screen == AppScreen::InGame,
                world.status == SessionStatus::Playing,
                focus_lost,
            ) {
                world.status = SessionStatus::Paused;
            }
        }
        if screen != AppScreen::InGame {
            grab_state.grab_session_live = false;
            grab_state.last_paddle_screen_x = None;
            touch_override_active = false;
            touch_deck.drag_touch_id = None;
        }

        if screen != AppScreen::Editor {
            // The high score only matters while the menu shows it; keying on it during play
            // would rebuild the whole model on every new record.
            let shown_high_score = if menu_is_visible(screen, world.status) {
                world.high_score
            } else {
                0
            };
            let key = MenuModelKey {
                language: lang,
                max_unlocked: world.max_unlocked_level,
                preferred_sector: last_started_sector,
                theme_idx,
                sfx_on: !sfx.muted,
                music_on: sfx.music_enabled,
                library_len: library.entries.len(),
                library_next_id: library.next_id,
                high_score: shown_high_score,
                editor_available: !touch_mode,
            };
            menu_model.get(key, || {
                build_menu_model(&MenuModelSource {
                    i18n,
                    levels: &level_pack.levels,
                    worlds: &worlds,
                    max_unlocked: world.max_unlocked_level,
                    preferred_sector: last_started_sector,
                    satisfaction_names: &satisfaction_names,
                    library: &library,
                    quit_supported: cfg!(not(target_arch = "wasm32")),
                    editor_available: !touch_mode,
                    language: lang,
                    renderer_name: i18n.t(&theme.name_key).to_owned(),
                    sfx_on: !sfx.muted,
                    music_on: sfx.music_enabled,
                    high_score: shown_high_score,
                })
            });
        }
        if screen != AppScreen::InGame {
            pause_menu_open = false;
        }

        if screen != AppScreen::Editor {
            paint_gate.reset();
        }
        if screen != AppScreen::InGame {
            restart_confirm.disarm();
        }

        match screen {
            AppScreen::TitleMenu => {
                let pointer = pointer_frame(
                    (mx, my),
                    is_mouse_button_pressed(MouseButton::Left),
                    is_mouse_button_released(MouseButton::Left),
                    &touches(),
                    miniquad::window::dpi_scale(),
                );
                let input = read_menu_input(
                    pointer,
                    wheel_step,
                    |x, y| screen_to_arena(x, y, view_scale, view_ox, view_oy),
                    dev_enter_consumed,
                    dev_esc_consumed,
                );
                menu_pointer = input.pointer;
                let action = menu.update(&input, menu_model.current());
                let handled = apply_settings_action(
                    action,
                    &mut SettingsContext {
                        lang: &mut lang,
                        theme_idx: &mut theme_idx,
                        theme_count: theme_reg.themes.len(),
                        sfx: &mut sfx,
                        reduce_motion,
                        save_tracker: &mut save_tracker,
                        world: &world,
                        now_sec,
                    },
                );
                if !handled {
                    match action {
                        MenuAction::StartSector(idx)
                            if is_sector_unlocked(idx, world.max_unlocked_level)
                                && idx < level_pack.levels.len() =>
                        {
                            session.source = PlaySource::Campaign;
                            start_run_from_title(
                                &mut world,
                                &mut dev_state,
                                &level_pack.levels,
                                idx,
                                session.source,
                            );
                            last_started_sector = Some(idx);
                            menu.open_home(arena_pointer);
                            screen = AppScreen::InGame;
                        }
                        MenuAction::StartSatisfaction(idx)
                            if start_satisfaction(
                                &mut session,
                                &mut world,
                                &satisfaction_levels.levels,
                                idx,
                            ) =>
                        {
                            menu.open_home(arena_pointer);
                            screen = AppScreen::InGame;
                        }
                        MenuAction::PlayLibrary(id) => {
                            let entry = u32::try_from(id).ok().and_then(|id| library.get(id));
                            if let Some(entry) = entry {
                                match start_library_level(&mut session, &mut world, entry) {
                                    Ok(()) => {
                                        menu.open_home(arena_pointer);
                                        screen = AppScreen::InGame;
                                    }
                                    Err(err) => popups.push(error_popup(i18n, &err)),
                                }
                            }
                        }
                        MenuAction::DeleteLibrary(id) => {
                            let outcome = match u32::try_from(id) {
                                Ok(id) if library.refresh_from(read_stored_library()) => {
                                    delete_library_level(&mut library, id, save_library)
                                }
                                Ok(_) => LibraryOutcome::SaveFailed,
                                Err(_) => LibraryOutcome::Missing,
                            };
                            push_library_toast(&mut popups, i18n, theme, &outcome);
                        }
                        MenuAction::OpenEditor => {
                            reload_library_if_unloaded(&mut library);
                            menu.open_home(arena_pointer);
                            enter_empty_editor(&mut screen, &mut session, &mut world);
                        }
                        #[cfg(not(target_arch = "wasm32"))]
                        MenuAction::QuitApp => {
                            set_native_cursor_grab(false);
                            save_tracker.persist(&world, theme_idx, lang == Language::Fr, now_sec);
                            break;
                        }
                        _ => {}
                    }
                }
                if input.enter && screen == AppScreen::InGame {
                    // Started by keyboard: the paddle stays centred until the pointer moves.
                    world.set_paddle_target(arena_w * 0.5);
                    touch_override_active = true;
                    grab_state.grab_session_live = true;
                }
            }
            AppScreen::Editor => {
                for (idx, key) in [
                    KeyCode::Key1,
                    KeyCode::Key2,
                    KeyCode::Key3,
                    KeyCode::Key4,
                    KeyCode::Key5,
                    KeyCode::Key6,
                ]
                .iter()
                .enumerate()
                {
                    if is_key_pressed(*key) {
                        let hp = if idx >= 4 { 2 } else { 1 };
                        editor_brush = BrickKind::Standard {
                            hp,
                            max_hp: hp,
                            color_idx: idx,
                        };
                    }
                }
                if is_key_pressed(KeyCode::E) {
                    editor_brush = BrickKind::Explosive;
                }
                if is_key_pressed(KeyCode::H) || is_key_pressed(KeyCode::GraveAccent) {
                    editor_brush = BrickKind::Indestructible;
                }
                if is_key_pressed(KeyCode::T) {
                    editor_brush = BrickKind::Portal;
                }
                if is_key_pressed(KeyCode::G) {
                    editor_brush = BrickKind::Ghost { revealed: false };
                }
                if is_key_pressed(KeyCode::V) {
                    editor_brush = BrickKind::Moving {
                        hp: MOVING_BRICK_HP,
                        color_idx: MOVING_BRICK_COLOR_IDX,
                    };
                }
                if is_key_pressed(KeyCode::U) {
                    editor_brush = BrickKind::Bumper {
                        hp: BUMPER_BRICK_HP,
                    };
                }
                if is_key_pressed(KeyCode::R) {
                    editor_brush = BrickKind::Regenerating { hp: REGEN_BRICK_HP };
                }
                if is_key_pressed(KeyCode::C) {
                    world.clear_bricks();
                }
                if is_key_pressed(KeyCode::X) {
                    let code = world.export_level_code();
                    let shared = share_level_code(
                        &code,
                        i18n.t("editor.share_prompt"),
                        i18n.t("touch.modal_copy"),
                        i18n.t("touch.modal_cancel"),
                    );
                    let (key, color) = if shared {
                        ("editor.exported", theme.text_accent)
                    } else {
                        ("editor.export_failed", MALUS_COLOR)
                    };
                    popups.push(FloatingPopup {
                        x: POPUP_X,
                        y: POPUP_Y,
                        text: i18n.t(key).to_string(),
                        life: POPUP_LIFE_SEC,
                        color: rgba(color),
                    });
                }
                if is_key_pressed(KeyCode::S) {
                    let loaded = library.refresh_from(read_stored_library());
                    let outcome = save_board_to_library(
                        &mut library,
                        loaded,
                        world.export_level_code(),
                        i18n.t("menu.library.label.default_name"),
                        save_library,
                    );
                    push_library_toast(&mut popups, i18n, theme, &outcome);
                }
                if is_key_pressed(KeyCode::I) {
                    request_import_level_code(
                        i18n.t("editor.paste_prompt"),
                        i18n.t("touch.modal_placeholder"),
                        i18n.t("touch.modal_import"),
                        i18n.t("touch.modal_cancel"),
                    );
                }
                if let Some(imported) = poll_imported_level_code() {
                    match imported {
                        Ok(code) => match world.import_level_code(&code) {
                            Ok(()) => popups.push(FloatingPopup {
                                x: POPUP_X,
                                y: POPUP_Y,
                                text: i18n.t("editor.imported").to_string(),
                                life: POPUP_LIFE_SEC,
                                color: rgba(theme.text_accent),
                            }),
                            Err(err) => popups.push(error_popup(i18n, &err)),
                        },
                        Err(err) => popups.push(error_popup(i18n, &err)),
                    }
                }
                let new_press = is_mouse_button_pressed(MouseButton::Left)
                    || is_mouse_button_pressed(MouseButton::Right);
                if paint_gate.update(new_press) {
                    if is_mouse_button_down(MouseButton::Left) {
                        world.paint_brick_at(world_mx, world_my, Some(editor_brush));
                    } else if is_mouse_button_down(MouseButton::Right) {
                        world.paint_brick_at(world_mx, world_my, None);
                    }
                }
            }
            AppScreen::InGame => {
                let touch_res = touch_deck.update_if(
                    world.status == SessionStatus::Playing && touch_mode,
                    &logical_touch_list,
                    &touch_layout,
                    arena_rect,
                );
                // P toggles pause; Escape only pauses (the browser also uses it to release the lock).
                let toggle_pause = is_key_pressed(KeyCode::P) || touch_res.pause_pressed;
                let pause_only = is_key_pressed(KeyCode::Escape) && !dev_esc_consumed;
                if toggle_pause || pause_only {
                    world.status = match world.status {
                        SessionStatus::Playing => SessionStatus::Paused,
                        SessionStatus::Paused if toggle_pause => SessionStatus::Playing,
                        other => other,
                    };
                }
                if is_key_pressed(KeyCode::R) && !end_gate.locked(world.status, now_sec) {
                    if restart_confirm.press(world.status, now_sec) {
                        match restart_current(
                            &session,
                            &mut world,
                            &mut dev_state,
                            &level_pack.levels,
                            &satisfaction_levels.levels,
                            &library,
                        ) {
                            RestartOutcome::Restarted => {}
                            RestartOutcome::ToTitle(page) => {
                                open_menu_page(
                                    &mut menu,
                                    menu_model.current(),
                                    page,
                                    arena_pointer,
                                );
                                screen = AppScreen::TitleMenu;
                            }
                            RestartOutcome::ToEditor => {
                                screen = AppScreen::Editor;
                                enter_editor(&mut session, &mut world);
                            }
                        }
                    } else {
                        popups.push(FloatingPopup {
                            x: POPUP_X,
                            y: POPUP_Y,
                            text: i18n.t("status.restart_confirm").to_string(),
                            life: RESTART_CONFIRM_SEC as f32,
                            color: rgba(theme.text_accent),
                        });
                    }
                }

                // The pause menu drives the paused session. A frame it handled never fires or
                // launches, so a Space that activates Resume does not also launch the ball.
                let pause_menu_shown = world.status == SessionStatus::Paused;
                if pause_menu_shown {
                    let pointer = pointer_frame(
                        (mx, my),
                        is_mouse_button_pressed(MouseButton::Left),
                        is_mouse_button_released(MouseButton::Left),
                        &touches(),
                        miniquad::window::dpi_scale(),
                    );
                    let input = read_menu_input(
                        pointer,
                        wheel_step,
                        |x, y| screen_to_arena(x, y, view_scale, view_ox, view_oy),
                        dev_enter_consumed,
                        dev_esc_consumed,
                    );
                    if !pause_menu_open {
                        // The pointer is wherever it was when the pause began: only a real move
                        // from there changes the focused button.
                        menu.open_pause(input.pointer);
                        pause_menu_open = true;
                    }
                    menu_pointer = input.pointer;
                    let action = menu.update(&input, menu_model.current());
                    let handled = apply_settings_action(
                        action,
                        &mut SettingsContext {
                            lang: &mut lang,
                            theme_idx: &mut theme_idx,
                            theme_count: theme_reg.themes.len(),
                            sfx: &mut sfx,
                            reduce_motion,
                            save_tracker: &mut save_tracker,
                            world: &world,
                            now_sec,
                        },
                    );
                    if !handled {
                        match apply_session_pause_action(
                            action,
                            &session,
                            &mut world,
                            &mut dev_state,
                            &level_pack.levels,
                            &satisfaction_levels.levels,
                            &library,
                        ) {
                            PauseOutcome::ToTitle => {
                                menu.open_home(arena_pointer);
                                pause_menu_open = false;
                                screen = AppScreen::TitleMenu;
                            }
                            PauseOutcome::ToTitlePage(page) => {
                                open_menu_page(
                                    &mut menu,
                                    menu_model.current(),
                                    page,
                                    arena_pointer,
                                );
                                pause_menu_open = false;
                                screen = AppScreen::TitleMenu;
                            }
                            PauseOutcome::ToEditor => {
                                pause_menu_open = false;
                                menu.open_home(arena_pointer);
                                screen = AppScreen::Editor;
                                enter_editor(&mut session, &mut world);
                            }
                            PauseOutcome::None | PauseOutcome::Resumed => {}
                        }
                    }
                } else if pause_menu_open {
                    // Resumed with P while a previewed renderer was still unsaved.
                    if menu.renderer_dirty() {
                        save_tracker.persist(&world, theme_idx, lang == Language::Fr, now_sec);
                    }
                    pause_menu_open = false;
                }

                let resumed = was_paused && world.status == SessionStatus::Playing;
                if resumed {
                    // The pointer sits where the menu was used: the paddle stays put until it
                    // moves, and a new lock starts from the paddle.
                    touch_override_active = true;
                    grab_state.grab_session_live = true;
                }

                let kb_left = is_key_down(KeyCode::Left)
                    || is_key_down(KeyCode::A)
                    || is_key_down(KeyCode::Q);
                let kb_right =
                    is_key_down(KeyCode::Right) || (is_key_down(KeyCode::D) && !dev_toggled);
                let kb_moving = (kb_left ^ kb_right) && world.status == SessionStatus::Playing;
                let kb_speed = KEYBOARD_PADDLE_SPEED * dt;
                if kb_moving {
                    touch_override_active = true;
                    let dir = if kb_right { 1.0 } else { -1.0 };
                    world.set_paddle_target(world.paddle_x + dir * kb_speed);
                } else if touch_res.touch_paddle_moved {
                    touch_override_active = true;
                    let current_screen_x = view_ox + world.paddle_x * view_scale;
                    let next_screen_x = (current_screen_x + touch_res.paddle_delta_screen_x)
                        .clamp(cursor_min_x, cursor_max_x);
                    let (next_arena_x, _) =
                        screen_to_arena(next_screen_x, my, view_scale, view_ox, view_oy);
                    world.set_paddle_target(next_arena_x);
                } else if touch_mode && touch_deck.drag_touch_id.is_some() {
                    touch_override_active = true;
                } else if !touch_mode
                    && pointer_drives_paddle(resumed, touch_override_active, pointer_moved)
                {
                    touch_override_active = false;
                    world.set_paddle_target(paddle_mx);
                }
                if kb_moving || touch_res.touch_paddle_moved {
                    let synced_screen_x = view_ox + world.paddle_x * view_scale;
                    grab_state.sync_from_paddle(synced_screen_x, cursor_min_x, cursor_max_x, mx);
                    sync_pointer_x(synced_screen_x);
                }

                let vortex_input = is_mouse_button_down(MouseButton::Right)
                    || touch_res.vortex_held
                    || (!dev_toggled
                        && (is_key_down(KeyCode::LeftShift) || is_key_down(KeyCode::RightShift)));
                world.set_vortex(vortex_input);
                if world.vortex_active && !reduce_motion {
                    warp_grid.apply_impulse(
                        world.paddle_x,
                        world.config.arena.paddle_y,
                        280.0,
                        -540.0 * dt,
                    );
                }

                let touch_screen_tap = touch_mode
                    && world.status != SessionStatus::Playing
                    && logical_touch_list
                        .iter()
                        .any(|t| t.phase == TouchPhase::Started);
                let action_triggered = !pause_menu_shown
                    && (touch_res.launch_pressed
                        || touch_screen_tap
                        || (!touch_mode && is_mouse_button_pressed(MouseButton::Left))
                        || is_key_pressed(KeyCode::Space));
                if action_triggered && !end_gate.locked(world.status, now_sec) {
                    match world.status {
                        SessionStatus::Playing => world.launch_or_fire(&mut events),
                        SessionStatus::Victory => {
                            let outcome = advance_after_victory(
                                &session,
                                &mut world,
                                &mut dev_state,
                                &level_pack.levels,
                                &satisfaction_levels.levels,
                            );
                            match outcome {
                                VictoryOutcome::NextLevel => {
                                    if session.source == PlaySource::Campaign {
                                        last_started_sector = Some(world.current_level_idx);
                                    }
                                }
                                VictoryOutcome::ToTitle(page) => {
                                    open_menu_page(
                                        &mut menu,
                                        menu_model.current(),
                                        page,
                                        arena_pointer,
                                    );
                                    screen = AppScreen::TitleMenu;
                                }
                                VictoryOutcome::ToEditor => {
                                    // A custom board has no next sector: back to the editor.
                                    screen = AppScreen::Editor;
                                    enter_editor(&mut session, &mut world);
                                }
                            }
                            save_tracker.persist(&world, theme_idx, lang == Language::Fr, now_sec);
                        }
                        SessionStatus::GameOver => {
                            save_tracker.persist(&world, theme_idx, lang == Language::Fr, now_sec);
                            match restart_current(
                                &session,
                                &mut world,
                                &mut dev_state,
                                &level_pack.levels,
                                &satisfaction_levels.levels,
                                &library,
                            ) {
                                RestartOutcome::Restarted => {}
                                RestartOutcome::ToTitle(page) => {
                                    open_menu_page(
                                        &mut menu,
                                        menu_model.current(),
                                        page,
                                        arena_pointer,
                                    );
                                    screen = AppScreen::TitleMenu;
                                }
                                RestartOutcome::ToEditor => {
                                    screen = AppScreen::Editor;
                                    enter_editor(&mut session, &mut world);
                                }
                            }
                        }
                        SessionStatus::Paused => {}
                    }
                }

                let prev_status = world.status;
                let lives_before = world.lives;
                world.update(dt, &mut events);
                if dev_state.active && dev_state.invulnerable && world.lives < lives_before {
                    world.lives = lives_before;
                    if world.status == SessionStatus::GameOver {
                        world.status = SessionStatus::Playing;
                        world.reset_paddle_and_ball();
                    }
                }
                match run_sound(prev_status, world.status, lives_before, world.lives) {
                    Some(RunSound::LifeLost) => sfx.play_life_lost(),
                    Some(RunSound::SectorCleared) => sfx.play_sector_cleared(),
                    Some(RunSound::GameOver) => sfx.play_game_over(),
                    None => {}
                }
                sync_progress(&mut progress_guard, &dev_state, &mut world, session.source);
                if prev_status == SessionStatus::Playing && world.status != SessionStatus::Playing {
                    save_tracker.persist(&world, theme_idx, lang == Language::Fr, now_sec);
                }
            }
        }

        sync_progress(&mut progress_guard, &dev_state, &mut world, session.source);
        // A new high score is persisted without waiting for pause / game over, throttled.
        save_tracker.persist_if_due(&world, theme_idx, lang == Language::Fr, now_sec);

        // Lock the pointer exactly while the player is actually playing with a mouse; evaluated
        // after input and world update so a start / resume takes effect in the same frame.
        let lock_wanted =
            screen == AppScreen::InGame && world.status == SessionStatus::Playing && !touch_mode;
        let relock = lock_wanted && !last_lock_wanted && grab_state.grab_session_live;
        grab_state.update_lock_state(
            lock_wanted,
            &mut last_lock_wanted,
            view_ox + world.paddle_x * view_scale,
            mx,
            cursor_min_x,
            cursor_max_x,
        );
        if relock {
            sync_pointer_x(view_ox + world.paddle_x * view_scale);
        }
        lock_was_active = lock_wanted && pointer_lock_active();
        was_paused = screen == AppScreen::InGame && world.status == SessionStatus::Paused;
        end_gate.observe(world.status, now_sec);

        // Tell the page which gestures will make the lock wanted next, so it can request the
        // lock synchronously inside the gesture (required by Firefox).
        let menu_visible = menu_is_visible(screen, world.status);
        let menu_play = if menu_visible {
            let model = menu_model.current();
            MenuPlay {
                click: menu_pointer.is_some_and(|p| menu.starts_play_at(model, p)),
                key: menu.focused_starts_play(model),
            }
        } else {
            MenuPlay::default()
        };
        let resume_mask = if touch_mode || end_gate.locked(world.status, now_sec) {
            0
        } else {
            mask_restart_confirm(
                resume_mask_for(
                    screen,
                    world.status,
                    menu_play,
                    victory_continues(
                        session.source,
                        &world,
                        level_pack.levels.len(),
                        satisfaction_levels.levels.len(),
                    ),
                ),
                restart_confirm.restarts_at_once(world.status, now_sec),
            )
        };
        if last_resume_mask != Some(resume_mask) {
            set_resume_mask(resume_mask);
            last_resume_mask = Some(resume_mask);
        }

        if !reduce_motion {
            for ball in &world.balls {
                if ball.stuck_offset.is_none() {
                    warp_grid.apply_impulse(ball.x, ball.y, 95.0, 120.0 * dt);
                }
            }
        }

        // Process visual & audio events
        let mut brick_sfx_budget = MAX_BRICK_SFX_PER_FRAME;
        let mut brick_warp_budget = MAX_BRICK_WARP_PER_FRAME;
        let fine_board = world.is_fine_board();
        let particle_stride = if reduce_motion {
            REDUCED_MOTION_PARTICLE_STEP
        } else {
            1
        };
        for ev in events.drain(..) {
            match ev {
                GameEvent::BrickHit {
                    x,
                    y,
                    color_idx,
                    destroyed,
                    points,
                    multiplier,
                } => {
                    if take_budget(&mut brick_sfx_budget) {
                        sfx.play_brick(world.combo);
                    }
                    if !reduce_motion && take_budget(&mut brick_warp_budget) {
                        warp_grid.apply_impulse(x, y, 165.0, if destroyed { 320.0 } else { 140.0 });
                    }
                    let base_col = rgba(theme.brick_palette[color_idx % theme.brick_palette.len()]);
                    let count = match (destroyed, fine_board) {
                        (true, false) => BRICK_PARTICLES_DESTROYED,
                        (false, false) => BRICK_PARTICLES_HIT,
                        (true, true) => FINE_BRICK_PARTICLES_DESTROYED,
                        (false, true) => FINE_BRICK_PARTICLES_HIT,
                    };
                    let gravity = if theme.style == RenderStyle::IndustrialMetal {
                        GRAVITY_INDUSTRIAL
                    } else {
                        GRAVITY_DEFAULT
                    };
                    for i in (0..count).step_by(particle_stride) {
                        let angle = (i as f32 / count as f32) * std::f32::consts::TAU
                            + rand::gen_range(
                                -BRICK_PARTICLE_ANGLE_JITTER,
                                BRICK_PARTICLE_ANGLE_JITTER,
                            );
                        let spd = rand_in(BRICK_PARTICLE_SPEED);
                        particles.push(Particle {
                            x,
                            y,
                            vx: angle.cos() * spd,
                            vy: angle.sin() * spd,
                            size: rand_in(BRICK_PARTICLE_SIZE),
                            life: BRICK_PARTICLE_LIFE,
                            max_life: BRICK_PARTICLE_LIFE,
                            color: base_col,
                            gravity,
                        });
                    }
                    if destroyed {
                        if !reduce_motion {
                            screen_shake =
                                (screen_shake + SHAKE_BRICK_DESTROYED).min(SCREEN_SHAKE_MINOR_MAX);
                        }
                        for _ in (0..SHARDS_PER_BRICK).step_by(particle_stride) {
                            shards.push(DebrisShard {
                                x: x + rand::gen_range(-SHARD_SPREAD_X, SHARD_SPREAD_X),
                                y: y + rand::gen_range(-SHARD_SPREAD_Y, SHARD_SPREAD_Y),
                                vx: rand::gen_range(-SHARD_SPEED_X, SHARD_SPEED_X),
                                vy: rand_in(SHARD_SPEED_Y),
                                w: rand_in(SHARD_WIDTH),
                                angle: rand::gen_range(0.0, std::f32::consts::TAU),
                                v_angle: rand::gen_range(-SHARD_SPIN, SHARD_SPIN),
                                life: SHARD_LIFE,
                                max_life: SHARD_LIFE,
                                color: base_col,
                            });
                        }
                        popups.push(FloatingPopup {
                            x: x + BRICK_POPUP_DX,
                            y,
                            text: format_score_popup(points, multiplier),
                            life: BRICK_POPUP_LIFE,
                            color: base_col,
                        });
                    }
                }
                GameEvent::Explosion { x, y, radius } => {
                    sfx.play_explosion();
                    if !reduce_motion {
                        warp_grid.apply_impulse(x, y, radius * 2.2, 920.0);
                        screen_shake = (screen_shake + SHAKE_EXPLOSION).min(SCREEN_SHAKE_MAX);
                        chromatic_pulse = CHROMATIC_EXPLOSION;
                        hit_stop_timer = HIT_STOP_SEC;
                    }
                    shockwaves.push(Shockwave {
                        x,
                        y,
                        radius: EXPLOSION_WAVE_START_RADIUS,
                        max_radius: radius * EXPLOSION_WAVE_RADIUS_FACTOR,
                        life: EXPLOSION_WAVE_LIFE,
                        max_life: EXPLOSION_WAVE_LIFE,
                        color: rgba(theme.fireball_glow),
                    });
                    for _ in (0..EXPLOSION_PARTICLES).step_by(particle_stride) {
                        let angle = rand::gen_range(0.0, std::f32::consts::TAU);
                        let spd = rand_in(EXPLOSION_PARTICLE_SPEED);
                        particles.push(Particle {
                            x,
                            y,
                            vx: angle.cos() * spd,
                            vy: angle.sin() * spd,
                            size: rand_in(EXPLOSION_PARTICLE_SIZE),
                            life: EXPLOSION_PARTICLE_LIFE,
                            max_life: EXPLOSION_PARTICLE_LIFE,
                            color: rgba(theme.fireball_glow),
                            gravity: EXPLOSION_GRAVITY,
                        });
                    }
                }
                GameEvent::LightningBolt { from, to } => {
                    sfx.play_lightning();
                    if !reduce_motion {
                        warp_grid.apply_impulse(to.0, to.1, 180.0, 520.0);
                        screen_shake = (screen_shake + SHAKE_LIGHTNING).min(SCREEN_SHAKE_MINOR_MAX);
                        chromatic_pulse = CHROMATIC_LIGHTNING;
                    }
                    arcs.push(LightningArc {
                        from,
                        to,
                        life: LIGHTNING_ARC_LIFE,
                    });
                }
                GameEvent::PortalWarp { from, to } => {
                    sfx.play_portal();
                    if !reduce_motion {
                        warp_grid.apply_impulse(from.0, from.1, 170.0, -420.0);
                        warp_grid.apply_impulse(to.0, to.1, 190.0, 520.0);
                    }
                    shockwaves.push(Shockwave {
                        x: from.0,
                        y: from.1,
                        radius: PORTAL_WAVE_START_RADIUS,
                        max_radius: PORTAL_WAVE_FROM.0,
                        life: PORTAL_WAVE_FROM.1,
                        max_life: PORTAL_WAVE_FROM.1,
                        color: rgba(theme.lightning_color),
                    });
                    shockwaves.push(Shockwave {
                        x: to.0,
                        y: to.1,
                        radius: PORTAL_WAVE_START_RADIUS,
                        max_radius: PORTAL_WAVE_TO.0,
                        life: PORTAL_WAVE_TO.1,
                        max_life: PORTAL_WAVE_TO.1,
                        color: rgba(theme.paddle_accent),
                    });
                    popups.push(FloatingPopup {
                        x: to.0 + PORTAL_POPUP_DX,
                        y: to.1 + PORTAL_POPUP_DY,
                        text: i18n.t("status.portal_warp").to_string(),
                        life: PORTAL_POPUP_LIFE,
                        color: rgba(theme.lightning_color),
                    });
                }
                GameEvent::PaddleHit { x, y } => {
                    sfx.play_paddle();
                    if !reduce_motion {
                        warp_grid.apply_impulse(x, y, 130.0, 260.0);
                    }
                    for _ in (0..PADDLE_PARTICLES).step_by(particle_stride) {
                        let angle = rand::gen_range(0.0, std::f32::consts::TAU);
                        let spd = rand_in(PADDLE_PARTICLE_SPEED);
                        particles.push(Particle {
                            x,
                            y,
                            vx: angle.cos() * spd,
                            vy: angle.sin() * spd,
                            size: PADDLE_PARTICLE_SIZE,
                            life: PADDLE_PARTICLE_LIFE,
                            max_life: PADDLE_PARTICLE_LIFE,
                            color: rgba(theme.paddle_core),
                            gravity: 0.0,
                        });
                    }
                }
                GameEvent::WallHit { x, y } => {
                    sfx.play_wall();
                    if !reduce_motion {
                        warp_grid.apply_impulse(x, y, 100.0, 180.0);
                    }
                    for _ in (0..WALL_PARTICLES).step_by(particle_stride) {
                        let angle = rand::gen_range(0.0, std::f32::consts::TAU);
                        let spd = rand_in(WALL_PARTICLE_SPEED);
                        particles.push(Particle {
                            x,
                            y,
                            vx: angle.cos() * spd,
                            vy: angle.sin() * spd,
                            size: WALL_PARTICLE_SIZE,
                            life: WALL_PARTICLE_LIFE,
                            max_life: WALL_PARTICLE_LIFE,
                            color: rgba(theme.border_color),
                            gravity: 0.0,
                        });
                    }
                }
                GameEvent::PowerUpCollected { kind, x, y } => {
                    sfx.play_powerup();
                    if !reduce_motion {
                        warp_grid.apply_impulse(x, y, 150.0, 360.0);
                    }
                    let pop_col = rgba(if kind.is_malus() {
                        MALUS_COLOR
                    } else {
                        BONUS_COLOR
                    });
                    shockwaves.push(Shockwave {
                        x,
                        y,
                        radius: POWERUP_WAVE_START_RADIUS,
                        max_radius: POWERUP_WAVE_RADIUS,
                        life: POWERUP_WAVE_LIFE,
                        max_life: POWERUP_WAVE_LIFE,
                        color: pop_col,
                    });
                    let label = i18n.t(kind.i18n_key()).to_string();
                    popups.push(FloatingPopup {
                        x: (x + POWERUP_POPUP_DX).clamp(POPUP_MIN_X, POPUP_MAX_X),
                        y: y + POWERUP_POPUP_DY,
                        text: label,
                        life: POWERUP_POPUP_LIFE,
                        color: pop_col,
                    });
                }
                GameEvent::LaserFired { x, y } => {
                    sfx.play_laser();
                    particles.push(Particle {
                        x,
                        y,
                        vx: 0.0,
                        vy: LASER_PARTICLE_VY,
                        size: LASER_PARTICLE_SIZE,
                        life: LASER_PARTICLE_LIFE,
                        max_life: LASER_PARTICLE_LIFE,
                        color: rgba(theme.paddle_accent),
                        gravity: 0.0,
                    });
                }
            }
        }
        cap_oldest(&mut particles, MAX_PARTICLES);
        cap_oldest(&mut shards, MAX_SHARDS);
        cap_oldest(&mut shockwaves, MAX_SHOCKWAVES);
        cap_oldest(&mut arcs, MAX_ARCS);
        cap_oldest(&mut popups, MAX_POPUPS);

        warp_grid.update(raw_dt);
        if screen_shake > 0.0 {
            screen_shake = (screen_shake - raw_dt * SCREEN_SHAKE_DECAY_PER_SEC).max(0.0);
        }
        if chromatic_pulse > 0.0 {
            chromatic_pulse = (chromatic_pulse - raw_dt * CHROMATIC_DECAY_PER_SEC).max(0.0);
        }
        particles.retain_mut(|p| {
            p.x += p.vx * dt;
            p.y += p.vy * dt;
            p.vy += p.gravity * dt;
            p.life -= raw_dt;
            p.life > 0.0
        });
        shards.retain_mut(|s| {
            s.x += s.vx * dt;
            s.y += s.vy * dt;
            s.vy += SHARD_GRAVITY * dt;
            s.angle += s.v_angle * dt;
            s.life -= raw_dt;
            s.life > 0.0
        });
        shockwaves.retain_mut(|s| {
            s.life -= raw_dt;
            let progress = 1.0 - (s.life / s.max_life).clamp(0.0, 1.0);
            s.radius = s.max_radius * progress;
            s.life > 0.0
        });
        arcs.retain_mut(|a| {
            a.life -= raw_dt;
            a.life > 0.0
        });
        popups.retain_mut(|pop| {
            pop.y -= POPUP_RISE_SPEED * raw_dt;
            pop.life -= raw_dt;
            pop.life > 0.0
        });

        let shake_x = if screen_shake > 0.0 {
            rand::gen_range(-screen_shake, screen_shake)
        } else {
            0.0
        };
        let shake_y = if screen_shake > 0.0 {
            rand::gen_range(-screen_shake, screen_shake)
        } else {
            0.0
        };

        // Backdrop pass: nebula and stars fill the whole window, bars included.
        let backdrop = backdrop_rect_for_layout(sw, sh, view_scale, view_ox, view_oy);
        let shake_target = vec2(arena_w * 0.5 + shake_x, arena_h * 0.5 + shake_y);
        set_default_camera();
        clear_background(LETTERBOX_COLOR);
        set_camera(&Camera2D {
            zoom: vec2(2.0 / backdrop.w, 2.0 / backdrop.h),
            target: backdrop_camera_target(backdrop, vec2(shake_x, shake_y)),
            ..Default::default()
        });
        // Drawn rect inflated by the shake amplitude so the shaking camera never shows the clear colour.
        let backdrop_drawn = Rect::new(
            backdrop.x - SCREEN_SHAKE_MAX,
            backdrop.y - SCREEN_SHAKE_MAX,
            backdrop.w + 2.0 * SCREEN_SHAKE_MAX,
            backdrop.h + 2.0 * SCREEN_SHAKE_MAX,
        );
        draw_backdrop(&world, theme, &neb_mat, &starfield, backdrop_drawn, time);

        // Dim the bars (screen space) so the playfield stays readable.
        set_default_camera();
        let dim = Color::new(0.0, 0.0, 0.0, LETTERBOX_DIM_ALPHA);
        let arena_px_w = arena_w * view_scale;
        let right_bar_x = view_ox + arena_px_w;
        draw_rectangle(0.0, 0.0, view_ox.max(0.0), sh, dim);
        draw_rectangle(right_bar_x, 0.0, (sw - right_bar_x).max(0.0), sh, dim);
        draw_rectangle(view_ox, 0.0, arena_px_w, view_oy.max(0.0), dim);
        draw_rectangle(
            view_ox,
            arena_bottom_y,
            arena_px_w,
            (sh - arena_bottom_y).max(0.0),
            dim,
        );

        // Arena pass: gameplay rendered into the positioned 16:9 viewport.
        set_camera(&Camera2D {
            zoom: vec2(2.0 / arena_w, 2.0 / arena_h),
            target: shake_target,
            viewport: Some(arena_viewport_for_screen(
                view_scale,
                view_ox,
                view_oy,
                arena_w,
                arena_h,
                sh,
                miniquad::window::dpi_scale(),
            )),
            ..Default::default()
        });

        draw_arena_background(&world, theme, &warp_grid, chromatic_pulse);
        draw_bricks(&world, theme, &ui_font, time);
        draw_boss_and_hazards(&world, theme, i18n, &ui_font);
        draw_paddle_and_lasers(&world, theme, time);

        gl_use_material(&add_mat);
        draw_balls(&world, theme, chromatic_pulse);
        draw_additive_fx(&particles, &shards, &shockwaves, &arcs, theme);
        gl_use_default_material();

        // Draw capsules above additive explosions/glows so icons stay 100% crisp and readable
        draw_capsules(&world, i18n, &ui_font, time);
        let (level_number, level_name) = level_label(
            session.source,
            world.current_level_idx,
            &level_pack.levels,
            &satisfaction_levels.levels,
            &library,
            i18n.t("menu.home.button.editor"),
        );
        if !menu_visible {
            draw_popups(&popups, &ui_font);
        }
        draw_hud(&HudContext {
            victory_outcome: victory_outcome(
                session.source,
                &world,
                level_pack.levels.len(),
                satisfaction_levels.levels.len(),
            ),
            touch_mode,
            world: &world,
            level_number,
            level_name,
            theme,
            i18n,
            lang,
            font: &ui_font,
            editor_mode: screen == AppScreen::Editor,
            rt_w,
            rt_h,
        });

        if menu_visible {
            draw_menu(
                &menu,
                menu_model.current(),
                theme,
                i18n,
                &ui_font,
                arena_w,
                arena_h,
            );
            // Toasts stay readable over the menu panel.
            draw_popups(&popups, &ui_font);
        }

        if dev_state.active {
            draw_dev_panel(&dev_state, i18n, theme, &ui_font, level_pack.levels.len());
        }

        if touch_mode && screen == AppScreen::InGame && world.status == SessionStatus::Playing {
            set_default_camera();
            draw_touch_overlay(&TouchOverlayContext {
                layout: &touch_layout,
                world: &world,
                deck_state: &touch_deck,
                theme,
                i18n,
                font: &ui_font,
                sw,
                view_oy,
                level_number,
            });
        }

        next_frame().await
    }
}

fn draw_backdrop(
    world: &GameWorld,
    theme: &ThemeDef,
    neb_mat: &Material,
    starfield: &Starfield,
    view: Rect,
    time: f32,
) {
    let w = world.config.arena.width;
    let h = world.config.arena.height;
    let top = rgba(theme.bg_top);
    let bot = rgba(theme.bg_bottom);
    let acc = rgba(theme.paddle_accent);

    // GPU Procedural Nebula / Aurora Shader pass
    neb_mat.set_uniform(
        "u_params",
        vec4(
            time,
            world.paddle_x / w,
            0.0,
            (world.combo as f32 / 12.0).min(1.0),
        ),
    );
    neb_mat.set_uniform("u_col_top", vec4(top.r, top.g, top.b, 1.0));
    neb_mat.set_uniform("u_col_bot", vec4(bot.r, bot.g, bot.b, 1.0));
    neb_mat.set_uniform("u_col_acc", vec4(acc.r, acc.g, acc.b, 1.0));
    neb_mat.set_uniform(
        "u_rect",
        vec4(view.x / w, view.y / h, view.w / w, view.h / h),
    );

    gl_use_material(neb_mat);
    draw_rectangle(view.x, view.y, view.w, view.h, WHITE);
    gl_use_default_material();

    starfield.draw(world.paddle_x, w, view, time, acc);
}

fn draw_arena_background(
    world: &GameWorld,
    theme: &ThemeDef,
    warp_grid: &WarpGrid,
    chromatic_pulse: f32,
) {
    let w = world.config.arena.width;
    let h = world.config.arena.height;
    let acc = rgba(theme.paddle_accent);

    warp_grid.draw(rgba(theme.grid_color), acc);

    if chromatic_pulse > 0.01 {
        let shift = chromatic_pulse * 6.0;
        draw_rectangle_lines(
            world.config.arena.wall_side - shift,
            world.config.arena.wall_top,
            w - world.config.arena.wall_side * 2.0,
            h - world.config.arena.wall_top,
            2.0,
            Color::new(1.0, 0.1, 0.4, chromatic_pulse * 0.45),
        );
    }

    // Modern Glowing Arena Frame
    let border = rgba(theme.border_color);
    let left = world.config.arena.wall_side;
    let right = w - world.config.arena.wall_side;
    let top_y = world.config.arena.wall_top;
    draw_line(
        left,
        top_y,
        right,
        top_y,
        10.0,
        Color::new(border.r, border.g, border.b, 0.22),
    );
    draw_line(
        left,
        top_y,
        left,
        h,
        10.0,
        Color::new(border.r, border.g, border.b, 0.22),
    );
    draw_line(
        right,
        top_y,
        right,
        h,
        10.0,
        Color::new(border.r, border.g, border.b, 0.22),
    );
    draw_line(left, top_y, right, top_y, 3.0, border);
    draw_line(left, top_y, left, h, 3.0, border);
    draw_line(right, top_y, right, h, 3.0, border);

    if world.shield_hits > 0 {
        let sy = world.shield_y();
        let shield_col = rgba(theme.paddle_core);
        let alpha = (world.shield_hits as f32 / world.config.gameplay.shield_hits.max(1) as f32)
            * SHIELD_MAX_ALPHA;
        draw_line(
            left + 4.0,
            sy,
            right - 4.0,
            sy,
            12.0,
            Color::new(shield_col.r, shield_col.g, shield_col.b, alpha * 0.32),
        );
        draw_line(left + 4.0, sy, right - 4.0, sy, 3.5, WHITE);
    }
}

fn draw_boss_and_hazards(world: &GameWorld, theme: &ThemeDef, i18n: &I18nCatalog, font: &Font) {
    if let Some(boss) = &world.boss {
        let base = rgba(theme.paddle_accent);
        let col = Color::new(
            (base.r + boss.hit_flash).min(1.0),
            (base.g + boss.hit_flash).min(1.0),
            (base.b + boss.hit_flash).min(1.0),
            1.0,
        );
        draw_modern_capsule_brick(boss.x, boss.y, boss.w, boss.h, col, WHITE, 0.45);

        let hp_ratio = boss.hp as f32 / boss.max_hp.max(1) as f32;
        draw_rounded_rect(
            boss.x,
            boss.y - 20.0,
            boss.w,
            10.0,
            5.0,
            Color::from_rgba(30, 32, 48, 230),
        );
        draw_rounded_rect(boss.x, boss.y - 20.0, boss.w * hp_ratio, 10.0, 5.0, col);
        txt(
            font,
            i18n.t("hud.boss"),
            boss.x + 52.0,
            boss.y + 42.0,
            BOSS_LABEL_SIZE,
            WHITE,
        );
    }

    let haz_col = rgba(theme.fireball_glow);
    for h in &world.hazards {
        draw_circle(
            h.x,
            h.y,
            h.radius * 2.0,
            Color::new(haz_col.r, haz_col.g, haz_col.b, 0.35),
        );
        draw_circle(h.x, h.y, h.radius, haz_col);
        draw_circle(h.x, h.y, h.radius * 0.45, WHITE);
    }
}

fn draw_bricks(world: &GameWorld, theme: &ThemeDef, font: &Font, time: f32) {
    let sweep_x = ((time * 340.0) % 2400.0) - 240.0;

    for brick in &world.bricks {
        let (base_col, alpha_mul) = match brick.kind {
            BrickKind::Standard { color_idx, .. } | BrickKind::Moving { color_idx, .. } => (
                rgba(theme.brick_palette[color_idx % theme.brick_palette.len()]),
                1.0,
            ),
            BrickKind::Explosive => (rgba(theme.fireball_glow), 1.0),
            BrickKind::Indestructible => (Color::from_rgba(145, 155, 175, 255), 1.0),
            BrickKind::Portal => (rgba(theme.lightning_color), 1.0),
            BrickKind::Ghost { revealed } => (
                rgba(theme.paddle_accent),
                if revealed { 0.94 } else { 0.24 },
            ),
            BrickKind::Bumper { .. } => (
                rgba(theme.brick_palette[BUMPER_COLOR_IDX % theme.brick_palette.len()]),
                1.0,
            ),
            BrickKind::Regenerating { .. } => (
                rgba(theme.brick_palette[REGEN_BRICK_COLOR_IDX % theme.brick_palette.len()]),
                1.0,
            ),
        };

        let (bx, by) = brick.center();
        let mut light_boost = 0.0f32;
        for ball in &world.balls {
            let d_sq = (ball.x - bx).powi(2) + (ball.y - by).powi(2);
            if d_sq < 260.0 * 260.0 {
                let factor = (1.0 - d_sq.sqrt() / 260.0) * 0.38;
                light_boost = light_boost.max(factor);
            }
        }

        let spec_dist = (bx + by * 0.5 - sweep_x).abs();
        let spec_boost = if spec_dist < 65.0 {
            (1.0 - spec_dist / 65.0) * 0.25
        } else {
            0.0
        };

        let boost = (brick.hit_flash + light_boost + spec_boost).min(1.0);
        let col = Color::new(
            (base_col.r + boost).min(1.0),
            (base_col.g + boost).min(1.0),
            (base_col.b + boost).min(1.0),
            alpha_mul,
        );

        let flat = brick.h < FLAT_BRICK_MAX_H;
        let pop = if flat {
            (brick.hit_flash * 4.5).min(FLAT_BRICK_POP_MAX)
        } else {
            brick.hit_flash * 4.5
        };
        let rx = brick.x - pop * 0.5;
        let ry = brick.y - pop * 0.5;
        let rw = brick.w + pop;
        let rh = brick.h + pop;

        if flat {
            // Small bricks of a fine grid: one filled rectangle, no style decoration.
            let damaged =
                matches!(brick.kind, BrickKind::Standard { hp, max_hp, .. } if hp < max_hp);
            let flat_col = if damaged {
                Color::new(
                    col.r * FLAT_BRICK_DAMAGED_SHADE,
                    col.g * FLAT_BRICK_DAMAGED_SHADE,
                    col.b * FLAT_BRICK_DAMAGED_SHADE,
                    col.a,
                )
            } else {
                col
            };
            draw_rectangle(rx, ry, rw, rh, flat_col);
            continue;
        }

        let rim = match theme.style {
            RenderStyle::NeonGlow | RenderStyle::WireframeHolo | RenderStyle::OutrunGold => {
                Color::new(
                    (col.r + 0.25).min(1.0),
                    (col.g + 0.25).min(1.0),
                    (col.b + 0.25).min(1.0),
                    alpha_mul,
                )
            }
            RenderStyle::IndustrialMetal | RenderStyle::VolcanicCore => {
                Color::from_rgba(45, 50, 62, (255.0 * alpha_mul) as u8)
            }
            RenderStyle::BeveledClassic | RenderStyle::CrystalFacet | RenderStyle::CryoGlass => {
                Color::from_rgba(245, 248, 255, (235.0 * alpha_mul) as u8)
            }
        };

        match theme.style {
            RenderStyle::WireframeHolo => {
                // Wireframe Hologram style: translucent grid body + glowing corner nodes
                draw_rounded_rect(
                    rx,
                    ry,
                    rw,
                    rh,
                    8.0,
                    Color::new(col.r * 0.12, col.g * 0.22, col.b * 0.15, 0.72 * alpha_mul),
                );
                draw_rectangle_lines(rx, ry, rw, rh, 2.5, col);
                let scan_y = ry + ((time * 40.0 + bx * 0.2) % rh.max(1.0));
                draw_line(
                    rx + 3.0,
                    scan_y,
                    rx + rw - 3.0,
                    scan_y,
                    1.5,
                    Color::new(1.0, 1.0, 1.0, 0.55 * alpha_mul),
                );
                draw_circle(rx + 4.0, ry + 4.0, 3.0, WHITE);
                draw_circle(rx + rw - 4.0, ry + 4.0, 3.0, WHITE);
                draw_circle(rx + 4.0, ry + rh - 4.0, 3.0, WHITE);
                draw_circle(rx + rw - 4.0, ry + rh - 4.0, 3.0, WHITE);
            }
            RenderStyle::CrystalFacet => {
                // Cut gemstone with inner diamond facet lines
                draw_modern_capsule_brick(rx, ry, rw, rh, col, rim, 0.32);
                let il = rx + 14.0;
                let ir = rx + rw - 14.0;
                let it = ry + 8.0;
                let ib = ry + rh - 8.0;
                let facet_c = Color::new(1.0, 1.0, 1.0, 0.55 * alpha_mul);
                draw_rectangle_lines(il, it, ir - il, ib - it, 1.8, facet_c);
                draw_line(rx + 4.0, ry + 4.0, il, it, 1.8, facet_c);
                draw_line(rx + rw - 4.0, ry + 4.0, ir, it, 1.8, facet_c);
                draw_line(rx + 4.0, ry + rh - 4.0, il, ib, 1.8, facet_c);
                draw_line(rx + rw - 4.0, ry + rh - 4.0, ir, ib, 1.8, facet_c);
            }
            RenderStyle::VolcanicCore => {
                // Dark obsidian crust with pulsing molten magma veins
                let obsidian = Color::from_rgba(26, 18, 20, (245.0 * alpha_mul) as u8);
                draw_rounded_rect(rx, ry, rw, rh, 9.0, col);
                draw_rounded_rect(rx + 3.0, ry + 3.0, rw - 6.0, rh - 6.0, 7.0, obsidian);
                let magma_pulse = 0.65 + 0.35 * (time * 5.0 + bx * 0.05).sin();
                let lava = Color::new(col.r, col.g * magma_pulse, 0.1, alpha_mul);
                draw_line(rx + 8.0, by, bx - 6.0, ry + 7.0, 3.0, lava);
                draw_line(bx - 6.0, ry + 7.0, bx + 8.0, ry + rh - 7.0, 3.0, lava);
                draw_line(bx + 8.0, ry + rh - 7.0, rx + rw - 8.0, by, 3.0, lava);
            }
            RenderStyle::CryoGlass => {
                // Frosted ice capsule with diagonal specular frost slashes
                draw_modern_capsule_brick(rx, ry, rw, rh, col, rim, 0.28);
                let frost = Color::new(1.0, 1.0, 1.0, 0.55 * alpha_mul);
                draw_line(rx + 18.0, ry + rh - 5.0, rx + 34.0, ry + 5.0, 3.0, frost);
                draw_line(rx + 30.0, ry + rh - 5.0, rx + 46.0, ry + 5.0, 1.8, frost);
            }
            RenderStyle::OutrunGold => {
                // 80s Synth Sunset horizontal chrome louver bars
                draw_modern_capsule_brick(rx, ry, rw, rh, col, rim, 0.36);
                let stripe = Color::from_rgba(28, 8, 42, (190.0 * alpha_mul) as u8);
                draw_rectangle(rx + 6.0, ry + rh * 0.52, rw - 12.0, 3.5, stripe);
                draw_rectangle(rx + 6.0, ry + rh * 0.72, rw - 12.0, 4.5, stripe);
            }
            _ => {
                draw_modern_capsule_brick(
                    rx,
                    ry,
                    rw,
                    rh,
                    col,
                    rim,
                    if theme.style == RenderStyle::NeonGlow {
                        0.28 + light_boost * 0.45
                    } else {
                        0.12
                    },
                );
            }
        }

        if theme.style == RenderStyle::IndustrialMetal {
            let rivet_col = Color::from_rgba(235, 240, 250, (220.0 * alpha_mul) as u8);
            draw_circle(rx + 8.0, ry + 8.0, 2.5, rivet_col);
            draw_circle(rx + rw - 8.0, ry + 8.0, 2.5, rivet_col);
            draw_circle(rx + 8.0, ry + rh - 8.0, 2.5, rivet_col);
            draw_circle(rx + rw - 8.0, ry + rh - 8.0, 2.5, rivet_col);
        }

        match brick.kind {
            BrickKind::Explosive => {
                let pulse = (time * 9.0).sin() * 0.5 + 0.5;
                draw_circle(bx, by, 8.0 + pulse * 4.0, Color::new(1.0, 0.92, 0.35, 0.9));
                draw_circle(bx, by, 4.0, WHITE);
            }
            BrickKind::Portal => {
                let r = 10.0 + (time * 6.0).sin() * 3.0;
                draw_circle_lines(bx, by, r, 3.0, WHITE);
                draw_circle(bx, by, 4.5, rgba(theme.paddle_accent));
            }
            BrickKind::Moving { hp, .. } => {
                txt(
                    font,
                    MOVING_GLYPH,
                    bx + MOVING_GLYPH_DX,
                    by + BRICK_GLYPH_DY,
                    BRICK_GLYPH_SIZE,
                    WHITE,
                );
                if hp == 1 {
                    draw_crack(rx, ry, rw, rh);
                }
            }
            BrickKind::Bumper { hp } => {
                let ring_r = BUMPER_RING_RADIUS
                    + (time * BUMPER_RING_PULSE_RATE).sin().abs() * BUMPER_RING_PULSE_AMP;
                draw_circle_lines(bx, by, ring_r, BUMPER_RING_THICKNESS, WHITE);
                txt(
                    font,
                    BUMPER_GLYPH,
                    bx + BUMPER_GLYPH_DX,
                    by + BRICK_GLYPH_DY,
                    BRICK_GLYPH_SIZE,
                    WHITE,
                );
                if hp == 1 {
                    draw_crack(rx, ry, rw, rh);
                }
            }
            BrickKind::Regenerating { hp } => {
                txt(
                    font,
                    REGEN_GLYPH,
                    bx + REGEN_GLYPH_DX,
                    by + BRICK_GLYPH_DY,
                    REGEN_GLYPH_SIZE,
                    WHITE,
                );
                if hp == 1 {
                    draw_crack(rx, ry, rw, rh);
                }
            }
            BrickKind::Standard { hp, max_hp, .. } if max_hp > 1 => {
                if hp > 1 {
                    draw_rounded_rect(
                        rx + 6.0,
                        ry + 6.0,
                        rw - 12.0,
                        rh - 12.0,
                        6.0,
                        Color::new(1.0, 1.0, 1.0, 0.25),
                    );
                } else {
                    draw_crack(rx, ry, rw, rh);
                }
            }
            _ => {}
        }
    }
}

fn draw_crack(x: f32, y: f32, w: f32, h: f32) {
    let cx = x + w * 0.5;
    let cy = y + h * 0.5;
    draw_line(x + w * 0.25, y + 3.0, cx - 4.0, cy, 2.5, WHITE);
    draw_line(cx - 4.0, cy, cx + 6.0, cy + 4.0, 2.5, WHITE);
    draw_line(cx + 6.0, cy + 4.0, x + w * 0.72, y + h - 3.0, 2.5, WHITE);
}

fn draw_paddle_and_lasers(world: &GameWorld, theme: &ThemeDef, time: f32) {
    let px = world.paddle_x - world.paddle_width * 0.5;
    let py = world.config.arena.paddle_y - world.config.paddle.height * 0.5;
    let pw = world.paddle_width;
    let ph = world.config.paddle.height;

    let core = rgba(theme.paddle_core);
    let accent = rgba(theme.paddle_accent);

    if world.vortex_active {
        let pulse = (time * 14.0).sin() * 10.0;
        let vortex_col = Color::new(accent.r, accent.g, accent.b, 0.35);
        draw_circle_lines(world.paddle_x, py, 70.0 + pulse, 3.0, vortex_col);
        draw_circle_lines(world.paddle_x, py, 130.0 - pulse, 2.0, vortex_col);
    }

    // Sleek twin plasma thrusters
    let flame_h = 12.0 + (time * 34.0).sin().abs() * 10.0;
    draw_triangle(
        vec2(px + 28.0, py + ph - 2.0),
        vec2(px + 46.0, py + ph - 2.0),
        vec2(px + 37.0, py + ph + flame_h),
        accent,
    );
    draw_triangle(
        vec2(px + pw - 46.0, py + ph - 2.0),
        vec2(px + pw - 28.0, py + ph - 2.0),
        vec2(px + pw - 37.0, py + ph + flame_h),
        accent,
    );

    // Modern Curved Spacecraft Paddle Chassis
    draw_modern_capsule_brick(px, py, pw, ph, core, accent, 0.35);
    // Glowing central energy core on paddle
    draw_circle(world.paddle_x, py + ph * 0.5, ph * 0.32, WHITE);
    draw_circle_lines(world.paddle_x, py + ph * 0.5, ph * 0.45, 2.0, accent);

    if world.laser_active {
        draw_rounded_rect(px + 14.0, py - 10.0, 8.0, 12.0, 3.0, accent);
        draw_rounded_rect(px + pw - 22.0, py - 10.0, 8.0, 12.0, 3.0, accent);
    }

    for bolt in &world.lasers {
        draw_rounded_rect(
            bolt.x - 6.0,
            bolt.y - 28.0,
            12.0,
            30.0,
            5.0,
            Color::new(accent.r, accent.g, accent.b, 0.42),
        );
        draw_rounded_rect(bolt.x - 2.5, bolt.y - 24.0, 5.0, 24.0, 2.5, WHITE);
    }
}

fn draw_balls(world: &GameWorld, theme: &ThemeDef, chromatic_pulse: f32) {
    for ball in &world.balls {
        let glow_col = if ball.fireball {
            rgba(theme.fireball_glow)
        } else {
            rgba(theme.ball_glow)
        };

        draw_ribbon_trail(&ball.trail, ball.radius, glow_col);

        if chromatic_pulse > 0.05 {
            let shift = chromatic_pulse * 6.0;
            draw_circle(
                ball.x - shift,
                ball.y,
                ball.radius,
                Color::new(1.0, 0.1, 0.3, 0.55),
            );
            draw_circle(
                ball.x + shift,
                ball.y,
                ball.radius,
                Color::new(0.1, 0.9, 1.0, 0.55),
            );
        }

        draw_circle(
            ball.x,
            ball.y,
            ball.radius * 3.4,
            Color::new(glow_col.r, glow_col.g, glow_col.b, 0.18),
        );
        draw_circle(
            ball.x,
            ball.y,
            ball.radius * 1.9,
            Color::new(glow_col.r, glow_col.g, glow_col.b, 0.48),
        );
        draw_circle(ball.x, ball.y, ball.radius, rgba(theme.ball_core));
    }
}

fn draw_capsules(world: &GameWorld, i18n: &I18nCatalog, font: &Font, time: f32) {
    for cap in &world.capsules {
        let badge = i18n.t(cap.kind.badge_key());
        draw_powerup_capsule(cap.x, cap.y, cap.radius, cap.kind, badge, time, Some(font));
    }
}

fn draw_additive_fx(
    particles: &[Particle],
    shards: &[DebrisShard],
    shockwaves: &[Shockwave],
    arcs: &[LightningArc],
    theme: &ThemeDef,
) {
    for p in particles {
        let alpha = (p.life / p.max_life).clamp(0.0, 1.0);
        let c = Color::new(p.color.r, p.color.g, p.color.b, alpha * 0.88);
        let tail_x = p.x - p.vx * 0.03;
        let tail_y = p.y - p.vy * 0.03;
        draw_line(p.x, p.y, tail_x, tail_y, p.size * 0.8, c);
        draw_circle(p.x, p.y, p.size * 0.45, WHITE);
    }

    for s in shards {
        let alpha = (s.life / s.max_life).clamp(0.0, 1.0);
        let c = Color::new(s.color.r, s.color.g, s.color.b, alpha * 0.78);
        draw_poly(s.x, s.y, 4, s.w * 0.65, s.angle.to_degrees(), c);
    }

    for s in shockwaves {
        let alpha = (s.life / s.max_life).clamp(0.0, 1.0);
        let c = Color::new(s.color.r, s.color.g, s.color.b, alpha * 0.88);
        draw_circle_lines(s.x, s.y, s.radius, 5.5, c);
        draw_circle_lines(
            s.x,
            s.y,
            s.radius * 0.92,
            2.0,
            Color::new(1.0, 1.0, 1.0, alpha * 0.65),
        );
    }

    let bolt_col = rgba(theme.lightning_color);
    for arc in arcs {
        let (x1, y1) = arc.from;
        let (x2, y2) = arc.to;
        let mut prev = (x1, y1);
        for seg in 1..=LIGHTNING_SEGMENTS {
            let t = seg as f32 / LIGHTNING_SEGMENTS as f32;
            let jitter = if seg < LIGHTNING_SEGMENTS {
                LIGHTNING_JITTER
            } else {
                0.0
            };
            let nx = x1 + (x2 - x1) * t + rand::gen_range(-jitter, jitter);
            let ny = y1 + (y2 - y1) * t + rand::gen_range(-jitter, jitter);
            draw_line(
                prev.0,
                prev.1,
                nx,
                ny,
                8.0,
                Color::new(bolt_col.r, bolt_col.g, bolt_col.b, 0.38),
            );
            draw_line(prev.0, prev.1, nx, ny, 2.8, WHITE);
            prev = (nx, ny);
        }
    }
}

fn draw_popups(popups: &[FloatingPopup], font: &Font) {
    for pop in popups {
        let alpha = (pop.life / POPUP_FADE_REF_SEC).clamp(0.0, 1.0);
        let c = Color::new(pop.color.r, pop.color.g, pop.color.b, alpha);
        txt(font, &pop.text, pop.x, pop.y, POPUP_FONT_SIZE, c);
    }
}

fn draw_hud(ctx: &HudContext) {
    let HudContext {
        world,
        level_number,
        level_name,
        theme,
        i18n,
        lang,
        font,
        editor_mode,
        rt_w,
        rt_h,
        victory_outcome,
        touch_mode,
    } = *ctx;
    let pri = rgba(theme.text_primary);
    let acc = rgba(theme.text_accent);
    let border = rgba(theme.border_color);

    // Sleek Compact Top Dashboard Bar
    draw_rounded_rect(
        HUD_BAR_X,
        HUD_BAR_Y,
        HUD_BAR_W,
        HUD_BAR_H,
        HUD_BAR_RADIUS,
        Color::new(border.r, border.g, border.b, HUD_BAR_BORDER_ALPHA),
    );
    draw_rounded_rect(
        HUD_BAR_X + HUD_BAR_INSET,
        HUD_BAR_Y + HUD_BAR_INSET,
        HUD_BAR_W - 2.0 * HUD_BAR_INSET,
        HUD_BAR_H - 2.0 * HUD_BAR_INSET,
        HUD_BAR_RADIUS - HUD_BAR_INSET,
        rgba(HUD_BAR_COLOR),
    );
    let text_x = HUD_BAR_X + HUD_TEXT_DX;
    let right_x = HUD_BAR_X + HUD_RIGHT_DX;

    let top_bar = format!(
        "{}   |   {}: {:07} ({}: {:07})   |   {}: {}   |   {}: x{}   |   {} {}: {}",
        i18n.t("app.title"),
        i18n.t("hud.score"),
        world.score,
        i18n.t("hud.high_score"),
        world.high_score,
        i18n.t("hud.lives"),
        world.lives,
        i18n.t("hud.combo"),
        world.combo.max(1),
        i18n.t("hud.level"),
        level_number,
        level_name
    );
    txt(
        font,
        &top_bar,
        text_x,
        HUD_TOP_TEXT_Y,
        HUD_TOP_TEXT_SIZE,
        pri,
    );

    let perf_badge = format!("{}x{} px | {} {}", rt_w, rt_h, get_fps(), i18n.t("hud.fps"));
    txt(
        font,
        &perf_badge,
        right_x,
        HUD_PERF_Y,
        HUD_RIGHT_TEXT_SIZE,
        acc,
    );

    let v_ratio = (world.vortex_energy / world.config.gameplay.vortex_max_energy).clamp(0.0, 1.0);
    txt(
        font,
        i18n.t("hud.vortex"),
        right_x,
        HUD_VORTEX_LABEL_Y,
        HUD_RIGHT_TEXT_SIZE,
        pri,
    );
    let vortex_x = HUD_BAR_X + HUD_VORTEX_BAR_DX;
    draw_rounded_rect(
        vortex_x,
        HUD_VORTEX_BAR_Y,
        HUD_VORTEX_BAR_W,
        HUD_VORTEX_BAR_H,
        HUD_VORTEX_BAR_H * 0.5,
        rgba(HUD_VORTEX_BAR_COLOR),
    );
    draw_rounded_rect(
        vortex_x,
        HUD_VORTEX_BAR_Y,
        (HUD_VORTEX_BAR_W * v_ratio).max(HUD_VORTEX_BAR_MIN_W),
        HUD_VORTEX_BAR_H,
        HUD_VORTEX_BAR_H * 0.5,
        acc,
    );

    // Shrinks (down to the badge minimum) instead of running under the right-hand block.
    let sub_bar = build_sub_bar(i18n, theme, lang);
    let sub_size = fit_font_size(
        |size| measure_text(&sub_bar, Some(font), size, 1.0).width,
        HUD_SUB_TEXT_SIZE,
        BADGE_FONT_SIZE_MIN,
        HUD_SUB_BAR_MAX_W,
    );
    txt(font, &sub_bar, text_x, HUD_SUB_TEXT_Y, sub_size, acc);

    if editor_mode {
        txt(
            font,
            i18n.t("editor.banner"),
            HUD_BANNER_X,
            HUD_BANNER_Y,
            HUD_BANNER_SIZE,
            acc,
        );
        let help = i18n.t("editor.instructions");
        let help_size = fit_font_size(
            |size| measure_text(help, Some(font), size, 1.0).width,
            HUD_FOOTER_SIZE,
            BADGE_FONT_SIZE_MIN,
            HUD_FOOTER_MAX_W,
        );
        txt(font, help, HUD_BANNER_X, HUD_FOOTER_Y, help_size, pri);
        txt(
            font,
            i18n.t("editor.library.save_hint"),
            HUD_BANNER_X,
            HUD_EDITOR_SAVE_HINT_Y,
            HUD_FOOTER_SIZE,
            pri,
        );
        return;
    }

    if sudden_death_banner_due(world) {
        txt(
            font,
            i18n.t("status.sudden_death"),
            HUD_BANNER_X,
            HUD_SUDDEN_DEATH_Y,
            HUD_SUDDEN_DEATH_SIZE,
            acc,
        );
    }

    if world.last_powerup_timer > 0.0 {
        if let Some(kind) = world.last_powerup {
            let msg = i18n.t(kind.i18n_key());
            let toast_col = rgba(if kind.is_malus() {
                MALUS_COLOR
            } else {
                BONUS_COLOR
            });
            let dims = measure_text(msg, Some(font), TOAST_FONT_SIZE, 1.0);
            let bw = dims.width + 2.0 * TOAST_PAD_X;
            let bx = world.config.arena.width * 0.5 - bw * 0.5;
            draw_rounded_rect(bx, TOAST_Y, bw, TOAST_H, TOAST_RADIUS, toast_col);
            draw_rounded_rect(
                bx + TOAST_BORDER,
                TOAST_Y + TOAST_BORDER,
                bw - 2.0 * TOAST_BORDER,
                TOAST_H - 2.0 * TOAST_BORDER,
                TOAST_RADIUS - TOAST_BORDER,
                rgba(TOAST_BG_COLOR),
            );
            txt(
                font,
                msg,
                bx + TOAST_PAD_X,
                TOAST_Y + TOAST_TEXT_DY,
                TOAST_FONT_SIZE,
                toast_col,
            );
        }
    }
    if world.balls.iter().any(|b| b.stuck_offset.is_some()) {
        txt(
            font,
            i18n.t("controls.launch_hint"),
            HUD_HINT_X,
            HUD_HINT_Y,
            HUD_FOOTER_SIZE,
            pri,
        );
    } else if world.laser_active {
        txt(
            font,
            i18n.t("controls.laser_hint"),
            HUD_HINT_X,
            HUD_HINT_Y,
            HUD_FOOTER_SIZE,
            acc,
        );
    }

    match world.status {
        // The pause menu draws the paused state.
        SessionStatus::Paused => {}
        SessionStatus::Victory => {
            draw_overlay_box(
                font,
                i18n.t("status.victory"),
                i18n.t(victory_sub_key(victory_outcome, touch_mode)),
                acc,
                pri,
            );
        }
        SessionStatus::GameOver => {
            draw_overlay_box(
                font,
                i18n.t("status.game_over"),
                i18n.t(game_over_sub_key(touch_mode)),
                acc,
                pri,
            );
        }
        SessionStatus::Playing => {}
    }
}

/// Second HUD line: current renderer, the hotkey reminders and the active language.
fn build_sub_bar(i18n: &I18nCatalog, theme: &ThemeDef, lang: Language) -> String {
    let level_hint = LEVEL_CHEAT_ENABLED.then(|| i18n.t("controls.level_hint").to_string());
    [
        Some(format!(
            "{}: {}",
            i18n.t("hud.theme"),
            i18n.t(&theme.name_key)
        )),
        Some(i18n.t("controls.theme_hint").to_string()),
        Some(i18n.t("controls.lang_hint").to_string()),
        level_hint,
        Some(i18n.t("controls.editor_hint").to_string()),
        Some(i18n.t("controls.mute_hint").to_string()),
        Some(i18n.t("controls.pause_hint").to_string()),
        Some(i18n.t("controls.restart_hint").to_string()),
        Some(format!("[{}: {}]", i18n.t("hud.lang"), lang.code())),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(HUD_SUB_BAR_SEPARATOR)
}

/// Text lines of the developer panel under the badge: state first, then the optional key help.
fn dev_panel_lines(i18n: &I18nCatalog, dev: &DevState, level_count: usize) -> Vec<String> {
    let mut lines = vec![i18n
        .t("dev.powerup.selected")
        .replace(DEV_NAME_PLACEHOLDER, i18n.t(dev.selected_kind().i18n_key()))];
    lines.push(
        i18n.t(if dev.invulnerable {
            "dev.status.invulnerable_on"
        } else {
            "dev.status.invulnerable_off"
        })
        .to_string(),
    );
    if !dev.buffer.is_empty() {
        lines.push(
            i18n.t("dev.level.prompt")
                .replace(DEV_MAX_PLACEHOLDER, &level_count.to_string())
                .replace(DEV_VALUE_PLACEHOLDER, &dev.buffer),
        );
    }
    if dev.help_visible {
        lines.extend(DEV_HELP_KEYS.iter().map(|key| i18n.t(key).to_string()));
    }
    lines
}

fn draw_dev_panel(
    dev: &DevState,
    i18n: &I18nCatalog,
    theme: &ThemeDef,
    font: &Font,
    level_count: usize,
) {
    let lines = dev_panel_lines(i18n, dev, level_count);
    let height = 2.0 * DEV_PANEL_PAD + DEV_LINE_H * (lines.len() as f32 + 1.0);
    draw_rounded_rect(
        DEV_PANEL_X,
        DEV_PANEL_Y,
        DEV_PANEL_W,
        height,
        DEV_PANEL_RADIUS,
        rgba(DEV_PANEL_COLOR),
    );
    let x = DEV_PANEL_X + DEV_PANEL_PAD;
    let mut y = DEV_PANEL_Y + DEV_PANEL_PAD + DEV_LINE_H;
    txt(
        font,
        i18n.t("dev.badge"),
        x,
        y,
        DEV_BADGE_SIZE,
        rgba(MALUS_COLOR),
    );
    for line in &lines {
        y += DEV_LINE_H;
        let size = fit_font_size(
            |s| measure_text(line, Some(font), s, 1.0).width,
            DEV_TEXT_SIZE,
            DEV_TEXT_SIZE_MIN,
            DEV_TEXT_MAX_W,
        );
        txt(font, line, x, y, size, rgba(theme.text_primary));
    }
}

fn draw_overlay_box(font: &Font, title: &str, subtitle: &str, title_col: Color, sub_col: Color) {
    draw_rounded_rect(
        OVERLAY_X,
        OVERLAY_Y,
        OVERLAY_W,
        OVERLAY_H,
        OVERLAY_RADIUS,
        title_col,
    );
    draw_rounded_rect(
        OVERLAY_X + OVERLAY_BORDER,
        OVERLAY_Y + OVERLAY_BORDER,
        OVERLAY_W - 2.0 * OVERLAY_BORDER,
        OVERLAY_H - 2.0 * OVERLAY_BORDER,
        OVERLAY_RADIUS - OVERLAY_BORDER,
        rgba(OVERLAY_COLOR),
    );
    txt(
        font,
        title,
        OVERLAY_X + OVERLAY_TEXT_DX,
        OVERLAY_Y + OVERLAY_TITLE_DY,
        OVERLAY_TITLE_SIZE,
        title_col,
    );
    txt(
        font,
        subtitle,
        OVERLAY_X + OVERLAY_TEXT_DX,
        OVERLAY_Y + OVERLAY_SUB_DY,
        OVERLAY_SUB_SIZE,
        sub_col,
    );
}

struct TouchOverlayContext<'a> {
    layout: &'a TouchDeckLayout,
    world: &'a GameWorld,
    deck_state: &'a TouchDeckState,
    theme: &'a ThemeDef,
    i18n: &'a I18nCatalog,
    font: &'a Font,
    sw: f32,
    view_oy: f32,
    level_number: usize,
}

fn draw_touch_button(
    rect: Rect,
    label: &str,
    font: &Font,
    border: Color,
    fill: Color,
    text_col: Color,
) {
    draw_rounded_rect(rect.x, rect.y, rect.w, rect.h, TOUCH_BTN_RADIUS, border);
    draw_rounded_rect(
        rect.x + 2.0,
        rect.y + 2.0,
        rect.w - 4.0,
        rect.h - 4.0,
        TOUCH_BTN_RADIUS - 2.0,
        fill,
    );
    let size = fit_font_size(
        |s| measure_text(label, Some(font), s, 1.0).width,
        MOBILE_FONT_SIZE,
        BADGE_FONT_SIZE_MIN,
        (rect.w - 12.0).max(24.0),
    );
    let dims = measure_text(label, Some(font), size, 1.0);
    txt(
        font,
        label,
        rect.x + (rect.w - dims.width) * 0.5,
        rect.y + (rect.h + dims.height) * 0.5,
        size,
        text_col,
    );
}

fn draw_touch_overlay(ctx: &TouchOverlayContext) {
    let pri = rgba(ctx.theme.text_primary);
    let acc = rgba(ctx.theme.text_accent);
    let border = rgba(ctx.theme.border_color);
    let bg = Color::new(0.04, 0.05, 0.11, 0.78);
    let active_bg = Color::new(acc.r, acc.g, acc.b, 0.25);

    if ctx.view_oy >= MOBILE_TOP_BAR_MIN_H {
        let bar_h = (ctx.view_oy - 8.0).clamp(32.0, 44.0);
        draw_rounded_rect(
            TOUCH_UI_PAD,
            4.0,
            ctx.sw - TOUCH_UI_PAD * 2.0,
            bar_h,
            8.0,
            bg,
        );
        let vortex_pct = ((ctx.world.vortex_energy / ctx.world.config.gameplay.vortex_max_energy)
            .clamp(0.0, 1.0)
            * 100.0)
            .round() as u32;
        let summary = format!(
            "{}: {} | {}: {} | {} {} | {}: {}%",
            ctx.i18n.t("hud.score"),
            ctx.world.score,
            ctx.i18n.t("hud.lives"),
            ctx.world.lives,
            ctx.i18n.t("hud.level"),
            ctx.level_number,
            ctx.i18n.t("hud.vortex"),
            vortex_pct
        );
        let size = fit_font_size(
            |s| measure_text(&summary, Some(ctx.font), s, 1.0).width,
            MOBILE_FONT_SIZE,
            BADGE_FONT_SIZE_MIN,
            (ctx.sw - TOUCH_UI_PAD * 4.0).max(80.0),
        );
        let dims = measure_text(&summary, Some(ctx.font), size, 1.0);
        txt(
            ctx.font,
            &summary,
            (ctx.sw - dims.width) * 0.5,
            4.0 + (bar_h + dims.height) * 0.5,
            size,
            pri,
        );
    }

    let pad_border = if ctx.deck_state.drag_touch_id.is_some() {
        acc
    } else {
        Color::new(border.r, border.g, border.b, 0.55)
    };
    draw_touch_button(
        ctx.layout.deck_rect,
        ctx.i18n.t("touch.pad_hint"),
        ctx.font,
        pad_border,
        if ctx.deck_state.drag_touch_id.is_some() {
            active_bg
        } else {
            bg
        },
        pri,
    );

    let launch_key = if ctx.world.balls.iter().any(|b| b.stuck_offset.is_some()) {
        "touch.launch"
    } else {
        "touch.fire"
    };
    draw_touch_button(
        ctx.layout.launch_btn,
        ctx.i18n.t(launch_key),
        ctx.font,
        acc,
        bg,
        acc,
    );
    draw_touch_button(
        ctx.layout.vortex_btn,
        ctx.i18n.t("touch.vortex"),
        ctx.font,
        if ctx.world.vortex_active { acc } else { border },
        if ctx.world.vortex_active {
            active_bg
        } else {
            bg
        },
        pri,
    );
    draw_touch_button(
        ctx.layout.pause_btn,
        ctx.i18n.t("touch.pause"),
        ctx.font,
        border,
        bg,
        pri,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::{absolute_input_detected, advance_virtual_cursor_x, seed_virtual_cursor_x};

    #[test]
    fn per_frame_effect_caps_leave_normal_play_untouched() {
        // A normal frame destroys one or two bricks; the caps only bite on bursts.
        const NORMAL_HITS_PER_FRAME: u32 = 2;
        const BURST_EXTRA_HITS: u32 = 10;
        const { assert!(MAX_BRICK_SFX_PER_FRAME >= NORMAL_HITS_PER_FRAME) };
        const { assert!(MAX_BRICK_WARP_PER_FRAME >= NORMAL_HITS_PER_FRAME) };
        const { assert!(FINE_BRICK_PARTICLES_HIT < BRICK_PARTICLES_HIT) };
        const { assert!(FINE_BRICK_PARTICLES_DESTROYED < BRICK_PARTICLES_DESTROYED) };

        // Same per-hit sequence as the event loop, for a burst larger than both caps.
        let burst = MAX_BRICK_SFX_PER_FRAME.max(MAX_BRICK_WARP_PER_FRAME) + BURST_EXTRA_HITS;
        let mut sfx_budget = MAX_BRICK_SFX_PER_FRAME;
        let mut warp_budget = MAX_BRICK_WARP_PER_FRAME;
        let mut sounds = 0;
        let mut impulses = 0;
        for _ in 0..burst {
            if take_budget(&mut sfx_budget) {
                sounds += 1;
            }
            if take_budget(&mut warp_budget) {
                impulses += 1;
            }
        }
        assert_eq!(sounds, MAX_BRICK_SFX_PER_FRAME);
        assert_eq!(impulses, MAX_BRICK_WARP_PER_FRAME);

        // A single hit per frame always passes, frame after frame.
        for _ in 0..burst {
            let mut sfx_budget = MAX_BRICK_SFX_PER_FRAME;
            let mut warp_budget = MAX_BRICK_WARP_PER_FRAME;
            assert!(take_budget(&mut sfx_budget));
            assert!(take_budget(&mut warp_budget));
        }
    }

    #[test]
    fn absolute_input_is_detected_by_oversized_deltas() {
        assert!(!absolute_input_detected(120.0, 1000.0));
        assert!(!absolute_input_detected(-1000.0, 1000.0));
        assert!(absolute_input_detected(1500.0, 1000.0));
        assert!(absolute_input_detected(-1500.0, 1000.0));
    }

    #[test]
    fn focus_loss_pauses_only_while_playing_in_game() {
        assert!(focus_loss_pauses(true, true, true));
        assert!(!focus_loss_pauses(true, true, false));
        assert!(!focus_loss_pauses(true, false, true));
        assert!(!focus_loss_pauses(false, true, true));
    }

    #[test]
    fn score_popup_shows_multiplier_only_above_one() {
        assert_eq!(format_score_popup(150, 1), "+150");
        assert_eq!(format_score_popup(300, 2), "+300 (x2)");
    }

    #[test]
    fn virtual_cursor_seed_and_advance_are_clamped() {
        // New session: seeded from the mouse. Running session: kept at the paddle.
        assert_eq!(
            seed_virtual_cursor_x(false, 700.0, 500.0, 100.0, 900.0),
            500.0
        );
        assert_eq!(
            seed_virtual_cursor_x(false, 700.0, -40.0, 100.0, 900.0),
            100.0
        );
        assert_eq!(
            seed_virtual_cursor_x(false, 700.0, 5000.0, 100.0, 900.0),
            900.0
        );
        assert_eq!(
            seed_virtual_cursor_x(true, 700.0, 5000.0, 100.0, 900.0),
            700.0
        );
        assert_eq!(
            seed_virtual_cursor_x(true, 50.0, 500.0, 100.0, 900.0),
            100.0
        );
        assert_eq!(advance_virtual_cursor_x(500.0, 30.0, 100.0, 900.0), 530.0);
        assert_eq!(
            advance_virtual_cursor_x(500.0, -9999.0, 100.0, 900.0),
            100.0
        );
        assert_eq!(advance_virtual_cursor_x(500.0, 9999.0, 100.0, 900.0), 900.0);
    }

    const ARENA_W: f32 = 1920.0;
    const ARENA_H: f32 = 1080.0;
    const EPS: f32 = 1e-3;

    #[test]
    fn letterbox_is_identity_at_native_size() {
        let (s, ox, oy) = letterbox(ARENA_W, ARENA_H, ARENA_W, ARENA_H);
        assert!((s - 1.0).abs() < EPS && ox.abs() < EPS && oy.abs() < EPS);
    }

    #[test]
    fn letterbox_pillarboxes_wide_windows() {
        let (s, ox, oy) = letterbox(2560.0, 1080.0, ARENA_W, ARENA_H);
        assert!((s - 1.0).abs() < EPS);
        assert!((ox - 320.0).abs() < EPS && oy.abs() < EPS);
    }

    #[test]
    fn letterbox_bars_on_tall_windows() {
        let (s, ox, oy) = letterbox(960.0, 960.0, ARENA_W, ARENA_H);
        assert!((s - 0.5).abs() < EPS);
        assert!(ox.abs() < EPS && (oy - 210.0).abs() < EPS);
    }

    #[test]
    fn backdrop_rect_equals_arena_at_16_9() {
        let r = backdrop_rect(1280.0, 720.0, ARENA_W, ARENA_H);
        assert!(r.x.abs() < 1e-3 && r.y.abs() < 1e-3);
        assert!((r.w - ARENA_W).abs() < 1e-2 && (r.h - ARENA_H).abs() < 1e-2);
    }

    #[test]
    fn backdrop_rect_extends_y_on_tall_windows() {
        let r = backdrop_rect(960.0, 960.0, ARENA_W, ARENA_H);
        assert!(r.x.abs() < 1e-3 && (r.w - ARENA_W).abs() < 1e-2);
        assert!(r.y < 0.0);
        assert!((r.y + r.h - (ARENA_H - r.y)).abs() < 1e-2);
    }

    #[test]
    fn backdrop_rect_extends_x_on_wide_windows() {
        let r = backdrop_rect(2560.0, 1080.0, ARENA_W, ARENA_H);
        assert!(r.y.abs() < 1e-3 && (r.h - ARENA_H).abs() < 1e-2);
        assert!(r.x < 0.0);
        assert!((r.x + r.w - (ARENA_W - r.x)).abs() < 1e-2);
    }

    #[test]
    fn the_backdrop_camera_shows_the_whole_window_when_the_arena_is_off_centre() {
        for (sw, sh) in [(390.0_f32, 844.0_f32), (844.0_f32, 390.0_f32)] {
            let (s, ox, oy) = in_game_letterbox(sw, sh, ARENA_W, ARENA_H, true);
            let rect = backdrop_rect_for_layout(sw, sh, s, ox, oy);
            let target = backdrop_camera_target(rect, Vec2::ZERO);
            assert!((target.x - rect.w * 0.5 - rect.x).abs() < EPS);
            assert!((target.y - rect.h * 0.5 - rect.y).abs() < EPS);
            assert!(
                (target.y - ARENA_H * 0.5).abs() > 1.0,
                "not the arena centre"
            );
            let shaken = backdrop_camera_target(rect, vec2(3.0, -2.0));
            assert_eq!(shaken - target, vec2(3.0, -2.0));
        }
    }

    #[test]
    fn screen_to_arena_maps_corners_and_center() {
        let (s, ox, oy) = letterbox(960.0, 960.0, ARENA_W, ARENA_H);
        let (x0, y0) = screen_to_arena(ox, oy, s, ox, oy);
        assert!(x0.abs() < EPS && y0.abs() < EPS);
        let (x1, y1) = screen_to_arena(480.0, 480.0, s, ox, oy);
        assert!((x1 - ARENA_W * 0.5).abs() < EPS && (y1 - ARENA_H * 0.5).abs() < EPS);
        let (x2, y2) = screen_to_arena(960.0 - ox, 960.0 - oy, s, ox, oy);
        assert!((x2 - ARENA_W).abs() < EPS && (y2 - ARENA_H).abs() < EPS);
    }

    #[test]
    fn viewport_is_in_physical_pixels() {
        let (s, ox, oy) = letterbox(1000.0, 1000.0, ARENA_W, ARENA_H);
        let (vx, vy, vw, vh) = arena_viewport(s, ox, oy, ARENA_W, ARENA_H, 2.0);
        assert_eq!(vx, 0);
        assert_eq!(vw, 2000);
        assert_eq!(vh, (1000.0f32 * 1080.0 / 1920.0 * 2.0).round() as i32);
        assert_eq!(
            vy,
            ((1000.0f32 - 1000.0 * 1080.0 / 1920.0) * 0.5 * 2.0).round() as i32
        );
    }

    #[test]
    fn in_game_letterbox_reserves_touch_margins_without_clipping_arena() {
        for (sw, sh) in [(390.0_f32, 844.0_f32), (844.0_f32, 390.0_f32)] {
            let (s, ox, oy) = in_game_letterbox(sw, sh, ARENA_W, ARENA_H, true);
            let arena_bottom = oy + ARENA_H * s;
            let min_reserve = if sh > sw {
                TOUCH_DECK_PORTRAIT_RESERVE_H
            } else {
                TOUCH_DECK_LANDSCAPE_RESERVE_H
            };
            assert!(ox >= -EPS && ox + ARENA_W * s <= sw + EPS);
            assert!(oy >= 0.0);
            assert!(sh - arena_bottom >= min_reserve - 1.0);
            let (_, gl_vy, _, gl_vh) =
                arena_viewport_for_screen(s, ox, oy, ARENA_W, ARENA_H, sh, 2.0);
            assert_eq!(gl_vy, ((sh - arena_bottom) * 2.0).round() as i32);
            assert_eq!(gl_vh, (ARENA_H * s * 2.0).round() as i32);
        }
    }

    #[test]
    fn title_resume_mask_follows_the_widget_that_would_start_play() {
        let mask = |click, key| {
            resume_mask_for(
                AppScreen::TitleMenu,
                SessionStatus::Paused,
                MenuPlay { click, key },
                true,
            )
        };
        let none = mask(false, false);
        assert_eq!(none, RESUME_CHEAT_MASK);
        let click = mask(true, false);
        assert_ne!(click & RESUME_CLICK, 0);
        assert_eq!(click & (RESUME_SPACE | RESUME_ENTER), 0);
        let key = mask(false, true);
        assert_eq!(key & RESUME_CLICK, 0);
        assert_eq!(
            key & (RESUME_SPACE | RESUME_ENTER),
            RESUME_SPACE | RESUME_ENTER
        );
        assert_eq!(mask(true, true), click | key);
        // Tab from the title only counts while the world is playing, whatever the widget.
        assert_ne!(
            resume_mask_for(
                AppScreen::TitleMenu,
                SessionStatus::Playing,
                MenuPlay::default(),
                true
            ) & RESUME_TAB,
            0
        );
    }

    #[test]
    fn resume_mask_matches_the_inputs_that_start_play() {
        assert_eq!(
            resume_mask_for(
                AppScreen::InGame,
                SessionStatus::Playing,
                MenuPlay::default(),
                true
            ),
            0
        );
        let paused = resume_mask_for(
            AppScreen::InGame,
            SessionStatus::Paused,
            MenuPlay::default(),
            true,
        );
        assert_eq!(paused, RESUME_P | RESUME_R | RESUME_CHEAT_MASK);
        let over = resume_mask_for(
            AppScreen::InGame,
            SessionStatus::GameOver,
            MenuPlay::default(),
            true,
        );
        assert_eq!(
            over,
            resume_mask_for(
                AppScreen::InGame,
                SessionStatus::Victory,
                MenuPlay::default(),
                true
            )
        );
        assert_eq!(over & RESUME_P, 0);
        let click_play = MenuPlay {
            click: true,
            key: false,
        };
        let key_play = MenuPlay {
            click: false,
            key: true,
        };
        assert_ne!(
            resume_mask_for(
                AppScreen::TitleMenu,
                SessionStatus::Playing,
                click_play,
                true
            ) & RESUME_CLICK,
            0
        );
        assert_ne!(
            resume_mask_for(AppScreen::TitleMenu, SessionStatus::Playing, key_play, true)
                & RESUME_TAB,
            0
        );
        assert_eq!(
            resume_mask_for(AppScreen::TitleMenu, SessionStatus::Paused, key_play, true)
                & RESUME_TAB,
            0
        );
        assert_eq!(
            resume_mask_for(
                AppScreen::Editor,
                SessionStatus::Playing,
                MenuPlay::default(),
                true
            ),
            RESUME_F4 | RESUME_CHEAT_MASK
        );
    }

    #[test]
    fn paused_resume_mask_follows_the_pause_widget_and_has_no_escape_bit() {
        let mask = |click, key| {
            resume_mask_for(
                AppScreen::InGame,
                SessionStatus::Paused,
                MenuPlay { click, key },
                true,
            )
        };
        let base = RESUME_P | RESUME_R | RESUME_CHEAT_MASK;
        assert_eq!(mask(false, false), base);
        assert_eq!(mask(true, false), base | RESUME_CLICK);
        assert_eq!(mask(false, true), base | RESUME_SPACE | RESUME_ENTER);
        assert_eq!(
            mask(true, true),
            base | RESUME_CLICK | RESUME_SPACE | RESUME_ENTER
        );
    }

    #[test]
    fn the_pause_menu_only_resumes_play_from_resume_and_restart() {
        use kinetix_app::menu::{Menu, MenuInput, MenuModel};
        let model = MenuModel::empty();
        let mut menu = Menu::new();
        menu.open_pause(None);
        // Resume is focused first and starts play; Escape does nothing on the pause page.
        assert!(menu.focused_starts_play(&model));
        let escape = MenuInput {
            escape: true,
            ..MenuInput::default()
        };
        assert_eq!(menu.update(&escape, &model), MenuAction::None);
        let enter = MenuInput {
            enter: true,
            ..MenuInput::default()
        };
        assert_eq!(menu.update(&enter, &model), MenuAction::Resume);
        // Options does not start play, and Escape from it goes back to the pause page.
        let down = MenuInput {
            down: true,
            ..MenuInput::default()
        };
        menu.update(&down, &model);
        assert!(menu.focused_starts_play(&model));
        menu.update(&down, &model);
        assert!(!menu.focused_starts_play(&model));
        menu.update(&enter, &model);
        assert_ne!(menu.page(), kinetix_app::menu::PageId::Pause);
        menu.update(&escape, &model);
        assert_eq!(menu.page(), kinetix_app::menu::PageId::Pause);
    }

    #[test]
    fn the_menu_is_visible_on_the_title_and_while_paused_in_game() {
        assert!(menu_is_visible(
            AppScreen::TitleMenu,
            SessionStatus::Playing
        ));
        assert!(menu_is_visible(AppScreen::InGame, SessionStatus::Paused));
        assert!(!menu_is_visible(AppScreen::InGame, SessionStatus::Playing));
        assert!(!menu_is_visible(AppScreen::InGame, SessionStatus::Victory));
        assert!(!menu_is_visible(AppScreen::Editor, SessionStatus::Paused));
    }

    pub(crate) fn text_width(face: &ttf_parser::Face, text: &str, size: f32) -> f32 {
        let scale = size / face.units_per_em() as f32;
        text.chars()
            .filter_map(|c| face.glyph_index(c))
            .filter_map(|g| face.glyph_hor_advance(g))
            .map(|a| a as f32 * scale)
            .sum()
    }

    pub(crate) fn catalogs() -> [(&'static str, I18nCatalog); 2] {
        [
            (
                "en",
                I18nCatalog::from_json_str(RAW_EN).expect("en catalog"),
            ),
            (
                "fr",
                I18nCatalog::from_json_str(RAW_FR).expect("fr catalog"),
            ),
        ]
    }

    #[test]
    fn editor_help_line_fits_the_arena_width() {
        let face = ttf_parser::Face::parse(RAW_FONT, 0).expect("valid font");
        let cfg: GameConfig = serde_json::from_str(RAW_GAME_CONFIG).expect("config");
        assert_eq!(HUD_FOOTER_MAX_W, cfg.arena.width - 2.0 * HUD_BANNER_X);
        for (code, catalog) in catalogs() {
            let width = text_width(
                &face,
                catalog.t("editor.instructions"),
                HUD_FOOTER_SIZE as f32,
            );
            assert!(
                width <= HUD_FOOTER_MAX_W,
                "{code}: editor help is {width:.0}px, limit {HUD_FOOTER_MAX_W:.0}px"
            );
        }
    }

    #[test]
    fn hud_sub_bar_fits_beside_the_right_hand_block() {
        let face = ttf_parser::Face::parse(RAW_FONT, 0).expect("valid font");
        let themes: ThemeRegistry = serde_json::from_str(RAW_THEMES).expect("themes");
        let limit = HUD_SUB_BAR_MAX_W;
        for (code, raw, lang) in [("en", RAW_EN, Language::En), ("fr", RAW_FR, Language::Fr)] {
            let i18n = I18nCatalog::from_json_str(raw).expect("catalog");
            for theme in &themes.themes {
                let line = build_sub_bar(&i18n, theme, lang);
                let width = text_width(&face, &line, HUD_SUB_TEXT_SIZE as f32);
                assert!(
                    width <= limit,
                    "{code}/{}: sub bar is {width:.0}px, limit {limit:.0}px",
                    theme.name_key
                );
            }
        }
    }

    #[test]
    fn dev_panel_lines_fit_the_panel_in_both_languages() {
        let face = ttf_parser::Face::parse(RAW_FONT, 0).expect("valid font");
        for (code, catalog) in catalogs() {
            let mut dev = DevState {
                help_visible: true,
                buffer: "9".repeat(DEV_SECTOR_DIGITS_MAX),
                ..DevState::default()
            };
            for idx in 0..kinetix_core::physics::PowerUpKind::all().len() {
                dev.selected_powerup = idx;
                for invulnerable in [false, true] {
                    dev.invulnerable = invulnerable;
                    for line in dev_panel_lines(&catalog, &dev, 9999) {
                        let width = text_width(&face, &line, DEV_TEXT_SIZE as f32);
                        assert!(
                            width <= DEV_TEXT_MAX_W,
                            "{code}: dev line '{line}' is {width:.0}px, limit {DEV_TEXT_MAX_W:.0}px"
                        );
                    }
                }
            }
            for key in DEV_HELP_KEYS {
                assert_ne!(catalog.t(key), key, "{code}: missing {key}");
            }
        }
    }

    #[test]
    fn dev_locale_strings_are_plain_ascii_punctuation() {
        for (code, catalog) in catalogs() {
            for key in [
                "dev.badge",
                "dev.toast.on",
                "dev.toast.off",
                "dev.level.prompt",
                "dev.powerup.selected",
                "dev.status.invulnerable_on",
                "dev.status.invulnerable_off",
            ]
            .into_iter()
            .chain(DEV_HELP_KEYS)
            {
                let text = catalog.t(key);
                assert_ne!(text, key, "{code}: missing {key}");
                assert!(
                    !text.chars().any(|c| matches!(
                        c,
                        '\u{2013}'
                            | '\u{2014}'
                            | '\u{2018}'
                            | '\u{2019}'
                            | '\u{201C}'
                            | '\u{201D}'
                            | '\u{00AB}'
                            | '\u{00BB}'
                            | '\u{2026}'
                            | '\u{00A0}'
                            | '\u{202F}'
                    )),
                    "{code}/{key}: typographic character"
                );
            }
        }
    }

    #[test]
    fn a_victory_that_returns_to_the_title_does_not_ask_for_the_pointer_lock() {
        let mask = |status, continues| {
            resume_mask_for(AppScreen::InGame, status, MenuPlay::default(), continues)
        };
        let to_next = mask(SessionStatus::Victory, true);
        assert_eq!(
            to_next & (RESUME_CLICK | RESUME_SPACE),
            RESUME_CLICK | RESUME_SPACE
        );
        let to_title = mask(SessionStatus::Victory, false);
        assert_eq!(to_title & (RESUME_CLICK | RESUME_SPACE), 0);
        assert_eq!(to_title, RESUME_R | RESUME_CHEAT_MASK);
        // A game over always restarts the board, whatever the source.
        assert_eq!(
            mask(SessionStatus::GameOver, false),
            mask(SessionStatus::GameOver, true)
        );
        assert_ne!(mask(SessionStatus::GameOver, false) & RESUME_CLICK, 0);
    }

    #[test]
    fn the_resume_mask_after_a_win_follows_the_source() {
        use kinetix_app::satisfaction::satisfaction_pack;
        let config: GameConfig = serde_json::from_str(RAW_GAME_CONFIG).expect("config");
        let pack: LevelPack = serde_json::from_str(RAW_LEVELS).expect("levels");
        let satisfaction = satisfaction_pack().levels;
        let mut world = GameWorld::new(config, &pack.levels);
        world.load_pack_level(0, &pack.levels, PlaySource::Campaign.pack_rules());
        assert!(victory_continues(
            PlaySource::Campaign,
            &world,
            pack.levels.len(),
            satisfaction.len()
        ));
        let last = satisfaction.len() - 1;
        world.load_pack_level(last, &satisfaction, PlaySource::Satisfaction.pack_rules());
        assert!(!victory_continues(
            PlaySource::Satisfaction,
            &world,
            pack.levels.len(),
            satisfaction.len()
        ));
        world.load_pack_level(0, &satisfaction, PlaySource::Satisfaction.pack_rules());
        assert!(victory_continues(
            PlaySource::Satisfaction,
            &world,
            pack.levels.len(),
            satisfaction.len()
        ));
        assert!(!victory_continues(
            PlaySource::Library(1),
            &world,
            pack.levels.len(),
            satisfaction.len()
        ));
    }

    #[test]
    fn f4_into_the_editor_always_leaves_the_campaign_source() {
        let config: GameConfig = serde_json::from_str(RAW_GAME_CONFIG).expect("config");
        let pack: LevelPack = serde_json::from_str(RAW_LEVELS).expect("levels");
        let mut world = GameWorld::new(config, &pack.levels);
        world.load_pack_level(0, &pack.levels, PlaySource::Campaign.pack_rules());
        let mut session = Session::campaign();
        let mut screen = AppScreen::InGame;

        toggle_editor(&mut screen, &mut session, &mut world);
        assert!(screen == AppScreen::Editor);
        assert_eq!(session.source, PlaySource::EditorTest);
        assert!(session.editor_snapshot.is_none());

        toggle_editor(&mut screen, &mut session, &mut world);
        assert!(screen == AppScreen::InGame);
        assert_eq!(session.source, PlaySource::EditorTest);
        assert!(session.editor_snapshot.is_some(), "the test board is kept");
        assert_eq!(world.status, SessionStatus::Playing);
    }

    #[test]
    fn a_new_level_starts_empty_even_after_a_test_play() {
        let config: GameConfig = serde_json::from_str(RAW_GAME_CONFIG).expect("config");
        let pack: LevelPack = serde_json::from_str(RAW_LEVELS).expect("levels");
        let mut world = GameWorld::new(config, &pack.levels);
        world.load_pack_level(0, &pack.levels, PlaySource::Campaign.pack_rules());
        let mut session = Session::campaign();
        let mut screen = AppScreen::InGame;
        toggle_editor(&mut screen, &mut session, &mut world);
        toggle_editor(&mut screen, &mut session, &mut world);
        assert!(session.editor_snapshot.is_some());
        enter_empty_editor(&mut screen, &mut session, &mut world);
        assert!(world.bricks.is_empty());
    }

    #[test]
    fn the_editor_key_does_not_end_a_campaign_run() {
        use SessionStatus::{GameOver, Paused, Playing, Victory};
        for status in [Playing, Paused] {
            assert!(editor_would_end_run(
                AppScreen::InGame,
                PlaySource::Campaign,
                status
            ));
            assert!(!editor_would_end_run(
                AppScreen::InGame,
                PlaySource::EditorTest,
                status
            ));
            assert!(!editor_would_end_run(
                AppScreen::TitleMenu,
                PlaySource::Campaign,
                status
            ));
        }
        for status in [Victory, GameOver] {
            assert!(!editor_would_end_run(
                AppScreen::InGame,
                PlaySource::Campaign,
                status
            ));
        }
    }

    #[test]
    fn a_refused_test_play_keeps_the_editor_open() {
        let config: GameConfig = serde_json::from_str(RAW_GAME_CONFIG).expect("config");
        let pack: LevelPack = serde_json::from_str(RAW_LEVELS).expect("levels");
        let mut world = GameWorld::new(config, &pack.levels);
        let mut session = Session::campaign();
        let mut screen = AppScreen::InGame;
        enter_empty_editor(&mut screen, &mut session, &mut world);
        assert!(toggle_editor(&mut screen, &mut session, &mut world).is_some());
        assert!(screen == AppScreen::Editor);
    }

    #[test]
    fn the_restart_key_asks_for_no_lock_until_one_press_restarts() {
        let paused = resume_mask_for(
            AppScreen::InGame,
            SessionStatus::Paused,
            MenuPlay::default(),
            true,
        );
        assert_eq!(mask_restart_confirm(paused, false) & RESUME_R, 0);
        assert_eq!(mask_restart_confirm(paused, true), paused);
        assert_eq!(
            mask_restart_confirm(paused, false) | RESUME_R,
            paused,
            "no other bit is touched"
        );
    }

    #[test]
    fn end_screen_lines_name_the_destination_and_fit_touch_players() {
        use kinetix_app::menu::PageId;
        let outcomes = [
            VictoryOutcome::NextLevel,
            VictoryOutcome::ToTitle(PageId::Library),
            VictoryOutcome::ToEditor,
        ];
        for (code, catalog) in catalogs() {
            let mut texts = BTreeSet::new();
            for outcome in outcomes {
                for touch in [false, true] {
                    let key = victory_sub_key(outcome, touch);
                    assert_ne!(catalog.t(key), key, "{code}: missing {key}");
                    texts.insert(catalog.t(key).to_owned());
                }
            }
            assert_eq!(texts.len(), 2 * outcomes.len(), "{code}: one line each");
            let touch_keys = outcomes
                .iter()
                .map(|&outcome| victory_sub_key(outcome, true))
                .chain([game_over_sub_key(true)]);
            for key in touch_keys {
                let text = catalog.t(key);
                assert_ne!(text, key, "{code}: missing {key}");
                let lower = text.to_lowercase();
                for word in ["click", "cliqu", "space", "espace", " r ", "tab"] {
                    assert!(!lower.contains(word), "{code}/{key}: {word}");
                }
            }
        }
    }

    #[test]
    fn each_end_of_ball_or_board_has_one_sound() {
        use SessionStatus::{GameOver, Playing, Victory};
        assert_eq!(run_sound(Playing, Playing, 3, 3), None);
        assert_eq!(run_sound(Playing, Playing, 3, 2), Some(RunSound::LifeLost));
        assert_eq!(
            run_sound(Playing, Victory, 3, 3),
            Some(RunSound::SectorCleared)
        );
        assert_eq!(run_sound(Playing, GameOver, 1, 0), Some(RunSound::GameOver));
        assert_eq!(run_sound(GameOver, GameOver, 0, 0), None);
        assert_eq!(run_sound(Victory, Victory, 3, 3), None);
    }

    #[test]
    fn sudden_death_banner_follows_the_pack_rules_and_the_timer() {
        let config: GameConfig = serde_json::from_str(RAW_GAME_CONFIG).expect("config");
        let pack: LevelPack = serde_json::from_str(RAW_LEVELS).expect("levels");
        let satisfaction = kinetix_app::satisfaction::satisfaction_pack().levels;
        let mut world = GameWorld::new(config, &pack.levels);
        world.load_pack_level(0, &pack.levels, PlaySource::Campaign.pack_rules());
        assert!(
            !sudden_death_banner_due(&world),
            "the timer has not run out"
        );
        world.level_elapsed = world.config.gameplay.sudden_death_time_sec;
        assert!(sudden_death_banner_due(&world));
        world.load_pack_level(0, &satisfaction, PlaySource::Satisfaction.pack_rules());
        world.level_elapsed = world.config.gameplay.sudden_death_time_sec * 2.0;
        assert!(
            !sudden_death_banner_due(&world),
            "no banner without sudden death"
        );
    }

    #[test]
    fn up_and_down_cycle_the_dev_powerup_only_when_no_menu_is_shown() {
        for key in [KeyCode::Up, KeyCode::Down] {
            assert!(dev_key_cycles_powerup(key, false));
            assert!(!dev_key_cycles_powerup(key, true));
        }
        for key in [KeyCode::LeftBracket, KeyCode::RightBracket] {
            assert!(dev_key_cycles_powerup(key, true));
        }
    }

    #[test]
    fn the_title_glyph_size_is_not_preloaded_for_the_full_charset() {
        for dpi in [1.0, 1.25, 1.5, 2.0, 3.0] {
            let sizes = full_charset_sizes(dpi);
            assert!(!sizes.is_empty());
            assert!(
                !sizes.contains(&physical_font_size(SIZE_HOME_TITLE, dpi)),
                "title size at dpi {dpi}"
            );
        }
        assert!(!MENU_FONT_SIZES.contains(&SIZE_HOME_TITLE));
    }
}
