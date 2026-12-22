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

//! The result card shown when a board is won or the run is over.

use super::{next_step_key, HudContext};
use crate::render::{fit_ui_size, rgba, text_width, txt_centered, txt_flat, wrap_text};
use crate::tuning::*;
use crate::vfx::draw_rounded_rect;
use kinetix_app::daily::format_time;
use kinetix_app::records::Medals;
use kinetix_core::physics::SessionStatus;
use macroquad::prelude::*;

/// What the end screen reports about the board, filled by the caller. A field left `None` is not
/// shown.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct ResultCard {
    /// Time spent on this board, in seconds.
    pub(crate) time_sec: Option<f64>,
    /// Best time of the sector, this run included, in seconds.
    pub(crate) best_time_sec: Option<f64>,
    /// Points won on this board alone; without it the card shows the run score.
    pub(crate) points: Option<u64>,
    /// Lives lost on this board.
    pub(crate) lives_lost: Option<u32>,
    /// Medals earned by this run and held afterwards; `None` for boards without medals.
    pub(crate) medals: Option<CardMedals>,
    /// This run set the best time.
    pub(crate) new_time_record: bool,
    /// This run set the best score.
    pub(crate) new_score_record: bool,
    /// Daily boards cleared in a row, for a daily board that was won.
    pub(crate) streak: Option<u32>,
}

/// Medals of the sector as the card shows them.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct CardMedals {
    /// Medals won for the first time by this run.
    pub(crate) won_now: Medals,
    /// Medals held before this run.
    pub(crate) owned: Medals,
}

impl ResultCard {
    /// What the card may show: a lost board wins no medal and sets no record, so only the medals
    /// held before the run look earned.
    fn shown(self, victory: bool) -> Self {
        if victory {
            return self;
        }
        Self {
            medals: self.medals.map(|medals| CardMedals {
                won_now: Medals::default(),
                ..medals
            }),
            new_time_record: false,
            new_score_record: false,
            ..self
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MedalState {
    WonNow,
    Owned,
    Missing,
}

/// State of each medal in display order: cleared, flawless, fast.
fn medal_states(medals: CardMedals) -> [MedalState; 3] {
    let state = |now: bool, owned: bool| match (owned, now) {
        (true, _) => MedalState::Owned,
        (false, true) => MedalState::WonNow,
        (false, false) => MedalState::Missing,
    };
    let (n, o) = (medals.won_now, medals.owned);
    [
        state(n.cleared, o.cleared),
        state(n.flawless, o.flawless),
        state(n.fast, o.fast),
    ]
}

/// Sizes of the card in one coordinate space.
pub(super) struct CardStyle {
    width: f32,
    pad: f32,
    gap: f32,
    border: f32,
    title: u16,
    label: u16,
    value: u16,
    line: u16,
    medal_r: f32,
    /// Narrowest a statistic column may be before the grid folds in two.
    cell_w: f32,
}

pub(super) const ARENA_CARD: CardStyle = CardStyle {
    width: CARD_W,
    pad: 40.0,
    gap: 24.0,
    border: 3.0,
    title: 48,
    label: 22,
    value: 34,
    line: 26,
    medal_r: 34.0,
    cell_w: 180.0,
};

pub(super) const SCREEN_CARD: CardStyle = CardStyle {
    width: TOUCH_CARD_W,
    pad: 14.0,
    gap: 12.0,
    border: 2.0,
    title: 28,
    label: 14,
    value: 22,
    line: 16,
    medal_r: 17.0,
    cell_w: 88.0,
};

struct Stat {
    label: &'static str,
    value: String,
    record: bool,
}

fn stats(ctx: &HudContext, card: &ResultCard) -> Vec<Stat> {
    let mut list = Vec::new();
    let mut push = |label, value, record| {
        list.push(Stat {
            label,
            value,
            record,
        })
    };
    if let Some(time) = card.time_sec {
        push(
            "status.result.time",
            format_time(time),
            card.new_time_record,
        );
    }
    if let Some(best) = card.best_time_sec {
        push("status.result.best_time", format_time(best), false);
    }
    match card.points {
        Some(points) => push(
            "status.result.points",
            points.to_string(),
            card.new_score_record,
        ),
        None => push(
            "hud.score",
            ctx.world.score.to_string(),
            card.new_score_record,
        ),
    }
    if let Some(lost) = card.lives_lost {
        push("status.result.lives_lost", lost.to_string(), false);
    }
    if let Some(streak) = card.streak {
        push("status.result.streak", streak.to_string(), false);
    }
    list
}

fn line_h(size: u16) -> f32 {
    f32::from(size) * CARD_LINE_RATIO
}

/// Draws the glyph of medal `index` in a disc of radius `r`.
fn medal_icon(index: usize, centre: Vec2, r: f32, state: MedalState, accent: Color) {
    let (ring, fill, ink) = match state {
        MedalState::WonNow => (WHITE, rgba(MEDAL_GOLD_COLOR), rgba(OVERLAY_COLOR)),
        MedalState::Owned => (
            rgba(MEDAL_GOLD_COLOR),
            rgba(OVERLAY_COLOR),
            rgba(MEDAL_GOLD_COLOR),
        ),
        MedalState::Missing => (
            rgba(MEDAL_MISSING_COLOR),
            rgba(OVERLAY_COLOR),
            rgba(MEDAL_MISSING_COLOR),
        ),
    };
    if state == MedalState::WonNow {
        draw_circle(
            centre.x,
            centre.y,
            r * 1.25,
            Color::new(accent.r, accent.g, accent.b, 0.3),
        );
    }
    draw_circle(centre.x, centre.y, r, ring);
    draw_circle(centre.x, centre.y, r * 0.86, fill);
    let p = |x: f32, y: f32| centre + vec2(x, y) * r;
    let stroke = r * 0.18;
    let line = |a: Vec2, b: Vec2| draw_line(a.x, a.y, b.x, b.y, stroke, ink);
    match index {
        // Cleared: a check mark.
        0 => {
            line(p(-0.45, 0.0), p(-0.1, 0.34));
            line(p(-0.1, 0.34), p(0.48, -0.3));
        }
        // Flawless: a diamond.
        1 => {
            draw_triangle(p(-0.48, 0.0), p(0.0, -0.55), p(0.48, 0.0), ink);
            draw_triangle(p(-0.48, 0.0), p(0.0, 0.55), p(0.48, 0.0), ink);
        }
        // Fast: a lightning bolt.
        _ => {
            draw_triangle(p(0.2, -0.6), p(-0.38, 0.1), p(0.08, 0.1), ink);
            draw_triangle(p(-0.2, 0.6), p(0.38, -0.1), p(-0.08, -0.1), ink);
        }
    }
}

const MEDAL_KEYS: [&str; 3] = [
    "medals.cleared.name",
    "medals.flawless.name",
    "medals.fast.name",
];

/// Dims `bounds` and draws the card in its middle.
pub(super) fn draw_end_screen(ctx: &HudContext, bounds: Rect, style: &CardStyle) {
    let victory = ctx.world.status == SessionStatus::Victory;
    let acc = rgba(ctx.theme.text_accent);
    let pri = rgba(ctx.theme.text_primary);
    let muted = Color::new(pri.r, pri.g, pri.b, CARD_MUTED_ALPHA);
    let font = ctx.font;

    let w = style.width.min(bounds.w - 2.0 * style.border - CARD_MARGIN);
    let inner = w - 2.0 * style.pad;
    let title = ctx.i18n.t(if victory {
        "status.victory"
    } else {
        "status.game_over"
    });
    let title_size = fit_ui_size(font, title, style.title, style.line, inner);
    let title_lines = wrap_text(title, inner, |s| text_width(font, s, title_size));
    let next = ctx.i18n.t(next_step_key(
        ctx.world.status,
        ctx.victory_outcome,
        ctx.input,
    ));
    let next_lines = wrap_text(next, inner, |s| text_width(font, s, style.line));
    let card = ctx.card.shown(victory);
    let stats = stats(ctx, &card);
    let columns = if inner / stats.len() as f32 >= style.cell_w {
        stats.len()
    } else {
        stats.len().div_ceil(2)
    };
    let record_row = stats.iter().any(|s| s.record);
    let cell_h = line_h(style.label)
        + line_h(style.value)
        + if record_row { line_h(style.label) } else { 0.0 };
    let rows = stats.len().div_ceil(columns.max(1));
    let medals = card.medals.map(medal_states);
    let medals_h = match medals {
        Some(_) => style.medal_r * 2.5 + 2.0 * line_h(style.label) + style.gap,
        None => 0.0,
    };
    let h = 2.0 * style.pad
        + title_lines.len() as f32 * line_h(title_size)
        + style.gap
        + rows as f32 * cell_h
        + style.gap
        + medals_h
        + next_lines.len() as f32 * line_h(style.line);

    draw_rectangle(
        bounds.x,
        bounds.y,
        bounds.w,
        bounds.h,
        Color::new(0.0, 0.0, 0.0, CARD_DIM_ALPHA),
    );
    let x = bounds.x + (bounds.w - w) * 0.5;
    let y = bounds.y + ((bounds.h - h) * 0.5).max(style.border);
    let b = style.border;
    let edge = if victory { acc } else { rgba(MALUS_EDGE_COLOR) };
    draw_rounded_rect(
        x - b,
        y - b,
        w + 2.0 * b,
        h + 2.0 * b,
        CARD_RADIUS + b,
        edge,
    );
    let body = rgba(OVERLAY_COLOR);
    draw_rounded_rect(
        x,
        y,
        w,
        h,
        CARD_RADIUS,
        Color::new(body.r, body.g, body.b, 1.0),
    );

    let cx = x + w * 0.5;
    let mut top = y + style.pad;
    for line in &title_lines {
        txt_centered(
            font,
            line,
            cx,
            top + f32::from(title_size),
            title_size,
            edge,
        );
        top += line_h(title_size);
    }
    top += style.gap;

    let cell_w = inner / columns.max(1) as f32;
    for (i, stat) in stats.iter().enumerate() {
        let sx = x + style.pad + cell_w * ((i % columns) as f32 + 0.5);
        let sy = top + (i / columns) as f32 * cell_h;
        let label = ctx.i18n.t(stat.label);
        let size = fit_ui_size(font, label, style.label, TOUCH_TEXT_MIN_SIZE, cell_w);
        txt_centered(font, label, sx, sy + f32::from(style.label), size, muted);
        let value_y = sy + line_h(style.label) + f32::from(style.value) * 0.9;
        txt_centered(font, &stat.value, sx, value_y, style.value, pri);
        if stat.record {
            let text = ctx.i18n.t("status.result.new_record");
            let size = fit_ui_size(font, text, style.label, TOUCH_TEXT_MIN_SIZE, cell_w);
            let ry = value_y + line_h(style.label);
            txt_centered(font, text, sx, ry, size, rgba(MEDAL_GOLD_COLOR));
        }
    }
    top += rows as f32 * cell_h + style.gap;

    if let Some(states) = medals {
        draw_line(x + style.pad, top, x + w - style.pad, top, 1.0, muted);
        let column = inner / states.len() as f32;
        for (i, (&state, key)) in states.iter().zip(MEDAL_KEYS).enumerate() {
            let mx = x + style.pad + column * (i as f32 + 0.5);
            let centre = vec2(mx, top + style.medal_r * 1.45);
            medal_icon(i, centre, style.medal_r, state, acc);
            let mut ty = top + style.medal_r * 2.6 + f32::from(style.label);
            let name = ctx.i18n.t(key);
            let size = fit_ui_size(font, name, style.label, TOUCH_TEXT_MIN_SIZE, column);
            let (status, color) = match state {
                MedalState::WonNow => ("status.result.medal_new", rgba(MEDAL_GOLD_COLOR)),
                MedalState::Owned => ("status.result.medal_owned", pri),
                MedalState::Missing => ("status.result.medal_missing", muted),
            };
            txt_centered(font, name, mx, ty, size, color);
            ty += line_h(style.label);
            let status = ctx.i18n.t(status);
            let size = fit_ui_size(font, status, style.label, TOUCH_TEXT_MIN_SIZE, column);
            txt_centered(font, status, mx, ty, size, color);
        }
        top += medals_h;
    }

    for line in &next_lines {
        let lx = cx - text_width(font, line, style.line) * 0.5;
        txt_flat(font, line, lx, top + f32::from(style.line), style.line, pri);
        top += line_h(style.line);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_medal_is_won_now_owned_or_missing() {
        let won_now = Medals {
            flawless: true,
            ..Medals::default()
        };
        let owned = Medals {
            cleared: true,
            ..Medals::default()
        };
        assert_eq!(
            medal_states(CardMedals { won_now, owned }),
            [MedalState::Owned, MedalState::WonNow, MedalState::Missing]
        );
    }

    #[test]
    fn a_game_over_card_shows_nothing_as_won_by_the_run() {
        let all = Medals {
            cleared: true,
            flawless: true,
            fast: true,
        };
        let owned = Medals {
            cleared: true,
            ..Medals::default()
        };
        let card = ResultCard {
            points: Some(100),
            medals: Some(CardMedals {
                won_now: all,
                owned,
            }),
            new_time_record: true,
            new_score_record: true,
            ..ResultCard::default()
        };
        assert_eq!(card.shown(true), card);
        let lost = card.shown(false);
        assert!(!lost.new_score_record && !lost.new_time_record);
        assert_eq!(lost.points, Some(100));
        assert_eq!(
            lost.medals.map(medal_states),
            Some([MedalState::Owned, MedalState::Missing, MedalState::Missing])
        );
    }
}
