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

//! Ball trails: the classic ribbon and the cosmetic ones unlocked with medals.

use super::rgba;
use crate::tuning::*;
use crate::vfx::draw_ribbon_trail;
use kinetix_app::trails::{TrailDef, TrailStyle};
use macroquad::prelude::*;

/// The look of the trail of this frame.
pub(crate) struct TrailLook<'a> {
    pub(crate) def: &'a TrailDef,
    /// Seconds, for the moving colours.
    pub(crate) time: f32,
    /// Stops the movement of sparks and colours.
    pub(crate) still: bool,
}

/// Colour at `at` (0 = head of the trail, 1 = its end) along `colors`.
fn gradient(colors: &[[u8; 4]], at: f32) -> Color {
    let last = colors.len().saturating_sub(1);
    let scaled = at.clamp(0.0, 1.0) * last as f32;
    let low = (scaled.floor() as usize).min(last);
    let high = (low + 1).min(last);
    let (a, b) = (rgba(colors[low]), rgba(colors[high]));
    let t = scaled - low as f32;
    let mix = |x: f32, y: f32| x + (y - x) * t;
    Color::new(mix(a.r, b.r), mix(a.g, b.g), mix(a.b, b.b), mix(a.a, b.a))
}

/// A fixed pseudo random value in -1..1 for a point of the trail.
fn jitter(seed: usize) -> f32 {
    let x = (seed as f32 * TRAIL_JITTER_STEP).sin() * TRAIL_JITTER_SCALE;
    (x - x.floor()) * 2.0 - 1.0
}

/// Fills one tapered segment.
fn segment(from: Vec2, to: Vec2, r_from: f32, r_to: f32, color: Color) {
    let normal = (to - from).perp().normalize_or_zero();
    let (a, b) = (from + normal * r_from, from - normal * r_from);
    let (c, d) = (to + normal * r_to, to - normal * r_to);
    draw_triangle(a, b, c, color);
    draw_triangle(b, d, c, color);
}

/// Draws the trail behind a ball of radius `radius`; `points` run from the oldest to the ball.
/// A trail without colours is the classic ribbon in the colour of the theme.
pub(crate) fn draw_trail(points: &[(f32, f32)], radius: f32, theme_glow: Color, look: &TrailLook) {
    let def = look.def;
    if def.colors.is_empty() {
        draw_ribbon_trail(points, radius, theme_glow);
        return;
    }
    let n = points.len();
    if n < 2 {
        return;
    }
    let shift = if look.still { 0.0 } else { look.time };
    for i in 0..n - 1 {
        let from = Vec2::from(points[i]);
        let to = Vec2::from(points[i + 1]);
        // 0 at the oldest point, 1 at the ball.
        let t1 = i as f32 / n as f32;
        let t2 = (i + 1) as f32 / n as f32;
        let mut color = match def.style {
            TrailStyle::Prism => {
                let band = (i + (shift * TRAIL_PRISM_SPEED) as usize) % def.colors.len();
                rgba(def.colors[band])
            }
            _ => gradient(&def.colors, 1.0 - t2),
        };
        color.a *= t2 * TRAIL_ALPHA;
        match def.style {
            TrailStyle::Ribbon | TrailStyle::Prism => {
                let width = TRAIL_WIDTH * radius;
                segment(from, to, width * t1, width * t2, color);
            }
            TrailStyle::Comet => {
                let width = TRAIL_COMET_WIDTH * radius;
                segment(from, to, width * t1 * t1, width * t2 * t2, color);
                let core = Color::new(1.0, 1.0, 1.0, color.a);
                segment(
                    from,
                    to,
                    radius * TRAIL_COMET_CORE * t1,
                    radius * TRAIL_COMET_CORE * t2,
                    core,
                );
            }
            TrailStyle::Sparks => {
                // The points move along the trail, so a spark keeps its place on the path.
                let seed = i + (shift * TRAIL_SPARK_SPEED) as usize;
                color.a = (color.a * 1.6).min(1.0);
                for k in 0..TRAIL_SPARKS_PER_POINT {
                    let offset = vec2(jitter(seed * 3 + k), jitter(seed * 7 + k + 1));
                    let at = to + offset * radius * TRAIL_SPARK_SPREAD * (1.2 - t2);
                    draw_circle(at.x, at.y, radius * TRAIL_SPARK_SIZE * t2.sqrt(), color);
                }
            }
        }
    }
}
