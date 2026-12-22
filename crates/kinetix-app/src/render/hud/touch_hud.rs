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

//! The HUD of touch screens, in window coordinates: a top bar, two side columns or a slim strip
//! around the arena, then banners, hints and the end screen.

use super::banners::{draw_banners, SCREEN_BANNER};
use super::bar::{draw_gauge, draw_lives};
use super::end_screen::{draw_end_screen, SCREEN_CARD};
use super::{ball_waiting, perf_badge, Heading, HudContext, HudState};
use crate::render::{fit_ui_size, rgba, text_width, txt_centered, txt_flat, txt_scaled, wrap_text};
use crate::tuning::*;
use crate::vfx::draw_rounded_rect;
use kinetix_app::menu::ellipsized;
use kinetix_core::physics::SessionStatus;
use macroquad::prelude::*;

/// Window geometry of a touch frame, in logical pixels.
#[derive(Debug, Clone, Copy)]
pub(crate) struct TouchScreen {
    pub(crate) sw: f32,
    pub(crate) sh: f32,
    pub(crate) arena: Rect,
    /// Top of the touch controls.
    pub(crate) deck_top: f32,
}

/// Where the statistics go around the arena.
#[derive(Debug, Clone, Copy, PartialEq)]
enum HudPlacement {
    /// Portrait: a bar above the arena.
    Top(Rect),
    /// Wide landscape: one column on each side.
    Sides { left: Rect, right: Rect },
    /// Narrow landscape: one slim line above the arena.
    Strip(Rect),
}

/// Placement that keeps the top right corner free for the fullscreen button of the page.
fn placement(screen: &TouchScreen) -> HudPlacement {
    let TouchScreen {
        sw,
        sh,
        arena,
        deck_top,
    } = *screen;
    let pad = TOUCH_HUD_PAD;
    let top_width = sw - TOUCH_KEEPOUT - 2.0 * pad;
    if sh > sw {
        let h = (arena.y - 2.0 * pad).clamp(TOUCH_STRIP_H - 2.0 * pad, TOUCH_TOP_BAR_MAX_H);
        return HudPlacement::Top(Rect::new(pad, pad, top_width, h));
    }
    let right_x = arena.x + arena.w;
    if arena.x.min(sw - right_x) >= TOUCH_SIDE_MIN_W {
        let bottom = deck_top - pad;
        HudPlacement::Sides {
            left: Rect::new(pad, pad, arena.x - 2.0 * pad, bottom - pad),
            right: Rect::new(
                right_x + pad,
                TOUCH_KEEPOUT + pad,
                sw - right_x - 2.0 * pad,
                bottom - TOUCH_KEEPOUT - pad,
            ),
        }
    } else {
        HudPlacement::Strip(Rect::new(pad, 2.0, top_width, TOUCH_STRIP_H - 4.0))
    }
}

fn panel(ctx: &HudContext, r: Rect) {
    let border = rgba(ctx.theme.border_color);
    let fill = rgba(HUD_BAR_COLOR);
    draw_rounded_rect(
        r.x - 1.0,
        r.y - 1.0,
        r.w + 2.0,
        r.h + 2.0,
        TOUCH_BTN_RADIUS,
        Color::new(border.r * 0.4, border.g * 0.4, border.b * 0.4, 1.0),
    );
    draw_rounded_rect(
        r.x,
        r.y,
        r.w,
        r.h,
        TOUCH_BTN_RADIUS - 1.0,
        Color::new(fill.r, fill.g, fill.b, 1.0),
    );
}

fn muted(ctx: &HudContext) -> Color {
    let pri = rgba(ctx.theme.text_primary);
    Color::new(pri.r, pri.g, pri.b, CARD_MUTED_ALPHA)
}

/// One row of the top bar or strip: score on the left, sector in the middle, lives on the right.
fn main_row(ctx: &HudContext, r: Rect, baseline: f32) {
    let pri = rgba(ctx.theme.text_primary);
    let x = r.x + TOUCH_HUD_INNER;
    let score = format!("{:07}", ctx.world.score);
    txt_flat(ctx.font, &score, x, baseline, TOUCH_VALUE_SIZE, pri);

    let icon = vec2(TOUCH_LIFE_W, TOUCH_LIFE_H);
    let icons = ctx.world.lives.min(HUD_LIFE_ICONS_MAX) as f32;
    let lives_w = if ctx.world.lives > HUD_LIFE_ICONS_MAX {
        icon.x * 3.0
    } else {
        (icons * icon.x * (1.0 + HUD_LIFE_GAP_RATIO)).max(icon.x)
    };
    let lives_x = r.x + r.w - TOUCH_HUD_INNER - lives_w;
    draw_lives(
        ctx,
        lives_x,
        baseline - TOUCH_LIFE_H - 4.0,
        icon,
        TOUCH_TEXT_MIN_SIZE,
    );

    let mut lives_x = lives_x;
    if r.w >= TOUCH_WIDE_STRIP_W && r.h < TOUCH_TWO_ROWS_H {
        // A wide single row has room for the vortex gauge and the combo beside the lives.
        let gauge = Rect::new(
            lives_x - TOUCH_STRIP_GAUGE_W - 2.0 * TOUCH_HUD_INNER,
            baseline - TOUCH_GAUGE_H - 2.0,
            TOUCH_STRIP_GAUGE_W,
            TOUCH_GAUGE_H,
        );
        draw_gauge(ctx, gauge);
        lives_x = gauge.x - TOUCH_COMBO_ROOM * 2.0;
        if ctx.world.combo > 1 {
            txt_scaled(
                ctx.font,
                &format!("x{}", ctx.world.combo),
                gauge.x - TOUCH_COMBO_ROOM,
                baseline,
                MOBILE_FONT_SIZE,
                ctx.state.combo_scale(),
                rgba(ctx.theme.text_accent),
            );
        }
    }
    let left = x + text_width(ctx.font, &score, TOUCH_VALUE_SIZE);
    let sector = ctx.heading.text(ctx.i18n).unwrap_or_default();
    let room = lives_x - left - 2.0 * TOUCH_HUD_INNER;
    if text_width(ctx.font, &sector, TOUCH_TEXT_MIN_SIZE) <= room {
        txt_centered(
            ctx.font,
            &sector,
            (left + lives_x) * 0.5,
            baseline,
            TOUCH_TEXT_MIN_SIZE,
            rgba(ctx.theme.text_accent),
        );
    }
}

fn top_bar(ctx: &HudContext, r: Rect) {
    panel(ctx, r);
    if r.h < TOUCH_TWO_ROWS_H {
        main_row(ctx, r, r.y + r.h * 0.5 + f32::from(TOUCH_VALUE_SIZE) * 0.35);
        return;
    }
    main_row(ctx, r, r.y + r.h * 0.42);
    // Second row: best score, combo, vortex gauge.
    let baseline = r.y + r.h * 0.82;
    let x = r.x + TOUCH_HUD_INNER;
    let best = format!("{} {}", ctx.i18n.t("hud.high_score"), ctx.best);
    txt_flat(
        ctx.font,
        &best,
        x,
        baseline,
        TOUCH_TEXT_MIN_SIZE,
        muted(ctx),
    );
    let gauge_w = r.w * TOUCH_GAUGE_RATIO;
    let gauge = Rect::new(
        r.x + r.w - TOUCH_HUD_INNER - gauge_w,
        baseline - TOUCH_GAUGE_H,
        gauge_w,
        TOUCH_GAUGE_H,
    );
    draw_gauge(ctx, gauge);
    if ctx.world.combo > 1 {
        txt_scaled(
            ctx.font,
            &format!("x{}", ctx.world.combo),
            gauge.x - TOUCH_COMBO_ROOM,
            baseline,
            MOBILE_FONT_SIZE,
            ctx.state.combo_scale(),
            rgba(ctx.theme.text_accent),
        );
    }
}

/// Label above value, centred in a column; returns the next free y.
fn block(ctx: &HudContext, column: Rect, y: f32, label: &str, value: &str) -> f32 {
    let cx = column.x + column.w * 0.5;
    let room = column.w - 4.0;
    let size = fit_ui_size(
        ctx.font,
        label,
        TOUCH_TEXT_MIN_SIZE,
        TOUCH_TEXT_MIN_SIZE,
        room,
    );
    txt_centered(ctx.font, label, cx, y + TOUCH_LABEL_DY, size, muted(ctx));
    let size = fit_ui_size(ctx.font, value, TOUCH_VALUE_SIZE, TOUCH_TEXT_MIN_SIZE, room);
    let pri = rgba(ctx.theme.text_primary);
    txt_centered(ctx.font, value, cx, y + TOUCH_VALUE_DY, size, pri);
    y + TOUCH_BLOCK_H
}

/// One line of text under the statistics of the left column.
#[derive(Debug, PartialEq)]
struct Caption {
    text: String,
    baseline: f32,
    /// A line of the board name, as opposed to the mode label.
    is_name: bool,
}

/// The mode label, then the board name, wrapped to `room` and laid out downwards from `y`. A
/// label with a word wider than the column is left out. The name starts a full line under the
/// label; what does not fit the column, across or down, is cut and marked.
fn column_captions(
    mode: Option<&str>,
    name: &str,
    y: f32,
    bottom: f32,
    room: f32,
    measure: impl Fn(&str) -> f32,
) -> Vec<Caption> {
    let mut label = mode.map_or_else(Vec::new, |label| wrap_text(label, room, &measure));
    if label.iter().any(|line| measure(line) > room) {
        label.clear();
    }
    let mut captions = Vec::new();
    let mut y = y;
    for text in label {
        y += TOUCH_LABEL_DY;
        captions.push(Caption {
            text,
            baseline: y,
            is_name: false,
        });
    }
    if !captions.is_empty() {
        y += TOUCH_LABEL_DY;
    }
    let mut lines = wrap_text(name, room, &measure);
    let fitting = ((bottom - y) / TOUCH_LABEL_DY).max(0.0) as usize;
    if lines.len() > fitting {
        let rest = lines.split_off(fitting.saturating_sub(1)).join(" ");
        if fitting > 0 {
            lines.push(rest);
        }
    }
    for line in lines {
        captions.push(Caption {
            text: ellipsized(&measure, &line, room),
            baseline: y,
            is_name: true,
        });
        y += TOUCH_LABEL_DY;
    }
    captions
}

fn side_columns(ctx: &HudContext, left: Rect, right: Rect) {
    panel(ctx, left);
    panel(ctx, right);
    let world = ctx.world;

    let mut y = left.y + TOUCH_HUD_INNER;
    y = block(
        ctx,
        left,
        y,
        ctx.i18n.t("hud.score"),
        &world.score.to_string(),
    );
    y = block(
        ctx,
        left,
        y,
        ctx.i18n.t("hud.high_score"),
        &ctx.best.to_string(),
    );
    let mode = match ctx.heading {
        Heading::Sector(number) => {
            y = block(ctx, left, y, ctx.i18n.t("hud.level"), &number.to_string());
            None
        }
        Heading::Mode(key) => Some(ctx.i18n.t(key)),
        Heading::None => None,
    };
    let room = left.w - 2.0 * TOUCH_HUD_PAD;
    let captions = column_captions(mode, ctx.level_name, y, left.y + left.h, room, |s| {
        text_width(ctx.font, s, TOUCH_TEXT_MIN_SIZE)
    });
    for caption in captions {
        let cx = left.x + left.w * 0.5;
        let (size, color) = if caption.is_name {
            let size = fit_ui_size(
                ctx.font,
                &caption.text,
                TOUCH_TEXT_MIN_SIZE,
                TOUCH_TEXT_MIN_SIZE,
                room,
            );
            (size, rgba(ctx.theme.text_accent))
        } else {
            (TOUCH_TEXT_MIN_SIZE, muted(ctx))
        };
        txt_centered(ctx.font, &caption.text, cx, caption.baseline, size, color);
    }

    let cx = right.x + right.w * 0.5;
    let mut y = right.y + TOUCH_HUD_INNER;
    txt_centered(
        ctx.font,
        ctx.i18n.t("hud.lives"),
        cx,
        y + TOUCH_LABEL_DY,
        TOUCH_TEXT_MIN_SIZE,
        muted(ctx),
    );
    let icon = vec2(TOUCH_LIFE_W, TOUCH_LIFE_H);
    let row_w = if world.lives > HUD_LIFE_ICONS_MAX.min(3) {
        icon.x * 2.5
    } else {
        world.lives as f32 * icon.x * (1.0 + HUD_LIFE_GAP_RATIO) - icon.x * HUD_LIFE_GAP_RATIO
    };
    if world.lives > 3 {
        let count = format!("x{}", world.lives);
        txt_centered(
            ctx.font,
            &count,
            cx,
            y + TOUCH_VALUE_DY,
            TOUCH_VALUE_SIZE,
            WHITE,
        );
    } else {
        draw_lives(
            ctx,
            cx - row_w * 0.5,
            y + TOUCH_LABEL_DY + 10.0,
            icon,
            TOUCH_TEXT_MIN_SIZE,
        );
    }
    y += TOUCH_BLOCK_H;
    txt_centered(
        ctx.font,
        ctx.i18n.t("hud.vortex"),
        cx,
        y + TOUCH_LABEL_DY,
        TOUCH_TEXT_MIN_SIZE,
        muted(ctx),
    );
    let gauge_w = right.w - 2.0 * TOUCH_HUD_INNER;
    draw_gauge(
        ctx,
        Rect::new(
            cx - gauge_w * 0.5,
            y + TOUCH_LABEL_DY + 10.0,
            gauge_w,
            TOUCH_GAUGE_H,
        ),
    );
    y += TOUCH_BLOCK_H;
    txt_centered(
        ctx.font,
        ctx.i18n.t("hud.combo"),
        cx,
        y + TOUCH_LABEL_DY,
        TOUCH_TEXT_MIN_SIZE,
        muted(ctx),
    );
    let combo = format!("x{}", world.combo.max(1));
    txt_scaled(
        ctx.font,
        &combo,
        cx,
        y + TOUCH_VALUE_DY,
        TOUCH_VALUE_SIZE,
        ctx.state.combo_scale(),
        rgba(ctx.theme.text_accent),
    );
}

/// Wrapped lines on a dark box with its top at `y`; returns the box height.
fn hint_box(ctx: &HudContext, text: &str, cx: f32, y: f32, max_w: f32, color: Color) -> f32 {
    let inner = max_w - 2.0 * TOUCH_BANNER_PAD_X;
    let lines = wrap_text(text, inner, |s| {
        text_width(ctx.font, s, TOUCH_TEXT_MIN_SIZE)
    });
    let widest = lines
        .iter()
        .map(|l| text_width(ctx.font, l, TOUCH_TEXT_MIN_SIZE))
        .fold(0.0, f32::max);
    let h = lines.len() as f32 * TOUCH_LABEL_DY + 12.0;
    draw_rounded_rect(
        cx - widest * 0.5 - TOUCH_BANNER_PAD_X,
        y,
        widest + 2.0 * TOUCH_BANNER_PAD_X,
        h,
        TOUCH_BTN_RADIUS,
        rgba(HUD_HINT_BG_COLOR),
    );
    for (i, line) in lines.iter().enumerate() {
        let baseline = y + 6.0 + (i as f32 + 0.8) * TOUCH_LABEL_DY;
        txt_centered(ctx.font, line, cx, baseline, TOUCH_TEXT_MIN_SIZE, color);
    }
    h
}

/// The hint suggesting landscape play, closed by a tap on it or after a while.
fn rotate_hint(ctx: &HudContext, state: &mut HudState, screen: &TouchScreen, y: f32) {
    if !state.rotate_hint_visible() {
        return;
    }
    state.hint_age += get_frame_time();
    let r = Rect::new(
        TOUCH_UI_PAD,
        y,
        screen.sw - 2.0 * TOUCH_UI_PAD,
        TOUCH_ROTATE_H,
    );
    panel(ctx, r);
    let close = vec2(r.x + r.w - TOUCH_ROTATE_H * 0.5, r.y + r.h * 0.5);
    let col = rgba(ctx.theme.text_accent);
    let arm = TOUCH_CLOSE_ARM;
    draw_line(
        close.x - arm,
        close.y - arm,
        close.x + arm,
        close.y + arm,
        2.0,
        col,
    );
    draw_line(
        close.x - arm,
        close.y + arm,
        close.x + arm,
        close.y - arm,
        2.0,
        col,
    );
    let room = r.w - TOUCH_ROTATE_H - TOUCH_HUD_INNER;
    let lines = wrap_text(ctx.i18n.t("touch.rotate_hint"), room, |s| {
        text_width(ctx.font, s, TOUCH_TEXT_MIN_SIZE)
    });
    let first = r.y + r.h * 0.5 - (lines.len() as f32 - 1.0) * TOUCH_LABEL_DY * 0.5 + 5.0;
    for (i, line) in lines.iter().enumerate() {
        txt_flat(
            ctx.font,
            line,
            r.x + TOUCH_HUD_INNER,
            first + i as f32 * TOUCH_LABEL_DY,
            TOUCH_TEXT_MIN_SIZE,
            rgba(ctx.theme.text_primary),
        );
    }
    let tapped = touches().iter().any(|t| {
        t.phase == TouchPhase::Started && {
            let dpi = miniquad::window::dpi_scale();
            r.contains(t.position / dpi)
        }
    });
    if tapped {
        state.hint_dismissed = true;
    }
}

/// Draws the whole touch HUD; call with the default (window) camera active.
pub(crate) fn draw_touch_hud(ctx: &HudContext, state: &mut HudState, screen: &TouchScreen) {
    let place = placement(screen);
    match place {
        HudPlacement::Top(r) => top_bar(ctx, r),
        HudPlacement::Sides { left, right } => side_columns(ctx, left, right),
        HudPlacement::Strip(r) => {
            panel(ctx, r);
            main_row(ctx, r, r.y + r.h * 0.5 + f32::from(TOUCH_VALUE_SIZE) * 0.35);
        }
    }
    if ctx.dev_mode {
        let badge = perf_badge(ctx);
        let y = screen.arena.y + screen.arena.h - 6.0;
        let acc = rgba(ctx.theme.text_accent);
        txt_flat(
            ctx.font,
            &badge,
            screen.arena.x + 6.0,
            y,
            TOUCH_TEXT_MIN_SIZE,
            acc,
        );
    }

    let arena = screen.arena;
    let cx = arena.x + arena.w * 0.5;
    let portrait = screen.sh > screen.sw;
    match ctx.world.status {
        SessionStatus::Paused => {}
        SessionStatus::Playing => {
            // Portrait has room under the arena; landscape writes over its quiet lower part.
            let below = arena.y + arena.h + TOUCH_HUD_INNER;
            let banner_y = if portrait { below } else { arena.y + 4.0 };
            let under_banners = draw_banners(ctx, cx, banner_y, arena.w, &SCREEN_BANNER);
            let y = if portrait {
                under_banners
            } else {
                arena.y + arena.h * TOUCH_HINT_LANDSCAPE_RATIO
            };
            let mut hint_bottom = y;
            let key = if ball_waiting(ctx.world) {
                Some("touch.launch_hint")
            } else if ctx.world.laser_active {
                Some("touch.laser_hint")
            } else {
                None
            };
            if let Some(key) = key {
                let color = rgba(ctx.theme.text_primary);
                hint_bottom += hint_box(ctx, ctx.i18n.t(key), cx, y, arena.w, color);
            }
            if portrait {
                // Anchored above the controls, so it stays put while banners come and go.
                let anchor = screen.deck_top - TOUCH_ROTATE_H - TOUCH_HUD_INNER;
                if anchor >= hint_bottom {
                    rotate_hint(ctx, state, screen, anchor);
                }
            }
        }
        SessionStatus::Victory | SessionStatus::GameOver => {
            let bounds = Rect::new(0.0, 0.0, screen.sw, screen.sh);
            draw_end_screen(ctx, bounds, &SCREEN_CARD);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::boss::boss_display_name;
    use crate::render::hud::hud_heading;
    use crate::render::in_game_letterbox;
    use crate::tests::{catalogs, text_width};
    use crate::{RAW_FONT, RAW_LEVELS};
    use kinetix_app::play_source::PlaySource;
    use kinetix_app::satisfaction::{level_names, satisfaction_levels};
    use kinetix_core::config::{LevelPack, MAX_LEVEL_NAME_LEN};

    #[test]
    fn the_hud_never_covers_the_arena_or_the_fullscreen_corner() {
        for (sw, sh) in [
            (390.0_f32, 844.0_f32),
            (360.0, 640.0),
            (844.0, 390.0),
            (1024.0, 768.0),
            (740.0, 420.0),
            (667.0, 375.0),
        ] {
            let (s, ox, oy) = in_game_letterbox(sw, sh, 1920.0, 1080.0, true);
            let arena = Rect::new(ox, oy, 1920.0 * s, 1080.0 * s);
            let screen = TouchScreen {
                sw,
                sh,
                arena,
                deck_top: arena.y + arena.h,
            };
            let corner = Rect::new(sw - TOUCH_KEEPOUT, 0.0, TOUCH_KEEPOUT, TOUCH_KEEPOUT);
            let rects = match placement(&screen) {
                HudPlacement::Top(r) | HudPlacement::Strip(r) => vec![r],
                HudPlacement::Sides { left, right } => vec![left, right],
            };
            for r in rects {
                assert!(r.w > 0.0 && r.h > 0.0, "{sw}x{sh}: {r:?}");
                assert!(!r.overlaps(&arena), "{sw}x{sh}: {r:?} covers {arena:?}");
                assert!(!r.overlaps(&corner), "{sw}x{sh}: {r:?} covers the corner");
            }
        }
    }

    #[test]
    fn the_mode_label_and_the_board_name_never_overlap() {
        let face = ttf_parser::Face::parse(RAW_FONT, 0).expect("valid font");
        let campaign: LevelPack = serde_json::from_str(RAW_LEVELS).expect("levels");
        let satisfaction = satisfaction_levels();
        // A library board is named by the player, up to the length limit.
        let typed: String = "WW ".chars().cycle().take(MAX_LEVEL_NAME_LEN).collect();
        let names: Vec<&str> = level_names(&campaign)
            .into_iter()
            .chain(level_names(&satisfaction))
            .chain([typed.as_str()])
            .map(|name| boss_display_name(name, name))
            .collect();
        let sources = [
            PlaySource::Campaign,
            PlaySource::Daily { day: 1 },
            PlaySource::Satisfaction,
            PlaySource::Library(0),
            PlaySource::Shared,
            PlaySource::EditorTest,
        ];
        let size = f32::from(TOUCH_TEXT_MIN_SIZE);
        let mut columns = 0;
        for (sw, sh) in [
            (568.0_f32, 320.0_f32),
            (667.0, 375.0),
            (740.0, 420.0),
            (844.0, 390.0),
            (932.0, 430.0),
            (1024.0, 768.0),
            (1280.0, 800.0),
        ] {
            let (s, ox, oy) = in_game_letterbox(sw, sh, 1920.0, 1080.0, true);
            let arena = Rect::new(ox, oy, 1920.0 * s, 1080.0 * s);
            let screen = TouchScreen {
                sw,
                sh,
                arena,
                deck_top: arena.y + arena.h,
            };
            let HudPlacement::Sides { left, .. } = placement(&screen) else {
                continue;
            };
            columns += 1;
            let room = left.w - 2.0 * TOUCH_HUD_PAD;
            for (code, i18n) in catalogs() {
                for source in sources {
                    // Score and best, then the sector number on campaign boards.
                    let (mode, blocks) = match hud_heading(source, 1) {
                        Heading::Sector(_) => (None, 3.0),
                        Heading::Mode(key) => (Some(i18n.t(key)), 2.0),
                        Heading::None => (None, 2.0),
                    };
                    let y = left.y + TOUCH_HUD_INNER + blocks * TOUCH_BLOCK_H;
                    for name in &names {
                        let captions = column_captions(mode, name, y, left.y + left.h, room, |s| {
                            text_width(&face, s, size)
                        });
                        let at = format!("{code} {sw}x{sh} {source:?} {name}");
                        assert!(captions.iter().any(|c| c.is_name), "{at}: no name");
                        for c in &captions {
                            let width = text_width(&face, &c.text, size);
                            assert!(width <= room, "{at}: {c:?} is {width}px of {room}px");
                            assert!(c.baseline < left.y + left.h, "{at}: {c:?}");
                        }
                        // The label is whole or absent, and there where it has the room.
                        let label: Vec<&str> = captions
                            .iter()
                            .filter(|c| !c.is_name)
                            .map(|c| c.text.as_str())
                            .collect();
                        if let Some(mode) = mode {
                            let fits = mode
                                .split_whitespace()
                                .all(|word| text_width(&face, word, size) <= room);
                            let expected = if fits { mode } else { "" };
                            assert_eq!(label.join(" "), expected, "{at}");
                        }
                        for pair in captions.windows(2) {
                            let gap = pair[1].baseline - pair[0].baseline;
                            assert!(gap >= TOUCH_LABEL_DY - 0.01, "{at}: {pair:?}");
                        }
                    }
                }
            }
        }
        assert!(columns >= 3, "only {columns} canvases have side columns");
    }
}
