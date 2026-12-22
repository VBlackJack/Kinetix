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

use serde::{Deserialize, Serialize};

/// Maximum length, in characters, of a level name (boss suffix included).
pub const MAX_LEVEL_NAME_LEN: usize = 24;

/// Default speed added by a bumper hit, used when a config predates the field.
const DEFAULT_BUMPER_SPEED_BOOST: f32 = 140.0;
/// Default time a bumper boost takes to fade out, used when a config predates the field.
const DEFAULT_BUMPER_BOOST_DECAY_SEC: f32 = 1.5;
/// Default time a damaged regenerating brick needs to heal, used when a config predates the field.
const DEFAULT_REGEN_DELAY_SEC: f32 = 4.0;

fn default_bumper_speed_boost() -> f32 {
    DEFAULT_BUMPER_SPEED_BOOST
}

fn default_bumper_boost_decay_sec() -> f32 {
    DEFAULT_BUMPER_BOOST_DECAY_SEC
}

fn default_regen_delay_sec() -> f32 {
    DEFAULT_REGEN_DELAY_SEC
}

/// Seconds in flight without a paddle contact or damage dealt before a ball is nudged.
const DEFAULT_BALL_TRAP_NUDGE_SEC: f32 = 10.0;
/// Size of that nudge, in degrees.
const DEFAULT_BALL_TRAP_NUDGE_DEG: f32 = 7.0;

fn default_ball_trap_nudge_sec() -> f32 {
    DEFAULT_BALL_TRAP_NUDGE_SEC
}

fn default_ball_trap_nudge_deg() -> f32 {
    DEFAULT_BALL_TRAP_NUDGE_DEG
}

fn unit_factor() -> f32 {
    1.0
}

/// How a boss moves. Every movement keeps the same hitbox.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BossMovement {
    /// Horizontal runs from wall to wall.
    #[default]
    Sweep,
    /// A sweep with a sine wave on the vertical axis.
    Weave,
    /// A short stop, then a fast run.
    Dash,
    /// Fades out, reappears elsewhere.
    Blink,
}

/// What a boss fires.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BossAttack {
    /// Two shots straight down from the turrets.
    #[default]
    Twin,
    /// Three spreading shots.
    Fan,
    /// One faster shot at the paddle.
    Aimed,
    /// A row of shots over the whole width with one safe gap.
    Rain,
}

/// One movement and one attack, active while the boss hp ratio is below `below_hp_ratio`.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct BossPhase {
    #[serde(default)]
    pub movement: BossMovement,
    #[serde(default)]
    pub attack: BossAttack,
    /// The last phase of a pattern whose value is above the current hp ratio is the active one.
    #[serde(default = "unit_factor")]
    pub below_hp_ratio: f32,
    #[serde(default = "unit_factor")]
    pub speed_scale: f32,
    #[serde(default = "unit_factor")]
    pub fire_interval_scale: f32,
    #[serde(default = "unit_factor")]
    pub hazard_speed_scale: f32,
}

impl Default for BossPhase {
    fn default() -> Self {
        Self {
            movement: BossMovement::default(),
            attack: BossAttack::default(),
            below_hp_ratio: unit_factor(),
            speed_scale: unit_factor(),
            fire_interval_scale: unit_factor(),
            hazard_speed_scale: unit_factor(),
        }
    }
}

/// Phases of the boss of one world, the first one at full hp.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BossPattern {
    pub phases: Vec<BossPhase>,
}

/// Shared tuning of the boss movements and attacks.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(default)]
pub struct BossTuning {
    /// Highest rise of a weaving boss above its resting line, in pixels.
    pub weave_amplitude: f32,
    pub weave_period_sec: f32,
    pub dash_pause_sec: f32,
    pub dash_run_sec: f32,
    /// Speed of a dash run relative to a sweep.
    pub dash_speed_mult: f32,
    pub blink_period_sec: f32,
    /// Duration of the fade out, and of the fade in that follows the jump.
    pub blink_fade_sec: f32,
    /// Horizontal speed of the two outer shots of a fan.
    pub fan_side_speed: f32,
    pub aimed_speed_mult: f32,
    /// Distance between two neighbouring shots of a rain.
    pub rain_spacing: f32,
    /// Free width of the safe gap of a rain, in paddle widths.
    pub rain_gap_paddle_widths: f32,
    /// Warning shown before every volley.
    pub telegraph_sec: f32,
}

impl Default for BossTuning {
    fn default() -> Self {
        Self {
            weave_amplitude: 55.0,
            weave_period_sec: 3.2,
            dash_pause_sec: 0.7,
            dash_run_sec: 1.1,
            dash_speed_mult: 2.2,
            blink_period_sec: 4.0,
            blink_fade_sec: 0.4,
            fan_side_speed: 170.0,
            aimed_speed_mult: 1.35,
            rain_spacing: 180.0,
            rain_gap_paddle_widths: 1.5,
            telegraph_sec: 0.5,
        }
    }
}

/// Coefficients of the "fast" medal target time of a board.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(default)]
pub struct FastTargetConfig {
    pub base_sec: f32,
    pub sec_per_brick_hp: f32,
    /// Added once on a boss board.
    pub boss_base_sec: f32,
    pub sec_per_boss_hp: f32,
}

impl Default for FastTargetConfig {
    fn default() -> Self {
        Self {
            base_sec: 33.0,
            sec_per_brick_hp: 0.33,
            boss_base_sec: 7.0,
            sec_per_boss_hp: 1.14,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArenaConfig {
    pub width: f32,
    pub height: f32,
    pub wall_top: f32,
    pub wall_side: f32,
    pub paddle_y: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PaddleConfig {
    pub default_width: f32,
    pub min_width: f32,
    pub max_width: f32,
    pub height: f32,
    pub width_step: f32,
    pub max_bounce_angle_deg: f32,
    pub laser_cooldown_sec: f32,
    pub laser_speed: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BallConfig {
    pub default_radius: f32,
    pub mega_radius: f32,
    pub default_speed: f32,
    pub min_speed: f32,
    pub max_speed: f32,
    pub speed_step_on_hit: f32,
    pub substeps: usize,
    /// Temporary speed added on top of the base speed by a bumper hit.
    #[serde(default = "default_bumper_speed_boost")]
    pub bumper_speed_boost: f32,
    /// Seconds a bumper boost takes to decay linearly back to zero.
    #[serde(default = "default_bumper_boost_decay_sec")]
    pub bumper_boost_decay_sec: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GameplayConfig {
    pub initial_lives: u32,
    pub powerup_drop_chance: f32,
    pub powerup_fall_speed: f32,
    pub powerup_radius: f32,
    pub combo_timeout_sec: f32,
    pub base_brick_score: u64,
    pub explosion_radius: f32,
    pub lightning_targets: usize,
    pub vortex_pull_strength: f32,
    pub vortex_max_energy: f32,
    pub vortex_drain_rate: f32,
    pub vortex_recharge_rate: f32,
    pub sudden_death_time_sec: f32,
    pub boss_base_hp: u32,
    pub boss_speed: f32,
    pub boss_fire_interval_sec: f32,
    pub boss_hazard_speed: f32,
    pub sudden_death_strike_interval_sec: f32,
    pub portal_cooldown_sec: f32,
    pub powerup_spawn_cooldown_sec: f32,
    pub powerup_min_spawn_distance: f32,
    pub powerup_wall_margin: f32,
    pub powerup_toast_sec: f32,
    pub slow_factor: f32,
    pub fast_factor: f32,
    pub shield_hits: u8,
    pub boss_hp_per_tier: u32,
    pub boss_speed_per_tier: f32,
    pub boss_kill_score_mult: u64,
    pub combo_step: u32,
    pub combo_max_mult: u32,
    pub multiball_spread_rad: f32,
    pub powerup_score_mult: u64,
    /// Seconds a damaged regenerating brick waits (since its last hit) before healing.
    #[serde(default = "default_regen_delay_sec")]
    pub regen_delay_sec: f32,
    #[serde(default = "default_ball_trap_nudge_sec")]
    pub ball_trap_nudge_sec: f32,
    #[serde(default = "default_ball_trap_nudge_deg")]
    pub ball_trap_nudge_deg: f32,
    /// Boss pattern of each world, world 1 first. A world without an entry sweeps and fires twins.
    #[serde(default)]
    pub boss_patterns: Vec<BossPattern>,
    #[serde(default)]
    pub boss_tuning: BossTuning,
    #[serde(default)]
    pub fast_target: FastTargetConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GameConfig {
    pub arena: ArenaConfig,
    pub paddle: PaddleConfig,
    pub ball: BallConfig,
    pub gameplay: GameplayConfig,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RenderStyle {
    NeonGlow,
    IndustrialMetal,
    BeveledClassic,
    WireframeHolo,
    CrystalFacet,
    VolcanicCore,
    CryoGlass,
    OutrunGold,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThemeDef {
    pub id: String,
    pub name_key: String,
    pub style: RenderStyle,
    pub bg_top: [u8; 4],
    pub bg_bottom: [u8; 4],
    pub grid_color: [u8; 4],
    pub border_color: [u8; 4],
    pub paddle_core: [u8; 4],
    pub paddle_accent: [u8; 4],
    pub ball_core: [u8; 4],
    pub ball_glow: [u8; 4],
    pub fireball_glow: [u8; 4],
    pub lightning_color: [u8; 4],
    pub text_primary: [u8; 4],
    pub text_accent: [u8; 4],
    pub brick_palette: Vec<[u8; 4]>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThemeRegistry {
    pub themes: Vec<ThemeDef>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LevelDef {
    pub id: usize,
    #[serde(default = "default_world")]
    pub world: usize,
    pub name: String,
    #[serde(default)]
    pub boss: bool,
    pub rows: Vec<String>,
    /// Optional brick cell geometry. `None` keeps the coarse default grid.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cell: Option<CellSize>,
}

/// Row height and gap, in pixels, of a fine brick grid. The brick width still follows from the
/// row length.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CellSize {
    pub h: f32,
    pub gap: f32,
}

fn default_world() -> usize {
    1
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LevelPack {
    pub levels: Vec<LevelDef>,
}
