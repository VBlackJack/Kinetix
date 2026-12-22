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

//! Short-lived visual effects and toasts: their data, drawing and text.

use crate::render::{rgba, txt, MALUS_COLOR};
use crate::session::LibraryOutcome;
use crate::tuning::*;
use crate::vfx::DebrisShard;
use kinetix_core::config::ThemeDef;
use kinetix_core::i18n::I18nCatalog;
use kinetix_core::level_code::LevelCodeError;
use macroquad::prelude::*;

pub(crate) struct Particle {
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) vx: f32,
    pub(crate) vy: f32,
    pub(crate) size: f32,
    pub(crate) life: f32,
    pub(crate) max_life: f32,
    pub(crate) color: Color,
    pub(crate) gravity: f32,
}

pub(crate) struct Shockwave {
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) radius: f32,
    pub(crate) max_radius: f32,
    pub(crate) life: f32,
    pub(crate) max_life: f32,
    pub(crate) color: Color,
}

pub(crate) struct LightningArc {
    pub(crate) from: (f32, f32),
    pub(crate) to: (f32, f32),
    pub(crate) life: f32,
}

pub(crate) struct FloatingPopup {
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) text: String,
    pub(crate) life: f32,
    pub(crate) color: Color,
}

pub(crate) fn error_popup(i18n: &I18nCatalog, err: &LevelCodeError) -> FloatingPopup {
    FloatingPopup {
        x: POPUP_X,
        y: POPUP_Y,
        text: i18n.t(err.i18n_key()).to_string(),
        life: POPUP_LIFE_SEC,
        color: rgba(MALUS_COLOR),
    }
}

/// Shows the toast that follows a library change (nothing for a change that did not happen).
pub(crate) fn push_library_toast(
    popups: &mut Vec<FloatingPopup>,
    i18n: &I18nCatalog,
    theme: &ThemeDef,
    outcome: &LibraryOutcome,
) {
    let Some(key) = outcome.toast_key() else {
        return;
    };
    let color = if outcome.is_failure() {
        MALUS_COLOR
    } else {
        theme.text_accent
    };
    popups.push(FloatingPopup {
        x: POPUP_X,
        y: POPUP_Y,
        text: i18n.t(key).to_string(),
        life: POPUP_LIFE_SEC,
        color: rgba(color),
    });
}

pub(crate) fn rand_in(range: (f32, f32)) -> f32 {
    rand::gen_range(range.0, range.1)
}

/// Text of a brick score popup: the points, plus the combo multiplier when it exceeds 1.
pub(crate) fn format_score_popup(points: u64, multiplier: u32) -> String {
    if multiplier > POPUP_MULTIPLIER_HIDDEN_MAX {
        format!(
            "{POPUP_POINTS_PREFIX}{points}{POPUP_MULTIPLIER_OPEN}{multiplier}{POPUP_MULTIPLIER_CLOSE}"
        )
    } else {
        format!("{POPUP_POINTS_PREFIX}{points}")
    }
}

pub(crate) fn draw_additive_fx(
    particles: &[Particle],
    shards: &[DebrisShard],
    shockwaves: &[Shockwave],
    arcs: &[LightningArc],
    theme: &ThemeDef,
) {
    for p in particles {
        let alpha = (p.life / p.max_life).clamp(0.0, 1.0);
        let c = Color::new(p.color.r, p.color.g, p.color.b, alpha * 0.88);
        let tail_x = p.x - p.vx * 0.03;
        let tail_y = p.y - p.vy * 0.03;
        draw_line(p.x, p.y, tail_x, tail_y, p.size * 0.8, c);
        draw_circle(p.x, p.y, p.size * 0.45, WHITE);
    }

    for s in shards {
        let alpha = (s.life / s.max_life).clamp(0.0, 1.0);
        let c = Color::new(s.color.r, s.color.g, s.color.b, alpha * 0.78);
        draw_poly(s.x, s.y, 4, s.w * 0.65, s.angle.to_degrees(), c);
    }

    for s in shockwaves {
        let alpha = (s.life / s.max_life).clamp(0.0, 1.0);
        let c = Color::new(s.color.r, s.color.g, s.color.b, alpha * 0.88);
        draw_circle_lines(s.x, s.y, s.radius, 5.5, c);
        draw_circle_lines(
            s.x,
            s.y,
            s.radius * 0.92,
            2.0,
            Color::new(1.0, 1.0, 1.0, alpha * 0.65),
        );
    }

    let bolt_col = rgba(theme.lightning_color);
    for arc in arcs {
        let (x1, y1) = arc.from;
        let (x2, y2) = arc.to;
        let mut prev = (x1, y1);
        for seg in 1..=LIGHTNING_SEGMENTS {
            let t = seg as f32 / LIGHTNING_SEGMENTS as f32;
            let jitter = if seg < LIGHTNING_SEGMENTS {
                LIGHTNING_JITTER
            } else {
                0.0
            };
            let nx = x1 + (x2 - x1) * t + rand::gen_range(-jitter, jitter);
            let ny = y1 + (y2 - y1) * t + rand::gen_range(-jitter, jitter);
            draw_line(
                prev.0,
                prev.1,
                nx,
                ny,
                8.0,
                Color::new(bolt_col.r, bolt_col.g, bolt_col.b, 0.38),
            );
            draw_line(prev.0, prev.1, nx, ny, 2.8, WHITE);
            prev = (nx, ny);
        }
    }
}

pub(crate) fn draw_popups(popups: &[FloatingPopup], font: &Font) {
    for pop in popups {
        let alpha = (pop.life / POPUP_FADE_REF_SEC).clamp(0.0, 1.0);
        let c = Color::new(pop.color.r, pop.color.g, pop.color.b, alpha);
        txt(font, &pop.text, pop.x, pop.y, POPUP_FONT_SIZE, c);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kinetix_app::frame_budget::take_budget;

    #[test]
    fn per_frame_effect_caps_leave_normal_play_untouched() {
        // A normal frame destroys one or two bricks; the caps only bite on bursts.
        const NORMAL_HITS_PER_FRAME: u32 = 2;
        const BURST_EXTRA_HITS: u32 = 10;
        const { assert!(MAX_BRICK_SFX_PER_FRAME >= NORMAL_HITS_PER_FRAME) };
        const { assert!(MAX_BRICK_WARP_PER_FRAME >= NORMAL_HITS_PER_FRAME) };
        const { assert!(FINE_BRICK_PARTICLES_HIT < BRICK_PARTICLES_HIT) };
        const { assert!(FINE_BRICK_PARTICLES_DESTROYED < BRICK_PARTICLES_DESTROYED) };

        // Same per-hit sequence as the event loop, for a burst larger than both caps.
        let burst = MAX_BRICK_SFX_PER_FRAME.max(MAX_BRICK_WARP_PER_FRAME) + BURST_EXTRA_HITS;
        let mut sfx_budget = MAX_BRICK_SFX_PER_FRAME;
        let mut warp_budget = MAX_BRICK_WARP_PER_FRAME;
        let mut sounds = 0;
        let mut impulses = 0;
        for _ in 0..burst {
            if take_budget(&mut sfx_budget) {
                sounds += 1;
            }
            if take_budget(&mut warp_budget) {
                impulses += 1;
            }
        }
        assert_eq!(sounds, MAX_BRICK_SFX_PER_FRAME);
        assert_eq!(impulses, MAX_BRICK_WARP_PER_FRAME);

        // A single hit per frame always passes, frame after frame.
        for _ in 0..burst {
            let mut sfx_budget = MAX_BRICK_SFX_PER_FRAME;
            let mut warp_budget = MAX_BRICK_WARP_PER_FRAME;
            assert!(take_budget(&mut sfx_budget));
            assert!(take_budget(&mut warp_budget));
        }
    }

    #[test]
    fn score_popup_shows_multiplier_only_above_one() {
        assert_eq!(format_score_popup(150, 1), "+150");
        assert_eq!(format_score_popup(300, 2), "+300 (x2)");
    }
}
