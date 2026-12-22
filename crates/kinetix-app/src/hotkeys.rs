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

//! Keys that work on every screen: renderer, language, editor, title, sound and reduced motion.

use crate::audio::{set_document_lang, SoundBank};
use crate::effects::Effects;
use crate::input::NativeGrabState;
use crate::profile::Profile;
use crate::render::MALUS_COLOR;
use crate::session::{resume_play_from_title, SaveTracker, Session};
use crate::tuning::LEVEL_CHEAT_ENABLED;
use crate::{editor_key_refused, persist_audio_settings, toggle_editor, AppScreen};
use kinetix_app::menu::Menu;
use kinetix_app::play_source::PlaySource;
use kinetix_core::config::LevelDef;
use kinetix_core::i18n::{I18nCatalog, Language};
use kinetix_core::physics::GameWorld;
use macroquad::prelude::*;

/// What the global hotkeys read and change.
pub(crate) struct Hotkeys<'a> {
    pub(crate) screen: &'a mut AppScreen,
    pub(crate) session: &'a mut Session,
    pub(crate) world: &'a mut GameWorld,
    pub(crate) levels: &'a [LevelDef],
    pub(crate) theme_idx: &'a mut usize,
    pub(crate) theme_count: usize,
    pub(crate) profile: &'a mut Profile,
    pub(crate) lang: &'a mut Language,
    /// Catalog of the language in use when the frame began.
    pub(crate) i18n: &'a I18nCatalog,
    pub(crate) menu: &'a mut Menu,
    pub(crate) sfx: &'a mut SoundBank,
    pub(crate) reduce_motion: &'a mut bool,
    pub(crate) effects: &'a mut Effects,
    pub(crate) save_tracker: &'a mut SaveTracker,
    pub(crate) grab_state: &'a mut NativeGrabState,
    pub(crate) touch_override_active: &'a mut bool,
    pub(crate) arena_pointer: Option<(f32, f32)>,
    pub(crate) now_sec: f64,
    /// The offer page of a shared level is up and a board waits to be given back.
    pub(crate) offer_gives_back: bool,
}

/// Applies the global hotkeys pressed this frame.
pub(crate) fn handle_global_hotkeys(keys: Hotkeys) {
    let Hotkeys {
        screen,
        session,
        world,
        levels,
        theme_idx,
        theme_count,
        profile,
        lang,
        i18n,
        menu,
        sfx,
        reduce_motion,
        effects,
        save_tracker,
        grab_state,
        touch_override_active,
        arena_pointer,
        now_sec,
        offer_gives_back,
    } = keys;

    if is_key_pressed(KeyCode::F1) {
        profile.cycle_renderer(theme_idx, theme_count);
        profile.save_choices(
            save_tracker,
            sfx,
            world,
            *theme_idx,
            *lang == Language::Fr,
            now_sec,
        );
    }
    if is_key_pressed(KeyCode::F2) {
        *lang = lang.next();
        set_document_lang(*lang == Language::Fr);
        profile.save_choices(
            save_tracker,
            sfx,
            world,
            *theme_idx,
            *lang == Language::Fr,
            now_sec,
        );
    }
    if LEVEL_CHEAT_ENABLED && is_key_pressed(KeyCode::F3) {
        let next_lvl = (world.current_level_idx + 1) % levels.len();
        world.load_level(next_lvl, levels);
        session.source = PlaySource::Campaign;
        *screen = AppScreen::InGame;
    }
    if is_key_pressed(KeyCode::F4) {
        if editor_key_refused(*screen, session.source, world.status, offer_gives_back) {
            effects.push_toast(i18n.t("editor.run_in_progress"), MALUS_COLOR);
        } else if let Some(err) = toggle_editor(screen, session, world) {
            effects.push_error(i18n, &err);
        }
    }
    if is_key_pressed(KeyCode::Tab) {
        if menu.renderer_dirty() {
            profile.save_choices(
                save_tracker,
                sfx,
                world,
                *theme_idx,
                *lang == Language::Fr,
                now_sec,
            );
        }
        *screen = match *screen {
            AppScreen::TitleMenu => AppScreen::InGame,
            _ => AppScreen::TitleMenu,
        };
        if *screen == AppScreen::TitleMenu {
            menu.open_home(arena_pointer);
        } else if *screen == AppScreen::InGame {
            resume_play_from_title(session, world);
            // Play comes back by keyboard: the paddle waits for the pointer to move.
            *touch_override_active = true;
            grab_state.grab_session_live = true;
        }
    }
    // Key codes are physical: [M] sits where QWERTY has [;] on an AZERTY keyboard.
    if is_key_pressed(KeyCode::M) || is_key_pressed(KeyCode::Semicolon) {
        sfx.muted = !sfx.muted;
        persist_audio_settings(sfx, *reduce_motion);
    }
    if is_key_pressed(KeyCode::B) {
        sfx.music_enabled = !sfx.music_enabled;
        persist_audio_settings(sfx, *reduce_motion);
    }
    if is_key_pressed(KeyCode::F6) {
        *reduce_motion = !*reduce_motion;
        if *reduce_motion {
            effects.clear_motion();
        }
        persist_audio_settings(sfx, *reduce_motion);
    }
}
