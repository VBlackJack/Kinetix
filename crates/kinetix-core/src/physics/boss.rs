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

//! Boss movements, attacks, damage and the sudden death strike.

use super::*;
use crate::config::{BossAttack, BossMovement, BossPhase};

/// Turret positions of a twin volley, as fractions of the boss width.
const TURRET_RATIOS: [f32; 2] = [0.25, 0.75];
/// Horizontal directions of the three shots of a fan.
const FAN_DIRECTIONS: [f32; 3] = [-1.0, 0.0, 1.0];

impl GameWorld {
    /// Index and settings of the phase matching the boss world and remaining hp.
    fn boss_phase(&self, boss: &BossEntity) -> (usize, BossPhase) {
        let ratio = boss.hp as f32 / boss.max_hp.max(1) as f32;
        boss.motion
            .world
            .checked_sub(1)
            .and_then(|idx| self.config.gameplay.boss_patterns.get(idx))
            .and_then(|pattern| {
                pattern
                    .phases
                    .iter()
                    .enumerate()
                    .rev()
                    .find(|(_, phase)| ratio < phase.below_hp_ratio)
                    .or_else(|| pattern.phases.iter().enumerate().next())
            })
            .map_or((0, BossPhase::default()), |(idx, phase)| (idx, *phase))
    }

    pub(super) fn step_boss_and_hazards(&mut self, dt: f32, events: &mut Vec<GameEvent>) {
        if let Some(mut boss) = self.boss.take() {
            let (phase_idx, phase) = self.boss_phase(&boss);
            if phase_idx != boss.motion.phase {
                boss.motion.phase = phase_idx;
                boss.motion.clock = 0.0;
                boss.motion.jumped = false;
                boss.y = BOSS_Y;
                boss.presence = 1.0;
            }
            self.move_boss(&mut boss, &phase, dt);
            self.fire_boss(&mut boss, &phase, dt, events);
            self.boss = Some(boss);
        }
        self.step_hazards(dt, events);
    }

    fn move_boss(&mut self, boss: &mut BossEntity, phase: &BossPhase, dt: f32) {
        let tuning = self.config.gameplay.boss_tuning;
        let wall_margin = self.config.ball.mega_radius * 2.0 + MOVING_BRICK_WALL_EXTRA_MARGIN;
        let wall_left = self.config.arena.wall_side + wall_margin;
        let wall_right = self.config.arena.width - self.config.arena.wall_side - wall_margin;

        if boss.hit_flash > 0.0 {
            boss.hit_flash = (boss.hit_flash - dt * BOSS_FLASH_DECAY).max(0.0);
        }
        boss.motion.clock += dt;

        let pace = match phase.movement {
            BossMovement::Sweep | BossMovement::Weave => 1.0,
            BossMovement::Dash => {
                let cycle = (tuning.dash_pause_sec + tuning.dash_run_sec).max(f32::EPSILON);
                if boss.motion.clock % cycle < tuning.dash_pause_sec {
                    0.0
                } else {
                    tuning.dash_speed_mult
                }
            }
            BossMovement::Blink => 0.0,
        };
        boss.x += boss.vx * phase.speed_scale * pace * dt;
        if boss.x < wall_left {
            boss.x = wall_left;
            boss.vx = boss.vx.abs();
        } else if boss.x + boss.w > wall_right {
            boss.x = wall_right - boss.w;
            boss.vx = -boss.vx.abs();
        }

        match phase.movement {
            BossMovement::Weave => {
                // Only upward: the resting line is just above the bricks.
                let room = (BOSS_Y - self.config.arena.wall_top - wall_margin).max(0.0);
                let turn = boss.motion.clock / tuning.weave_period_sec.max(f32::EPSILON);
                let rise = 0.5 - 0.5 * (turn * std::f32::consts::TAU).cos();
                boss.y = BOSS_Y - tuning.weave_amplitude.min(room) * rise;
            }
            BossMovement::Blink => {
                let period = tuning.blink_period_sec.max(f32::EPSILON);
                let fade = tuning.blink_fade_sec.max(f32::EPSILON);
                // Solid first, then fade out, jump, fade in until the period ends.
                let t = boss.motion.clock % period;
                let fade_out_start = period - 2.0 * fade;
                let jump_at = period - fade;
                boss.presence = if t < fade_out_start {
                    boss.motion.jumped = false;
                    1.0
                } else if t < jump_at {
                    (jump_at - t) / fade
                } else {
                    if !boss.motion.jumped {
                        boss.motion.jumped = true;
                        let span = (wall_right - wall_left - boss.w).max(0.0);
                        boss.x = wall_left + self.next_rand_f32() * span;
                    }
                    (t - jump_at) / fade
                };
            }
            BossMovement::Sweep | BossMovement::Dash => {}
        }
    }

    /// Counts down to the next volley. A faded boss holds its fire.
    fn fire_boss(
        &mut self,
        boss: &mut BossEntity,
        phase: &BossPhase,
        dt: f32,
        events: &mut Vec<GameEvent>,
    ) {
        if boss.presence < BOSS_SOLID_PRESENCE {
            boss.telegraph = 0.0;
            return;
        }
        boss.fire_timer -= dt;
        let warning = self.config.gameplay.boss_tuning.telegraph_sec;
        if boss.fire_timer <= 0.0 {
            boss.fire_timer =
                self.config.gameplay.boss_fire_interval_sec * phase.fire_interval_scale;
            self.volley(boss, phase, events);
        }
        boss.telegraph = if boss.fire_timer < warning {
            (1.0 - boss.fire_timer / warning).clamp(0.0, 1.0)
        } else {
            0.0
        };
    }

    fn volley(&mut self, boss: &BossEntity, phase: &BossPhase, events: &mut Vec<GameEvent>) {
        let tuning = self.config.gameplay.boss_tuning;
        let speed = self.config.gameplay.boss_hazard_speed * phase.hazard_speed_scale;
        let y = boss.y + boss.h;
        let centre = boss.x + boss.w * 0.5;
        let shot = |x: f32, vx: f32, vy: f32| HazardProjectile {
            x,
            y,
            vx,
            vy,
            radius: HAZARD_RADIUS,
        };
        let first = self.hazards.len();
        match phase.attack {
            BossAttack::Twin => {
                for ratio in TURRET_RATIOS {
                    self.hazards.push(shot(boss.x + boss.w * ratio, 0.0, speed));
                }
            }
            BossAttack::Fan => {
                for direction in FAN_DIRECTIONS {
                    self.hazards
                        .push(shot(centre, direction * tuning.fan_side_speed, speed));
                }
            }
            BossAttack::Aimed => {
                let vy = speed * tuning.aimed_speed_mult;
                let fall = (self.config.arena.paddle_y - y).max(1.0);
                let vx = (self.paddle_x - centre) * vy / fall;
                self.hazards.push(shot(centre, vx, vy));
            }
            BossAttack::Rain => {
                let left = self.config.arena.wall_side + HAZARD_RADIUS;
                let right = self.config.arena.width - self.config.arena.wall_side - HAZARD_RADIUS;
                let paddle = self.paddle_width.max(self.config.paddle.default_width);
                // Centre distance of the two shots that frame the gap.
                let gap = paddle * tuning.rain_gap_paddle_widths + HAZARD_RADIUS * 2.0;
                let gap_left = left + self.next_rand_f32() * (right - left - gap).max(0.0);
                let gap_right = gap_left + gap;
                let spacing = tuning.rain_spacing.max(HAZARD_RADIUS * 2.0);
                let mut x = gap_left;
                while x >= left {
                    self.hazards.push(shot(x, 0.0, speed));
                    x -= spacing;
                }
                let mut x = gap_right;
                while x <= right {
                    self.hazards.push(shot(x, 0.0, speed));
                    x += spacing;
                }
            }
        }
        if let Some(hazard) = self.hazards.get(first) {
            events.push(GameEvent::LaserFired {
                x: hazard.x,
                y: hazard.y,
            });
        }
    }

    fn step_hazards(&mut self, dt: f32, events: &mut Vec<GameEvent>) {
        let paddle_x = self.paddle_x;
        let paddle_y = self.config.arena.paddle_y;
        let paddle_h = self.config.paddle.height;
        let paddle_half_w = self.paddle_width * 0.5;
        let arena_w = self.config.arena.width;
        let arena_h = self.config.arena.height;
        let mut hit_player = false;

        self.hazards.retain_mut(|h| {
            h.x += h.vx * dt;
            h.y += h.vy * dt;
            let hit = (h.x - paddle_x).abs() <= paddle_half_w + h.radius
                && (h.y - paddle_y).abs() <= paddle_h * 0.5 + h.radius;
            if hit {
                hit_player = true;
                false
            } else {
                h.y - h.radius <= arena_h && h.x >= 0.0 && h.x <= arena_w
            }
        });

        if hit_player {
            events.push(GameEvent::Explosion {
                x: paddle_x,
                y: paddle_y,
                radius: HAZARD_EXPLOSION_RADIUS,
            });
            self.shrink_paddle();
        }
    }

    /// Takes `damage` hp from the boss and reports the hit. Returns the centre of the boss when
    /// this hit destroys it, so that the caller sets off the final explosion.
    pub(super) fn damage_boss(
        &mut self,
        damage: u32,
        at: (f32, f32),
        events: &mut Vec<GameEvent>,
    ) -> Option<(f32, f32)> {
        let striking = self.striking;
        let kill_points =
            self.config.gameplay.base_brick_score * self.config.gameplay.boss_kill_score_mult;
        let boss = self.boss.as_mut()?;
        let slices_lost = |boss: &BossEntity| {
            (boss.max_hp - boss.hp.min(boss.max_hp)) * BOSS_HP_SLICES / boss.max_hp.max(1)
        };
        let before = slices_lost(boss);
        boss.hp = boss.hp.saturating_sub(damage);
        boss.hit_flash = 1.0;
        let crossed = slices_lost(boss) > before;
        let destroyed = boss.hp == 0;
        let centre = (boss.x + boss.w * 0.5, boss.y + boss.h * 0.5);
        let bottom = boss.y + boss.h;
        let points = if destroyed && !striking {
            kill_points
        } else {
            0
        };
        events.push(GameEvent::BrickHit {
            x: at.0,
            y: at.1,
            color_idx: BOSS_HIT_COLOR_IDX,
            destroyed,
            points,
            multiplier: NO_MULTIPLIER,
        });
        self.score += points;
        self.high_score = self.high_score.max(self.score);
        if destroyed {
            self.boss = None;
            return Some(centre);
        }
        if crossed && !striking {
            self.drop_bonus_capsule(centre.0, bottom);
        }
        None
    }

    fn drop_bonus_capsule(&mut self, x: f32, y: f32) {
        if self.capsules.len() >= MAX_CAPSULES {
            return;
        }
        let bonuses: Vec<PowerUpKind> = PowerUpKind::all()
            .iter()
            .copied()
            .filter(|kind| !kind.is_malus())
            .collect();
        let pick = (self.next_rand_f32() * bonuses.len() as f32) as usize % bonuses.len();
        let (min_x, max_x) = self.capsule_x_bounds();
        self.capsules.push(PowerUpCapsule {
            x: x.clamp(min_x, max_x),
            y,
            radius: self.config.gameplay.powerup_radius,
            kind: bonuses[pick],
        });
    }

    /// True when a laser bolt touches a boss that can be hit.
    pub(super) fn boss_blocks_laser(&self, bolt: &LaserBolt) -> bool {
        self.boss.as_ref().is_some_and(|boss| {
            boss.presence >= BOSS_SOLID_PRESENCE
                && bolt.x + LASER_WIDTH >= boss.x
                && bolt.x - LASER_WIDTH <= boss.x + boss.w
                && bolt.y - LASER_HEIGHT <= boss.y + boss.h
                && bolt.y >= boss.y
        })
    }

    /// Sudden death strike: a destructible brick, else the boss. It rewards nothing. A faded
    /// boss keeps the strike pending until it is solid again.
    pub(super) fn strike(&mut self, events: &mut Vec<GameEvent>) {
        let brick = self
            .bricks
            .iter()
            .enumerate()
            .find(|(_, b)| b.is_destructible())
            .map(|(idx, b)| (idx, b.center()));
        let boss = self
            .boss
            .as_ref()
            .filter(|boss| boss.presence >= BOSS_SOLID_PRESENCE)
            .map(|boss| (boss.x + boss.w * 0.5, boss.y + boss.h * 0.5));
        let Some(target) = brick.map(|(_, centre)| centre).or(boss) else {
            return;
        };
        self.sudden_death_timer = 0.0;
        events.push(GameEvent::LightningBolt {
            from: (self.config.arena.width * 0.5, self.config.arena.wall_top),
            to: target,
        });
        self.striking = true;
        match brick {
            Some((idx, _)) => {
                self.damage_brick(idx, true, events);
            }
            None => {
                if let Some((x, y)) = self.damage_boss(BOSS_STRIKE_DAMAGE, target, events) {
                    self.trigger_explosion(x, y, events);
                }
            }
        }
        self.striking = false;
    }
}

#[cfg(test)]
mod tests;
