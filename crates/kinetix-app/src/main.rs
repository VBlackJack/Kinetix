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
#[cfg(windows)]
mod audio_out;
mod dev;
mod editor_input;
mod effects;
mod hotkeys;
mod input;
mod profile;
mod render;
mod resume;
mod session;
mod title;
mod tuning;
mod vfx;

use audio::{
    is_touch_device, pointer_lock_active, set_document_lang, set_pointer_bounds, set_resume_mask,
    share_text, sync_pointer_x, take_fragment, Shared, SoundBank,
};
use dev::{handle_dev_keys, toggle_dev_mode, DevKeys, DevState, ProgressGuard};
use editor_input::{handle_editor_input, EditorContext};
use effects::{Effects, EventContext};
use hotkeys::{handle_global_hotkeys, Hotkeys};
#[cfg(not(target_arch = "wasm32"))]
use input::set_native_cursor_grab;
use input::{
    is_end_status, logical_touches, pointer_drives_paddle, touch_deck_layout, EndScreenGate,
    NativeGrabState, PaintGate, RestartConfirm, TouchDeckState,
};
use kinetix_app::daily;
use kinetix_app::library::{
    load_library, read_stored_library, reload_library_if_unloaded, save_library,
};
use kinetix_app::menu::{
    draw_menu, AchievementRow, FocusAnim, Menu, MenuAction, MenuBackdrop, MenuCanvas, MenuFrame,
    PageId,
};
use kinetix_app::persistence::{load_progress, load_settings, save_settings, Settings};
use kinetix_app::play_source::PlaySource;
use kinetix_app::prefs::{setting, Setting};
use kinetix_app::satisfaction::{level_names, satisfaction_levels as combined_satisfaction_levels};
use kinetix_app::shared_level::{from_fragment, present, Place, SharedOffer, Showing};
use kinetix_core::config::{GameConfig, LevelPack, ThemeRegistry};
use kinetix_core::i18n::{I18nCatalog, Language};
use kinetix_core::level_code::LevelCodeError;
use kinetix_core::physics::{BrickKind, GameEvent, GameWorld, SessionStatus};
use macroquad::prelude::*;
use profile::Profile;
use render::arena::{
    draw_arena_background, draw_balls, draw_bricks, draw_capsules, draw_hazards,
    draw_paddle_and_lasers,
};
use render::backdrop::{draw_backdrop, ArtScene, Backdrop, BackdropArt};
use render::boss::{boss_display_name, draw_boss, BossView};
use render::hud::{
    draw_dev_panel, draw_hud, draw_touch_hud, hud_best, hud_heading, HudContext, HudState,
    InputKind, TouchScreen,
};
use render::touch::{draw_touch_overlay, TouchOverlayContext};
use render::trail::TrailLook;
use render::world::{theme_for, worlds as world_looks, BossShape};
use render::{
    arena_viewport_for_screen, backdrop_camera_target, backdrop_rect_for_layout,
    current_arena_pointer, in_game_letterbox, prewarm_font, screen_to_arena, LETTERBOX_COLOR,
};
use resume::{mask_restart_confirm, resume_mask_for, MenuPlay};
use session::{
    advance_after_victory, apply_session_pause_action, delete_library_level, enter_editor,
    kept_behind_menus, level_label, live_campaign_sector, page_after_board, restart_current,
    resume_live_run, save_board_to_library, start_daily, start_editor_test, start_library_level,
    start_run_from_title, start_satisfaction, start_shared_level, sync_progress, victory_continues,
    victory_outcome, LibraryOutcome, PauseOutcome, RestartOutcome, SaveTracker, Session,
    VictoryOutcome,
};
use title::{
    add_menu_details, build_menu_model, build_worlds, continue_info, continue_sector,
    daily_share_text, daily_view, is_sector_unlocked, menu_model_needed, open_menu_page,
    pointer_frame, read_menu_input, shareable_day, shared_name, trail_info, MenuDetails,
    MenuModelCache, MenuModelKey, MenuModelSource, WheelPager,
};
use tuning::*;
use vfx::{additive_material, nebula_material, Starfield, WarpGrid};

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

/// Records window focus events forwarded by macroquad (on the web, the page reports lost focus
/// and hidden tabs through them).
#[derive(Default)]
struct FocusWatcher {
    /// Focus was lost at least once, even if it came back since: the game pauses.
    lost: bool,
    /// Losses not yet matched by a return, for the sound; kept from one frame to the next.
    /// macroquad reports a return both for an activation and for the end of a minimise, so a
    /// window restored behind another one gets a single return for its two losses.
    losses: u32,
}

impl FocusWatcher {
    fn in_front(&self) -> bool {
        self.losses == 0
    }
}

impl miniquad::EventHandler for FocusWatcher {
    fn update(&mut self) {}
    fn draw(&mut self) {}
    fn window_minimized_event(&mut self) {
        self.lost = true;
        self.losses = self.losses.saturating_add(1);
    }
    fn window_restored_event(&mut self) {
        self.losses = self.losses.saturating_sub(1);
    }
    // Keys and clicks only reach a window in front, so they make up for a return that was not
    // reported. Pointer motion does not: Windows also sends it to windows behind.
    fn key_down_event(&mut self, _keycode: KeyCode, _keymods: miniquad::KeyMods, _repeat: bool) {
        self.losses = 0;
    }
    fn mouse_button_down_event(&mut self, _button: MouseButton, _x: f32, _y: f32) {
        self.losses = 0;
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
    /// Campaign sectors, over which the medals that unlock trails are counted.
    sectors: usize,
    sfx: &'a mut SoundBank,
    reduce_motion: &'a mut bool,
    profile: &'a mut Profile,
    save_tracker: &'a mut SaveTracker,
    world: &'a GameWorld,
    now_sec: f64,
}

fn save_choices(ctx: &mut SettingsContext) {
    ctx.profile.save_choices(
        ctx.save_tracker,
        ctx.sfx,
        ctx.world,
        *ctx.theme_idx,
        *ctx.lang == Language::Fr,
        ctx.now_sec,
    );
}

/// Performs the settings actions (language, renderer, sound, music). Returns false when
/// `action` is not a settings action, so the caller handles it.
fn apply_settings_action(action: MenuAction, ctx: &mut SettingsContext) -> bool {
    let Some(setting) = setting(action) else {
        return false;
    };
    match setting {
        Setting::Language(language) => {
            *ctx.lang = language;
            set_document_lang(language == Language::Fr);
            save_choices(ctx);
        }
        Setting::NextRenderer => {
            ctx.profile.cycle_renderer(ctx.theme_idx, ctx.theme_count);
            save_choices(ctx);
        }
        Setting::KeepRenderer => save_choices(ctx),
        Setting::ToggleSfx => {
            ctx.sfx.muted = !ctx.sfx.muted;
            persist_audio_settings(ctx.sfx, *ctx.reduce_motion);
        }
        Setting::ToggleMusic => {
            ctx.sfx.music_enabled = !ctx.sfx.music_enabled;
            persist_audio_settings(ctx.sfx, *ctx.reduce_motion);
        }
        // Zero is muted: the level stays, for the mute keys to come back to it.
        Setting::SfxVolume(volume) => {
            if volume > 0 {
                ctx.sfx.sfx_volume = volume;
            }
            ctx.sfx.muted = volume == 0;
            ctx.sfx.apply_volumes();
            persist_audio_settings(ctx.sfx, *ctx.reduce_motion);
            ctx.profile.save_prefs(ctx.sfx);
        }
        Setting::MusicVolume(volume) => {
            if volume > 0 {
                ctx.sfx.music_volume = volume;
            }
            ctx.sfx.music_enabled = volume > 0;
            ctx.sfx.apply_volumes();
            persist_audio_settings(ctx.sfx, *ctx.reduce_motion);
            ctx.profile.save_prefs(ctx.sfx);
        }
        Setting::ReduceMotion => {
            *ctx.reduce_motion = !*ctx.reduce_motion;
            persist_audio_settings(ctx.sfx, *ctx.reduce_motion);
        }
        Setting::NextTrail => {
            let medals = ctx
                .profile
                .medal_total(ctx.sectors, ctx.world.max_unlocked_level);
            ctx.profile.cycle_trail(medals);
        }
    }
    true
}

/// The offer page before it is shown.
const NOT_SHOWN: Showing = Showing {
    return_to_board: false,
    warn: false,
};

/// The clock of a drawing that only moves for show: it stands still under reduced motion.
fn animation_time(time: f32, reduce_motion: bool) -> f32 {
    if reduce_motion {
        0.0
    } else {
        time
    }
}

/// Volume shown for a channel: silent when switched off, else the last level chosen.
fn shown_volume(on: bool, volume: u8) -> u8 {
    if on {
        volume
    } else {
        0
    }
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

/// True when the editor key is refused: it would end a campaign run, on screen or waiting to be
/// given back behind the offer page of a shared level.
fn editor_key_refused(
    screen: AppScreen,
    source: PlaySource,
    status: SessionStatus,
    offer_gives_back: bool,
) -> bool {
    (screen == AppScreen::TitleMenu && offer_gives_back)
        || editor_would_end_run(screen, source, status)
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
    let warp_grid = WarpGrid::new(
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
    let mut profile = Profile::load(&mut sfx, saved_theme, saved_settings.reduce_motion);
    // Not before: the profile applies the saved volumes and may switch the music off.
    sfx.start();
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
    let mut menu_anim = FocusAnim::default();
    let mut menu_canvas = MenuCanvas::default();
    let mut menu_model = MenuModelCache::new();
    // Sector started last from the menu, focused first when its world is opened again.
    let mut last_started_sector: Option<usize> = None;
    // A level received through a share link, until it is saved or declined.
    let mut shared_offer: Option<SharedOffer> = None;
    // True while the offer page still has to be shown.
    let mut shared_waiting = false;
    // How the offer page was opened: what leaving it goes back to.
    let mut shared_showing = NOT_SHOWN;
    // True once any board was on screen.
    let mut board_started = false;
    // True while the power-up generator holds the seed of a daily board.
    let mut daily_seeded = false;
    // True once a campaign run was played, so that Continue may take it up again.
    let mut campaign_run_started = false;
    // Arena position of the pointer over the menu (title or pause), for the resume mask.
    let mut menu_pointer: Option<(f32, f32)> = None;
    // True while the menu shows the pause page for the current pause.
    let mut pause_menu_open = false;

    let mut events: Vec<GameEvent> = Vec::with_capacity(MAX_EVENTS);
    let mut effects = Effects::new(warp_grid);
    let mut backdrop_art = BackdropArt::default();
    let mut hud_state = HudState::default();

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
            profile.save_choices(
                &mut save_tracker,
                &sfx,
                &world,
                theme_idx,
                lang == Language::Fr,
                now_sec,
            );
            break;
        }
        let today = daily::day_number(miniquad::date::now() as u64);
        let raw_dt = get_frame_time().min(MAX_FRAME_DT);
        let dt = effects.advance_hit_stop(raw_dt);

        let i18n = match lang {
            Language::En => &catalog_en,
            Language::Fr => &catalog_fr,
        };
        // In Auto, campaign and daily boards are drawn with the renderer of their world.
        let follows_world = profile.auto_renderer
            && screen != AppScreen::TitleMenu
            && matches!(
                session.source,
                PlaySource::Campaign | PlaySource::Daily { .. }
            );
        let sector_world = level_pack
            .levels
            .get(world.current_level_idx)
            .map_or(0, |level| level.world);
        let forced = (!follows_world).then_some(theme_idx);
        let theme = &theme_reg.themes[theme_for(sector_world, forced) % theme_reg.themes.len()];
        // Where the mouse is, in the coordinates of the menu.
        let arena_pointer = if menu_canvas.is_desktop() {
            current_arena_pointer(world.config.arena.width, world.config.arena.height)
        } else {
            let (x, y) = mouse_position();
            Some(menu_canvas.to_canvas(x, y))
        };

        let wheel_step = wheel_pager.feed(mouse_wheel().1);

        sfx.update_music(
            world.boss.is_some(),
            world.combo,
            screen == AppScreen::TitleMenu,
        );

        // The offer page holds the board it interrupted.
        let offer_gives_back = menu.page() == PageId::Shared && shared_showing.return_to_board;
        handle_global_hotkeys(Hotkeys {
            offer_gives_back,
            screen: &mut screen,
            session: &mut session,
            world: &mut world,
            levels: &level_pack.levels,
            theme_idx: &mut theme_idx,
            theme_count: theme_reg.themes.len(),
            profile: &mut profile,
            lang: &mut lang,
            i18n,
            menu: &mut menu,
            sfx: &mut sfx,
            reduce_motion: &mut reduce_motion,
            effects: &mut effects,
            save_tracker: &mut save_tracker,
            grab_state: &mut grab_state,
            touch_override_active: &mut touch_override_active,
            arena_pointer,
            now_sec,
        });

        // A share link never starts anything by itself: it opens the offer page.
        if let Some(fragment) = take_fragment() {
            match from_fragment(&fragment, &config, &level_pack.levels) {
                Some(Ok(offer)) => {
                    shared_offer = Some(offer);
                    shared_waiting = true;
                }
                Some(Err(err)) => effects.push_error(i18n, &err),
                None => {}
            }
        }
        // The page waits until the editor and its test are left; a game in progress is paused.
        if shared_waiting {
            let place = match screen {
                AppScreen::TitleMenu => Place::Menus,
                AppScreen::InGame => Place::Board,
                AppScreen::Editor => Place::Editor,
            };
            let editor_test = session.source == PlaySource::EditorTest;
            // What Continue or Tab would take up again from the menus.
            let resumable = kept_behind_menus(
                board_started,
                campaign_run_started,
                session.source,
                session.editor_snapshot.is_some(),
                &world,
                level_pack.levels.len(),
            );
            if let Some(showing) = present(place, editor_test, resumable) {
                if screen == AppScreen::InGame && world.status == SessionStatus::Playing {
                    world.status = SessionStatus::Paused;
                }
                // A second link over the page keeps the way back to the board.
                shared_showing = Showing {
                    return_to_board: showing.return_to_board || shared_showing.return_to_board,
                    warn: showing.warn || shared_showing.warn,
                };
                screen = AppScreen::TitleMenu;
                pause_menu_open = false;
                menu.open_shared(arena_pointer);
                shared_waiting = false;
            }
        } else if screen != AppScreen::TitleMenu {
            shared_showing = NOT_SHOWN;
        }
        board_started |= screen == AppScreen::InGame;

        let dev_toggled = toggle_dev_mode(&mut dev_state, &mut effects, i18n, theme);
        let DevKeys {
            enter_consumed: dev_enter_consumed,
            esc_consumed: dev_esc_consumed,
        } = handle_dev_keys(
            &mut dev_state,
            &mut world,
            &mut session,
            &mut screen,
            &mut events,
            &level_pack.levels,
        );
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
        menu_canvas = MenuCanvas::new(sw, sh, touch_mode);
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
            sfx.set_active(focus_watcher.in_front());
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

        if profile.take_menu_change() {
            menu_model.invalidate();
        }
        // The pause page holds fixed buttons only, but it is laid out on the frame the pause
        // begins: the canvas follows every frame.
        let model = menu_model.current_mut();
        model.canvas = menu_canvas;
        model.touch = touch_mode;
        model.reduce_motion = reduce_motion;
        if menu_model_needed(screen, world.status) {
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
            // A hotkey may have switched the language since this frame picked its catalog.
            let i18n = match lang {
                Language::En => &catalog_en,
                Language::Fr => &catalog_fr,
            };
            menu_model.get(key, || {
                let mut model = build_menu_model(&MenuModelSource {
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
                    renderer_name: i18n
                        .t(&theme_reg.themes[theme_idx % theme_reg.themes.len()].name_key)
                        .to_owned(),
                    sfx_on: !sfx.muted,
                    music_on: sfx.music_enabled,
                    high_score: shown_high_score,
                });
                add_menu_details(
                    &mut model,
                    &MenuDetails {
                        i18n,
                        levels: &level_pack.levels,
                        worlds: &worlds,
                        max_unlocked: world.max_unlocked_level,
                        themes: &theme_reg.themes,
                        records: &profile.records,
                    },
                );
                model
            });
            let model = menu_model.current_mut();
            let live = live_campaign_sector(
                campaign_run_started,
                session.source,
                &world,
                level_pack.levels.len(),
            );
            let target = live.unwrap_or_else(|| {
                continue_sector(world.max_unlocked_level, level_pack.levels.len())
            });
            model.continue_target = continue_info(
                i18n,
                &level_pack.levels,
                target,
                live.is_some(),
                world.max_unlocked_level == 0,
            );
            let view = daily_view(i18n, &level_pack.levels, &profile.daily, today);
            model.shared_level = shared_offer
                .as_ref()
                .map(|offer| shared_name(i18n, offer.bricks));
            model.shared_warns = shared_showing.warn;
            model.daily = Some(view.info);
            model.daily_summary = view.summary;
            model.daily_shareable = view.shareable;
            model.canvas = menu_canvas;
            model.touch = touch_mode;
            model.reduce_motion = reduce_motion;
            model.sfx_volume = Some(shown_volume(!sfx.muted, sfx.sfx_volume));
            model.music_volume = Some(shown_volume(sfx.music_enabled, sfx.music_volume));
            model.renderer_auto = profile.auto_renderer;
            let (medals, achieved) = profile.scans(world.max_unlocked_level, &level_pack.levels);
            let medals = *medals;
            model.achievements = achieved
                .iter()
                .map(|a| AchievementRow {
                    name_key: a.name_key,
                    desc_key: a.desc_key,
                    progress: a.progress,
                    goal: a.goal,
                })
                .collect();
            model.trail = Some(trail_info(
                i18n,
                &profile.trails,
                medals,
                &profile.trail(medals).name_key,
            ));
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
                    |x, y| menu_canvas.to_canvas(x, y),
                    dev_enter_consumed,
                    dev_esc_consumed,
                );
                menu_pointer = input.pointer;
                let mut action = menu.update(&input, menu_model.current());
                if action == MenuAction::Continue {
                    let live = live_campaign_sector(
                        campaign_run_started,
                        session.source,
                        &world,
                        level_pack.levels.len(),
                    );
                    if let Some(sector) = live {
                        resume_live_run(&mut world);
                        last_started_sector = Some(sector);
                        menu.open_home(arena_pointer);
                        screen = AppScreen::InGame;
                        // The paddle waits for the pointer to move, as after Tab.
                        touch_override_active = true;
                        grab_state.grab_session_live = true;
                        action = MenuAction::None;
                    } else {
                        action = MenuAction::StartSector(continue_sector(
                            world.max_unlocked_level,
                            level_pack.levels.len(),
                        ));
                    }
                }
                if action == MenuAction::ToggleReduceMotion && !reduce_motion {
                    effects.clear_motion();
                }
                let handled = apply_settings_action(
                    action,
                    &mut SettingsContext {
                        lang: &mut lang,
                        theme_idx: &mut theme_idx,
                        theme_count: theme_reg.themes.len(),
                        sectors: level_pack.levels.len(),
                        sfx: &mut sfx,
                        reduce_motion: &mut reduce_motion,
                        profile: &mut profile,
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
                                    Err(err) => effects.push_error(i18n, &err),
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
                            effects.push_library_toast(i18n, theme, &outcome);
                        }
                        MenuAction::PlayShared => {
                            if let Some(offer) = &shared_offer {
                                match start_shared_level(&mut session, &mut world, &offer.code) {
                                    Ok(()) => {
                                        menu.open_home(arena_pointer);
                                        screen = AppScreen::InGame;
                                    }
                                    Err(err) => effects.push_error(i18n, &err),
                                }
                            }
                        }
                        MenuAction::SaveShared => {
                            if let Some(offer) = shared_offer.take() {
                                let loaded = library.refresh_from(read_stored_library());
                                let outcome = save_board_to_library(
                                    &mut library,
                                    loaded,
                                    offer.code.clone(),
                                    i18n.t("menu.library.label.default_name"),
                                    save_library,
                                );
                                if outcome != LibraryOutcome::Saved {
                                    // Still on offer, so that it can be tried again.
                                    shared_offer = Some(offer);
                                    shared_waiting = true;
                                } else {
                                    if shared_showing.return_to_board {
                                        // Back to the game, still paused.
                                        screen = AppScreen::InGame;
                                    }
                                    shared_showing = NOT_SHOWN;
                                }
                                effects.push_library_toast(i18n, theme, &outcome);
                            }
                        }
                        MenuAction::DismissShared => {
                            shared_offer = None;
                            if shared_showing.return_to_board {
                                screen = AppScreen::InGame;
                            }
                            shared_showing = NOT_SHOWN;
                        }
                        MenuAction::StartDaily => {
                            start_daily(
                                &mut session,
                                &mut world,
                                &mut dev_state,
                                &level_pack.levels,
                                today,
                            );
                            menu.open_home(arena_pointer);
                            screen = AppScreen::InGame;
                        }
                        MenuAction::ShareDaily => {
                            if let Some(day) = shareable_day(&profile.daily, today) {
                                let text =
                                    daily_share_text(i18n, &level_pack.levels, &profile.daily, day);
                                let shared = share_text(
                                    &text,
                                    i18n.t("daily.share_prompt"),
                                    i18n.t("share.copy_button"),
                                    i18n.t("touch.modal_cancel"),
                                );
                                if shared == Shared::Copied {
                                    effects.push_toast(i18n.t("share.copied"), theme.text_accent);
                                }
                            }
                        }
                        MenuAction::OpenEditor => {
                            reload_library_if_unloaded(&mut library);
                            menu.open_home(arena_pointer);
                            enter_empty_editor(&mut screen, &mut session, &mut world);
                        }
                        #[cfg(not(target_arch = "wasm32"))]
                        MenuAction::QuitApp => {
                            set_native_cursor_grab(false);
                            profile.save_choices(
                                &mut save_tracker,
                                &sfx,
                                &world,
                                theme_idx,
                                lang == Language::Fr,
                                now_sec,
                            );
                            break;
                        }
                        _ => {}
                    }
                }
                // Going back from the offer page leaves the board exactly as it was.
                let went_back =
                    matches!(action, MenuAction::DismissShared | MenuAction::SaveShared);
                if input.enter && screen == AppScreen::InGame && !went_back {
                    // Started by keyboard: the paddle stays centred until the pointer moves.
                    world.set_paddle_target(arena_w * 0.5);
                    touch_override_active = true;
                    grab_state.grab_session_live = true;
                }
            }
            AppScreen::Editor => handle_editor_input(
                EditorContext {
                    world: &mut world,
                    brush: &mut editor_brush,
                    paint_gate: &mut paint_gate,
                    library: &mut library,
                    effects: &mut effects,
                    i18n,
                    theme,
                },
                (world_mx, world_my),
            ),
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
                        effects.push_timed_toast(
                            i18n.t("status.restart_confirm"),
                            theme.text_accent,
                            RESTART_CONFIRM_SEC as f32,
                        );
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
                        |x, y| menu_canvas.to_canvas(x, y),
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
                    if action == MenuAction::ToggleReduceMotion && !reduce_motion {
                        effects.clear_motion();
                    }
                    let handled = apply_settings_action(
                        action,
                        &mut SettingsContext {
                            lang: &mut lang,
                            theme_idx: &mut theme_idx,
                            theme_count: theme_reg.themes.len(),
                            sectors: level_pack.levels.len(),
                            sfx: &mut sfx,
                            reduce_motion: &mut reduce_motion,
                            profile: &mut profile,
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
                                // Giving a shared level up leads back to its page.
                                let page = if session.source == PlaySource::Shared {
                                    PageId::Shared
                                } else {
                                    PageId::Home
                                };
                                let page = page_after_board(
                                    page,
                                    &session,
                                    &mut shared_offer,
                                    &config,
                                    &level_pack.levels,
                                );
                                if page == PageId::Shared {
                                    menu.open_shared(arena_pointer);
                                } else {
                                    menu.open_home(arena_pointer);
                                }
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
                        profile.save_choices(
                            &mut save_tracker,
                            &sfx,
                            &world,
                            theme_idx,
                            lang == Language::Fr,
                            now_sec,
                        );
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
                    effects.ripple_vortex(&world, dt);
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
                                    let page = page_after_board(
                                        page,
                                        &session,
                                        &mut shared_offer,
                                        &config,
                                        &level_pack.levels,
                                    );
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
                            profile.save_choices(
                                &mut save_tracker,
                                &sfx,
                                &world,
                                theme_idx,
                                lang == Language::Fr,
                                now_sec,
                            );
                        }
                        SessionStatus::GameOver => {
                            profile.save_choices(
                                &mut save_tracker,
                                &sfx,
                                &world,
                                theme_idx,
                                lang == Language::Fr,
                                now_sec,
                            );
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

                profile.tracker.before_update(&world);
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
                    profile.save_choices(
                        &mut save_tracker,
                        &sfx,
                        &world,
                        theme_idx,
                        lang == Language::Fr,
                        now_sec,
                    );
                }
            }
        }

        // Leaving the daily board for anything else gives the power-ups a fresh seed again.
        if matches!(session.source, PlaySource::Daily { .. }) {
            daily_seeded = true;
        } else if std::mem::take(&mut daily_seeded) {
            world.reseed((miniquad::date::now() * MS_PER_SEC) as u64);
        }
        campaign_run_started |=
            screen == AppScreen::InGame && session.source == PlaySource::Campaign;
        profile.observe(&world, &session, &dev_state, &level_pack.levels, i18n);
        profile.warn(&mut effects, i18n);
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
            effects.ripple_balls(&world, dt);
        }

        // Process visual & audio events
        let mut event_ctx = EventContext::new(&sfx, theme, i18n, &world, reduce_motion);
        for ev in events.drain(..) {
            effects.handle(ev, &mut event_ctx);
        }
        effects.update(dt, raw_dt);
        let shake = effects.shake_offset();

        // Backdrop pass: nebula and stars fill the whole window, bars included.
        let backdrop = backdrop_rect_for_layout(sw, sh, view_scale, view_ox, view_oy);
        let shake_target = vec2(arena_w * 0.5 + shake.x, arena_h * 0.5 + shake.y);
        set_default_camera();
        clear_background(LETTERBOX_COLOR);
        let backdrop_camera = Camera2D {
            zoom: vec2(2.0 / backdrop.w, 2.0 / backdrop.h),
            target: backdrop_camera_target(backdrop, shake),
            ..Default::default()
        };
        set_camera(&backdrop_camera);
        // Drawn rect inflated by the shake amplitude so the shaking camera never shows the clear colour.
        let backdrop_drawn = Rect::new(
            backdrop.x - SCREEN_SHAKE_MAX,
            backdrop.y - SCREEN_SHAKE_MAX,
            backdrop.w + 2.0 * SCREEN_SHAKE_MAX,
            backdrop.h + 2.0 * SCREEN_SHAKE_MAX,
        );
        // Campaign world of the board, which picks its painted art and boss look.
        let campaign_world = level_pack
            .levels
            .get(world.current_level_idx)
            .filter(|_| {
                matches!(
                    session.source,
                    PlaySource::Campaign | PlaySource::Daily { .. }
                )
            })
            .map(|level| level.world);
        backdrop_art.update(
            match campaign_world {
                _ if screen == AppScreen::TitleMenu => ArtScene::Title,
                Some(number) => ArtScene::World(number),
                None => ArtScene::None,
            },
            world.boss.is_some(),
        );
        let scene = Backdrop {
            world: &world,
            theme,
            nebula: &neb_mat,
            starfield: &starfield,
            art: &backdrop_art,
            view: backdrop_drawn,
            time,
            reduce_motion,
        };
        draw_backdrop(&scene);

        // Dim the bars (screen space) so the playfield stays readable.
        set_default_camera();
        let dim = Color::new(0.0, 0.0, 0.0, LETTERBOX_DIM_ALPHA);
        let arena_px_w = arena_w * view_scale;
        let right_bar_x = view_ox + arena_px_w;
        // A painting carries its own veil, so it is not dimmed a second time in play. Menus and
        // end screens darken the arena, so the bars keep their dim there.
        let playing = screen != AppScreen::TitleMenu && world.status == SessionStatus::Playing;
        let dim = if backdrop_art.painted() && playing {
            Color::new(0.0, 0.0, 0.0, 0.0)
        } else {
            dim
        };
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
        let arena_camera = Camera2D {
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
        };
        set_camera(&arena_camera);

        draw_arena_background(
            &world,
            theme,
            effects.warp_grid(),
            effects.chromatic_pulse(),
            backdrop_art.painted(),
        );
        draw_bricks(&world, theme, &ui_font, time);
        let (level_number, level_name) = level_label(
            session.source,
            world.current_level_idx,
            &level_pack.levels,
            &satisfaction_levels.levels,
            &library,
            i18n.t(if session.source == PlaySource::Shared {
                "menu.shared.level_name"
            } else {
                "menu.home.button.editor"
            }),
        );
        if let Some(boss) = &world.boss {
            draw_boss(&BossView {
                boss,
                shape: campaign_world
                    .and_then(|number| world_looks().get(number))
                    .map_or(BossShape::Warden, |def| def.boss),
                sprite: backdrop_art.boss_sprite(),
                additive: &add_mat,
                arena: &config.arena,
                theme,
                time: animation_time(time, reduce_motion),
            });
        }
        draw_hazards(&world, theme);
        draw_paddle_and_lasers(&world, theme, time);

        gl_use_material(&add_mat);
        let medals = profile
            .scans(world.max_unlocked_level, &level_pack.levels)
            .0;
        draw_balls(
            &world,
            theme,
            effects.chromatic_pulse(),
            &TrailLook {
                def: profile.trail(medals),
                time,
                still: reduce_motion,
            },
        );
        effects.draw_additive(theme);
        gl_use_default_material();

        // Draw capsules above additive explosions/glows so icons stay 100% crisp and readable
        draw_capsules(&world, i18n, &ui_font, time);
        if !menu_visible {
            effects.draw_popups(&ui_font);
        }
        hud_state.advance(world.combo, raw_dt, reduce_motion);
        // A boss board is named like its boss, without the tag of the level pack.
        let level_name = boss_display_name(level_name, level_name);
        let hud = HudContext {
            victory_outcome: victory_outcome(
                session.source,
                &world,
                level_pack.levels.len(),
                satisfaction_levels.levels.len(),
            ),
            input: if touch_mode {
                InputKind::Touch
            } else if touch_override_active {
                InputKind::Keyboard
            } else {
                InputKind::Mouse
            },
            world: &world,
            heading: hud_heading(session.source, level_number),
            best: hud_best(session.source, world.high_score, &profile.daily),
            level_name,
            theme,
            renderer_auto: profile.auto_renderer,
            i18n,
            lang,
            font: &ui_font,
            editor_mode: screen == AppScreen::Editor,
            dev_mode: dev_state.active,
            rt_w,
            rt_h,
            card: profile.card(),
            state: &hud_state.clone(),
        };
        // Touch screens get their HUD in window space, below; the title has none.
        let touch_hud = touch_mode && screen == AppScreen::InGame;
        if !touch_hud && screen != AppScreen::TitleMenu {
            draw_hud(&hud);
        }

        if menu_visible {
            let behind = if screen == AppScreen::TitleMenu {
                // The title screen covers the playfield with its backdrop.
                set_camera(&backdrop_camera);
                draw_backdrop(&scene);
                MenuBackdrop::Title
            } else {
                MenuBackdrop::Game
            };
            draw_menu(
                &menu,
                menu_model.current(),
                theme,
                i18n,
                &ui_font,
                MenuFrame {
                    backdrop: behind,
                    anim: &mut menu_anim,
                    time,
                },
            );
            set_camera(&arena_camera);
        }

        if dev_state.active {
            draw_dev_panel(&dev_state, i18n, theme, &ui_font, level_pack.levels.len());
        }

        // The touch HUD sits in window space, on top; it must not cover the pause menu.
        if touch_hud && !menu_visible {
            set_default_camera();
            draw_touch_hud(
                &hud,
                &mut hud_state,
                &TouchScreen {
                    sw,
                    sh,
                    arena: arena_rect,
                    deck_top: touch_layout.deck_rect.y,
                },
            );
            if world.status == SessionStatus::Playing {
                draw_touch_overlay(&TouchOverlayContext {
                    layout: &touch_layout,
                    world: &world,
                    deck_state: &touch_deck,
                    theme,
                    i18n,
                    font: &ui_font,
                });
            }
        }

        set_default_camera();
        // Over a menu the toasts are boxed at the top of the window, clear of the buttons.
        let toasts = effects.toasts().filter(|_| menu_visible);
        profile.draw_announcements(raw_dt, &ui_font, theme, toasts);

        next_frame().await
    }
    // The web build never leaves the loop.
    #[cfg(not(target_arch = "wasm32"))]
    sfx.close();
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

    /// The watcher after the given events of one frame.
    fn watched(events: &[fn(&mut FocusWatcher)]) -> FocusWatcher {
        let mut watcher = FocusWatcher::default();
        for event in events {
            event(&mut watcher);
        }
        watcher
    }

    const LOSS: fn(&mut FocusWatcher) = |w| miniquad::EventHandler::window_minimized_event(w);
    const BACK: fn(&mut FocusWatcher) = |w| miniquad::EventHandler::window_restored_event(w);

    #[test]
    fn the_window_is_in_front_once_every_loss_has_its_return() {
        assert!(watched(&[]).in_front());
        assert!(!watched(&[LOSS]).in_front());
        assert!(watched(&[LOSS, BACK]).in_front());
        // A minimise is reported twice each way; a restore behind another window only once.
        assert!(!watched(&[LOSS, LOSS, BACK]).in_front());
        assert!(watched(&[LOSS, LOSS, BACK, BACK]).in_front());
        assert!(watched(&[BACK]).in_front());
        assert!(!watched(&[BACK, LOSS]).in_front(), "a return is not banked");
    }

    #[test]
    fn a_loss_undone_within_the_frame_still_pauses() {
        let returned = watched(&[LOSS, BACK]);
        assert!(returned.in_front());
        assert!(returned.lost);
        assert!(!watched(&[BACK]).lost);
    }

    #[test]
    fn the_losses_outlast_the_frame() {
        let mut watcher = watched(&[LOSS, LOSS]);
        // What the loop takes at the end of a frame.
        assert!(std::mem::take(&mut watcher.lost));
        BACK(&mut watcher);
        assert!(!watcher.in_front());
        BACK(&mut watcher);
        assert!(watcher.in_front());
    }

    #[test]
    fn a_key_or_a_click_tells_that_the_window_is_in_front() {
        use miniquad::EventHandler;
        let key: fn(&mut FocusWatcher) =
            |w| w.key_down_event(KeyCode::Space, miniquad::KeyMods::default(), false);
        let click: fn(&mut FocusWatcher) =
            |w| w.mouse_button_down_event(MouseButton::Left, 0.0, 0.0);
        let motion: fn(&mut FocusWatcher) = |w| w.mouse_motion_event(1.0, 1.0);
        assert!(watched(&[LOSS, LOSS, key]).in_front());
        assert!(watched(&[LOSS, click]).in_front());
        assert!(!watched(&[LOSS, motion]).in_front());
        // Alt+Tab: the keys come before the loss.
        assert!(!watched(&[key, LOSS]).in_front());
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
    fn the_editor_key_is_refused_over_an_offer_that_holds_a_board() {
        use AppScreen::{InGame, TitleMenu};
        let (campaign, playing) = (PlaySource::Campaign, SessionStatus::Paused);
        assert!(editor_key_refused(TitleMenu, campaign, playing, true));
        assert!(!editor_key_refused(TitleMenu, campaign, playing, false));
        assert!(editor_key_refused(InGame, campaign, playing, false));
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
}

#[cfg(test)]
mod motion_tests {
    #[test]
    fn reduced_motion_stops_the_boss_clock() {
        assert_eq!(super::animation_time(12.5, true), 0.0);
        assert_eq!(super::animation_time(12.5, false), 12.5);
        let source = include_str!("main.rs");
        let boss = &source[source.find("draw_boss(&BossView").expect("boss drawing")..];
        let call = &boss[..boss.find("});").expect("end of call")];
        assert!(call.contains("time: animation_time("), "{call}");
    }
}
