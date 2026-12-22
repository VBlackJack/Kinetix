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

//! The desktop bar, the hints under the ball and the editor help, in arena coordinates.

use super::{ball_waiting, build_sub_bar, perf_badge, HudContext, InputKind};
use crate::render::{fit_ui_size, rgba, text_width, txt, txt_centered, txt_scaled};
use crate::tuning::*;
use crate::vfx::draw_rounded_rect;
use macroquad::prelude::*;

/// Opaque mix of two colours.
fn mix(a: Color, b: Color, t: f32) -> Color {
    Color::new(
        a.r + (b.r - a.r) * t,
        a.g + (b.g - a.g) * t,
        a.b + (b.b - a.b) * t,
        1.0,
    )
}

pub(super) fn draw_bar(ctx: &HudContext) {
    let pri = rgba(ctx.theme.text_primary);
    let acc = rgba(ctx.theme.text_accent);
    let fill = rgba(HUD_BAR_COLOR);
    let fill = Color::new(fill.r, fill.g, fill.b, 1.0);
    let muted = mix(fill, pri, HUD_LABEL_MIX);
    let font = ctx.font;
    let world = ctx.world;

    // One opaque shape: the rim and the body never blend through each other.
    draw_rounded_rect(
        HUD_BAR_X,
        HUD_BAR_Y,
        HUD_BAR_W,
        HUD_BAR_H,
        HUD_BAR_RADIUS,
        mix(fill, rgba(ctx.theme.border_color), HUD_BAR_BORDER_ALPHA),
    );
    draw_rounded_rect(
        HUD_BAR_X + HUD_BAR_INSET,
        HUD_BAR_Y + HUD_BAR_INSET,
        HUD_BAR_W - 2.0 * HUD_BAR_INSET,
        HUD_BAR_H - 2.0 * HUD_BAR_INSET,
        HUD_BAR_RADIUS - HUD_BAR_INSET,
        fill,
    );

    // Score, large, with the best score under it.
    let score_label = ctx.i18n.t("hud.score");
    let best_label = ctx.i18n.t("hud.high_score");
    let label_w = text_width(font, score_label, HUD_LABEL_SIZE).max(text_width(
        font,
        best_label,
        HUD_LABEL_SIZE,
    ));
    let label_x = HUD_BAR_X + HUD_TEXT_DX;
    let value_x = label_x + label_w + HUD_LABEL_GAP;
    txt(
        font,
        score_label,
        label_x,
        HUD_ROW1_Y,
        HUD_LABEL_SIZE,
        muted,
    );
    txt(
        font,
        &format!("{:07}", world.score),
        value_x,
        HUD_ROW1_Y + HUD_SCORE_DY,
        HUD_SCORE_SIZE,
        pri,
    );
    txt(font, best_label, label_x, HUD_ROW2_Y, HUD_LABEL_SIZE, muted);
    txt(
        font,
        &format!("{:07}", world.high_score),
        value_x,
        HUD_ROW2_Y,
        HUD_LABEL_SIZE,
        muted,
    );

    // Combo, pulsing when it rises.
    let combo = format!("x{}", world.combo.max(1));
    let combo_col = if world.combo > 1 { acc } else { muted };
    txt_scaled(
        font,
        &combo,
        HUD_COMBO_X,
        HUD_COMBO_Y,
        HUD_SCORE_SIZE,
        ctx.state.combo_scale(),
        combo_col,
    );
    txt_centered(
        font,
        ctx.i18n.t("hud.combo"),
        HUD_COMBO_X,
        HUD_ROW2_Y,
        HUD_LABEL_SIZE,
        muted,
    );

    // Sector number and name in the centre.
    let centre = HUD_BAR_X + HUD_BAR_W * 0.5;
    txt_centered(
        font,
        &format!("{} {}", ctx.i18n.t("hud.level"), ctx.level_number),
        centre,
        HUD_ROW1_Y,
        HUD_LABEL_SIZE,
        acc,
    );
    let size = fit_ui_size(
        font,
        ctx.level_name,
        HUD_NAME_SIZE,
        HUD_LABEL_SIZE,
        HUD_NAME_MAX_W,
    );
    txt_centered(font, ctx.level_name, centre, HUD_NAME_Y, size, pri);

    // Lives as small paddles.
    txt(
        font,
        ctx.i18n.t("hud.lives"),
        HUD_LIVES_X,
        HUD_ROW1_Y,
        HUD_LABEL_SIZE,
        muted,
    );
    draw_lives(
        ctx,
        HUD_LIVES_X,
        HUD_LIVES_Y,
        vec2(HUD_LIFE_W, HUD_LIFE_H),
        HUD_NAME_SIZE,
    );

    // Vortex gauge.
    txt(
        font,
        ctx.i18n.t("hud.vortex"),
        HUD_VORTEX_X,
        HUD_ROW1_Y,
        HUD_LABEL_SIZE,
        muted,
    );
    draw_gauge(
        ctx,
        Rect::new(
            HUD_VORTEX_X,
            HUD_VORTEX_BAR_Y,
            HUD_VORTEX_BAR_W,
            HUD_VORTEX_BAR_H,
        ),
    );

    if ctx.dev_mode {
        let badge = perf_badge(ctx);
        let x = HUD_BAR_X + HUD_BAR_W - text_width(font, &badge, HUD_LABEL_SIZE);
        txt(font, &badge, x, HUD_PERF_Y, HUD_LABEL_SIZE, acc);
    }
}

/// Lives as paddle icons from `x`; a long row collapses into one icon and a count.
pub(super) fn draw_lives(ctx: &HudContext, x: f32, y: f32, icon: Vec2, count_size: u16) {
    let lives = ctx.world.lives;
    let core = rgba(ctx.theme.paddle_core);
    let pill = |x: f32| draw_rounded_rect(x, y, icon.x, icon.y, icon.y * 0.5, core);
    let gap = icon.x * HUD_LIFE_GAP_RATIO;
    if lives <= HUD_LIFE_ICONS_MAX {
        for i in 0..lives {
            pill(x + i as f32 * (icon.x + gap));
        }
    } else {
        pill(x);
        txt(
            ctx.font,
            &format!("x{lives}"),
            x + icon.x + gap,
            y + icon.y * 0.5 + f32::from(count_size) * 0.35,
            count_size,
            rgba(ctx.theme.text_primary),
        );
    }
}

/// Vortex energy gauge.
pub(super) fn draw_gauge(ctx: &HudContext, r: Rect) {
    let ratio =
        (ctx.world.vortex_energy / ctx.world.config.gameplay.vortex_max_energy).clamp(0.0, 1.0);
    draw_rounded_rect(r.x, r.y, r.w, r.h, r.h * 0.5, rgba(HUD_VORTEX_BAR_COLOR));
    if ratio > 0.0 {
        draw_rounded_rect(
            r.x,
            r.y,
            (r.w * ratio).max(r.h),
            r.h,
            r.h * 0.5,
            rgba(ctx.theme.text_accent),
        );
    }
}

/// A centred line on a dark pill, shrunk to the hint width.
fn hint(ctx: &HudContext, text: &str, y: f32, size: u16, color: Color) {
    let centre = ctx.world.config.arena.width * 0.5;
    let size = fit_ui_size(ctx.font, text, size, HUD_LABEL_SIZE, HUD_SUB_BAR_MAX_W);
    let w = text_width(ctx.font, text, size) + 2.0 * HUD_HINT_PAD_X;
    let h = f32::from(size) + HUD_HINT_PAD_Y;
    draw_rounded_rect(
        centre - w * 0.5,
        y - f32::from(size) * 0.5 - h * 0.5 - 1.0,
        w,
        h,
        h * 0.5,
        rgba(HUD_HINT_BG_COLOR),
    );
    txt_centered(
        ctx.font,
        text,
        centre,
        y - f32::from(size) * 0.2,
        size,
        color,
    );
}

/// Controls under the ball while it waits on the paddle, or the laser controls.
pub(super) fn draw_hints(ctx: &HudContext) {
    if ctx.world.status != kinetix_core::physics::SessionStatus::Playing
        || ctx.input == InputKind::Touch
    {
        return;
    }
    let pri = rgba(ctx.theme.text_primary);
    if ball_waiting(ctx.world) {
        hint(
            ctx,
            ctx.i18n.t("controls.launch_hint"),
            HUD_HINT_Y,
            HUD_FOOTER_SIZE,
            pri,
        );
        hint(
            ctx,
            &sub_bar(ctx),
            HUD_HOTKEYS_Y,
            HUD_SUB_TEXT_SIZE,
            rgba(ctx.theme.text_accent),
        );
    } else if ctx.world.laser_active {
        hint(
            ctx,
            ctx.i18n.t("controls.laser_hint"),
            HUD_HINT_Y,
            HUD_FOOTER_SIZE,
            rgba(ctx.theme.text_accent),
        );
    }
}

pub(super) fn draw_editor_help(ctx: &HudContext) {
    let pri = rgba(ctx.theme.text_primary);
    let acc = rgba(ctx.theme.text_accent);
    txt(
        ctx.font,
        ctx.i18n.t("editor.banner"),
        HUD_BANNER_X,
        HUD_BANNER_Y,
        HUD_BANNER_SIZE,
        acc,
    );
    let help = ctx.i18n.t("editor.instructions");
    let size = fit_ui_size(
        ctx.font,
        help,
        HUD_FOOTER_SIZE,
        HUD_LABEL_SIZE,
        HUD_FOOTER_MAX_W,
    );
    txt(ctx.font, help, HUD_BANNER_X, HUD_FOOTER_Y, size, pri);
    txt(
        ctx.font,
        ctx.i18n.t("editor.library.save_hint"),
        HUD_BANNER_X,
        HUD_EDITOR_SAVE_HINT_Y,
        HUD_FOOTER_SIZE,
        pri,
    );
}

/// The second HUD line, naming the renderer setting.
fn sub_bar(ctx: &HudContext) -> String {
    let line = build_sub_bar(ctx.i18n, ctx.theme, ctx.lang);
    if !ctx.renderer_auto {
        return line;
    }
    let auto = ctx.i18n.t("menu.options.value.auto");
    line.replacen(ctx.i18n.t(&ctx.theme.name_key), auto, 1)
}
