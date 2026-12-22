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

use super::*;
use crate::test_support::world;

const FRAME: f32 = 1.0 / 60.0;
const SEEDS: u64 = 24;

/// World holding only the boss of `tier`, with its ball still on the paddle.
fn boss_world(tier: usize) -> GameWorld {
    let mut w = world();
    w.load_from_rows(&["0".repeat(EDITOR_COLS)], true, tier);
    w
}

fn boss(w: &GameWorld) -> &BossEntity {
    w.boss.as_ref().expect("boss alive")
}

fn boss_mut(w: &mut GameWorld) -> &mut BossEntity {
    w.boss.as_mut().expect("boss alive")
}

fn steps(w: &mut GameWorld, seconds: f32) {
    let mut events = Vec::new();
    for _ in 0..(seconds / FRAME).round() as usize {
        w.step_boss_and_hazards(FRAME, &mut events);
    }
}

/// Fires one volley on the next step and returns its shots.
fn volley(w: &mut GameWorld) -> Vec<HazardProjectile> {
    w.hazards.clear();
    boss_mut(w).fire_timer = FRAME * 0.5;
    w.step_boss_and_hazards(FRAME, &mut Vec::new());
    w.hazards.clone()
}

fn phase_of(w: &GameWorld) -> (BossMovement, BossAttack) {
    let phase = w.boss_phase(boss(w)).1;
    (phase.movement, phase.attack)
}

#[test]
fn each_world_has_its_own_pattern() {
    use BossAttack::{Aimed, Fan, Rain, Twin};
    use BossMovement::{Blink, Dash, Sweep, Weave};
    let expected = [
        (Sweep, Twin),
        (Blink, Twin),
        (Sweep, Fan),
        (Weave, Rain),
        (Dash, Aimed),
        (Blink, Fan),
        (Weave, Aimed),
        (Dash, Fan),
    ];
    for (idx, pattern) in expected.into_iter().enumerate() {
        assert_eq!(phase_of(&boss_world(idx + 1)), pattern, "world {}", idx + 1);
    }
}

#[test]
fn the_last_world_changes_phase_under_half_hp() {
    let mut w = boss_world(8);
    let max = boss(&w).max_hp;
    boss_mut(&mut w).hp = max / 2 + 1;
    assert_eq!(phase_of(&w), (BossMovement::Dash, BossAttack::Fan));
    boss_mut(&mut w).hp = max / 2 - 1;
    assert_eq!(phase_of(&w), (BossMovement::Blink, BossAttack::Rain));
}

#[test]
fn a_config_without_patterns_keeps_the_sweeping_twin_boss() {
    let mut w = boss_world(5);
    w.config.gameplay.boss_patterns.clear();
    assert_eq!(phase_of(&w), (BossMovement::Sweep, BossAttack::Twin));
}

#[test]
fn boss_hp_grows_by_the_tier_step() {
    let w = boss_world(3);
    let gameplay = &w.config.gameplay;
    assert_eq!(
        boss(&w).max_hp,
        gameplay.boss_base_hp + 2 * gameplay.boss_hp_per_tier
    );
}

#[test]
fn a_weaving_boss_rises_and_stays_clear_of_walls() {
    let mut w = boss_world(4);
    let floor = w.config.arena.wall_top + 2.0 * w.config.ball.mega_radius;
    let mut highest = BOSS_Y;
    for _ in 0..600 {
        steps(&mut w, FRAME);
        let b = boss(&w);
        assert!(b.y >= floor && b.y <= BOSS_Y);
        assert!(b.x >= w.config.arena.wall_side && b.x + b.w <= w.config.arena.width);
        highest = highest.min(b.y);
    }
    assert!(highest < BOSS_Y - 30.0);
}

#[test]
fn a_dashing_boss_stops_then_runs_faster_than_a_sweep() {
    let mut w = boss_world(5);
    let start = boss(&w).x;
    steps(&mut w, 0.5);
    assert_eq!(boss(&w).x, start, "still during the pause");
    steps(&mut w, 0.3);
    let before = boss(&w).x;
    steps(&mut w, FRAME);
    let moved = (boss(&w).x - before).abs();
    assert!(moved > boss(&w).vx.abs() * FRAME * 1.5);
}

#[test]
fn a_blinking_boss_fades_moves_and_cannot_be_hit_while_faded() {
    let mut w = boss_world(2);
    let tuning = w.config.gameplay.boss_tuning;
    let start = boss(&w).x;
    steps(
        &mut w,
        tuning.blink_period_sec - tuning.blink_fade_sec - FRAME,
    );
    assert!(boss(&w).presence < BOSS_SOLID_PRESENCE);
    let b = boss(&w);
    let bolt = LaserBolt {
        x: b.x + b.w * 0.5,
        y: b.y + b.h,
    };
    assert!(!w.boss_blocks_laser(&bolt));
    steps(&mut w, tuning.blink_fade_sec + 4.0 * FRAME);
    assert_eq!(boss(&w).presence, 1.0);
    assert_ne!(boss(&w).x, start);
}

#[test]
fn a_volley_is_announced() {
    let mut w = boss_world(1);
    boss_mut(&mut w).fire_timer = 1.0;
    steps(&mut w, 0.25);
    assert_eq!(boss(&w).telegraph, 0.0);
    steps(&mut w, 0.5);
    let warning = boss(&w).telegraph;
    assert!(warning > 0.3 && warning < 1.0, "{warning}");
    steps(&mut w, 0.3);
    assert_eq!(boss(&w).telegraph, 0.0, "reset once fired");
}

#[test]
fn twin_and_fan_volleys_have_two_and_three_shots() {
    let twin = volley(&mut boss_world(1));
    assert_eq!(twin.len(), 2);
    assert!(twin.iter().all(|h| h.vx == 0.0));
    let fan = volley(&mut boss_world(3));
    assert_eq!(fan.len(), 3);
    assert!(fan[0].vx < 0.0 && fan[1].vx == 0.0 && fan[2].vx > 0.0);
}

#[test]
fn an_aimed_shot_lands_on_the_paddle() {
    let mut w = boss_world(5);
    w.paddle_x = 300.0;
    let shots = volley(&mut w);
    assert_eq!(shots.len(), 1);
    let shot = &shots[0];
    let fall = (w.config.arena.paddle_y - shot.y) / shot.vy;
    // The shot already flew for one step when it is observed.
    assert!((shot.x + shot.vx * fall - w.paddle_x).abs() < 1.0);
    assert!(shot.vy > w.config.gameplay.boss_hazard_speed);
}

#[test]
fn a_rain_leaves_a_safe_gap() {
    let mut w = boss_world(4);
    for seed in 0..SEEDS {
        w.reseed(seed);
        let mut xs: Vec<f32> = volley(&mut w).iter().map(|h| h.x).collect();
        xs.sort_by(f32::total_cmp);
        assert!(xs.len() > 3);
        let widest = xs
            .windows(2)
            .map(|p| p[1] - p[0] - 2.0 * HAZARD_RADIUS)
            .fold(0.0, f32::max);
        assert!(
            widest >= 1.5 * w.paddle_width - 0.01,
            "seed {seed}: {widest}"
        );
    }
}

#[test]
fn a_laser_damages_the_boss_like_a_ball() {
    let mut w = boss_world(1);
    let b = boss(&w).clone();
    w.lasers.push(LaserBolt {
        x: b.x + b.w * 0.5,
        y: b.y + b.h + LASER_HEIGHT,
    });
    let mut events = Vec::new();
    w.step_lasers(FRAME, &mut events);
    assert_eq!(boss(&w).hp, b.hp - 1);
    assert_eq!(boss(&w).hit_flash, 1.0);
    assert!(w.lasers.is_empty());
    assert!(matches!(events[..], [GameEvent::BrickHit { .. }]));
}

#[test]
fn every_quarter_of_boss_hp_drops_one_bonus() {
    for seed in 0..SEEDS {
        let mut w = boss_world(1);
        w.reseed(seed);
        let max = boss(&w).max_hp;
        let mut dropped = 0;
        for _ in 0..max {
            w.damage_boss(1, (0.0, 0.0), &mut Vec::new());
            assert!(w.capsules.iter().all(|c| !c.kind.is_malus()));
            dropped += w.capsules.len();
            w.capsules.clear();
        }
        assert!(w.boss.is_none());
        assert_eq!(dropped, 3, "the fourth quarter is the kill");
    }
}

#[test]
fn a_boss_bonus_respects_the_capsule_limit() {
    let mut w = boss_world(1);
    for _ in 0..MAX_CAPSULES {
        w.capsules.push(PowerUpCapsule {
            x: 500.0,
            y: 500.0,
            radius: 30.0,
            kind: PowerUpKind::Slow,
        });
    }
    let quarter = boss(&w).max_hp.div_ceil(4);
    w.damage_boss(quarter, (0.0, 0.0), &mut Vec::new());
    assert_eq!(w.capsules.len(), MAX_CAPSULES);
}

#[test]
fn a_strike_destroys_a_brick_without_any_reward() {
    let mut w = world();
    w.config.gameplay.powerup_drop_chance = 1.0;
    let bricks = w.bricks.len();
    let mut events = Vec::new();
    w.strike(&mut events);
    assert!(w.bricks.len() < bricks);
    assert_eq!((w.score, w.combo), (0, 0));
    assert!(w.capsules.is_empty());
    assert!(events.iter().all(|e| !matches!(
        e,
        GameEvent::BrickHit { points, .. } if *points > 0
    )));
}

#[test]
fn a_strike_hits_the_boss_once_no_brick_is_left() {
    let mut w = boss_world(1);
    w.load_from_rows(&["#".to_string()], true, 1);
    let max = boss(&w).max_hp;
    let mut events = Vec::new();
    w.strike(&mut events);
    assert_eq!(boss(&w).hp, max - 1);
    assert_eq!(w.score, 0);
    assert!(events
        .iter()
        .any(|e| matches!(e, GameEvent::LightningBolt { .. })));
}

#[test]
fn the_fast_target_counts_brick_and_boss_hp() {
    let mut w = world();
    // One two-hit brick, one plain, one ghost (two hits), one steel.
    w.load_from_rows(&["61G#".to_string()], true, 1);
    let cfg = w.config.gameplay.fast_target;
    let boss_hp = boss(&w).max_hp as f32;
    let expected = cfg.base_sec
        + cfg.sec_per_brick_hp * 5.0
        + cfg.boss_base_sec
        + cfg.sec_per_boss_hp * boss_hp;
    assert!((w.fast_target_sec() - expected).abs() < 1e-3);
    w.load_from_rows(&["61G#".to_string()], false, 1);
    let regular = cfg.base_sec + cfg.sec_per_brick_hp * 5.0;
    assert!((w.fast_target_sec() - regular).abs() < 1e-3);
}
