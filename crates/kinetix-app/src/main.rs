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
mod effects;
mod input;
mod render;
mod resume;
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
use effects::{
    draw_additive_fx, draw_popups, error_popup, format_score_popup, push_library_toast, rand_in,
    FloatingPopup, LightningArc, Particle, Shockwave,
};
#[cfg(not(target_arch = "wasm32"))]
use input::set_native_cursor_grab;
use input::{
    is_end_status, logical_touches, pointer_drives_paddle, touch_deck_layout, EndScreenGate,
    NativeGrabState, PaintGate, RestartConfirm, TouchDeckState,
};
use kinetix_app::frame_budget::take_budget;
use kinetix_app::library::{
    load_library, read_stored_library, reload_library_if_unloaded, save_library,
};
use kinetix_app::menu::{draw_menu, Menu, MenuAction};
use kinetix_app::persistence::{load_progress, load_settings, save_settings, Settings};
use kinetix_app::play_source::PlaySource;
use kinetix_app::satisfaction::{level_names, satisfaction_levels as combined_satisfaction_levels};
use kinetix_core::config::{GameConfig, LevelPack, RenderStyle, ThemeRegistry};
use kinetix_core::i18n::{I18nCatalog, Language};
use kinetix_core::level_code::LevelCodeError;
use kinetix_core::physics::{
    BrickKind, GameEvent, GameWorld, PowerUpCapsule, SessionStatus, BUMPER_BRICK_HP, MAX_CAPSULES,
    MOVING_BRICK_COLOR_IDX, MOVING_BRICK_HP, REGEN_BRICK_HP,
};
use macroquad::prelude::*;
use render::arena::{
    draw_arena_background, draw_backdrop, draw_balls, draw_boss_and_hazards, draw_bricks,
    draw_capsules, draw_paddle_and_lasers,
};
use render::hud::{draw_dev_panel, draw_hud, HudContext};
use render::touch::{draw_touch_overlay, TouchOverlayContext};
use render::{
    arena_viewport_for_screen, backdrop_camera_target, backdrop_rect_for_layout,
    current_arena_pointer, in_game_letterbox, prewarm_font, rgba, screen_to_arena, BONUS_COLOR,
    LETTERBOX_COLOR, MALUS_COLOR,
};
use resume::{mask_restart_confirm, resume_mask_for, MenuPlay};
use session::{
    advance_after_victory, apply_session_pause_action, delete_library_level, enter_editor,
    level_label, restart_current, resume_play_from_title, save_board_to_library, start_editor_test,
    start_library_level, start_run_from_title, start_satisfaction, sync_progress,
    victory_continues, victory_outcome, LibraryOutcome, PauseOutcome, RestartOutcome, SaveTracker,
    Session, VictoryOutcome,
};
use title::{
    build_menu_model, build_worlds, is_sector_unlocked, open_menu_page, pointer_frame,
    read_menu_input, MenuModelCache, MenuModelKey, MenuModelSource, WheelPager,
};
use tuning::*;
use vfx::{additive_material, cap_oldest, nebula_material, DebrisShard, Starfield, WarpGrid};

const RAW_GAME_CONFIG: &str = include_str!("../../../assets/config/game_config.json");
const RAW_THEMES: &str = include_str!("../../../assets/config/themes.json");
const RAW_LEVELS: &str = include_str!("../../../assets/config/levels.json");
const RAW_EN: &str = include_str!("../../../assets/locales/en.json");
const RAW_FR: &str = include_str!("../../../assets/locales/fr.json");
const RAW_FONT: &[u8] = include_bytes!("../../../assets/fonts/ui_font.ttf");

#[derive(Clone, Copy, PartialEq, Eq)]
enum AppScreen {
    TitleMenu,
    InGame,
    Editor,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn focus_loss_pauses_only_while_playing_in_game() {
        assert!(focus_loss_pauses(true, true, true));
        assert!(!focus_loss_pauses(true, true, false));
        assert!(!focus_loss_pauses(true, false, true));
        assert!(!focus_loss_pauses(false, true, true));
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
    fn up_and_down_cycle_the_dev_powerup_only_when_no_menu_is_shown() {
        for key in [KeyCode::Up, KeyCode::Down] {
            assert!(dev_key_cycles_powerup(key, false));
            assert!(!dev_key_cycles_powerup(key, true));
        }
        for key in [KeyCode::LeftBracket, KeyCode::RightBracket] {
            assert!(dev_key_cycles_powerup(key, true));
        }
    }
}
