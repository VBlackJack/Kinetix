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

//! The HUD: the desktop bar, the touch HUD, banners, end screens and the developer panel.

mod banners;
mod bar;
mod end_screen;
mod touch_hud;

pub(crate) use end_screen::{CardMedals, ResultCard};
pub(crate) use touch_hud::{draw_touch_hud, TouchScreen};

use super::{rgba, txt, MALUS_COLOR};
use crate::dev::DevState;
use crate::session::VictoryOutcome;
use crate::tuning::*;
use crate::vfx::{draw_rounded_rect, fit_font_size};
use kinetix_app::daily::DailyState;
use kinetix_app::menu::PageId;
use kinetix_app::play_source::PlaySource;
use kinetix_core::config::ThemeDef;
use kinetix_core::i18n::{I18nCatalog, Language};
use kinetix_core::physics::{GameWorld, SessionStatus};
use macroquad::prelude::*;

/// True when the sudden death banner is due: the board has sudden death and its timer ran out.
pub(crate) fn sudden_death_banner_due(world: &GameWorld) -> bool {
    world.sudden_death_enabled()
        && world.level_elapsed >= world.config.gameplay.sudden_death_time_sec
}

/// Device the player is using, which decides the wording of prompts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum InputKind {
    Mouse,
    Keyboard,
    Touch,
}

/// Locale key of the line under the victory title, which names where the next input leads.
pub(crate) fn victory_sub_key(outcome: VictoryOutcome, touch_mode: bool) -> &'static str {
    match (outcome, touch_mode) {
        (VictoryOutcome::NextLevel, false) => "status.victory_sub",
        (VictoryOutcome::NextLevel, true) => "status.victory_sub_touch",
        (VictoryOutcome::ToTitle(PageId::Daily), false) => "status.victory_sub_daily",
        (VictoryOutcome::ToTitle(PageId::Daily), true) => "status.victory_sub_daily_touch",
        (VictoryOutcome::ToTitle(_), false) => "status.victory_sub_list",
        (VictoryOutcome::ToTitle(_), true) => "status.victory_sub_list_touch",
        (VictoryOutcome::ToEditor, false) => "status.victory_sub_editor",
        (VictoryOutcome::ToEditor, true) => "status.victory_sub_editor_touch",
    }
}

/// Locale key of the line under the game over title.
pub(crate) fn game_over_sub_key(touch_mode: bool) -> &'static str {
    if touch_mode {
        "status.game_over_sub_touch"
    } else {
        "status.game_over_sub"
    }
}

/// Locale key of the next step line of an end screen for the device in use.
pub(crate) fn next_step_key(
    status: SessionStatus,
    outcome: VictoryOutcome,
    input: InputKind,
) -> &'static str {
    let victory = status == SessionStatus::Victory;
    match (input, victory) {
        (InputKind::Keyboard, true) => match outcome {
            VictoryOutcome::NextLevel => "status.victory_sub_keys",
            VictoryOutcome::ToTitle(PageId::Daily) => "status.victory_sub_daily_keys",
            VictoryOutcome::ToTitle(_) => "status.victory_sub_list_keys",
            VictoryOutcome::ToEditor => "status.victory_sub_editor_keys",
        },
        (InputKind::Keyboard, false) => "status.game_over_sub_keys",
        (_, true) => victory_sub_key(outcome, input == InputKind::Touch),
        (_, false) => game_over_sub_key(input == InputKind::Touch),
    }
}

/// HUD animation and dismissal state kept between frames.
#[derive(Debug, Clone, Default)]
pub(crate) struct HudState {
    combo_seen: u32,
    /// Remaining strength of the combo pulse, 1 right after the combo rose.
    pulse: f32,
    /// Seconds the rotate hint has been on screen.
    hint_age: f32,
    hint_dismissed: bool,
}

impl HudState {
    /// Advances the animations by one frame.
    pub(crate) fn advance(&mut self, combo: u32, dt: f32, reduce_motion: bool) {
        self.pulse = (self.pulse - dt / HUD_COMBO_PULSE_SEC).max(0.0);
        if combo > self.combo_seen && combo > 1 && !reduce_motion {
            self.pulse = 1.0;
        }
        self.combo_seen = combo;
    }

    fn combo_scale(&self) -> f32 {
        1.0 + HUD_COMBO_PULSE_SCALE * self.pulse
    }

    fn rotate_hint_visible(&self) -> bool {
        !self.hint_dismissed && self.hint_age < ROTATE_HINT_SEC
    }
}

/// What the HUD says above the name of the board.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Heading {
    /// The number of a campaign sector.
    Sector(usize),
    /// The locale key of the mode the board belongs to.
    Mode(&'static str),
    /// The name says it all.
    None,
}

/// Only the campaign numbers its boards as sectors.
pub(crate) fn hud_heading(source: PlaySource, number: usize) -> Heading {
    match source {
        PlaySource::Campaign => Heading::Sector(number),
        PlaySource::Daily { .. } => Heading::Mode("daily.title"),
        PlaySource::Satisfaction => Heading::Mode("menu.home.button.satisfaction"),
        PlaySource::Library(_) => Heading::Mode("menu.home.button.library"),
        PlaySource::Shared | PlaySource::EditorTest => Heading::None,
    }
}

/// The record shown beside the score: the best of today's daily on the daily board, the
/// campaign high score elsewhere.
pub(crate) fn hud_best(source: PlaySource, high_score: u64, daily: &DailyState) -> u64 {
    match source {
        PlaySource::Daily { day } => daily.results(day).map_or(0, |r| r.best_score()),
        _ => high_score,
    }
}

impl Heading {
    /// The line of the heading, if it has one.
    pub(crate) fn text(self, i18n: &I18nCatalog) -> Option<String> {
        match self {
            Self::Sector(number) => Some(format!("{} {number}", i18n.t("hud.level"))),
            Self::Mode(key) => Some(i18n.t(key).to_owned()),
            Self::None => None,
        }
    }
}

pub(crate) struct HudContext<'a> {
    /// Where a victory on this board leads.
    pub(crate) victory_outcome: VictoryOutcome,
    pub(crate) input: InputKind,
    pub(crate) world: &'a GameWorld,
    /// One-based number and name of the board being played.
    pub(crate) heading: Heading,
    /// Record shown beside the score.
    pub(crate) best: u64,
    pub(crate) level_name: &'a str,
    pub(crate) theme: &'a ThemeDef,
    /// The renderer follows the world: the hints say so instead of naming the one drawn.
    pub(crate) renderer_auto: bool,
    pub(crate) i18n: &'a I18nCatalog,
    pub(crate) lang: Language,
    pub(crate) font: &'a Font,
    pub(crate) editor_mode: bool,
    /// Shows the resolution and frame rate.
    pub(crate) dev_mode: bool,
    pub(crate) rt_w: u32,
    pub(crate) rt_h: u32,
    /// What the end screen reports about the board.
    pub(crate) card: ResultCard,
    pub(crate) state: &'a HudState,
}

fn perf_badge(ctx: &HudContext) -> String {
    format!(
        "{}x{} px | {} {}",
        ctx.rt_w,
        ctx.rt_h,
        get_fps(),
        ctx.i18n.t("hud.fps")
    )
}

fn ball_waiting(world: &GameWorld) -> bool {
    world.balls.iter().any(|b| b.stuck_offset.is_some())
}

/// The HUD in arena coordinates. Touch screens draw it with [`draw_touch_hud`] instead.
pub(crate) fn draw_hud(ctx: &HudContext) {
    bar::draw_bar(ctx);
    if ctx.editor_mode {
        bar::draw_editor_help(ctx);
        return;
    }
    banners::draw_arena_banners(ctx);
    bar::draw_hints(ctx);
    match ctx.world.status {
        // The pause menu draws the paused state.
        SessionStatus::Paused | SessionStatus::Playing => {}
        SessionStatus::Victory | SessionStatus::GameOver => {
            let arena = &ctx.world.config.arena;
            end_screen::draw_end_screen(
                ctx,
                Rect::new(0.0, 0.0, arena.width, arena.height),
                &end_screen::ARENA_CARD,
            );
        }
    }
}

/// Second HUD line: current renderer, the hotkey reminders and the active language.
pub(crate) fn build_sub_bar(i18n: &I18nCatalog, theme: &ThemeDef, lang: Language) -> String {
    let level_hint = LEVEL_CHEAT_ENABLED.then(|| i18n.t("controls.level_hint").to_string());
    [
        Some(format!(
            "{}: {}",
            i18n.t("hud.theme"),
            i18n.t(&theme.name_key)
        )),
        Some(i18n.t("controls.theme_hint").to_string()),
        Some(i18n.t("controls.lang_hint").to_string()),
        level_hint,
        Some(i18n.t("controls.editor_hint").to_string()),
        Some(i18n.t("controls.mute_hint").to_string()),
        Some(i18n.t("controls.pause_hint").to_string()),
        Some(i18n.t("controls.restart_hint").to_string()),
        Some(format!("[{}: {}]", i18n.t("hud.lang"), lang.code())),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(HUD_SUB_BAR_SEPARATOR)
}

/// Text lines of the developer panel under the badge: state first, then the optional key help.
pub(crate) fn dev_panel_lines(
    i18n: &I18nCatalog,
    dev: &DevState,
    level_count: usize,
) -> Vec<String> {
    let mut lines = vec![i18n
        .t("dev.powerup.selected")
        .replace(DEV_NAME_PLACEHOLDER, i18n.t(dev.selected_kind().i18n_key()))];
    lines.push(
        i18n.t(if dev.invulnerable {
            "dev.status.invulnerable_on"
        } else {
            "dev.status.invulnerable_off"
        })
        .to_string(),
    );
    if !dev.buffer.is_empty() {
        lines.push(
            i18n.t("dev.level.prompt")
                .replace(DEV_MAX_PLACEHOLDER, &level_count.to_string())
                .replace(DEV_VALUE_PLACEHOLDER, &dev.buffer),
        );
    }
    if dev.help_visible {
        lines.extend(DEV_HELP_KEYS.iter().map(|key| i18n.t(key).to_string()));
    }
    lines
}

pub(crate) fn draw_dev_panel(
    dev: &DevState,
    i18n: &I18nCatalog,
    theme: &ThemeDef,
    font: &Font,
    level_count: usize,
) {
    let lines = dev_panel_lines(i18n, dev, level_count);
    let height = 2.0 * DEV_PANEL_PAD + DEV_LINE_H * (lines.len() as f32 + 1.0);
    draw_rounded_rect(
        DEV_PANEL_X,
        DEV_PANEL_Y,
        DEV_PANEL_W,
        height,
        DEV_PANEL_RADIUS,
        rgba(DEV_PANEL_COLOR),
    );
    let x = DEV_PANEL_X + DEV_PANEL_PAD;
    let mut y = DEV_PANEL_Y + DEV_PANEL_PAD + DEV_LINE_H;
    txt(
        font,
        i18n.t("dev.badge"),
        x,
        y,
        DEV_BADGE_SIZE,
        rgba(MALUS_COLOR),
    );
    for line in &lines {
        y += DEV_LINE_H;
        let size = fit_font_size(
            |s| measure_text(line, Some(font), s, 1.0).width,
            DEV_TEXT_SIZE,
            DEV_TEXT_SIZE_MIN,
            DEV_TEXT_MAX_W,
        );
        txt(font, line, x, y, size, rgba(theme.text_primary));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cleared_daily_announces_the_daily_page() {
        let daily = VictoryOutcome::ToTitle(PageId::Daily);
        let list = VictoryOutcome::ToTitle(PageId::Chapters);
        for raw in [
            include_str!("../../../../assets/locales/en.json"),
            include_str!("../../../../assets/locales/fr.json"),
        ] {
            let i18n = I18nCatalog::from_json_str(raw).expect("catalog");
            for input in [InputKind::Mouse, InputKind::Keyboard, InputKind::Touch] {
                let key = next_step_key(SessionStatus::Victory, daily, input);
                assert_ne!(key, next_step_key(SessionStatus::Victory, list, input));
                assert_ne!(i18n.t(key), key, "missing {key}");
            }
        }
    }

    #[test]
    fn only_campaign_boards_are_numbered_and_the_daily_shows_its_own_record() {
        let daily = PlaySource::Daily { day: 7 };
        assert_eq!(hud_heading(PlaySource::Campaign, 38), Heading::Sector(38));
        assert_eq!(hud_heading(daily, 38), Heading::Mode("daily.title"));
        for source in [
            PlaySource::Satisfaction,
            PlaySource::Library(1),
            PlaySource::Shared,
            PlaySource::EditorTest,
        ] {
            assert!(!matches!(hud_heading(source, 3), Heading::Sector(_)));
        }
        let mut state = DailyState::default();
        assert_eq!(hud_best(daily, 48200, &state), 0);
        assert_eq!(hud_best(PlaySource::Campaign, 48200, &state), 48200);
        let run = kinetix_app::records::RunResult {
            time_sec: 30.0,
            lives_lost: 0,
            fast_target_sec: 60.0,
            score: 700,
        };
        state.register(7, &run);
        assert_eq!(hud_best(daily, 48200, &state), 700);
    }
    use crate::tests::{catalogs, text_width};
    use crate::{RAW_EN, RAW_FONT, RAW_FR, RAW_GAME_CONFIG, RAW_LEVELS, RAW_THEMES};
    use kinetix_app::play_source::PlaySource;
    use kinetix_core::config::{GameConfig, LevelPack, ThemeRegistry};
    use kinetix_core::physics::{BrickKind, GameWorld};
    use std::collections::BTreeSet;

    #[test]
    fn editor_help_line_fits_the_arena_width() {
        let face = ttf_parser::Face::parse(RAW_FONT, 0).expect("valid font");
        let cfg: GameConfig = serde_json::from_str(RAW_GAME_CONFIG).expect("config");
        assert_eq!(HUD_FOOTER_MAX_W, cfg.arena.width - 2.0 * HUD_BANNER_X);
        for (code, catalog) in catalogs() {
            let width = text_width(
                &face,
                catalog.t("editor.instructions"),
                HUD_FOOTER_SIZE as f32,
            );
            assert!(
                width <= HUD_FOOTER_MAX_W,
                "{code}: editor help is {width:.0}px, limit {HUD_FOOTER_MAX_W:.0}px"
            );
        }
    }

    #[test]
    fn the_editor_lines_stay_clear_of_every_brick_and_of_each_other() {
        let cfg: GameConfig = serde_json::from_str(RAW_GAME_CONFIG).expect("config");
        let levels: LevelPack = serde_json::from_str(RAW_LEVELS).expect("levels");
        let paddle_top = cfg.arena.paddle_y - cfg.paddle.height;
        let middle = cfg.arena.width * 0.5;
        let height = cfg.arena.height;
        let mut world = GameWorld::new(cfg, &levels.levels);
        world.clear_bricks();
        // Painting down the whole arena fills every row the editor has.
        for y in 0..height as u16 {
            world.paint_brick_at(middle, f32::from(y), Some(BrickKind::Explosive));
        }
        let lowest = world.bricks.iter().map(|b| b.y + b.h).fold(0.0, f32::max);
        assert!(lowest > 0.0, "nothing was painted");
        assert!(HUD_BANNER_Y - f32::from(HUD_BANNER_SIZE) > lowest);
        assert!(HUD_EDITOR_SAVE_HINT_Y - f32::from(HUD_FOOTER_SIZE) >= HUD_BANNER_Y);
        assert!(HUD_EDITOR_SAVE_HINT_Y < paddle_top);
        assert!(HUD_EDITOR_SAVE_HINT_Y < HUD_FOOTER_Y - f32::from(HUD_FOOTER_SIZE));
    }

    #[test]
    fn hud_sub_bar_fits_beside_the_right_hand_block() {
        let face = ttf_parser::Face::parse(RAW_FONT, 0).expect("valid font");
        let themes: ThemeRegistry = serde_json::from_str(RAW_THEMES).expect("themes");
        let limit = HUD_SUB_BAR_MAX_W;
        for (code, raw, lang) in [("en", RAW_EN, Language::En), ("fr", RAW_FR, Language::Fr)] {
            let i18n = I18nCatalog::from_json_str(raw).expect("catalog");
            for theme in &themes.themes {
                let line = build_sub_bar(&i18n, theme, lang);
                let width = text_width(&face, &line, HUD_SUB_TEXT_SIZE as f32);
                assert!(
                    width <= limit,
                    "{code}/{}: sub bar is {width:.0}px, limit {limit:.0}px",
                    theme.name_key
                );
            }
        }
    }

    #[test]
    fn dev_panel_lines_fit_the_panel_in_both_languages() {
        let face = ttf_parser::Face::parse(RAW_FONT, 0).expect("valid font");
        for (code, catalog) in catalogs() {
            let mut dev = DevState {
                help_visible: true,
                buffer: "9".repeat(DEV_SECTOR_DIGITS_MAX),
                ..DevState::default()
            };
            for idx in 0..kinetix_core::physics::PowerUpKind::all().len() {
                dev.selected_powerup = idx;
                for invulnerable in [false, true] {
                    dev.invulnerable = invulnerable;
                    for line in dev_panel_lines(&catalog, &dev, 9999) {
                        let width = text_width(&face, &line, DEV_TEXT_SIZE as f32);
                        assert!(
                            width <= DEV_TEXT_MAX_W,
                            "{code}: dev line '{line}' is {width:.0}px, limit {DEV_TEXT_MAX_W:.0}px"
                        );
                    }
                }
            }
            for key in DEV_HELP_KEYS {
                assert_ne!(catalog.t(key), key, "{code}: missing {key}");
            }
        }
    }

    #[test]
    fn dev_locale_strings_are_plain_ascii_punctuation() {
        for (code, catalog) in catalogs() {
            for key in [
                "dev.badge",
                "dev.toast.on",
                "dev.toast.off",
                "dev.level.prompt",
                "dev.powerup.selected",
                "dev.status.invulnerable_on",
                "dev.status.invulnerable_off",
            ]
            .into_iter()
            .chain(DEV_HELP_KEYS)
            {
                let text = catalog.t(key);
                assert_ne!(text, key, "{code}: missing {key}");
                assert!(
                    !text.chars().any(|c| matches!(
                        c,
                        '\u{2013}'
                            | '\u{2014}'
                            | '\u{2018}'
                            | '\u{2019}'
                            | '\u{201C}'
                            | '\u{201D}'
                            | '\u{00AB}'
                            | '\u{00BB}'
                            | '\u{2026}'
                            | '\u{00A0}'
                            | '\u{202F}'
                    )),
                    "{code}/{key}: typographic character"
                );
            }
        }
    }

    #[test]
    fn end_screen_lines_name_the_destination_and_fit_touch_players() {
        use kinetix_app::menu::PageId;
        let outcomes = [
            VictoryOutcome::NextLevel,
            VictoryOutcome::ToTitle(PageId::Library),
            VictoryOutcome::ToEditor,
        ];
        for (code, catalog) in catalogs() {
            let mut texts = BTreeSet::new();
            for outcome in outcomes {
                for touch in [false, true] {
                    let key = victory_sub_key(outcome, touch);
                    assert_ne!(catalog.t(key), key, "{code}: missing {key}");
                    texts.insert(catalog.t(key).to_owned());
                }
            }
            assert_eq!(texts.len(), 2 * outcomes.len(), "{code}: one line each");
            let touch_keys = outcomes
                .iter()
                .map(|&outcome| victory_sub_key(outcome, true))
                .chain([game_over_sub_key(true)]);
            for key in touch_keys {
                let text = catalog.t(key);
                assert_ne!(text, key, "{code}: missing {key}");
                let lower = text.to_lowercase();
                for word in ["click", "cliqu", "space", "espace", " r ", "tab"] {
                    assert!(!lower.contains(word), "{code}/{key}: {word}");
                }
            }
        }
    }

    #[test]
    fn sudden_death_banner_follows_the_pack_rules_and_the_timer() {
        let config: GameConfig = serde_json::from_str(RAW_GAME_CONFIG).expect("config");
        let pack: LevelPack = serde_json::from_str(RAW_LEVELS).expect("levels");
        let satisfaction = kinetix_app::satisfaction::satisfaction_pack().levels;
        let mut world = GameWorld::new(config, &pack.levels);
        world.load_pack_level(0, &pack.levels, PlaySource::Campaign.pack_rules());
        assert!(
            !sudden_death_banner_due(&world),
            "the timer has not run out"
        );
        world.level_elapsed = world.config.gameplay.sudden_death_time_sec;
        assert!(sudden_death_banner_due(&world));
        world.load_pack_level(0, &satisfaction, PlaySource::Satisfaction.pack_rules());
        world.level_elapsed = world.config.gameplay.sudden_death_time_sec * 2.0;
        assert!(
            !sudden_death_banner_due(&world),
            "no banner without sudden death"
        );
    }

    #[test]
    fn every_device_has_its_own_next_step_line() {
        use kinetix_app::menu::PageId;
        let outcomes = [
            VictoryOutcome::NextLevel,
            VictoryOutcome::ToTitle(PageId::Library),
            VictoryOutcome::ToEditor,
        ];
        let inputs = [InputKind::Mouse, InputKind::Keyboard, InputKind::Touch];
        for (code, catalog) in catalogs() {
            for status in [SessionStatus::Victory, SessionStatus::GameOver] {
                for outcome in outcomes {
                    let texts: BTreeSet<&str> = inputs
                        .iter()
                        .map(|&input| {
                            let key = next_step_key(status, outcome, input);
                            assert_ne!(catalog.t(key), key, "{code}: missing {key}");
                            catalog.t(key)
                        })
                        .collect();
                    assert_eq!(texts.len(), inputs.len(), "{code}");
                }
            }
        }
    }

    #[test]
    fn the_combo_pulses_only_when_it_rises_and_never_with_reduced_motion() {
        let mut state = HudState::default();
        state.advance(3, 0.0, false);
        assert!(state.combo_scale() > 1.0);
        state.advance(3, HUD_COMBO_PULSE_SEC, false);
        assert_eq!(state.combo_scale(), 1.0);
        state.advance(4, 0.0, true);
        assert_eq!(state.combo_scale(), 1.0);
    }
}
