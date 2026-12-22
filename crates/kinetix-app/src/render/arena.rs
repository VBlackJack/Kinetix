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

//! The playfield: arena frame, hazards, bricks, paddle, balls and capsules.

use super::trail::{draw_trail, TrailLook};
use super::{rgba, txt};
use crate::tuning::*;
use crate::vfx::{
    draw_modern_capsule_brick, draw_powerup_capsule, draw_ribbon_trail, draw_rounded_rect, WarpGrid,
};
use kinetix_core::config::{RenderStyle, ThemeDef};
use kinetix_core::i18n::I18nCatalog;
use kinetix_core::physics::{BrickKind, GameWorld, BUMPER_COLOR_IDX, REGEN_BRICK_COLOR_IDX};
use macroquad::prelude::*;

pub(crate) fn draw_arena_background(
    world: &GameWorld,
    theme: &ThemeDef,
    warp_grid: &WarpGrid,
    chromatic_pulse: f32,
    painted: bool,
) {
    let w = world.config.arena.width;
    let h = world.config.arena.height;
    let acc = rgba(theme.paddle_accent);

    let mut grid = rgba(theme.grid_color);
    if painted {
        // The grid stays for the ripples without fighting the painting.
        grid.a *= ART_GRID_ALPHA_SCALE;
    }
    warp_grid.draw(grid, acc);

    if chromatic_pulse > 0.01 {
        let shift = chromatic_pulse * 6.0;
        draw_rectangle_lines(
            world.config.arena.wall_side - shift,
            world.config.arena.wall_top,
            w - world.config.arena.wall_side * 2.0,
            h - world.config.arena.wall_top,
            2.0,
            Color::new(1.0, 0.1, 0.4, chromatic_pulse * 0.45),
        );
    }

    // Modern Glowing Arena Frame
    let border = rgba(theme.border_color);
    let left = world.config.arena.wall_side;
    let right = w - world.config.arena.wall_side;
    let top_y = world.config.arena.wall_top;
    draw_line(
        left,
        top_y,
        right,
        top_y,
        10.0,
        Color::new(border.r, border.g, border.b, 0.22),
    );
    draw_line(
        left,
        top_y,
        left,
        h,
        10.0,
        Color::new(border.r, border.g, border.b, 0.22),
    );
    draw_line(
        right,
        top_y,
        right,
        h,
        10.0,
        Color::new(border.r, border.g, border.b, 0.22),
    );
    draw_line(left, top_y, right, top_y, 3.0, border);
    draw_line(left, top_y, left, h, 3.0, border);
    draw_line(right, top_y, right, h, 3.0, border);

    if world.shield_hits > 0 {
        let sy = world.shield_y();
        let shield_col = rgba(theme.paddle_core);
        let alpha = (world.shield_hits as f32 / world.config.gameplay.shield_hits.max(1) as f32)
            * SHIELD_MAX_ALPHA;
        draw_line(
            left + 4.0,
            sy,
            right - 4.0,
            sy,
            12.0,
            Color::new(shield_col.r, shield_col.g, shield_col.b, alpha * 0.32),
        );
        draw_line(left + 4.0, sy, right - 4.0, sy, 3.5, WHITE);
    }
}

pub(crate) fn draw_hazards(world: &GameWorld, theme: &ThemeDef) {
    let haz_col = rgba(theme.fireball_glow);
    for h in &world.hazards {
        draw_circle(
            h.x,
            h.y,
            h.radius * 2.0,
            Color::new(haz_col.r, haz_col.g, haz_col.b, 0.35),
        );
        // A dark ring keeps the shot apart from bright scenery.
        draw_circle(h.x, h.y, h.radius * 1.5, HAZARD_RIM_COLOR);
        draw_circle(h.x, h.y, h.radius, haz_col);
        draw_circle(h.x, h.y, h.radius * 0.45, WHITE);
    }
}

pub(crate) fn draw_bricks(world: &GameWorld, theme: &ThemeDef, font: &Font, time: f32) {
    let sweep_x = ((time * 340.0) % 2400.0) - 240.0;

    for brick in &world.bricks {
        let (base_col, alpha_mul) = match brick.kind {
            BrickKind::Standard { color_idx, .. } | BrickKind::Moving { color_idx, .. } => (
                rgba(theme.brick_palette[color_idx % theme.brick_palette.len()]),
                1.0,
            ),
            BrickKind::Explosive => (rgba(theme.fireball_glow), 1.0),
            BrickKind::Indestructible => (Color::from_rgba(145, 155, 175, 255), 1.0),
            BrickKind::Portal => (rgba(theme.lightning_color), 1.0),
            BrickKind::Ghost { revealed } => (
                rgba(theme.paddle_accent),
                if revealed { 0.94 } else { 0.24 },
            ),
            BrickKind::Bumper { .. } => (
                rgba(theme.brick_palette[BUMPER_COLOR_IDX % theme.brick_palette.len()]),
                1.0,
            ),
            BrickKind::Regenerating { .. } => (
                rgba(theme.brick_palette[REGEN_BRICK_COLOR_IDX % theme.brick_palette.len()]),
                1.0,
            ),
        };

        let (bx, by) = brick.center();
        let mut light_boost = 0.0f32;
        for ball in &world.balls {
            let d_sq = (ball.x - bx).powi(2) + (ball.y - by).powi(2);
            if d_sq < 260.0 * 260.0 {
                let factor = (1.0 - d_sq.sqrt() / 260.0) * 0.38;
                light_boost = light_boost.max(factor);
            }
        }

        let spec_dist = (bx + by * 0.5 - sweep_x).abs();
        let spec_boost = if spec_dist < 65.0 {
            (1.0 - spec_dist / 65.0) * 0.25
        } else {
            0.0
        };

        let boost = (brick.hit_flash + light_boost + spec_boost).min(1.0);
        let col = Color::new(
            (base_col.r + boost).min(1.0),
            (base_col.g + boost).min(1.0),
            (base_col.b + boost).min(1.0),
            alpha_mul,
        );

        let flat = brick.h < FLAT_BRICK_MAX_H;
        let pop = if flat {
            (brick.hit_flash * 4.5).min(FLAT_BRICK_POP_MAX)
        } else {
            brick.hit_flash * 4.5
        };
        let rx = brick.x - pop * 0.5;
        let ry = brick.y - pop * 0.5;
        let rw = brick.w + pop;
        let rh = brick.h + pop;

        if flat {
            // Small bricks of a fine grid: one filled rectangle, no style decoration.
            let damaged =
                matches!(brick.kind, BrickKind::Standard { hp, max_hp, .. } if hp < max_hp);
            let flat_col = if damaged {
                Color::new(
                    col.r * FLAT_BRICK_DAMAGED_SHADE,
                    col.g * FLAT_BRICK_DAMAGED_SHADE,
                    col.b * FLAT_BRICK_DAMAGED_SHADE,
                    col.a,
                )
            } else {
                col
            };
            draw_rectangle(rx, ry, rw, rh, flat_col);
            if brick_is_armoured(brick.kind) {
                draw_rectangle(
                    rx + rw * 0.25,
                    ry + rh * 0.3,
                    rw * 0.5,
                    rh * 0.4,
                    ARMOUR_INK,
                );
            }
            continue;
        }

        let rim = match theme.style {
            RenderStyle::NeonGlow | RenderStyle::WireframeHolo | RenderStyle::OutrunGold => {
                Color::new(
                    (col.r + 0.25).min(1.0),
                    (col.g + 0.25).min(1.0),
                    (col.b + 0.25).min(1.0),
                    alpha_mul,
                )
            }
            RenderStyle::IndustrialMetal | RenderStyle::VolcanicCore => {
                Color::from_rgba(45, 50, 62, (255.0 * alpha_mul) as u8)
            }
            RenderStyle::BeveledClassic | RenderStyle::CrystalFacet | RenderStyle::CryoGlass => {
                Color::from_rgba(245, 248, 255, (235.0 * alpha_mul) as u8)
            }
        };

        match theme.style {
            RenderStyle::WireframeHolo => {
                // Wireframe Hologram style: translucent grid body + glowing corner nodes
                draw_rounded_rect(
                    rx,
                    ry,
                    rw,
                    rh,
                    8.0,
                    Color::new(col.r * 0.12, col.g * 0.22, col.b * 0.15, 0.72 * alpha_mul),
                );
                draw_rectangle_lines(rx, ry, rw, rh, 2.5, col);
                let scan_y = ry + ((time * 40.0 + bx * 0.2) % rh.max(1.0));
                draw_line(
                    rx + 3.0,
                    scan_y,
                    rx + rw - 3.0,
                    scan_y,
                    1.5,
                    Color::new(1.0, 1.0, 1.0, 0.55 * alpha_mul),
                );
                draw_circle(rx + 4.0, ry + 4.0, 3.0, WHITE);
                draw_circle(rx + rw - 4.0, ry + 4.0, 3.0, WHITE);
                draw_circle(rx + 4.0, ry + rh - 4.0, 3.0, WHITE);
                draw_circle(rx + rw - 4.0, ry + rh - 4.0, 3.0, WHITE);
            }
            RenderStyle::CrystalFacet => {
                // Cut gemstone with inner diamond facet lines
                draw_modern_capsule_brick(rx, ry, rw, rh, col, rim, 0.32);
                let il = rx + 14.0;
                let ir = rx + rw - 14.0;
                let it = ry + 8.0;
                let ib = ry + rh - 8.0;
                let facet_c = Color::new(1.0, 1.0, 1.0, 0.55 * alpha_mul);
                draw_rectangle_lines(il, it, ir - il, ib - it, 1.8, facet_c);
                draw_line(rx + 4.0, ry + 4.0, il, it, 1.8, facet_c);
                draw_line(rx + rw - 4.0, ry + 4.0, ir, it, 1.8, facet_c);
                draw_line(rx + 4.0, ry + rh - 4.0, il, ib, 1.8, facet_c);
                draw_line(rx + rw - 4.0, ry + rh - 4.0, ir, ib, 1.8, facet_c);
            }
            RenderStyle::VolcanicCore => {
                // Dark obsidian crust with pulsing molten magma veins
                let obsidian = Color::from_rgba(26, 18, 20, (245.0 * alpha_mul) as u8);
                draw_rounded_rect(rx, ry, rw, rh, 9.0, col);
                draw_rounded_rect(rx + 3.0, ry + 3.0, rw - 6.0, rh - 6.0, 7.0, obsidian);
                let magma_pulse = 0.65 + 0.35 * (time * 5.0 + bx * 0.05).sin();
                let lava = Color::new(col.r, col.g * magma_pulse, 0.1, alpha_mul);
                draw_line(rx + 8.0, by, bx - 6.0, ry + 7.0, 3.0, lava);
                draw_line(bx - 6.0, ry + 7.0, bx + 8.0, ry + rh - 7.0, 3.0, lava);
                draw_line(bx + 8.0, ry + rh - 7.0, rx + rw - 8.0, by, 3.0, lava);
            }
            RenderStyle::CryoGlass => {
                // Frosted ice capsule with diagonal specular frost slashes
                draw_modern_capsule_brick(rx, ry, rw, rh, col, rim, 0.28);
                let frost = Color::new(1.0, 1.0, 1.0, 0.55 * alpha_mul);
                draw_line(rx + 18.0, ry + rh - 5.0, rx + 34.0, ry + 5.0, 3.0, frost);
                draw_line(rx + 30.0, ry + rh - 5.0, rx + 46.0, ry + 5.0, 1.8, frost);
            }
            RenderStyle::OutrunGold => {
                // 80s Synth Sunset horizontal chrome louver bars
                draw_modern_capsule_brick(rx, ry, rw, rh, col, rim, 0.36);
                let stripe = Color::from_rgba(28, 8, 42, (190.0 * alpha_mul) as u8);
                draw_rectangle(rx + 6.0, ry + rh * 0.52, rw - 12.0, 3.5, stripe);
                draw_rectangle(rx + 6.0, ry + rh * 0.72, rw - 12.0, 4.5, stripe);
            }
            _ => {
                draw_modern_capsule_brick(
                    rx,
                    ry,
                    rw,
                    rh,
                    col,
                    rim,
                    if theme.style == RenderStyle::NeonGlow {
                        0.28 + light_boost * 0.45
                    } else {
                        0.12
                    },
                );
            }
        }

        if theme.style == RenderStyle::IndustrialMetal {
            let rivet_col = Color::from_rgba(235, 240, 250, (220.0 * alpha_mul) as u8);
            draw_circle(rx + 8.0, ry + 8.0, 2.5, rivet_col);
            draw_circle(rx + rw - 8.0, ry + 8.0, 2.5, rivet_col);
            draw_circle(rx + 8.0, ry + rh - 8.0, 2.5, rivet_col);
            draw_circle(rx + rw - 8.0, ry + rh - 8.0, 2.5, rivet_col);
        }

        if brick_is_armoured(brick.kind) {
            draw_armour(rx, ry, rw, rh, alpha_mul);
        }

        match brick.kind {
            BrickKind::Explosive => {
                let pulse = (time * 9.0).sin() * 0.5 + 0.5;
                draw_circle(bx, by, 8.0 + pulse * 4.0, Color::new(1.0, 0.92, 0.35, 0.9));
                draw_circle(bx, by, 4.0, WHITE);
            }
            BrickKind::Portal => {
                let r = 10.0 + (time * 6.0).sin() * 3.0;
                draw_circle_lines(bx, by, r, 3.0, WHITE);
                draw_circle(bx, by, 4.5, rgba(theme.paddle_accent));
            }
            BrickKind::Moving { hp, .. } => {
                txt(
                    font,
                    MOVING_GLYPH,
                    bx + MOVING_GLYPH_DX,
                    by + BRICK_GLYPH_DY,
                    BRICK_GLYPH_SIZE,
                    WHITE,
                );
                if hp == 1 {
                    draw_crack(rx, ry, rw, rh);
                }
            }
            BrickKind::Bumper { hp } => {
                let ring_r = BUMPER_RING_RADIUS
                    + (time * BUMPER_RING_PULSE_RATE).sin().abs() * BUMPER_RING_PULSE_AMP;
                draw_circle_lines(bx, by, ring_r, BUMPER_RING_THICKNESS, WHITE);
                txt(
                    font,
                    BUMPER_GLYPH,
                    bx + BUMPER_GLYPH_DX,
                    by + BRICK_GLYPH_DY,
                    BRICK_GLYPH_SIZE,
                    WHITE,
                );
                if hp == 1 {
                    draw_crack(rx, ry, rw, rh);
                }
            }
            BrickKind::Regenerating { hp } => {
                txt(
                    font,
                    REGEN_GLYPH,
                    bx + REGEN_GLYPH_DX,
                    by + BRICK_GLYPH_DY,
                    REGEN_GLYPH_SIZE,
                    WHITE,
                );
                if hp == 1 {
                    draw_crack(rx, ry, rw, rh);
                }
            }
            BrickKind::Standard { hp: 1, max_hp, .. } if max_hp > 1 => {
                draw_crack(rx, ry, rw, rh);
            }
            _ => {}
        }
    }
}

/// True for a brick that survives the next hit.
pub(crate) fn brick_is_armoured(kind: BrickKind) -> bool {
    match kind {
        BrickKind::Standard { hp, .. }
        | BrickKind::Moving { hp, .. }
        | BrickKind::Bumper { hp }
        | BrickKind::Regenerating { hp } => hp > 1,
        _ => false,
    }
}

/// Marks an armoured brick by shape, readable on any palette: a bolted inner plate drawn with a
/// dark and a light outline, and a dark notch cut into each end.
fn draw_armour(x: f32, y: f32, w: f32, h: f32, alpha: f32) {
    let ink = Color::new(ARMOUR_INK.r, ARMOUR_INK.g, ARMOUR_INK.b, alpha);
    let light = Color::new(1.0, 1.0, 1.0, 0.85 * alpha);
    let inset = (h * ARMOUR_INSET_RATIO).max(3.0);
    let side = inset + ARMOUR_NOTCH;
    let (px, py) = (x + side, y + inset);
    let (pw, ph) = (w - 2.0 * side, h - 2.0 * inset);
    if pw <= 0.0 || ph <= 0.0 {
        return;
    }
    draw_rectangle_lines(px, py, pw, ph, 5.0, ink);
    draw_rectangle_lines(px + 2.5, py + 2.5, pw - 5.0, ph - 5.0, 2.0, light);
    let mid = y + h * 0.5;
    let half = h * 0.3;
    draw_triangle(
        vec2(x, mid - half),
        vec2(x + ARMOUR_NOTCH, mid),
        vec2(x, mid + half),
        ink,
    );
    draw_triangle(
        vec2(x + w, mid - half),
        vec2(x + w - ARMOUR_NOTCH, mid),
        vec2(x + w, mid + half),
        ink,
    );
}

pub(crate) fn draw_crack(x: f32, y: f32, w: f32, h: f32) {
    let cx = x + w * 0.5;
    let cy = y + h * 0.5;
    draw_line(x + w * 0.25, y + 3.0, cx - 4.0, cy, 2.5, WHITE);
    draw_line(cx - 4.0, cy, cx + 6.0, cy + 4.0, 2.5, WHITE);
    draw_line(cx + 6.0, cy + 4.0, x + w * 0.72, y + h - 3.0, 2.5, WHITE);
}

pub(crate) fn draw_paddle_and_lasers(world: &GameWorld, theme: &ThemeDef, time: f32) {
    let px = world.paddle_x - world.paddle_width * 0.5;
    let py = world.config.arena.paddle_y - world.config.paddle.height * 0.5;
    let pw = world.paddle_width;
    let ph = world.config.paddle.height;

    let core = rgba(theme.paddle_core);
    let accent = rgba(theme.paddle_accent);

    if world.vortex_active {
        let pulse = (time * 14.0).sin() * 10.0;
        let vortex_col = Color::new(accent.r, accent.g, accent.b, 0.35);
        draw_circle_lines(world.paddle_x, py, 70.0 + pulse, 3.0, vortex_col);
        draw_circle_lines(world.paddle_x, py, 130.0 - pulse, 2.0, vortex_col);
    }

    // Sleek twin plasma thrusters
    let flame_h = 12.0 + (time * 34.0).sin().abs() * 10.0;
    draw_triangle(
        vec2(px + 28.0, py + ph - 2.0),
        vec2(px + 46.0, py + ph - 2.0),
        vec2(px + 37.0, py + ph + flame_h),
        accent,
    );
    draw_triangle(
        vec2(px + pw - 46.0, py + ph - 2.0),
        vec2(px + pw - 28.0, py + ph - 2.0),
        vec2(px + pw - 37.0, py + ph + flame_h),
        accent,
    );

    // Modern Curved Spacecraft Paddle Chassis
    draw_modern_capsule_brick(px, py, pw, ph, core, accent, 0.35);
    // Glowing central energy core on paddle
    draw_circle(world.paddle_x, py + ph * 0.5, ph * 0.32, WHITE);
    draw_circle_lines(world.paddle_x, py + ph * 0.5, ph * 0.45, 2.0, accent);

    if world.laser_active {
        draw_rounded_rect(px + 14.0, py - 10.0, 8.0, 12.0, 3.0, accent);
        draw_rounded_rect(px + pw - 22.0, py - 10.0, 8.0, 12.0, 3.0, accent);
    }

    for bolt in &world.lasers {
        draw_rounded_rect(
            bolt.x - 6.0,
            bolt.y - 28.0,
            12.0,
            30.0,
            5.0,
            Color::new(accent.r, accent.g, accent.b, 0.42),
        );
        draw_rounded_rect(bolt.x - 2.5, bolt.y - 24.0, 5.0, 24.0, 2.5, WHITE);
    }
}

pub(crate) fn draw_balls(
    world: &GameWorld,
    theme: &ThemeDef,
    chromatic_pulse: f32,
    trail: &TrailLook,
) {
    for ball in &world.balls {
        let glow_col = if ball.fireball {
            rgba(theme.fireball_glow)
        } else {
            rgba(theme.ball_glow)
        };

        // A burning ball keeps the trail of the theme, so that it stays recognisable.
        if ball.fireball {
            draw_ribbon_trail(&ball.trail, ball.radius, glow_col);
        } else {
            draw_trail(&ball.trail, ball.radius, glow_col, trail);
        }

        if chromatic_pulse > 0.05 {
            let shift = chromatic_pulse * 6.0;
            draw_circle(
                ball.x - shift,
                ball.y,
                ball.radius,
                Color::new(1.0, 0.1, 0.3, 0.55),
            );
            draw_circle(
                ball.x + shift,
                ball.y,
                ball.radius,
                Color::new(0.1, 0.9, 1.0, 0.55),
            );
        }

        draw_circle(
            ball.x,
            ball.y,
            ball.radius * 3.4,
            Color::new(glow_col.r, glow_col.g, glow_col.b, 0.18),
        );
        draw_circle(
            ball.x,
            ball.y,
            ball.radius * 1.9,
            Color::new(glow_col.r, glow_col.g, glow_col.b, 0.48),
        );
        draw_circle(ball.x, ball.y, ball.radius, rgba(theme.ball_core));
    }
}

pub(crate) fn draw_capsules(world: &GameWorld, i18n: &I18nCatalog, font: &Font, time: f32) {
    for cap in &world.capsules {
        let badge = i18n.t(cap.kind.badge_key());
        draw_powerup_capsule(cap.x, cap.y, cap.radius, cap.kind, badge, time, Some(font));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_bricks_that_survive_a_hit_wear_armour() {
        let standard = |hp| BrickKind::Standard {
            hp,
            max_hp: 2,
            color_idx: 0,
        };
        assert!(brick_is_armoured(standard(2)));
        assert!(!brick_is_armoured(standard(1)));
        assert!(brick_is_armoured(BrickKind::Bumper { hp: 2 }));
        assert!(!brick_is_armoured(BrickKind::Explosive));
    }
}
