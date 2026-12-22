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

//! Neon rendering of the menu in its own canvas, over the title backdrop or the paused game.

use kinetix_core::config::ThemeDef;
use kinetix_core::i18n::I18nCatalog;
use macroquad::prelude::*;

use super::canvas::CanvasProfile;
use super::model::MenuModel;
use super::shapes;
use super::state::Menu;
use super::widgets::{
    arrange_pill, fit_to_sizes, pill_inner_width, Align, ChapterCard, Content, Decor, Label,
    MedalKind, PageId, PageLayout, PillShape, Role, SectorCard, TextItem, Tone, UiRect, Widget,
    PANEL_BORDER, PANEL_RADIUS, PILL_PAD_X, PILL_VALUE_GAP, SIZE_HOME_TITLE,
};
use crate::daily::format_time;

const DIM_COLOR: [u8; 4] = [5, 4, 15, 215];
const PANEL_COLOR: [u8; 4] = [12, 14, 30, 245];
const IDLE_PILL_COLOR: [u8; 4] = [24, 28, 52, 200];
/// Text colours tried on the accent-filled focused widget: the panel background and white.
const FOCUS_TEXT_DARK: [u8; 4] = [12, 14, 30, 255];
const FOCUS_TEXT_LIGHT: [u8; 4] = [255, 255, 255, 255];
/// Share of the primary text colour kept on a focused but disabled widget (the rest is the pill).
const DISABLED_FOCUS_TEXT_MIX: f32 = 0.75;
/// Width of the accent outline of a focused disabled widget.
const DISABLED_FOCUS_BORDER: f32 = 3.0;
/// Linearisation of an sRGB channel (WCAG relative luminance).
const SRGB_THRESHOLD: f32 = 0.039_28;
const SRGB_LINEAR_DIVISOR: f32 = 12.92;
const SRGB_OFFSET: f32 = 0.055;
const SRGB_SCALE: f32 = 1.055;
const SRGB_GAMMA: f32 = 2.4;
const LUMINANCE_WEIGHTS: [f32; 3] = [0.2126, 0.7152, 0.0722];
/// Offset added to both luminances in the WCAG contrast ratio.
const CONTRAST_OFFSET: f32 = 0.05;
const PILL_RADIUS: f32 = 14.0;
const DISABLED_ALPHA: f32 = 0.45;
const SHADOW_OFFSET: f32 = 2.0;
const SHADOW_ALPHA: f32 = 0.65;
const STACKED_LABEL_RISE: f32 = 0.15;
const STACKED_VALUE_DROP: f32 = 0.95;
/// Baseline offset below the vertical centre of a pill, as a fraction of the font size.
const BASELINE_FACTOR: f32 = 0.35;
const TEXT_SPACING: f32 = 1.0;
const ELLIPSIS: &str = "...";
const LINE_HEIGHT: f32 = 1.25;
const WRAPPED_LINE_HEIGHT: f32 = 1.05;
/// Card backing and pill outline.
const CARD_COLOR: [u8; 4] = [16, 19, 40, 215];
const CARD_FRAME_ALPHA: f32 = 0.35;
const PILL_FRAME_ALPHA: f32 = 0.22;
const PILL_FRAME: f32 = 1.5;
const DIM_TEXT_ALPHA: f32 = 0.66;
const TRACK_ALPHA: f32 = 0.16;
const BAND_EDGE: f32 = 3.0;
const CHAPTER_MEDAL: f32 = 24.0;
const TIME_SIZE: u16 = 22;
const CHIP_PAD: f32 = 6.0;
const CAP_PAD: f32 = 12.0;
const CAP_GAP: f32 = 8.0;
const CAP_RADIUS: f32 = 7.0;
/// Veils over the title painting. Home stays light: on landscape screens only the side of the
/// menu column is shaded, on portrait screens the shade grows towards the bottom.
const HOME_SIDE_SHADE: [u8; 4] = [5, 4, 15, 175];
/// Share of the window width over which the side shade fades out.
const HOME_SIDE_SHARE: f32 = 0.62;
const HOME_TOP_SHADE: [u8; 4] = [5, 4, 15, 30];
const HOME_BOTTOM_SHADE: [u8; 4] = [5, 4, 15, 185];
/// The other pages are read rather than looked at.
const PAGE_VEIL: [u8; 4] = [5, 4, 15, 165];
const NO_SHADE: [u8; 4] = [5, 4, 15, 0];
/// Halo of the focused widget: size, opacity, ease-in time and breathing rate.
const GLOW_SPREAD: f32 = 6.0;
const GLOW_ALPHA: f32 = 0.35;
const FOCUS_EASE_SEC: f32 = 0.14;
const GLOW_PULSE_RATE: f32 = 2.6;
const GLOW_PULSE_DEPTH: f32 = 0.3;
const BAND_W: f32 = 7.0;
const BAND_INSET: f32 = 8.0;

/// What is behind the menu.
#[derive(Clone, Copy)]
pub enum MenuBackdrop {
    /// The paused game, which is dimmed.
    Game,
    /// The title screen, over the backdrop the caller has drawn.
    Title,
}

/// Easing state of the focus highlight, kept between frames.
#[derive(Debug, Clone, Default)]
pub struct FocusAnim {
    target: Option<(PageId, usize, usize)>,
    since: f32,
}

impl FocusAnim {
    /// Strength of the halo for the focused widget at `time`: eases in after a move, then
    /// breathes. Constant when motion is reduced.
    fn strength(&mut self, target: (PageId, usize, usize), time: f32, reduce_motion: bool) -> f32 {
        if self.target != Some(target) {
            self.target = Some(target);
            self.since = time;
        }
        if reduce_motion {
            return 1.0;
        }
        let age = (time - self.since).max(0.0);
        let left = 1.0 - (age / FOCUS_EASE_SEC).min(1.0);
        let pulse = 1.0 - GLOW_PULSE_DEPTH * (0.5 - 0.5 * (age * GLOW_PULSE_RATE).cos());
        (1.0 - left * left) * pulse
    }
}

fn rgba(c: [u8; 4]) -> Color {
    Color::from_rgba(c[0], c[1], c[2], c[3])
}

fn linear_channel(value: u8) -> f32 {
    let c = f32::from(value) / f32::from(u8::MAX);
    if c <= SRGB_THRESHOLD {
        c / SRGB_LINEAR_DIVISOR
    } else {
        ((c + SRGB_OFFSET) / SRGB_SCALE).powf(SRGB_GAMMA)
    }
}

fn luminance(c: [u8; 4]) -> f32 {
    LUMINANCE_WEIGHTS[0] * linear_channel(c[0])
        + LUMINANCE_WEIGHTS[1] * linear_channel(c[1])
        + LUMINANCE_WEIGHTS[2] * linear_channel(c[2])
}

/// WCAG contrast ratio between two colours (always at least 1).
pub(crate) fn contrast_ratio(a: [u8; 4], b: [u8; 4]) -> f32 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + CONTRAST_OFFSET) / (la.min(lb) + CONTRAST_OFFSET)
}

/// Text colour of a focused disabled widget: the primary colour dimmed towards the idle pill, so
/// it reads as disabled and stays readable.
pub(crate) fn disabled_focus_text_color(primary: [u8; 4]) -> [u8; 4] {
    let mix = |fg: u8, bg: u8| {
        (f32::from(fg) * DISABLED_FOCUS_TEXT_MIX + f32::from(bg) * (1.0 - DISABLED_FOCUS_TEXT_MIX))
            .round() as u8
    };
    [
        mix(primary[0], IDLE_PILL_COLOR[0]),
        mix(primary[1], IDLE_PILL_COLOR[1]),
        mix(primary[2], IDLE_PILL_COLOR[2]),
        u8::MAX,
    ]
}

/// Text colour drawn on a widget filled with `fill`: whichever of the panel background and white
/// contrasts more.
pub(crate) fn focus_text_color(fill: [u8; 4]) -> [u8; 4] {
    if contrast_ratio(fill, FOCUS_TEXT_DARK) >= contrast_ratio(fill, FOCUS_TEXT_LIGHT) {
        FOCUS_TEXT_DARK
    } else {
        FOCUS_TEXT_LIGHT
    }
}

fn with_alpha(c: Color, alpha: f32) -> Color {
    Color::new(c.r, c.g, c.b, c.a * alpha)
}

fn text_width(font: &Font, text: &str, size: u16) -> f32 {
    measure_text(text, Some(font), size, TEXT_SPACING).width
}

/// Where and how a fitted text is drawn.
#[derive(Clone, Copy)]
struct FitSpec {
    x: f32,
    y: f32,
    preferred: u16,
    limit: f32,
    align: Align,
    color: Color,
    /// Off on filled pills, where a shadow would double dark text.
    shadow: bool,
}

/// Draws `text` shrunk (to a menu size) to fit `spec.limit`. Returns the drawn width.
fn draw_fitted(font: &Font, text: &str, spec: FitSpec) -> f32 {
    let size = fit_to_sizes(|s| text_width(font, text, s), spec.preferred, spec.limit);
    let text = &ellipsized(|t| text_width(font, t, size), text, spec.limit);
    let width = text_width(font, text, size);
    let left = match spec.align {
        Align::Left => spec.x,
        Align::Center => spec.x - width * 0.5,
        Align::Right => spec.x - width,
    };
    let params = |color: Color| TextParams {
        font: Some(font),
        font_size: size,
        color,
        ..Default::default()
    };
    if spec.shadow {
        draw_text_ex(
            text,
            left + SHADOW_OFFSET,
            spec.y + SHADOW_OFFSET,
            params(Color::new(0.0, 0.0, 0.0, SHADOW_ALPHA * spec.color.a)),
        );
    }
    draw_text_ex(text, left, spec.y, params(spec.color));
    width
}

/// `text`, cut and marked when even the smallest menu size is wider than `limit`.
pub fn ellipsized(measure: impl Fn(&str) -> f32, text: &str, limit: f32) -> String {
    if measure(text) <= limit {
        return text.to_owned();
    }
    let mut kept = text.to_owned();
    while kept.pop().is_some() {
        let candidate = format!("{}{ELLIPSIS}", kept.trim_end());
        if measure(&candidate) <= limit {
            return candidate;
        }
    }
    ELLIPSIS.to_owned()
}

/// Splits `text` into at most `lines` lines no wider than `limit` where its words allow it.
pub(super) fn wrap(
    measure: impl Fn(&str) -> f32,
    text: &str,
    limit: f32,
    lines: usize,
) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for word in text.split_whitespace() {
        let room = out.len() < lines.max(1);
        match out.last_mut() {
            Some(line) => {
                let joined = format!("{line} {word}");
                if room && measure(&joined) > limit {
                    out.push(word.to_owned());
                } else {
                    *line = joined;
                }
            }
            None => out.push(word.to_owned()),
        }
    }
    out
}

/// Theme colours the menu is drawn with.
#[derive(Clone, Copy)]
struct Palette {
    primary: Color,
    accent: Color,
    border: Color,
    /// Text on the accent-filled focused widget.
    focus_text: Color,
    /// Text on a focused disabled widget.
    dimmed_text: Color,
}

/// Colours of one widget in its current state.
#[derive(Clone, Copy)]
struct Ink {
    main: Color,
    soft: Color,
    value: Color,
    /// True on the accent fill.
    filled: bool,
    alpha: f32,
}

fn draw_pill(widget: &Widget, focused: bool, glow: f32, palette: Palette) -> Ink {
    let r = widget.rect;
    let alpha = if widget.enabled { 1.0 } else { DISABLED_ALPHA };
    let Palette {
        primary,
        accent,
        border,
        focus_text,
        dimmed_text,
    } = palette;
    if focused {
        let halo = UiRect::new(
            r.x - GLOW_SPREAD,
            r.y - GLOW_SPREAD,
            r.w + 2.0 * GLOW_SPREAD,
            r.h + 2.0 * GLOW_SPREAD,
        );
        shapes::stroke_rounded(
            halo,
            PILL_RADIUS + GLOW_SPREAD,
            GLOW_SPREAD,
            with_alpha(accent, GLOW_ALPHA * glow),
        );
    }
    if focused && !widget.enabled {
        // Idle pill with an accent outline and dimmed but readable text.
        shapes::framed(
            r,
            PILL_RADIUS,
            DISABLED_FOCUS_BORDER,
            rgba(IDLE_PILL_COLOR),
            accent,
        );
        return Ink {
            main: dimmed_text,
            soft: dimmed_text,
            value: dimmed_text,
            filled: false,
            alpha: 1.0,
        };
    }
    if focused {
        shapes::fill_rounded(r, PILL_RADIUS, accent);
        return Ink {
            main: focus_text,
            soft: focus_text,
            value: focus_text,
            filled: true,
            alpha: 1.0,
        };
    }
    // The primary action stays outlined in the accent colour while another widget has focus.
    let (frame, width) = if matches!(widget.content, Content::Primary(_)) {
        (accent, 2.0 * PILL_FRAME)
    } else {
        (with_alpha(border, PILL_FRAME_ALPHA), PILL_FRAME)
    };
    shapes::framed(r, PILL_RADIUS, width, rgba(IDLE_PILL_COLOR), frame);
    Ink {
        main: with_alpha(primary, alpha),
        soft: with_alpha(primary, alpha * DIM_TEXT_ALPHA),
        value: with_alpha(accent, alpha),
        filled: false,
        alpha,
    }
}

struct Painter<'a> {
    i18n: &'a I18nCatalog,
    font: &'a Font,
    palette: Palette,
}

impl Painter<'_> {
    /// Draws one line of a widget; `at` is its anchor and baseline, `fit` its size and room.
    fn line(
        &self,
        text: &str,
        at: (f32, f32),
        fit: (u16, f32, Align),
        ink: Ink,
        color: Color,
    ) -> f32 {
        let (size, limit, align) = fit;
        draw_fitted(
            self.font,
            text,
            FitSpec {
                x: at.0,
                y: at.1,
                preferred: size,
                limit,
                align,
                color,
                shadow: !ink.filled,
            },
        )
    }

    fn widget(&self, widget: &Widget, ink: Ink) {
        match &widget.content {
            Content::Plain => self.plain(widget, ink),
            Content::Primary(second) => self.primary(widget, second, ink),
            Content::Chapter(card) => self.chapter(widget, card, ink),
            Content::Sector(card) => self.sector(widget, card, ink),
        }
    }

    fn plain(&self, widget: &Widget, ink: Ink) {
        let UiRect { x, y, w, h } = widget.rect;
        let baseline = y + h * 0.5 + widget.size as f32 * BASELINE_FACTOR;
        let label = widget.label.resolve(self.i18n);
        let inner = pill_inner_width(w);
        let pad = (w - inner) * 0.5;
        // Minus and plus are large glyphs centred by their own box.
        if matches!(widget.role, Role::Step(_)) {
            self.line(
                &label,
                (x + w * 0.5, baseline),
                (widget.size, inner, Align::Center),
                ink,
                ink.main,
            );
            return;
        }
        let value = widget.value.as_ref().map(|v| v.resolve(self.i18n));
        let centred = value.is_none()
            && matches!(
                widget.role,
                Role::Extra | Role::Back | Role::PagePrev | Role::PageNext | Role::Delete(_)
            );
        let (tx, align) = if centred {
            (x + w * 0.5, Align::Center)
        } else {
            (x + pad, Align::Left)
        };
        let (shape, size) = arrange_pill(
            |text, s| text_width(self.font, text, s),
            &label,
            value.as_deref(),
            widget.size,
            (w, h),
        );
        let middle = y + h * 0.5 + f32::from(size) * BASELINE_FACTOR;
        match (shape, value) {
            (PillShape::Wrapped, _) => {
                let lines = wrap(|t| text_width(self.font, t, size), &label, inner, 2);
                let step = f32::from(size) * WRAPPED_LINE_HEIGHT;
                let top = middle - step * (lines.len().saturating_sub(1)) as f32 * 0.5;
                for (i, line) in lines.iter().enumerate() {
                    self.line(
                        line,
                        (tx, top + i as f32 * step),
                        (size, inner, align),
                        ink,
                        ink.main,
                    );
                }
            }
            (PillShape::Stacked, Some(value)) => {
                for (text, drop, color) in [
                    (&label, -STACKED_LABEL_RISE, ink.main),
                    (&value, STACKED_VALUE_DROP, ink.value),
                ] {
                    self.line(
                        text,
                        (x + pad, y + h * 0.5 + f32::from(size) * drop),
                        (size, inner, Align::Left),
                        ink,
                        color,
                    );
                }
            }
            (_, None) => {
                self.line(&label, (tx, middle), (size, inner, align), ink, ink.main);
            }
            (_, Some(value)) => {
                // The label keeps its natural width up to half the pill; the value gets the rest.
                let label_w = text_width(self.font, &label, size).min(inner * 0.55);
                let value_w = self.line(
                    &value,
                    (x + w - pad, middle),
                    (size, inner - label_w - PILL_VALUE_GAP, Align::Right),
                    ink,
                    ink.value,
                );
                self.line(
                    &label,
                    (x + pad, middle),
                    (size, inner - value_w - PILL_VALUE_GAP, Align::Left),
                    ink,
                    ink.main,
                );
            }
        }
    }

    fn primary(&self, widget: &Widget, second: &str, ink: Ink) {
        let UiRect { x, y, w, h } = widget.rect;
        let inner = w - 2.0 * PILL_PAD_X;
        let cx = x + w * 0.5;
        let label = widget.label.resolve(self.i18n);
        self.line(
            &label,
            (cx, y + h * 0.52),
            (widget.size, inner, Align::Center),
            ink,
            ink.main,
        );
        self.line(
            second,
            (cx, y + h * 0.83),
            (22, inner, Align::Center),
            ink,
            ink.soft,
        );
    }

    fn chapter(&self, widget: &Widget, card: &ChapterCard, ink: Ink) {
        let UiRect { x, y, w, h } = widget.rect;
        let [upper, lower] = card
            .stripe
            .map(|[r, g, b, _]| with_alpha(rgba([r, g, b, u8::MAX]), ink.alpha));
        let stripe = UiRect::new(x + BAND_INSET, y + BAND_INSET, BAND_W, h - 2.0 * BAND_INSET);
        if ink.filled {
            // A dark edge keeps the world colours apart from the accent fill.
            shapes::fill_rounded(
                UiRect::new(
                    stripe.x - BAND_EDGE,
                    stripe.y - BAND_EDGE,
                    stripe.w + 2.0 * BAND_EDGE,
                    stripe.h + 2.0 * BAND_EDGE,
                ),
                BAND_W * 0.5 + BAND_EDGE,
                rgba(PANEL_COLOR),
            );
        }
        shapes::fill_rounded(stripe, BAND_W * 0.5, upper);
        if card.stripe[0] != card.stripe[1] {
            let half = UiRect::new(
                stripe.x,
                stripe.y + stripe.h * 0.5,
                stripe.w,
                stripe.h * 0.5,
            );
            shapes::fill_rounded(half, BAND_W * 0.5, lower);
        }
        let left = x + BAND_INSET + BAND_W + 14.0;
        let right = x + w - 16.0;
        let lock_w = if widget.enabled { 0.0 } else { 40.0 };
        let name = widget.label.resolve(self.i18n);
        self.line(
            &name,
            (left, y + h * 0.42),
            (widget.size, right - left - lock_w, Align::Left),
            ink,
            ink.main,
        );
        let value = widget
            .value
            .as_ref()
            .map(|v| v.resolve(self.i18n))
            .unwrap_or_default();
        let row = y + h * 0.80;
        if !widget.enabled {
            shapes::lock(
                right - 14.0,
                y + h * 0.34,
                (h * 0.42).min(34.0),
                ink.main,
                rgba(IDLE_PILL_COLOR),
            );
            self.line(
                &value,
                (left, row),
                (22, right - left, Align::Left),
                ink,
                ink.soft,
            );
            return;
        }
        let medals_w = match card.medals {
            Some((won, total)) => {
                let text = format!("{won}/{total}");
                let width = self.line(
                    &text,
                    (right, row),
                    (22, w * 0.3, Align::Right),
                    ink,
                    ink.soft,
                );
                shapes::medal(
                    MedalKind::Cleared,
                    right - width - CHAPTER_MEDAL * 0.5 - 6.0,
                    row - 8.0,
                    CHAPTER_MEDAL,
                    won > 0,
                    ink.alpha,
                );
                width + CHAPTER_MEDAL + 22.0
            }
            None => 0.0,
        };
        let count_w = self.line(
            &value,
            (right - medals_w, row),
            (22, w * 0.25, Align::Right),
            ink,
            ink.main,
        );
        let bar_w = right - medals_w - count_w - 16.0 - left;
        // The bar wears the colour of the world, on a dark track over the accent fill.
        let track = if ink.filled {
            rgba(PANEL_COLOR)
        } else {
            with_alpha(ink.main, TRACK_ALPHA)
        };
        shapes::bar(
            UiRect::new(left, row - 13.0, bar_w, 9.0),
            card.cleared as f32 / card.total.max(1) as f32,
            track,
            upper,
        );
    }

    fn sector(&self, widget: &Widget, card: &SectorCard, ink: Ink) {
        let UiRect { x, y, w, h } = widget.rect;
        let size = widget.size;
        let middle = y + h * 0.5 + size as f32 * BASELINE_FACTOR;
        if card.boss {
            shapes::stroke_rounded(
                widget.rect,
                PILL_RADIUS,
                3.0,
                with_alpha(ink.value, ink.alpha),
            );
        }
        let number_w = 76.0;
        let number_x = x + number_w * 0.5 + 4.0;
        let number_y = if card.boss {
            y + h * 0.5 + 22.0 * 0.9
        } else {
            middle
        };
        if card.boss {
            shapes::crown(number_x, y + h * 0.34, (h * 0.46).min(32.0), ink.value);
        }
        self.line(
            &card.number.to_string(),
            (number_x, number_y.min(y + h - 8.0)),
            (
                if card.boss { 22 } else { size },
                number_w - 8.0,
                Align::Center,
            ),
            ink,
            ink.value,
        );
        let left = x + number_w + 12.0;
        let pip = (h * 0.38).clamp(22.0, 34.0);
        let pips_w = 3.0 * pip + 2.0 * 6.0 + 18.0;
        let right = x + w - 12.0;
        let name = widget.label.resolve(self.i18n);
        let name_w = right - pips_w - left;
        let second = if widget.enabled {
            card.best_time.map(format_time)
        } else {
            widget.value.as_ref().map(|v| v.resolve(self.i18n))
        };
        match &second {
            Some(second) => {
                self.line(
                    &name,
                    (left, y + h * 0.45),
                    (size, name_w, Align::Left),
                    ink,
                    ink.main,
                );
                let baseline = y + h * 0.83;
                let soft = if ink.filled {
                    // A dark chip keeps the small time readable on the accent fill.
                    let width = text_width(self.font, second, TIME_SIZE).min(name_w);
                    let chip = f32::from(TIME_SIZE);
                    // Short rows: the chip stops under the name.
                    let top = (baseline - chip * 0.9).max(y + h * 0.45 + 3.0);
                    shapes::fill_rounded(
                        UiRect::new(
                            left - CHIP_PAD,
                            top,
                            width + 2.0 * CHIP_PAD,
                            baseline + chip * 0.22 - top,
                        ),
                        CHIP_PAD,
                        rgba(PANEL_COLOR),
                    );
                    rgba(FOCUS_TEXT_LIGHT)
                } else {
                    ink.soft
                };
                self.line(
                    second,
                    (left, baseline),
                    (TIME_SIZE, name_w, Align::Left),
                    ink,
                    soft,
                );
            }
            None => {
                self.line(
                    &name,
                    (left, middle),
                    (size, name_w, Align::Left),
                    ink,
                    ink.main,
                );
            }
        }
        if !widget.enabled {
            shapes::lock(
                right - pips_w * 0.35,
                y + h * 0.5,
                (h * 0.5).min(34.0),
                ink.main,
                rgba(IDLE_PILL_COLOR),
            );
            return;
        }
        let kinds = [
            (MedalKind::Cleared, card.medals.cleared),
            (MedalKind::Flawless, card.medals.flawless),
            (MedalKind::Fast, card.medals.fast),
        ];
        for (i, (kind, earned)) in kinds.into_iter().enumerate() {
            let cx = right - (2 - i) as f32 * (pip + 6.0) - pip * 0.5;
            shapes::medal(kind, cx, y + h * 0.5, pip, earned, ink.alpha);
        }
    }

    fn text_item(&self, item: &TextItem) {
        let color = match item.tone {
            Tone::Primary => self.palette.primary,
            Tone::Accent => self.palette.accent,
            Tone::Dim => with_alpha(self.palette.primary, DIM_TEXT_ALPHA),
        };
        let text = item.label.resolve(self.i18n);
        let spec = FitSpec {
            x: item.x,
            y: item.y,
            preferred: item.size,
            limit: item.max_w,
            align: item.align,
            color,
            shadow: true,
        };
        // The Home title has glyphs at its own size only; it shrinks to the menu sizes.
        if item.lines <= 1 || item.size == SIZE_HOME_TITLE {
            draw_fitted(self.font, &text, spec);
            return;
        }
        let lines = wrap(
            |s| text_width(self.font, s, item.size),
            &text,
            item.max_w,
            usize::from(item.lines),
        );
        let step = f32::from(item.size) * LINE_HEIGHT;
        let top = item.y - step * (lines.len().saturating_sub(1)) as f32 * 0.5;
        for (i, line) in lines.iter().enumerate() {
            draw_fitted(
                self.font,
                line,
                FitSpec {
                    y: top + i as f32 * step,
                    ..spec
                },
            );
        }
    }

    /// Rounded key caps side by side, the last one ending at `at.0`; narrower columns shrink the
    /// names rather than overflow.
    fn key_caps(&self, caps: &[Label], at: (f32, f32), room: (f32, f32), size: u16) {
        let names: Vec<String> = caps.iter().map(|c| c.resolve(self.i18n)).collect();
        let (max_w, h) = room;
        let count = names.len().max(1) as f32;
        let natural: Vec<f32> = names
            .iter()
            .map(|n| (text_width(self.font, n, size) + 2.0 * CAP_PAD).max(h))
            .collect();
        let room_w = max_w - CAP_GAP * (count - 1.0);
        let shrink = (room_w / natural.iter().sum::<f32>()).min(1.0);
        let widths: Vec<f32> = natural.iter().map(|w| w * shrink).collect();
        let total: f32 = widths.iter().sum::<f32>() + CAP_GAP * (count - 1.0);
        let mut x = at.0 - total;
        for (name, width) in names.iter().zip(widths) {
            shapes::framed(
                UiRect::new(x, at.1 - h * 0.5, width, h),
                CAP_RADIUS,
                PILL_FRAME,
                rgba(IDLE_PILL_COLOR),
                with_alpha(self.palette.border, PILL_FRAME_ALPHA),
            );
            draw_fitted(
                self.font,
                name,
                FitSpec {
                    x: x + width * 0.5,
                    y: at.1 + f32::from(size) * BASELINE_FACTOR,
                    preferred: size,
                    limit: width - CAP_PAD,
                    align: Align::Center,
                    color: self.palette.primary,
                    shadow: false,
                },
            );
            x += width + CAP_GAP;
        }
    }

    fn decor(&self, layout: &PageLayout) {
        let palette = self.palette;
        for decor in &layout.decor {
            match *decor {
                Decor::Card(rect) => shapes::framed(
                    rect,
                    PILL_RADIUS,
                    PILL_FRAME,
                    rgba(CARD_COLOR),
                    with_alpha(palette.border, CARD_FRAME_ALPHA),
                ),
                Decor::Bar { rect, frac } => shapes::bar(
                    rect,
                    frac,
                    with_alpha(palette.primary, TRACK_ALPHA),
                    palette.accent,
                ),
                Decor::Pip {
                    cx,
                    cy,
                    size,
                    kind,
                    earned,
                } => shapes::medal(kind, cx, cy, size, earned, 1.0),
                Decor::Keys {
                    right,
                    cy,
                    h,
                    max_w,
                    size,
                    ref caps,
                } => self.key_caps(caps, (right, cy), (max_w, h), size),
            }
        }
    }
}

/// Draws what is behind the widgets: the dimmed game, or the veil over the title painting.
fn draw_behind(backdrop: MenuBackdrop, window: UiRect, page: PageId, profile: CanvasProfile) {
    let solid = |color: [u8; 4]| {
        draw_rectangle(window.x, window.y, window.w, window.h, rgba(color));
    };
    match backdrop {
        MenuBackdrop::Game => solid(DIM_COLOR),
        MenuBackdrop::Title if page != PageId::Home => solid(PAGE_VEIL),
        MenuBackdrop::Title if profile == CanvasProfile::CompactPortrait => {
            shapes::vertical_gradient(window, rgba(HOME_TOP_SHADE), rgba(HOME_BOTTOM_SHADE));
        }
        MenuBackdrop::Title => shapes::horizontal_gradient(
            UiRect::new(window.x, window.y, window.w * HOME_SIDE_SHARE, window.h),
            rgba(HOME_SIDE_SHADE),
            rgba(NO_SHADE),
        ),
    }
}

/// Per-frame drawing state the application supplies.
pub struct MenuFrame<'a> {
    pub backdrop: MenuBackdrop,
    pub anim: &'a mut FocusAnim,
    /// Seconds since the start.
    pub time: f32,
}

/// Draws the current menu page over the whole window, in the canvas of the model.
pub fn draw_menu(
    menu: &Menu,
    model: &MenuModel,
    theme: &ThemeDef,
    i18n: &I18nCatalog,
    font: &Font,
    frame: MenuFrame,
) {
    let MenuFrame {
        backdrop,
        anim,
        time,
    } = frame;
    let palette = Palette {
        primary: rgba(theme.text_primary),
        accent: rgba(theme.text_accent),
        border: rgba(theme.border_color),
        focus_text: rgba(focus_text_color(theme.text_accent)),
        dimmed_text: rgba(disabled_focus_text_color(theme.text_primary)),
    };
    let window = model.canvas.window_rect();
    set_camera(&Camera2D {
        zoom: vec2(2.0 / window.w, 2.0 / window.h),
        target: vec2(window.x + window.w * 0.5, window.y + window.h * 0.5),
        ..Default::default()
    });
    let layout = menu.layout(model);
    draw_behind(backdrop, window, layout.page, model.canvas.profile);
    if let Some(panel) = layout.panel {
        shapes::framed(
            panel,
            PANEL_RADIUS,
            PANEL_BORDER,
            rgba(PANEL_COLOR),
            palette.border,
        );
    }
    let painter = Painter {
        i18n,
        font,
        palette,
    };
    painter.decor(&layout);
    for item in &layout.texts {
        painter.text_item(item);
    }
    let glow = anim.strength(
        (layout.page, layout.list_page, menu.focus()),
        time,
        model.reduce_motion,
    );
    for (index, widget) in layout.widgets.iter().enumerate() {
        let ink = draw_pill(widget, index == menu.focus(), glow, palette);
        painter.widget(widget, ink);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kinetix_core::config::ThemeRegistry;

    const RAW_THEMES: &str = include_str!("../../../../assets/config/themes.json");
    /// Minimum contrast ratio of the focused text against the accent fill (WCAG AA for the
    /// large text the menu uses is 3; this keeps a margin above it).
    const MIN_FOCUS_CONTRAST: f32 = 4.0;

    #[test]
    fn contrast_ratio_is_symmetric_and_bounded() {
        let black = [0, 0, 0, 255];
        let white = [255, 255, 255, 255];
        assert!((contrast_ratio(black, white) - 21.0).abs() < 0.01);
        assert_eq!(contrast_ratio(black, white), contrast_ratio(white, black));
        assert!((contrast_ratio(white, white) - 1.0).abs() < f32::EPSILON);
    }

    #[test]
    fn focus_text_picks_the_more_readable_of_the_two_colours() {
        assert_eq!(focus_text_color([255, 255, 80, 255]), FOCUS_TEXT_DARK);
        assert_eq!(focus_text_color([20, 30, 140, 255]), FOCUS_TEXT_LIGHT);
    }

    #[test]
    fn focused_disabled_text_is_readable_on_the_idle_pill_for_every_theme() {
        let registry: ThemeRegistry = serde_json::from_str(RAW_THEMES).unwrap();
        for theme in &registry.themes {
            let text = disabled_focus_text_color(theme.text_primary);
            let ratio = contrast_ratio(IDLE_PILL_COLOR, text);
            assert!(
                ratio >= MIN_FOCUS_CONTRAST,
                "{} disabled focus contrast {ratio}",
                theme.name_key
            );
            // It is still dimmer than the enabled text, so the widget reads as disabled.
            assert!(
                contrast_ratio(IDLE_PILL_COLOR, text)
                    < contrast_ratio(IDLE_PILL_COLOR, theme.text_primary)
            );
        }
    }

    #[test]
    fn text_wraps_on_words_within_the_line_budget() {
        let measure = |s: &str| s.len() as f32;
        assert_eq!(wrap(measure, "aaa bbb ccc", 7.0, 2), ["aaa bbb", "ccc"]);
        // Past the last line the words stay on it; the draw step shrinks it.
        assert_eq!(wrap(measure, "aaa bbb ccc", 3.0, 2), ["aaa", "bbb ccc"]);
        assert_eq!(wrap(measure, "a", 1.0, 3), ["a"]);
    }

    #[test]
    fn a_name_too_long_for_its_room_is_cut() {
        let measure = |s: &str| s.len() as f32;
        assert_eq!(ellipsized(measure, "abc", 3.0), "abc");
        assert_eq!(ellipsized(measure, "abcdefgh", 6.0), "abc...");
        assert_eq!(ellipsized(measure, "ab cdefgh", 6.0), "ab...");
        assert_eq!(ellipsized(measure, "abcdefgh", 1.0), "...");
    }

    #[test]
    fn the_focus_halo_is_static_when_motion_is_reduced() {
        let mut anim = FocusAnim::default();
        let target = (PageId::Home, 0, 0);
        assert_eq!(anim.strength(target, 1.0, true), 1.0);
        assert_eq!(anim.strength(target, 9.3, true), 1.0);
        let mut moving = FocusAnim::default();
        assert!(moving.strength(target, 1.0, false) < 0.01);
        assert!(moving.strength(target, 1.0 + FOCUS_EASE_SEC, false) > 0.9);
    }

    #[test]
    fn focused_text_is_readable_on_every_theme_accent() {
        let registry: ThemeRegistry = serde_json::from_str(RAW_THEMES).unwrap();
        assert!(!registry.themes.is_empty());
        for theme in &registry.themes {
            let text = focus_text_color(theme.text_accent);
            let ratio = contrast_ratio(theme.text_accent, text);
            assert!(
                ratio >= MIN_FOCUS_CONTRAST,
                "{} focus contrast {ratio}",
                theme.name_key
            );
        }
    }
}
