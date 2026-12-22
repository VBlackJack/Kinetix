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

//! Level editor input: brush selection, board commands, level codes and painting.

use crate::audio::{
    page_address, poll_imported_level_code, request_import_level_code, share_level_code,
};
use crate::effects::Effects;
use crate::input::PaintGate;
use crate::render::MALUS_COLOR;
use crate::session::save_board_to_library;
use kinetix_app::library::{read_stored_library, save_library, Library};
use kinetix_app::share_link;
use kinetix_app::shared_level::code_from_input;
use kinetix_core::config::ThemeDef;
use kinetix_core::i18n::I18nCatalog;
use kinetix_core::physics::{
    BrickKind, GameWorld, BUMPER_BRICK_HP, MOVING_BRICK_COLOR_IDX, MOVING_BRICK_HP, REGEN_BRICK_HP,
};
use macroquad::prelude::*;

/// What the editor input reads and changes.
pub(crate) struct EditorContext<'a> {
    pub(crate) world: &'a mut GameWorld,
    pub(crate) brush: &'a mut BrickKind,
    pub(crate) paint_gate: &'a mut PaintGate,
    pub(crate) library: &'a mut Library,
    pub(crate) effects: &'a mut Effects,
    pub(crate) i18n: &'a I18nCatalog,
    pub(crate) theme: &'a ThemeDef,
}

/// Selects the brush from the keys pressed this frame.
fn select_brush(brush: &mut BrickKind) {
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
            *brush = BrickKind::Standard {
                hp,
                max_hp: hp,
                color_idx: idx,
            };
        }
    }
    if is_key_pressed(KeyCode::E) {
        *brush = BrickKind::Explosive;
    }
    if is_key_pressed(KeyCode::H) || is_key_pressed(KeyCode::GraveAccent) {
        *brush = BrickKind::Indestructible;
    }
    if is_key_pressed(KeyCode::T) {
        *brush = BrickKind::Portal;
    }
    if is_key_pressed(KeyCode::G) {
        *brush = BrickKind::Ghost { revealed: false };
    }
    if is_key_pressed(KeyCode::V) {
        *brush = BrickKind::Moving {
            hp: MOVING_BRICK_HP,
            color_idx: MOVING_BRICK_COLOR_IDX,
        };
    }
    if is_key_pressed(KeyCode::U) {
        *brush = BrickKind::Bumper {
            hp: BUMPER_BRICK_HP,
        };
    }
    if is_key_pressed(KeyCode::R) {
        *brush = BrickKind::Regenerating { hp: REGEN_BRICK_HP };
    }
}

/// One editor frame; `pointer` is the mouse position in arena coordinates.
pub(crate) fn handle_editor_input(ctx: EditorContext, pointer: (f32, f32)) {
    let EditorContext {
        world,
        brush,
        paint_gate,
        library,
        effects,
        i18n,
        theme,
    } = ctx;

    select_brush(brush);
    if is_key_pressed(KeyCode::C) {
        world.clear_bricks();
    }
    if is_key_pressed(KeyCode::X) {
        let code = world.export_level_code();
        // The web build hands over a link to this page, native builds the code itself.
        let link = page_address().map(|address| share_link::build(&address, &code));
        let (text, prompt, copy, done) = match &link {
            Some(link) => (
                link.as_str(),
                "editor.share_link_prompt",
                "share.link_button",
                "editor.exported_link",
            ),
            None => (
                code.as_str(),
                "editor.share_prompt",
                "touch.modal_copy",
                "editor.exported",
            ),
        };
        let shared = share_level_code(
            text,
            i18n.t(prompt),
            i18n.t(copy),
            i18n.t("touch.modal_cancel"),
        );
        let (key, color) = if shared {
            (done, theme.text_accent)
        } else {
            ("editor.export_failed", MALUS_COLOR)
        };
        effects.push_toast(i18n.t(key), color);
    }
    if is_key_pressed(KeyCode::S) {
        let loaded = library.refresh_from(read_stored_library());
        let outcome = save_board_to_library(
            library,
            loaded,
            world.export_level_code(),
            i18n.t("menu.library.label.default_name"),
            save_library,
        );
        effects.push_library_toast(i18n, theme, &outcome);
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
        match imported.and_then(|text| code_from_input(&text)) {
            Ok(code) => match world.import_level_code(&code) {
                Ok(()) => effects.push_toast(i18n.t("editor.imported"), theme.text_accent),
                Err(err) => effects.push_error(i18n, &err),
            },
            Err(err) => effects.push_error(i18n, &err),
        }
    }
    let new_press =
        is_mouse_button_pressed(MouseButton::Left) || is_mouse_button_pressed(MouseButton::Right);
    if paint_gate.update(new_press) {
        if is_mouse_button_down(MouseButton::Left) {
            world.paint_brick_at(pointer.0, pointer.1, Some(*brush));
        } else if is_mouse_button_down(MouseButton::Right) {
            world.paint_brick_at(pointer.0, pointer.1, None);
        }
    }
}
