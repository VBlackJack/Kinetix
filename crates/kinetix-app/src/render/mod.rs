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

//! Drawing of a frame: shared colour, text, layout and font helpers, then one module per layer.

pub(crate) mod arena;
pub(crate) mod backdrop;
pub(crate) mod boss;
pub(crate) mod hud;
pub(crate) mod touch;
pub(crate) mod trail;
pub(crate) mod world;

use crate::tuning::*;
use kinetix_app::menu::{MENU_FONT_SIZES, SIZE_HOME_TITLE};
use kinetix_core::config::LevelDef;
use macroquad::prelude::*;
use std::collections::BTreeSet;

use crate::vfx::{BADGE_FONT_SIZE_MAX, BADGE_FONT_SIZE_MIN};

/// Malus power-ups and error popups.
pub(crate) const MALUS_COLOR: [u8; 4] = [255, 65, 75, 255];

/// Bonus power-ups (popups and HUD toast).
pub(crate) const BONUS_COLOR: [u8; 4] = [30, 250, 165, 255];

/// Colour of the bars around the arena when the window is not 16:9.
pub(crate) const LETTERBOX_COLOR: Color = BLACK;

pub(crate) fn rgba(c: [u8; 4]) -> Color {
    Color::from_rgba(c[0], c[1], c[2], c[3])
}

/// Fits an arena of `arena_w` x `arena_h` into a `sw` x `sh` window, keeping the aspect ratio.
/// Returns the uniform scale and the offsets of the arena inside the window.
pub(crate) fn letterbox(sw: f32, sh: f32, arena_w: f32, arena_h: f32) -> (f32, f32, f32) {
    let scale = (sw / arena_w).min(sh / arena_h).max(f32::EPSILON);
    (
        scale,
        (sw - arena_w * scale) * 0.5,
        (sh - arena_h * scale) * 0.5,
    )
}

/// Computes arena scale and placement while reserving top/bottom bars on touch screens so controls never overlap gameplay.
pub(crate) fn in_game_letterbox(
    sw: f32,
    sh: f32,
    arena_w: f32,
    arena_h: f32,
    touch_mode: bool,
) -> (f32, f32, f32) {
    if !touch_mode {
        return letterbox(sw, sh, arena_w, arena_h);
    }
    let portrait = sh > sw;
    let reserve_top = if portrait { MOBILE_TOP_BAR_MIN_H } else { 0.0 };
    let reserve_bottom = if portrait {
        TOUCH_DECK_PORTRAIT_RESERVE_H
    } else {
        TOUCH_DECK_LANDSCAPE_RESERVE_H
    };
    let fit = |reserve_top: f32, side: f32| {
        let usable_h = (sh - reserve_top - reserve_bottom).max(120.0);
        let scale = ((sw - 2.0 * side) / arena_w)
            .min(usable_h / arena_h)
            .max(f32::EPSILON);
        let scaled_h = arena_h * scale;
        let ox = (sw - arena_w * scale) * 0.5;
        let lift = if portrait { 0.35 } else { 0.5 };
        let oy = reserve_top + (usable_h - scaled_h).max(0.0) * lift;
        (scale, ox, oy)
    };
    let layout = fit(reserve_top, 0.0);
    if portrait || layout.1 >= TOUCH_SIDE_MIN_W {
        return layout;
    }
    // A landscape window too narrow for side columns: make room for them or for a strip above
    // the arena, whichever leaves the larger arena.
    let sides = fit(0.0, TOUCH_SIDE_MIN_W);
    let strip = fit(TOUCH_STRIP_H, 0.0);
    if sides.0 > strip.0 {
        sides
    } else {
        strip
    }
}

/// Maps a window position (logical pixels) to arena coordinates.
pub(crate) fn screen_to_arena(mx: f32, my: f32, scale: f32, ox: f32, oy: f32) -> (f32, f32) {
    ((mx - ox) / scale, (my - oy) / scale)
}

/// Window rectangle expressed in arena units for an explicit scale and offset.
pub(crate) fn backdrop_rect_for_layout(sw: f32, sh: f32, scale: f32, ox: f32, oy: f32) -> Rect {
    Rect::new(-ox / scale, -oy / scale, sw / scale, sh / scale)
}

/// Window rectangle expressed in arena units: the arena extended symmetrically to the window aspect.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn backdrop_rect(sw: f32, sh: f32, arena_w: f32, arena_h: f32) -> Rect {
    let (scale, ox, oy) = letterbox(sw, sh, arena_w, arena_h);
    backdrop_rect_for_layout(sw, sh, scale, ox, oy)
}

/// Camera target of the backdrop pass: the centre of the backdrop rect, which is off the arena
/// centre when the arena is not centred in the window (touch layouts), plus the shake.
pub(crate) fn backdrop_camera_target(backdrop: Rect, shake: Vec2) -> Vec2 {
    vec2(backdrop.x + backdrop.w * 0.5, backdrop.y + backdrop.h * 0.5) + shake
}

/// Physical-pixel viewport rectangle of the arena for `Camera2D::viewport` (OpenGL bottom-up Y).
pub(crate) fn arena_viewport_for_screen(
    scale: f32,
    ox: f32,
    oy: f32,
    arena_w: f32,
    arena_h: f32,
    sh: f32,
    dpi: f32,
) -> (i32, i32, i32, i32) {
    let gl_y = (sh - (oy + arena_h * scale)).max(0.0);
    (
        (ox * dpi).round() as i32,
        (gl_y * dpi).round() as i32,
        (arena_w * scale * dpi).round() as i32,
        (arena_h * scale * dpi).round() as i32,
    )
}

/// Physical-pixel viewport rectangle of a centred arena for `Camera2D::viewport`.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn arena_viewport(
    scale: f32,
    ox: f32,
    oy: f32,
    arena_w: f32,
    arena_h: f32,
    dpi: f32,
) -> (i32, i32, i32, i32) {
    (
        (ox * dpi).round() as i32,
        (oy * dpi).round() as i32,
        (arena_w * scale * dpi).round() as i32,
        (arena_h * scale * dpi).round() as i32,
    )
}

/// Where the mouse is, in arena coordinates.
pub(crate) fn current_arena_pointer(arena_w: f32, arena_h: f32) -> Option<(f32, f32)> {
    let (mx, my) = mouse_position();
    let (scale, ox, oy) = letterbox(screen_width(), screen_height(), arena_w, arena_h);
    Some(screen_to_arena(mx, my, scale, ox, oy))
}

/// Fills the glyph atlas with every glyph and size the UI uses, before the first frame, so the
/// atlas is never grown (and its texture recreated) in the middle of a frame.
pub(crate) fn prewarm_font(
    font: &Font,
    raw_locales: &[&str],
    levels: &[LevelDef],
    titles: &[&str],
    extra_names: &[&str],
) {
    let mut chars: BTreeSet<char> = Font::ascii_character_list()
        .into_iter()
        .filter(|c| !c.is_control())
        .collect();
    let printable = |c: &char| !c.is_control();
    for raw in raw_locales {
        chars.extend(raw.chars().filter(printable));
    }
    for level in levels {
        chars.extend(level.name.chars().filter(printable));
    }
    for name in extra_names {
        chars.extend(name.chars().filter(printable));
    }
    let chars: Vec<char> = chars.into_iter().collect();

    // Glyphs are cached per physical pixel size (font size times the DPI scale, rounded up).
    let dpi = miniquad::window::dpi_scale();
    for size in full_charset_sizes(dpi) {
        font.populate_font_cache(&chars, size);
    }

    let title_chars: Vec<char> = titles
        .iter()
        .flat_map(|t| t.chars())
        .filter(printable)
        .collect::<BTreeSet<char>>()
        .into_iter()
        .collect();
    font.populate_font_cache(&title_chars, physical_font_size(SIZE_HOME_TITLE, dpi));
}

/// Glyph cache size of a font size at the given DPI scale (rounded up).
pub(crate) fn physical_font_size(size: u16, dpi: f32) -> u16 {
    (size as f32 * dpi).ceil() as u16
}

/// Physical glyph sizes preloaded for the full character set. The menu title size is not part of
/// it: the title is only a few characters, warmed separately.
pub(crate) fn full_charset_sizes(dpi: f32) -> BTreeSet<u16> {
    UI_FONT_SIZES
        .iter()
        .copied()
        .chain(BADGE_FONT_SIZE_MIN..=BADGE_FONT_SIZE_MAX)
        .chain(MENU_FONT_SIZES.iter().copied())
        .map(|size| physical_font_size(size, dpi))
        .collect()
}

/// Largest preloaded UI size in `min..=max` whose measured width fits `limit`; `min` when none
/// fits. Only preloaded sizes are tried, so fitting never grows the glyph atlas.
pub(crate) fn fit_preloaded(measure: impl Fn(u16) -> f32, max: u16, min: u16, limit: f32) -> u16 {
    UI_FONT_SIZES
        .iter()
        .rev()
        .copied()
        .filter(|size| (min..=max).contains(size))
        .find(|&size| measure(size) <= limit)
        .unwrap_or(min)
}

pub(crate) fn text_width(font: &Font, text: &str, size: u16) -> f32 {
    measure_text(text, Some(font), size, 1.0).width
}

pub(crate) fn fit_ui_size(font: &Font, text: &str, max: u16, min: u16, limit: f32) -> u16 {
    fit_preloaded(|size| text_width(font, text, size), max, min, limit)
}

/// Greedy word wrap to lines no wider than `limit`; a longer single word keeps its own line.
pub(crate) fn wrap_text(text: &str, limit: f32, measure: impl Fn(&str) -> f32) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for word in text.split_whitespace() {
        match lines.last_mut() {
            Some(line) if measure(&format!("{line} {word}")) <= limit => {
                line.push(' ');
                line.push_str(word);
            }
            _ => lines.push(word.to_owned()),
        }
    }
    lines
}

/// Text without the drop shadow, for text on opaque panels, where the shadow only blurs it.
pub(crate) fn txt_flat(font: &Font, text: &str, x: f32, y: f32, size: u16, color: Color) {
    draw_text_ex(
        text,
        x,
        y,
        TextParams {
            font: Some(font),
            font_size: size,
            color,
            ..Default::default()
        },
    );
}

pub(crate) fn txt_centered(font: &Font, text: &str, cx: f32, y: f32, size: u16, color: Color) {
    txt_flat(
        font,
        text,
        cx - text_width(font, text, size) * 0.5,
        y,
        size,
        color,
    );
}

/// Centred text enlarged by `scale` without rasterising a new glyph size.
pub(crate) fn txt_scaled(
    font: &Font,
    text: &str,
    cx: f32,
    y: f32,
    size: u16,
    scale: f32,
    color: Color,
) {
    let width = text_width(font, text, size) * scale;
    draw_text_ex(
        text,
        cx - width * 0.5,
        y,
        TextParams {
            font: Some(font),
            font_size: size,
            font_scale: scale,
            color,
            ..Default::default()
        },
    );
}

pub(crate) fn txt(font: &Font, text: &str, x: f32, y: f32, size: u16, color: Color) {
    draw_text_ex(
        text,
        x + 2.0,
        y + 2.0,
        TextParams {
            font: Some(font),
            font_size: size,
            color: Color::new(0.0, 0.0, 0.0, 0.65 * color.a),
            ..Default::default()
        },
    );
    draw_text_ex(
        text,
        x,
        y,
        TextParams {
            font: Some(font),
            font_size: size,
            color,
            ..Default::default()
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    const ARENA_W: f32 = 1920.0;

    const ARENA_H: f32 = 1080.0;

    const EPS: f32 = 1e-3;

    #[test]
    fn fitting_picks_only_preloaded_sizes() {
        let measure = |size: u16| f32::from(size) * 10.0;
        assert_eq!(fit_preloaded(measure, 48, 14, 1000.0), 48);
        assert_eq!(fit_preloaded(measure, 48, 14, 270.0), 26);
        assert_eq!(fit_preloaded(measure, 48, 14, 1.0), 14);
        for limit in [1.0, 100.0, 215.0, 333.0, 900.0] {
            assert!(UI_FONT_SIZES.contains(&fit_preloaded(measure, 48, 14, limit)));
        }
    }

    #[test]
    fn wrapping_keeps_every_word_within_the_limit() {
        let measure = |s: &str| s.len() as f32;
        assert_eq!(
            wrap_text("aa bb cc dddddddd", 5.0, measure),
            ["aa bb", "cc", "dddddddd"]
        );
        assert!(wrap_text("", 5.0, measure).is_empty());
    }

    #[test]
    fn a_landscape_window_keeps_room_for_the_hud() {
        // Close to 16:9: shrinking a little leaves side columns.
        let (_, ox, _) = in_game_letterbox(740.0, 420.0, ARENA_W, ARENA_H, true);
        assert!(ox >= TOUCH_SIDE_MIN_W - EPS);
        // Tablet: a strip above the arena costs less than side columns.
        let (_, ox, oy) = in_game_letterbox(1024.0, 768.0, ARENA_W, ARENA_H, true);
        assert!(ox < TOUCH_SIDE_MIN_W && oy >= TOUCH_STRIP_H - EPS);
    }

    #[test]
    fn letterbox_is_identity_at_native_size() {
        let (s, ox, oy) = letterbox(ARENA_W, ARENA_H, ARENA_W, ARENA_H);
        assert!((s - 1.0).abs() < EPS && ox.abs() < EPS && oy.abs() < EPS);
    }

    #[test]
    fn letterbox_pillarboxes_wide_windows() {
        let (s, ox, oy) = letterbox(2560.0, 1080.0, ARENA_W, ARENA_H);
        assert!((s - 1.0).abs() < EPS);
        assert!((ox - 320.0).abs() < EPS && oy.abs() < EPS);
    }

    #[test]
    fn letterbox_bars_on_tall_windows() {
        let (s, ox, oy) = letterbox(960.0, 960.0, ARENA_W, ARENA_H);
        assert!((s - 0.5).abs() < EPS);
        assert!(ox.abs() < EPS && (oy - 210.0).abs() < EPS);
    }

    #[test]
    fn backdrop_rect_equals_arena_at_16_9() {
        let r = backdrop_rect(1280.0, 720.0, ARENA_W, ARENA_H);
        assert!(r.x.abs() < 1e-3 && r.y.abs() < 1e-3);
        assert!((r.w - ARENA_W).abs() < 1e-2 && (r.h - ARENA_H).abs() < 1e-2);
    }

    #[test]
    fn backdrop_rect_extends_y_on_tall_windows() {
        let r = backdrop_rect(960.0, 960.0, ARENA_W, ARENA_H);
        assert!(r.x.abs() < 1e-3 && (r.w - ARENA_W).abs() < 1e-2);
        assert!(r.y < 0.0);
        assert!((r.y + r.h - (ARENA_H - r.y)).abs() < 1e-2);
    }

    #[test]
    fn backdrop_rect_extends_x_on_wide_windows() {
        let r = backdrop_rect(2560.0, 1080.0, ARENA_W, ARENA_H);
        assert!(r.y.abs() < 1e-3 && (r.h - ARENA_H).abs() < 1e-2);
        assert!(r.x < 0.0);
        assert!((r.x + r.w - (ARENA_W - r.x)).abs() < 1e-2);
    }

    #[test]
    fn the_backdrop_camera_shows_the_whole_window_when_the_arena_is_off_centre() {
        for (sw, sh) in [(390.0_f32, 844.0_f32), (844.0_f32, 390.0_f32)] {
            let (s, ox, oy) = in_game_letterbox(sw, sh, ARENA_W, ARENA_H, true);
            let rect = backdrop_rect_for_layout(sw, sh, s, ox, oy);
            let target = backdrop_camera_target(rect, Vec2::ZERO);
            assert!((target.x - rect.w * 0.5 - rect.x).abs() < EPS);
            assert!((target.y - rect.h * 0.5 - rect.y).abs() < EPS);
            assert!(
                (target.y - ARENA_H * 0.5).abs() > 1.0,
                "not the arena centre"
            );
            let shaken = backdrop_camera_target(rect, vec2(3.0, -2.0));
            assert_eq!(shaken - target, vec2(3.0, -2.0));
        }
    }

    #[test]
    fn screen_to_arena_maps_corners_and_center() {
        let (s, ox, oy) = letterbox(960.0, 960.0, ARENA_W, ARENA_H);
        let (x0, y0) = screen_to_arena(ox, oy, s, ox, oy);
        assert!(x0.abs() < EPS && y0.abs() < EPS);
        let (x1, y1) = screen_to_arena(480.0, 480.0, s, ox, oy);
        assert!((x1 - ARENA_W * 0.5).abs() < EPS && (y1 - ARENA_H * 0.5).abs() < EPS);
        let (x2, y2) = screen_to_arena(960.0 - ox, 960.0 - oy, s, ox, oy);
        assert!((x2 - ARENA_W).abs() < EPS && (y2 - ARENA_H).abs() < EPS);
    }

    #[test]
    fn viewport_is_in_physical_pixels() {
        let (s, ox, oy) = letterbox(1000.0, 1000.0, ARENA_W, ARENA_H);
        let (vx, vy, vw, vh) = arena_viewport(s, ox, oy, ARENA_W, ARENA_H, 2.0);
        assert_eq!(vx, 0);
        assert_eq!(vw, 2000);
        assert_eq!(vh, (1000.0f32 * 1080.0 / 1920.0 * 2.0).round() as i32);
        assert_eq!(
            vy,
            ((1000.0f32 - 1000.0 * 1080.0 / 1920.0) * 0.5 * 2.0).round() as i32
        );
    }

    #[test]
    fn in_game_letterbox_reserves_touch_margins_without_clipping_arena() {
        for (sw, sh) in [(390.0_f32, 844.0_f32), (844.0_f32, 390.0_f32)] {
            let (s, ox, oy) = in_game_letterbox(sw, sh, ARENA_W, ARENA_H, true);
            let arena_bottom = oy + ARENA_H * s;
            let min_reserve = if sh > sw {
                TOUCH_DECK_PORTRAIT_RESERVE_H
            } else {
                TOUCH_DECK_LANDSCAPE_RESERVE_H
            };
            assert!(ox >= -EPS && ox + ARENA_W * s <= sw + EPS);
            assert!(oy >= 0.0);
            assert!(sh - arena_bottom >= min_reserve - 1.0);
            let (_, gl_vy, _, gl_vh) =
                arena_viewport_for_screen(s, ox, oy, ARENA_W, ARENA_H, sh, 2.0);
            assert_eq!(gl_vy, ((sh - arena_bottom) * 2.0).round() as i32);
            assert_eq!(gl_vh, (ARENA_H * s * 2.0).round() as i32);
        }
    }

    #[test]
    fn the_title_glyph_size_is_not_preloaded_for_the_full_charset() {
        for dpi in [1.0, 1.25, 1.5, 2.0, 3.0] {
            let sizes = full_charset_sizes(dpi);
            assert!(!sizes.is_empty());
            assert!(
                !sizes.contains(&physical_font_size(SIZE_HOME_TITLE, dpi)),
                "title size at dpi {dpi}"
            );
        }
        assert!(!MENU_FONT_SIZES.contains(&SIZE_HOME_TITLE));
    }
}
