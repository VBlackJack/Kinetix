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

//! Menu shapes built from triangles that never overlap, so translucent colours stay even.

use macroquad::prelude::*;

use super::widgets::{MedalKind, UiRect};

/// Straight segments of one rounded corner.
const CORNER_SEGMENTS: usize = 8;

/// Outline of a rounded rectangle, clockwise. The point count does not depend on the size, so two
/// outlines can be joined into a ring.
fn outline(r: UiRect, radius: f32) -> Vec<Vec2> {
    let radius = radius.clamp(0.0, r.w.min(r.h) * 0.5);
    let corners = [
        (r.x + r.w - radius, r.y + radius, -90.0_f32),
        (r.x + r.w - radius, r.y + r.h - radius, 0.0),
        (r.x + radius, r.y + r.h - radius, 90.0),
        (r.x + radius, r.y + radius, 180.0),
    ];
    let mut points = Vec::with_capacity(corners.len() * (CORNER_SEGMENTS + 1));
    for (cx, cy, start) in corners {
        for i in 0..=CORNER_SEGMENTS {
            let angle = (start + 90.0 * i as f32 / CORNER_SEGMENTS as f32).to_radians();
            points.push(vec2(cx + radius * angle.cos(), cy + radius * angle.sin()));
        }
    }
    points
}

/// Fills a polygon that is convex, or star shaped around `centre`.
fn fan(centre: Vec2, points: &[Vec2], color: Color) {
    for (i, &a) in points.iter().enumerate() {
        let b = points[(i + 1) % points.len()];
        draw_triangle(centre, a, b, color);
    }
}

pub(super) fn fill_rounded(r: UiRect, radius: f32, color: Color) {
    let centre = vec2(r.x + r.w * 0.5, r.y + r.h * 0.5);
    fan(centre, &outline(r, radius), color);
}

/// A frame of `width` inside the edge of `r`.
pub(super) fn stroke_rounded(r: UiRect, radius: f32, width: f32, color: Color) {
    let inner = UiRect::new(
        r.x + width,
        r.y + width,
        r.w - 2.0 * width,
        r.h - 2.0 * width,
    );
    let (a, b) = (outline(r, radius), outline(inner, radius - width));
    for i in 0..a.len() {
        let j = (i + 1) % a.len();
        draw_triangle(a[i], a[j], b[j], color);
        draw_triangle(a[i], b[j], b[i], color);
    }
}

/// A filled, framed box.
pub(super) fn framed(r: UiRect, radius: f32, width: f32, fill: Color, frame: Color) {
    stroke_rounded(r, radius, width, frame);
    let inner = UiRect::new(
        r.x + width,
        r.y + width,
        r.w - 2.0 * width,
        r.h - 2.0 * width,
    );
    fill_rounded(inner, radius - width, fill);
}

/// A rectangle shading from `top` to `bottom`.
pub(super) fn vertical_gradient(r: UiRect, top: Color, bottom: Color) {
    let vertex = |x: f32, y: f32, color: Color| Vertex::new(x, y, 0.0, 0.0, 0.0, color);
    draw_mesh(&Mesh {
        vertices: vec![
            vertex(r.x, r.y, top),
            vertex(r.x + r.w, r.y, top),
            vertex(r.x + r.w, r.y + r.h, bottom),
            vertex(r.x, r.y + r.h, bottom),
        ],
        indices: vec![0, 1, 2, 0, 2, 3],
        texture: None,
    });
}

/// A rect shading from `left` to `right`.
pub(super) fn horizontal_gradient(r: UiRect, left: Color, right: Color) {
    let vertex = |x: f32, y: f32, color: Color| Vertex::new(x, y, 0.0, 0.0, 0.0, color);
    draw_mesh(&Mesh {
        vertices: vec![
            vertex(r.x, r.y, left),
            vertex(r.x + r.w, r.y, right),
            vertex(r.x + r.w, r.y + r.h, right),
            vertex(r.x, r.y + r.h, left),
        ],
        indices: vec![0, 1, 2, 0, 2, 3],
        texture: None,
    });
}

/// A progress bar.
pub(super) fn bar(r: UiRect, frac: f32, track: Color, fill: Color) {
    fill_rounded(r, r.h * 0.5, track);
    let frac = frac.clamp(0.0, 1.0);
    if frac > 0.0 {
        let w = (r.w * frac).max(r.h);
        fill_rounded(UiRect::new(r.x, r.y, w, r.h), r.h * 0.5, fill);
    }
}

/// Gold of an earned medal and grey of a missing one, as on the end-of-sector card.
const MEDAL_GOLD: [u8; 4] = [255, 205, 70, 255];
const MEDAL_GREY: [u8; 4] = [95, 102, 130, 255];
/// Dark face of the medal, which keeps it readable on any background.
const MEDAL_FACE: [u8; 4] = [10, 12, 26, 242];
const MEDAL_FACE_SHARE: f32 = 0.84;
const MEDAL_STROKE: f32 = 0.22;
const MEDAL_SIDES: u8 = 28;

/// A medal of diameter `size` with the symbol of the end card: a check mark for a cleared sector,
/// a diamond for a flawless one, a bolt for a fast one.
pub(super) fn medal(kind: MedalKind, cx: f32, cy: f32, size: f32, earned: bool, alpha: f32) {
    let tint = |c: [u8; 4]| Color::from_rgba(c[0], c[1], c[2], (f32::from(c[3]) * alpha) as u8);
    let ink = tint(if earned { MEDAL_GOLD } else { MEDAL_GREY });
    let r = size * 0.5;
    draw_poly(cx, cy, MEDAL_SIDES, r, 0.0, ink);
    draw_poly(
        cx,
        cy,
        MEDAL_SIDES,
        r * MEDAL_FACE_SHARE,
        0.0,
        tint(MEDAL_FACE),
    );
    let p = |x: f32, y: f32| vec2(cx + x * r, cy + y * r);
    match kind {
        MedalKind::Cleared => {
            let stroke = r * MEDAL_STROKE;
            let line = |a: Vec2, b: Vec2| draw_line(a.x, a.y, b.x, b.y, stroke, ink);
            line(p(-0.48, 0.0), p(-0.1, 0.36));
            line(p(-0.1, 0.36), p(0.5, -0.32));
        }
        MedalKind::Flawless => {
            draw_triangle(p(-0.5, 0.0), p(0.0, -0.6), p(0.5, 0.0), ink);
            draw_triangle(p(-0.5, 0.0), p(0.0, 0.6), p(0.5, 0.0), ink);
        }
        MedalKind::Fast => {
            draw_triangle(p(0.22, -0.66), p(-0.42, 0.12), p(0.08, 0.12), ink);
            draw_triangle(p(-0.22, 0.66), p(0.42, -0.12), p(-0.08, -0.12), ink);
        }
    }
}

/// A padlock of height `size` centred on the point.
pub(super) fn lock(cx: f32, cy: f32, size: f32, color: Color, hole: Color) {
    let body = UiRect::new(cx - size * 0.38, cy - size * 0.08, size * 0.76, size * 0.56);
    let thickness = size * 0.12;
    let radius = size * 0.24;
    let top = cy - size * 0.24;
    let steps = 12;
    let point = |i: usize, r: f32| {
        let angle = std::f32::consts::PI * (1.0 + i as f32 / steps as f32);
        vec2(cx + r * angle.cos(), top + r * angle.sin())
    };
    for i in 0..steps {
        let (a, b) = (point(i, radius), point(i + 1, radius));
        let (c, d) = (
            point(i, radius - thickness),
            point(i + 1, radius - thickness),
        );
        draw_triangle(a, b, d, color);
        draw_triangle(a, d, c, color);
    }
    for x in [cx - radius, cx + radius - thickness] {
        draw_rectangle(x, top, thickness, body.y - top, color);
    }
    fill_rounded(body, size * 0.1, color);
    draw_circle(cx, body.y + body.h * 0.45, size * 0.08, hole);
}

/// A boss marker: a crown.
pub(super) fn crown(cx: f32, cy: f32, size: f32, color: Color) {
    let at = |x: f32, y: f32| vec2(cx + x * size, cy + y * size);
    let base_y = 0.16;
    for [a, b, c] in [
        [at(-0.5, -0.30), at(-0.18, base_y), at(-0.5, base_y)],
        [at(0.0, -0.42), at(0.24, base_y), at(-0.24, base_y)],
        [at(0.5, -0.30), at(0.5, base_y), at(0.18, base_y)],
    ] {
        draw_triangle(a, b, c, color);
    }
    draw_rectangle(
        cx - 0.5 * size,
        cy + base_y * size,
        size,
        0.22 * size,
        color,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    const TUNING: &str = include_str!("../tuning.rs");

    #[test]
    fn the_medal_colours_are_those_of_the_end_card() {
        for (name, [r, g, b, a]) in [
            ("MEDAL_GOLD_COLOR", MEDAL_GOLD),
            ("MEDAL_MISSING_COLOR", MEDAL_GREY),
        ] {
            let line = format!("pub const {name}: [u8; 4] = [{r}, {g}, {b}, {a}];");
            assert!(TUNING.contains(&line), "{line}");
        }
    }
}
