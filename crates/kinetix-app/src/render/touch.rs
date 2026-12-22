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

//! The touch deck drawn over the game on touch screens.

use super::{rgba, txt};
use crate::input::{TouchDeckLayout, TouchDeckState};
use crate::tuning::*;
use crate::vfx::{draw_rounded_rect, fit_font_size, BADGE_FONT_SIZE_MIN};
use kinetix_core::config::ThemeDef;
use kinetix_core::i18n::I18nCatalog;
use kinetix_core::physics::GameWorld;
use macroquad::prelude::*;

pub(crate) struct TouchOverlayContext<'a> {
    pub(crate) layout: &'a TouchDeckLayout,
    pub(crate) world: &'a GameWorld,
    pub(crate) deck_state: &'a TouchDeckState,
    pub(crate) theme: &'a ThemeDef,
    pub(crate) i18n: &'a I18nCatalog,
    pub(crate) font: &'a Font,
    pub(crate) sw: f32,
    pub(crate) view_oy: f32,
    pub(crate) level_number: usize,
}

pub(crate) fn draw_touch_button(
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

pub(crate) fn draw_touch_overlay(ctx: &TouchOverlayContext) {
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
