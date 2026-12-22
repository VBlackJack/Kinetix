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

//! Short-lived visual effects and toasts: how game events spawn them, how they age and draw.

use crate::audio::SoundBank;
use crate::render::{rgba, txt, BONUS_COLOR, MALUS_COLOR};
use crate::session::LibraryOutcome;
use crate::tuning::*;
use crate::vfx::{cap_oldest, DebrisShard, WarpGrid};
use kinetix_app::frame_budget::take_budget;
use kinetix_core::config::{RenderStyle, ThemeDef};
use kinetix_core::i18n::I18nCatalog;
use kinetix_core::level_code::LevelCodeError;
use kinetix_core::physics::{GameEvent, GameWorld};
use macroquad::prelude::*;

struct Particle {
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    size: f32,
    life: f32,
    max_life: f32,
    color: Color,
    gravity: f32,
}

struct Shockwave {
    x: f32,
    y: f32,
    radius: f32,
    max_radius: f32,
    life: f32,
    max_life: f32,
    color: Color,
}

struct LightningArc {
    from: (f32, f32),
    to: (f32, f32),
    life: f32,
}

struct FloatingPopup {
    x: f32,
    y: f32,
    text: String,
    life: f32,
    color: Color,
    /// A message to the player, as opposed to points rising from the board.
    toast: bool,
}

/// Everything on screen that fades on its own, and the motion that goes with it.
pub(crate) struct Effects {
    particles: Vec<Particle>,
    shards: Vec<DebrisShard>,
    shockwaves: Vec<Shockwave>,
    arcs: Vec<LightningArc>,
    popups: Vec<FloatingPopup>,
    screen_shake: f32,
    chromatic_pulse: f32,
    hit_stop_timer: f32,
    warp_grid: WarpGrid,
}

/// What the events of one frame are turned into effects with; build one per frame, since it
/// carries the per-frame sound and grid budgets.
pub(crate) struct EventContext<'a> {
    sfx: &'a SoundBank,
    theme: &'a ThemeDef,
    i18n: &'a I18nCatalog,
    combo: u32,
    fine_board: bool,
    reduce_motion: bool,
    brick_sfx_budget: u32,
    brick_warp_budget: u32,
}

impl<'a> EventContext<'a> {
    pub(crate) fn new(
        sfx: &'a SoundBank,
        theme: &'a ThemeDef,
        i18n: &'a I18nCatalog,
        world: &GameWorld,
        reduce_motion: bool,
    ) -> Self {
        Self {
            sfx,
            theme,
            i18n,
            combo: world.combo,
            fine_board: world.is_fine_board(),
            reduce_motion,
            brick_sfx_budget: MAX_BRICK_SFX_PER_FRAME,
            brick_warp_budget: MAX_BRICK_WARP_PER_FRAME,
        }
    }
}

impl Effects {
    pub(crate) fn new(warp_grid: WarpGrid) -> Self {
        Self {
            particles: Vec::with_capacity(MAX_PARTICLES),
            shards: Vec::with_capacity(MAX_SHARDS),
            shockwaves: Vec::with_capacity(MAX_SHOCKWAVES),
            arcs: Vec::with_capacity(MAX_ARCS),
            popups: Vec::with_capacity(MAX_POPUPS),
            screen_shake: 0.0,
            chromatic_pulse: 0.0,
            hit_stop_timer: 0.0,
            warp_grid,
        }
    }

    /// Runs the hit-stop timer down and returns the time step of the simulation for this frame.
    pub(crate) fn advance_hit_stop(&mut self, raw_dt: f32) -> f32 {
        if self.hit_stop_timer > 0.0 {
            self.hit_stop_timer = (self.hit_stop_timer - raw_dt).max(0.0);
        }
        if self.hit_stop_timer > 0.0 {
            raw_dt * HIT_STOP_TIME_SCALE
        } else {
            raw_dt
        }
    }

    /// Turns one game event into its sound, particles, toast and motion.
    pub(crate) fn handle(&mut self, ev: GameEvent, ctx: &mut EventContext) {
        let particle_stride = if ctx.reduce_motion {
            REDUCED_MOTION_PARTICLE_STEP
        } else {
            1
        };
        match ev {
            GameEvent::BrickHit {
                x,
                y,
                color_idx,
                destroyed,
                points,
                multiplier,
            } => {
                if take_budget(&mut ctx.brick_sfx_budget) {
                    ctx.sfx.play_brick(ctx.combo);
                }
                if !ctx.reduce_motion && take_budget(&mut ctx.brick_warp_budget) {
                    self.warp_grid.apply_impulse(
                        x,
                        y,
                        165.0,
                        if destroyed { 320.0 } else { 140.0 },
                    );
                }
                let base_col =
                    rgba(ctx.theme.brick_palette[color_idx % ctx.theme.brick_palette.len()]);
                let count = match (destroyed, ctx.fine_board) {
                    (true, false) => BRICK_PARTICLES_DESTROYED,
                    (false, false) => BRICK_PARTICLES_HIT,
                    (true, true) => FINE_BRICK_PARTICLES_DESTROYED,
                    (false, true) => FINE_BRICK_PARTICLES_HIT,
                };
                let gravity = if ctx.theme.style == RenderStyle::IndustrialMetal {
                    GRAVITY_INDUSTRIAL
                } else {
                    GRAVITY_DEFAULT
                };
                for i in (0..count).step_by(particle_stride) {
                    let angle = (i as f32 / count as f32) * std::f32::consts::TAU
                        + rand::gen_range(
                            -BRICK_PARTICLE_ANGLE_JITTER,
                            BRICK_PARTICLE_ANGLE_JITTER,
                        );
                    let spd = rand_in(BRICK_PARTICLE_SPEED);
                    self.particles.push(Particle {
                        x,
                        y,
                        vx: angle.cos() * spd,
                        vy: angle.sin() * spd,
                        size: rand_in(BRICK_PARTICLE_SIZE),
                        life: BRICK_PARTICLE_LIFE,
                        max_life: BRICK_PARTICLE_LIFE,
                        color: base_col,
                        gravity,
                    });
                }
                if destroyed {
                    if !ctx.reduce_motion {
                        self.screen_shake =
                            (self.screen_shake + SHAKE_BRICK_DESTROYED).min(SCREEN_SHAKE_MINOR_MAX);
                    }
                    for _ in (0..SHARDS_PER_BRICK).step_by(particle_stride) {
                        self.shards.push(DebrisShard {
                            x: x + rand::gen_range(-SHARD_SPREAD_X, SHARD_SPREAD_X),
                            y: y + rand::gen_range(-SHARD_SPREAD_Y, SHARD_SPREAD_Y),
                            vx: rand::gen_range(-SHARD_SPEED_X, SHARD_SPEED_X),
                            vy: rand_in(SHARD_SPEED_Y),
                            w: rand_in(SHARD_WIDTH),
                            angle: rand::gen_range(0.0, std::f32::consts::TAU),
                            v_angle: rand::gen_range(-SHARD_SPIN, SHARD_SPIN),
                            life: SHARD_LIFE,
                            max_life: SHARD_LIFE,
                            color: base_col,
                        });
                    }
                    if let Some(text) = brick_popup_text(points, multiplier) {
                        self.popups.push(FloatingPopup {
                            toast: false,
                            x: x + BRICK_POPUP_DX,
                            y,
                            text,
                            life: BRICK_POPUP_LIFE,
                            color: base_col,
                        });
                    }
                }
            }
            GameEvent::Explosion { x, y, radius } => {
                ctx.sfx.play_explosion();
                if !ctx.reduce_motion {
                    self.warp_grid.apply_impulse(x, y, radius * 2.2, 920.0);
                    self.screen_shake = (self.screen_shake + SHAKE_EXPLOSION).min(SCREEN_SHAKE_MAX);
                    self.chromatic_pulse = CHROMATIC_EXPLOSION;
                    self.hit_stop_timer = HIT_STOP_SEC;
                }
                self.shockwaves.push(Shockwave {
                    x,
                    y,
                    radius: EXPLOSION_WAVE_START_RADIUS,
                    max_radius: radius * EXPLOSION_WAVE_RADIUS_FACTOR,
                    life: EXPLOSION_WAVE_LIFE,
                    max_life: EXPLOSION_WAVE_LIFE,
                    color: rgba(ctx.theme.fireball_glow),
                });
                for _ in (0..EXPLOSION_PARTICLES).step_by(particle_stride) {
                    let angle = rand::gen_range(0.0, std::f32::consts::TAU);
                    let spd = rand_in(EXPLOSION_PARTICLE_SPEED);
                    self.particles.push(Particle {
                        x,
                        y,
                        vx: angle.cos() * spd,
                        vy: angle.sin() * spd,
                        size: rand_in(EXPLOSION_PARTICLE_SIZE),
                        life: EXPLOSION_PARTICLE_LIFE,
                        max_life: EXPLOSION_PARTICLE_LIFE,
                        color: rgba(ctx.theme.fireball_glow),
                        gravity: EXPLOSION_GRAVITY,
                    });
                }
            }
            GameEvent::LightningBolt { from, to } => {
                ctx.sfx.play_lightning();
                if !ctx.reduce_motion {
                    self.warp_grid.apply_impulse(to.0, to.1, 180.0, 520.0);
                    self.screen_shake =
                        (self.screen_shake + SHAKE_LIGHTNING).min(SCREEN_SHAKE_MINOR_MAX);
                    self.chromatic_pulse = CHROMATIC_LIGHTNING;
                }
                self.arcs.push(LightningArc {
                    from,
                    to,
                    life: LIGHTNING_ARC_LIFE,
                });
            }
            GameEvent::PortalWarp { from, to } => {
                ctx.sfx.play_portal();
                if !ctx.reduce_motion {
                    self.warp_grid.apply_impulse(from.0, from.1, 170.0, -420.0);
                    self.warp_grid.apply_impulse(to.0, to.1, 190.0, 520.0);
                }
                self.shockwaves.push(Shockwave {
                    x: from.0,
                    y: from.1,
                    radius: PORTAL_WAVE_START_RADIUS,
                    max_radius: PORTAL_WAVE_FROM.0,
                    life: PORTAL_WAVE_FROM.1,
                    max_life: PORTAL_WAVE_FROM.1,
                    color: rgba(ctx.theme.lightning_color),
                });
                self.shockwaves.push(Shockwave {
                    x: to.0,
                    y: to.1,
                    radius: PORTAL_WAVE_START_RADIUS,
                    max_radius: PORTAL_WAVE_TO.0,
                    life: PORTAL_WAVE_TO.1,
                    max_life: PORTAL_WAVE_TO.1,
                    color: rgba(ctx.theme.paddle_accent),
                });
                self.popups.push(FloatingPopup {
                    toast: false,
                    x: to.0 + PORTAL_POPUP_DX,
                    y: to.1 + PORTAL_POPUP_DY,
                    text: ctx.i18n.t("status.portal_warp").to_string(),
                    life: PORTAL_POPUP_LIFE,
                    color: rgba(ctx.theme.lightning_color),
                });
            }
            GameEvent::PaddleHit { x, y } => {
                ctx.sfx.play_paddle();
                if !ctx.reduce_motion {
                    self.warp_grid.apply_impulse(x, y, 130.0, 260.0);
                }
                for _ in (0..PADDLE_PARTICLES).step_by(particle_stride) {
                    let angle = rand::gen_range(0.0, std::f32::consts::TAU);
                    let spd = rand_in(PADDLE_PARTICLE_SPEED);
                    self.particles.push(Particle {
                        x,
                        y,
                        vx: angle.cos() * spd,
                        vy: angle.sin() * spd,
                        size: PADDLE_PARTICLE_SIZE,
                        life: PADDLE_PARTICLE_LIFE,
                        max_life: PADDLE_PARTICLE_LIFE,
                        color: rgba(ctx.theme.paddle_core),
                        gravity: 0.0,
                    });
                }
            }
            GameEvent::WallHit { x, y } => {
                ctx.sfx.play_wall();
                if !ctx.reduce_motion {
                    self.warp_grid.apply_impulse(x, y, 100.0, 180.0);
                }
                for _ in (0..WALL_PARTICLES).step_by(particle_stride) {
                    let angle = rand::gen_range(0.0, std::f32::consts::TAU);
                    let spd = rand_in(WALL_PARTICLE_SPEED);
                    self.particles.push(Particle {
                        x,
                        y,
                        vx: angle.cos() * spd,
                        vy: angle.sin() * spd,
                        size: WALL_PARTICLE_SIZE,
                        life: WALL_PARTICLE_LIFE,
                        max_life: WALL_PARTICLE_LIFE,
                        color: rgba(ctx.theme.border_color),
                        gravity: 0.0,
                    });
                }
            }
            GameEvent::PowerUpCollected { kind, x, y } => {
                ctx.sfx.play_powerup();
                if !ctx.reduce_motion {
                    self.warp_grid.apply_impulse(x, y, 150.0, 360.0);
                }
                let pop_col = rgba(if kind.is_malus() {
                    MALUS_COLOR
                } else {
                    BONUS_COLOR
                });
                self.shockwaves.push(Shockwave {
                    x,
                    y,
                    radius: POWERUP_WAVE_START_RADIUS,
                    max_radius: POWERUP_WAVE_RADIUS,
                    life: POWERUP_WAVE_LIFE,
                    max_life: POWERUP_WAVE_LIFE,
                    color: pop_col,
                });
                let label = ctx.i18n.t(kind.i18n_key()).to_string();
                self.popups.push(FloatingPopup {
                    toast: false,
                    x: (x + POWERUP_POPUP_DX).clamp(POPUP_MIN_X, POPUP_MAX_X),
                    y: y + POWERUP_POPUP_DY,
                    text: label,
                    life: POWERUP_POPUP_LIFE,
                    color: pop_col,
                });
            }
            GameEvent::LaserFired { x, y } => {
                ctx.sfx.play_laser();
                self.particles.push(Particle {
                    x,
                    y,
                    vx: 0.0,
                    vy: LASER_PARTICLE_VY,
                    size: LASER_PARTICLE_SIZE,
                    life: LASER_PARTICLE_LIFE,
                    max_life: LASER_PARTICLE_LIFE,
                    color: rgba(ctx.theme.paddle_accent),
                    gravity: 0.0,
                });
            }
        }
    }

    /// Bends the grid towards the paddle while the vortex pulls.
    pub(crate) fn ripple_vortex(&mut self, world: &GameWorld, dt: f32) {
        self.warp_grid.apply_impulse(
            world.paddle_x,
            world.config.arena.paddle_y,
            280.0,
            -540.0 * dt,
        );
    }

    /// Bends the grid around every ball in flight.
    pub(crate) fn ripple_balls(&mut self, world: &GameWorld, dt: f32) {
        for ball in &world.balls {
            if ball.stuck_offset.is_none() {
                self.warp_grid
                    .apply_impulse(ball.x, ball.y, 95.0, 120.0 * dt);
            }
        }
    }

    /// Ages everything by one frame. `dt` is slowed by the hit-stop (movement), `raw_dt` is not
    /// (lifetimes and decays).
    pub(crate) fn update(&mut self, dt: f32, raw_dt: f32) {
        cap_oldest(&mut self.particles, MAX_PARTICLES);
        cap_oldest(&mut self.shards, MAX_SHARDS);
        cap_oldest(&mut self.shockwaves, MAX_SHOCKWAVES);
        cap_oldest(&mut self.arcs, MAX_ARCS);
        cap_oldest(&mut self.popups, MAX_POPUPS);

        self.warp_grid.update(raw_dt);
        if self.screen_shake > 0.0 {
            self.screen_shake = (self.screen_shake - raw_dt * SCREEN_SHAKE_DECAY_PER_SEC).max(0.0);
        }
        if self.chromatic_pulse > 0.0 {
            self.chromatic_pulse =
                (self.chromatic_pulse - raw_dt * CHROMATIC_DECAY_PER_SEC).max(0.0);
        }
        self.particles.retain_mut(|p| {
            p.x += p.vx * dt;
            p.y += p.vy * dt;
            p.vy += p.gravity * dt;
            p.life -= raw_dt;
            p.life > 0.0
        });
        self.shards.retain_mut(|s| {
            s.x += s.vx * dt;
            s.y += s.vy * dt;
            s.vy += SHARD_GRAVITY * dt;
            s.angle += s.v_angle * dt;
            s.life -= raw_dt;
            s.life > 0.0
        });
        self.shockwaves.retain_mut(|s| {
            s.life -= raw_dt;
            let progress = 1.0 - (s.life / s.max_life).clamp(0.0, 1.0);
            s.radius = s.max_radius * progress;
            s.life > 0.0
        });
        self.arcs.retain_mut(|a| {
            a.life -= raw_dt;
            a.life > 0.0
        });
        self.popups.retain_mut(|pop| {
            pop.y -= POPUP_RISE_SPEED * raw_dt;
            pop.life -= raw_dt;
            pop.life > 0.0
        });
    }

    /// Random camera offset of this frame for the current screen shake.
    pub(crate) fn shake_offset(&self) -> Vec2 {
        let shake_x = if self.screen_shake > 0.0 {
            rand::gen_range(-self.screen_shake, self.screen_shake)
        } else {
            0.0
        };
        let shake_y = if self.screen_shake > 0.0 {
            rand::gen_range(-self.screen_shake, self.screen_shake)
        } else {
            0.0
        };
        vec2(shake_x, shake_y)
    }

    /// Stops the shake, the chromatic split and the hit-stop (reduced motion switched on).
    pub(crate) fn clear_motion(&mut self) {
        self.screen_shake = 0.0;
        self.chromatic_pulse = 0.0;
        self.hit_stop_timer = 0.0;
    }

    /// Shows a toast for the default time.
    pub(crate) fn push_toast(&mut self, text: &str, color: [u8; 4]) {
        self.push_timed_toast(text, color, POPUP_LIFE_SEC);
    }

    /// Shows a toast for `life` seconds.
    pub(crate) fn push_timed_toast(&mut self, text: &str, color: [u8; 4], life: f32) {
        self.popups.push(FloatingPopup {
            toast: true,
            x: POPUP_X,
            y: POPUP_Y,
            text: text.to_string(),
            life,
            color: rgba(color),
        });
    }

    /// Shows why a level code was refused.
    pub(crate) fn push_error(&mut self, i18n: &I18nCatalog, err: &LevelCodeError) {
        self.push_toast(i18n.t(err.i18n_key()), MALUS_COLOR);
    }

    /// Shows the toast that follows a library change (nothing for a change that did not happen).
    pub(crate) fn push_library_toast(
        &mut self,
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
        self.push_toast(i18n.t(key), color);
    }

    pub(crate) fn warp_grid(&self) -> &WarpGrid {
        &self.warp_grid
    }

    pub(crate) fn chromatic_pulse(&self) -> f32 {
        self.chromatic_pulse
    }

    /// Particles, shards, shockwaves and arcs; drawn with the additive material.
    pub(crate) fn draw_additive(&self, theme: &ThemeDef) {
        draw_additive_fx(
            &self.particles,
            &self.shards,
            &self.shockwaves,
            &self.arcs,
            theme,
        );
    }

    pub(crate) fn draw_popups(&self, font: &Font) {
        draw_popups(&self.popups, font);
    }

    /// Messages to the player with their colour, faded as they end.
    pub(crate) fn toasts(&self) -> impl Iterator<Item = (&str, Color)> {
        self.popups.iter().filter(|pop| pop.toast).map(|pop| {
            let mut color = pop.color;
            color.a = (pop.life / POPUP_FADE_REF_SEC).clamp(0.0, 1.0);
            (pop.text.as_str(), color)
        })
    }
}

fn rand_in(range: (f32, f32)) -> f32 {
    rand::gen_range(range.0, range.1)
}

/// Score popup of a destroyed brick; a brick destroyed for no points (a sudden death strike)
/// shows none.
fn brick_popup_text(points: u64, multiplier: u32) -> Option<String> {
    (points > 0).then(|| format_score_popup(points, multiplier))
}

/// Text of a brick score popup: the points, plus the combo multiplier when it exceeds 1.
fn format_score_popup(points: u64, multiplier: u32) -> String {
    if multiplier > POPUP_MULTIPLIER_HIDDEN_MAX {
        format!(
            "{POPUP_POINTS_PREFIX}{points}{POPUP_MULTIPLIER_OPEN}{multiplier}{POPUP_MULTIPLIER_CLOSE}"
        )
    } else {
        format!("{POPUP_POINTS_PREFIX}{points}")
    }
}

fn draw_additive_fx(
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

fn draw_popups(popups: &[FloatingPopup], font: &Font) {
    for pop in popups {
        let alpha = (pop.life / POPUP_FADE_REF_SEC).clamp(0.0, 1.0);
        let c = Color::new(pop.color.r, pop.color.g, pop.color.b, alpha);
        txt(font, &pop.text, pop.x, pop.y, POPUP_FONT_SIZE, c);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_brick_worth_nothing_shows_no_popup() {
        assert_eq!(brick_popup_text(0, 4), None);
        assert!(brick_popup_text(100, 1).is_some());
    }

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
