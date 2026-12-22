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

//! Transient banners: the power-up toast and the sudden death warning.

use super::{sudden_death_banner_due, HudContext};
use crate::render::{fit_ui_size, rgba, text_width, txt_centered, BONUS_COLOR, MALUS_COLOR};
use crate::tuning::*;
use crate::vfx::draw_rounded_rect;
use macroquad::prelude::*;

/// Sizes of a banner in one coordinate space.
pub(super) struct BannerStyle {
    pub(super) font_size: u16,
    pub(super) height: f32,
    pub(super) pad_x: f32,
    pub(super) border: f32,
}

pub(super) const ARENA_BANNER: BannerStyle = BannerStyle {
    font_size: TOAST_FONT_SIZE,
    height: TOAST_H,
    pad_x: TOAST_PAD_X,
    border: TOAST_BORDER,
};

pub(super) const SCREEN_BANNER: BannerStyle = BannerStyle {
    font_size: MOBILE_FONT_SIZE,
    height: TOUCH_BANNER_H,
    pad_x: TOUCH_BANNER_PAD_X,
    border: TOUCH_BANNER_BORDER,
};

/// One boxed line centred on `cx`, with its top at `y`.
fn banner(ctx: &HudContext, text: &str, cx: f32, y: f32, max_w: f32, s: &BannerStyle, col: Color) {
    let size = fit_ui_size(
        ctx.font,
        text,
        s.font_size,
        TOUCH_TEXT_MIN_SIZE,
        max_w - 2.0 * s.pad_x,
    );
    let w = text_width(ctx.font, text, size) + 2.0 * s.pad_x;
    let radius = s.height * 0.25;
    draw_rounded_rect(cx - w * 0.5, y, w, s.height, radius, col);
    draw_rounded_rect(
        cx - w * 0.5 + s.border,
        y + s.border,
        w - 2.0 * s.border,
        s.height - 2.0 * s.border,
        radius - s.border,
        rgba(TOAST_BG_COLOR),
    );
    let baseline = y + s.height * 0.5 + f32::from(size) * 0.35;
    txt_centered(ctx.font, text, cx, baseline, size, col);
}

/// Stacks the banners due from `y` downwards and returns the y under the last one.
pub(super) fn draw_banners(
    ctx: &HudContext,
    cx: f32,
    mut y: f32,
    max_w: f32,
    s: &BannerStyle,
) -> f32 {
    let world = ctx.world;
    if world.last_powerup_timer > 0.0 {
        if let Some(kind) = world.last_powerup {
            let col = rgba(if kind.is_malus() {
                MALUS_COLOR
            } else {
                BONUS_COLOR
            });
            banner(ctx, ctx.i18n.t(kind.i18n_key()), cx, y, max_w, s, col);
            y += s.height * BANNER_STACK_STEP;
        }
    }
    if sudden_death_banner_due(world) {
        let col = rgba(ctx.theme.text_accent);
        banner(ctx, ctx.i18n.t("status.sudden_death"), cx, y, max_w, s, col);
        y += s.height * BANNER_STACK_STEP;
    }
    y
}

pub(super) fn draw_arena_banners(ctx: &HudContext) {
    let width = ctx.world.config.arena.width;
    draw_banners(ctx, width * 0.5, TOAST_Y, width, &ARENA_BANNER);
}
