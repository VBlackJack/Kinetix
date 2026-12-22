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

//! The boss: a silhouette per world inside its hitbox (or the world sprite), its name and its
//! health bar.

use super::world::BossShape;
use super::{rgba, txt};
use crate::tuning::*;
use crate::vfx::{draw_rounded_rect, fit_font_size};
use kinetix_core::config::ThemeDef;
use kinetix_core::physics::{BossEntity, BOSS_SOLID_PRESENCE};
use macroquad::prelude::*;

/// How solid the boss is and how close it is to attacking, both in 0..=1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct BossStance {
    pub(crate) presence: f32,
    pub(crate) telegraph: f32,
}

/// Single place that reads the stance from the engine.
pub(crate) fn boss_stance(boss: &BossEntity) -> BossStance {
    BossStance {
        presence: boss.presence.clamp(0.0, 1.0),
        telegraph: boss.telegraph.clamp(0.0, 1.0),
    }
}

/// Opacity of the body: a boss that cannot be hit looks clearly ghostly.
fn body_alpha(presence: f32) -> f32 {
    let alpha = BOSS_MIN_ALPHA + (1.0 - BOSS_MIN_ALPHA) * presence;
    if presence < BOSS_SOLID_PRESENCE {
        alpha * BOSS_GHOST_ALPHA_SCALE
    } else {
        alpha
    }
}

/// Name shown above the health bar: the level name without its "[...]" tag, or `fallback` for a
/// board whose name carries no tag (library and editor boards).
pub(crate) fn boss_display_name<'a>(level_name: &'a str, fallback: &'a str) -> &'a str {
    match level_name.split_once('[') {
        Some((name, _)) if !name.trim().is_empty() => name.trim(),
        _ => fallback,
    }
}

/// Points of a silhouette given in hitbox fractions.
fn points(area: Rect, fractions: &[(f32, f32)]) -> Vec<Vec2> {
    fractions
        .iter()
        .map(|&(x, y)| vec2(area.x + area.w * x, area.y + area.h * y))
        .collect()
}

/// Fills a polygon star shaped around its centroid, then outlines it.
fn polygon(area: Rect, fractions: &[(f32, f32)], fill: Color, edge: Color) {
    let pts = points(area, fractions);
    let centre = pts.iter().fold(Vec2::ZERO, |sum, &p| sum + p) / pts.len() as f32;
    for i in 0..pts.len() {
        draw_triangle(centre, pts[i], pts[(i + 1) % pts.len()], fill);
    }
    for i in 0..pts.len() {
        let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
        draw_line(a.x, a.y, b.x, b.y, BOSS_EDGE_W, edge);
    }
}

fn shade(c: Color, factor: f32) -> Color {
    Color::new(c.r * factor, c.g * factor, c.b * factor, c.a)
}

fn faded(c: Color, alpha: f32) -> Color {
    Color::new(c.r, c.g, c.b, c.a * alpha)
}

struct Palette {
    hull: Color,
    plate: Color,
    edge: Color,
    core: Color,
    detail: Color,
}

fn silhouette(shape: BossShape, r: Rect, p: &Palette, time: f32) {
    let c = vec2(r.x + r.w * 0.5, r.y + r.h * 0.5);
    let at = |fx: f32, fy: f32| vec2(r.x + r.w * fx, r.y + r.h * fy);
    let line = |a: (f32, f32), b: (f32, f32), w: f32, col: Color| {
        let (a, b) = (at(a.0, a.1), at(b.0, b.1));
        draw_line(a.x, a.y, b.x, b.y, w, col);
    };
    let eye = |fx: f32, fy: f32, radius: f32| {
        let q = at(fx, fy);
        draw_circle(q.x, q.y, radius * 1.7, faded(p.core, 0.35));
        draw_circle(q.x, q.y, radius, p.core);
        draw_circle(q.x, q.y, radius * 0.45, WHITE);
    };
    match shape {
        // Armoured gatekeeper: winged hull with a central visor.
        BossShape::Warden => {
            polygon(
                r,
                &[
                    (0.0, 0.1),
                    (0.2, 0.0),
                    (0.8, 0.0),
                    (1.0, 0.1),
                    (0.92, 0.75),
                    (0.7, 1.0),
                    (0.3, 1.0),
                    (0.08, 0.75),
                ],
                p.hull,
                p.edge,
            );
            polygon(
                r,
                &[(0.3, 0.18), (0.7, 0.18), (0.62, 0.8), (0.38, 0.8)],
                p.plate,
                p.edge,
            );
            line((0.38, 0.45), (0.62, 0.45), 6.0, p.core);
            eye(0.14, 0.4, 6.0);
            eye(0.86, 0.4, 6.0);
        }
        // Hologram cage: open lattice around a floating core.
        BossShape::Lattice => {
            polygon(
                r,
                &[
                    (0.0, 0.5),
                    (0.14, 0.0),
                    (0.86, 0.0),
                    (1.0, 0.5),
                    (0.86, 1.0),
                    (0.14, 1.0),
                ],
                faded(p.hull, 0.35),
                p.edge,
            );
            for i in 0..6 {
                let x = 0.14 + i as f32 * 0.12;
                line((x, 0.0), (x + 0.12, 1.0), 1.6, faded(p.detail, 0.8));
                line((x + 0.12, 0.0), (x, 1.0), 1.6, faded(p.detail, 0.8));
            }
            let spin = (time * 2.0).sin() * 3.0;
            draw_poly(c.x, c.y, 6, 20.0 + spin, time * 40.0, p.plate);
            eye(0.5, 0.5, 8.0);
        }
        // Forge anvil: heavy head, narrow waist, broad foot and rivets.
        BossShape::Anvil => {
            polygon(
                r,
                &[
                    (0.0, 0.0),
                    (1.0, 0.0),
                    (1.0, 0.45),
                    (0.78, 0.56),
                    (0.22, 0.56),
                    (0.0, 0.45),
                ],
                p.hull,
                p.edge,
            );
            polygon(
                r,
                &[(0.26, 0.56), (0.74, 0.56), (0.86, 1.0), (0.14, 1.0)],
                p.plate,
                p.edge,
            );
            for i in 0..7 {
                let q = at(0.08 + i as f32 * 0.14, 0.14);
                draw_circle(q.x, q.y, 3.0, p.detail);
            }
            draw_rectangle(r.x + r.w * 0.36, r.y + r.h * 0.68, r.w * 0.28, 7.0, p.core);
        }
        // Glacier: jagged ice spikes over a frozen slab.
        BossShape::Glacier => {
            polygon(
                r,
                &[
                    (0.0, 0.3),
                    (0.1, 0.0),
                    (0.2, 0.3),
                    (0.33, 0.02),
                    (0.42, 0.3),
                    (0.5, 0.0),
                    (0.58, 0.3),
                    (0.67, 0.02),
                    (0.8, 0.3),
                    (0.9, 0.0),
                    (1.0, 0.3),
                    (0.9, 1.0),
                    (0.1, 1.0),
                ],
                p.hull,
                p.edge,
            );
            polygon(
                r,
                &[(0.18, 0.42), (0.82, 0.42), (0.74, 0.86), (0.26, 0.86)],
                p.plate,
                p.detail,
            );
            line((0.24, 0.8), (0.34, 0.48), 3.0, p.detail);
            eye(0.42, 0.64, 6.0);
            eye(0.58, 0.64, 6.0);
        }
        // Solar titan: a sun core between two horned plates.
        BossShape::Titan => {
            polygon(
                r,
                &[
                    (0.0, 0.0),
                    (0.16, 0.34),
                    (0.36, 0.16),
                    (0.64, 0.16),
                    (0.84, 0.34),
                    (1.0, 0.0),
                    (0.94, 0.8),
                    (0.66, 1.0),
                    (0.34, 1.0),
                    (0.06, 0.8),
                ],
                p.hull,
                p.edge,
            );
            let flare = 19.0 + (time * 5.0).sin() * 3.0;
            draw_circle(c.x, c.y + 3.0, flare, p.plate);
            eye(0.5, 0.56, 10.0);
            for x in [0.16, 0.26, 0.74, 0.84] {
                line((x, 0.5), (x, 0.82), 3.0, p.core);
            }
        }
        // Prism: a long cut gem with facet edges.
        BossShape::Prism => {
            let outline = [
                (0.0, 0.5),
                (0.18, 0.0),
                (0.82, 0.0),
                (1.0, 0.5),
                (0.82, 1.0),
                (0.18, 1.0),
            ];
            polygon(r, &outline, p.hull, p.edge);
            polygon(
                r,
                &[
                    (0.2, 0.5),
                    (0.34, 0.2),
                    (0.66, 0.2),
                    (0.8, 0.5),
                    (0.66, 0.8),
                    (0.34, 0.8),
                ],
                p.plate,
                p.detail,
            );
            for (a, b) in [
                ((0.18, 0.0), (0.34, 0.2)),
                ((0.82, 0.0), (0.66, 0.2)),
                ((1.0, 0.5), (0.8, 0.5)),
                ((0.82, 1.0), (0.66, 0.8)),
                ((0.18, 1.0), (0.34, 0.8)),
                ((0.0, 0.5), (0.2, 0.5)),
            ] {
                line(a, b, 2.0, p.detail);
            }
            eye(0.5, 0.5, 8.0);
        }
        // Sunset cruiser: swept wings and horizon louvres.
        BossShape::Horizon => {
            polygon(
                r,
                &[
                    (0.0, 1.0),
                    (0.16, 0.2),
                    (0.34, 0.0),
                    (0.66, 0.0),
                    (0.84, 0.2),
                    (1.0, 1.0),
                    (0.72, 0.8),
                    (0.28, 0.8),
                ],
                p.hull,
                p.edge,
            );
            for (i, height) in [3.0, 4.0, 5.0].iter().enumerate() {
                let y = r.y + r.h * (0.3 + i as f32 * 0.16);
                draw_rectangle(r.x + r.w * 0.3, y, r.w * 0.4, *height, p.core);
            }
            eye(0.2, 0.62, 5.0);
            eye(0.8, 0.62, 5.0);
        }
        // Arcade invader: blocky sprite on a coarse pixel grid.
        BossShape::Invader => {
            const ROWS: [&str; 6] = [
                "..#...........#..",
                "...#.........#...",
                "..#############..",
                "###..#######..###",
                "#################",
                "#.##.........##.#",
            ];
            let cell = vec2(r.w / ROWS[0].len() as f32, r.h / ROWS.len() as f32);
            for (row, cells) in ROWS.iter().enumerate() {
                for (col, ch) in cells.chars().enumerate() {
                    if ch == '#' {
                        let x = r.x + col as f32 * cell.x;
                        let y = r.y + row as f32 * cell.y;
                        draw_rectangle(x, y, cell.x + 0.5, cell.y + 0.5, p.hull);
                    }
                }
            }
            for col in [4.0, 11.0] {
                let x = r.x + col * cell.x;
                draw_rectangle(x, r.y + cell.y * 3.0, cell.x * 2.0, cell.y, p.core);
            }
        }
    }
}

pub(crate) struct BossView<'a> {
    pub(crate) boss: &'a BossEntity,
    pub(crate) shape: BossShape,
    pub(crate) sprite: Option<&'a Texture2D>,
    pub(crate) name: &'a str,
    pub(crate) theme: &'a ThemeDef,
    pub(crate) font: &'a Font,
    pub(crate) time: f32,
}

pub(crate) fn draw_boss(view: &BossView) {
    let BossView {
        boss,
        shape,
        sprite,
        name,
        theme,
        font,
        time,
    } = *view;
    let stance = boss_stance(boss);
    let alpha = body_alpha(stance.presence);
    // The body brightens as a volley gets close.
    let flash = boss.hit_flash.max(BOSS_TELEGRAPH_FLASH * stance.telegraph);
    let lit = |c: Color| {
        Color::new(
            (c.r + flash).min(1.0),
            (c.g + flash).min(1.0),
            (c.b + flash).min(1.0),
            c.a * alpha,
        )
    };
    let accent = rgba(theme.paddle_accent);
    let area = Rect::new(boss.x, boss.y, boss.w, boss.h);

    // Warning halo while an attack is announced.
    if stance.telegraph > 0.0 {
        let grow = BOSS_TELEGRAPH_GROW * stance.telegraph;
        draw_rounded_rect(
            area.x - grow,
            area.y - grow,
            area.w + grow * 2.0,
            area.h + grow * 2.0,
            grow + 8.0,
            faded(rgba(theme.fireball_glow), 0.5 * stance.telegraph),
        );
    }

    match sprite {
        Some(texture) => draw_texture_ex(
            texture,
            area.x,
            area.y,
            lit(WHITE),
            DrawTextureParams {
                dest_size: Some(vec2(area.w, area.h)),
                ..Default::default()
            },
        ),
        None => {
            let palette = Palette {
                hull: lit(shade(accent, 0.72)),
                plate: lit(shade(accent, 0.3)),
                edge: lit(rgba(theme.border_color)),
                core: lit(rgba(theme.fireball_glow)),
                detail: faded(WHITE, 0.75 * alpha),
            };
            silhouette(shape, area, &palette, time);
        }
    }

    // Health bar with a mark at each quarter.
    let bar = Rect::new(area.x, area.y - BOSS_BAR_GAP, area.w, BOSS_BAR_H);
    draw_rectangle(
        bar.x - 2.0,
        bar.y - 2.0,
        bar.w + 4.0,
        bar.h + 4.0,
        rgba(BOSS_BAR_BG_COLOR),
    );
    let ratio = boss.hp as f32 / boss.max_hp.max(1) as f32;
    draw_rectangle(bar.x, bar.y, bar.w * ratio, bar.h, lit(accent));
    for quarter in 1..4 {
        let x = bar.x + bar.w * quarter as f32 * 0.25;
        draw_line(x, bar.y - 3.0, x, bar.y + bar.h + 3.0, 3.0, WHITE);
    }

    let size = fit_font_size(
        |s| measure_text(name, Some(font), s, 1.0).width,
        BOSS_NAME_SIZE,
        BOSS_NAME_SIZE_MIN,
        boss.w,
    );
    let width = measure_text(name, Some(font), size, 1.0).width;
    txt(
        font,
        name,
        area.x + (area.w - width) * 0.5,
        bar.y - BOSS_NAME_GAP,
        size,
        WHITE,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::text_width;
    use crate::{RAW_FONT, RAW_LEVELS};
    use kinetix_core::config::LevelPack;

    #[test]
    fn a_boss_that_cannot_be_hit_looks_ghostly() {
        let solid = body_alpha(BOSS_SOLID_PRESENCE);
        assert!(body_alpha(1.0) > 0.99 && body_alpha(BOSS_SOLID_PRESENCE - 0.01) < solid * 0.7);
        assert!(body_alpha(0.0) > 0.0);
    }

    #[test]
    fn boss_names_lose_their_tag() {
        assert_eq!(boss_display_name("FROST KING [BOSS]", "X"), "FROST KING");
        assert_eq!(
            boss_display_name("APEX ARCHON [FINAL BOSS]", "X"),
            "APEX ARCHON"
        );
        assert_eq!(boss_display_name("EDITOR", "OMEGA CORE"), "OMEGA CORE");
        assert_eq!(boss_display_name("[BOSS]", "OMEGA CORE"), "OMEGA CORE");
    }

    #[test]
    fn every_campaign_boss_name_fits_above_its_bar() {
        /// Width of the boss in the engine.
        const BOSS_W: f32 = 230.0;
        let face = ttf_parser::Face::parse(RAW_FONT, 0).expect("valid font");
        let pack: LevelPack = serde_json::from_str(RAW_LEVELS).expect("levels");
        for level in pack.levels.iter().filter(|level| level.boss) {
            let name = boss_display_name(&level.name, "");
            assert!(!name.is_empty(), "{}", level.name);
            let width = text_width(&face, name, BOSS_NAME_SIZE_MIN as f32);
            assert!(width <= BOSS_W, "{name}: {width}");
        }
    }
}
