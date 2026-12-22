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

//! The HUD: top bar, hotkey line, end screen boxes and the developer panel.

use super::{rgba, txt, BONUS_COLOR, MALUS_COLOR};
use crate::dev::DevState;
use crate::session::VictoryOutcome;
use crate::tuning::*;
use crate::vfx::{draw_rounded_rect, fit_font_size, BADGE_FONT_SIZE_MIN};
use kinetix_core::config::ThemeDef;
use kinetix_core::i18n::{I18nCatalog, Language};
use kinetix_core::physics::{GameWorld, SessionStatus};
use macroquad::prelude::*;

/// True when the sudden death banner is due: the board has sudden death and its timer ran out.
pub(crate) fn sudden_death_banner_due(world: &GameWorld) -> bool {
    world.sudden_death_enabled()
        && world.level_elapsed >= world.config.gameplay.sudden_death_time_sec
}

/// Locale key of the line under the victory title, which names where the next input leads.
pub(crate) fn victory_sub_key(outcome: VictoryOutcome, touch_mode: bool) -> &'static str {
    match (outcome, touch_mode) {
        (VictoryOutcome::NextLevel, false) => "status.victory_sub",
        (VictoryOutcome::NextLevel, true) => "status.victory_sub_touch",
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

pub(crate) struct HudContext<'a> {
    /// Where a victory on this board leads.
    pub(crate) victory_outcome: VictoryOutcome,
    pub(crate) touch_mode: bool,
    pub(crate) world: &'a GameWorld,
    /// One-based number and name of the board being played.
    pub(crate) level_number: usize,
    pub(crate) level_name: &'a str,
    pub(crate) theme: &'a ThemeDef,
    pub(crate) i18n: &'a I18nCatalog,
    pub(crate) lang: Language,
    pub(crate) font: &'a Font,
    pub(crate) editor_mode: bool,
    pub(crate) rt_w: u32,
    pub(crate) rt_h: u32,
}

pub(crate) fn draw_hud(ctx: &HudContext) {
    let HudContext {
        world,
        level_number,
        level_name,
        theme,
        i18n,
        lang,
        font,
        editor_mode,
        rt_w,
        rt_h,
        victory_outcome,
        touch_mode,
    } = *ctx;
    let pri = rgba(theme.text_primary);
    let acc = rgba(theme.text_accent);
    let border = rgba(theme.border_color);

    // Sleek Compact Top Dashboard Bar
    draw_rounded_rect(
        HUD_BAR_X,
        HUD_BAR_Y,
        HUD_BAR_W,
        HUD_BAR_H,
        HUD_BAR_RADIUS,
        Color::new(border.r, border.g, border.b, HUD_BAR_BORDER_ALPHA),
    );
    draw_rounded_rect(
        HUD_BAR_X + HUD_BAR_INSET,
        HUD_BAR_Y + HUD_BAR_INSET,
        HUD_BAR_W - 2.0 * HUD_BAR_INSET,
        HUD_BAR_H - 2.0 * HUD_BAR_INSET,
        HUD_BAR_RADIUS - HUD_BAR_INSET,
        rgba(HUD_BAR_COLOR),
    );
    let text_x = HUD_BAR_X + HUD_TEXT_DX;
    let right_x = HUD_BAR_X + HUD_RIGHT_DX;

    let top_bar = format!(
        "{}   |   {}: {:07} ({}: {:07})   |   {}: {}   |   {}: x{}   |   {} {}: {}",
        i18n.t("app.title"),
        i18n.t("hud.score"),
        world.score,
        i18n.t("hud.high_score"),
        world.high_score,
        i18n.t("hud.lives"),
        world.lives,
        i18n.t("hud.combo"),
        world.combo.max(1),
        i18n.t("hud.level"),
        level_number,
        level_name
    );
    txt(
        font,
        &top_bar,
        text_x,
        HUD_TOP_TEXT_Y,
        HUD_TOP_TEXT_SIZE,
        pri,
    );

    let perf_badge = format!("{}x{} px | {} {}", rt_w, rt_h, get_fps(), i18n.t("hud.fps"));
    txt(
        font,
        &perf_badge,
        right_x,
        HUD_PERF_Y,
        HUD_RIGHT_TEXT_SIZE,
        acc,
    );

    let v_ratio = (world.vortex_energy / world.config.gameplay.vortex_max_energy).clamp(0.0, 1.0);
    txt(
        font,
        i18n.t("hud.vortex"),
        right_x,
        HUD_VORTEX_LABEL_Y,
        HUD_RIGHT_TEXT_SIZE,
        pri,
    );
    let vortex_x = HUD_BAR_X + HUD_VORTEX_BAR_DX;
    draw_rounded_rect(
        vortex_x,
        HUD_VORTEX_BAR_Y,
        HUD_VORTEX_BAR_W,
        HUD_VORTEX_BAR_H,
        HUD_VORTEX_BAR_H * 0.5,
        rgba(HUD_VORTEX_BAR_COLOR),
    );
    draw_rounded_rect(
        vortex_x,
        HUD_VORTEX_BAR_Y,
        (HUD_VORTEX_BAR_W * v_ratio).max(HUD_VORTEX_BAR_MIN_W),
        HUD_VORTEX_BAR_H,
        HUD_VORTEX_BAR_H * 0.5,
        acc,
    );

    // Shrinks (down to the badge minimum) instead of running under the right-hand block.
    let sub_bar = build_sub_bar(i18n, theme, lang);
    let sub_size = fit_font_size(
        |size| measure_text(&sub_bar, Some(font), size, 1.0).width,
        HUD_SUB_TEXT_SIZE,
        BADGE_FONT_SIZE_MIN,
        HUD_SUB_BAR_MAX_W,
    );
    txt(font, &sub_bar, text_x, HUD_SUB_TEXT_Y, sub_size, acc);

    if editor_mode {
        txt(
            font,
            i18n.t("editor.banner"),
            HUD_BANNER_X,
            HUD_BANNER_Y,
            HUD_BANNER_SIZE,
            acc,
        );
        let help = i18n.t("editor.instructions");
        let help_size = fit_font_size(
            |size| measure_text(help, Some(font), size, 1.0).width,
            HUD_FOOTER_SIZE,
            BADGE_FONT_SIZE_MIN,
            HUD_FOOTER_MAX_W,
        );
        txt(font, help, HUD_BANNER_X, HUD_FOOTER_Y, help_size, pri);
        txt(
            font,
            i18n.t("editor.library.save_hint"),
            HUD_BANNER_X,
            HUD_EDITOR_SAVE_HINT_Y,
            HUD_FOOTER_SIZE,
            pri,
        );
        return;
    }

    if sudden_death_banner_due(world) {
        txt(
            font,
            i18n.t("status.sudden_death"),
            HUD_BANNER_X,
            HUD_SUDDEN_DEATH_Y,
            HUD_SUDDEN_DEATH_SIZE,
            acc,
        );
    }

    if world.last_powerup_timer > 0.0 {
        if let Some(kind) = world.last_powerup {
            let msg = i18n.t(kind.i18n_key());
            let toast_col = rgba(if kind.is_malus() {
                MALUS_COLOR
            } else {
                BONUS_COLOR
            });
            let dims = measure_text(msg, Some(font), TOAST_FONT_SIZE, 1.0);
            let bw = dims.width + 2.0 * TOAST_PAD_X;
            let bx = world.config.arena.width * 0.5 - bw * 0.5;
            draw_rounded_rect(bx, TOAST_Y, bw, TOAST_H, TOAST_RADIUS, toast_col);
            draw_rounded_rect(
                bx + TOAST_BORDER,
                TOAST_Y + TOAST_BORDER,
                bw - 2.0 * TOAST_BORDER,
                TOAST_H - 2.0 * TOAST_BORDER,
                TOAST_RADIUS - TOAST_BORDER,
                rgba(TOAST_BG_COLOR),
            );
            txt(
                font,
                msg,
                bx + TOAST_PAD_X,
                TOAST_Y + TOAST_TEXT_DY,
                TOAST_FONT_SIZE,
                toast_col,
            );
        }
    }
    if world.balls.iter().any(|b| b.stuck_offset.is_some()) {
        txt(
            font,
            i18n.t("controls.launch_hint"),
            HUD_HINT_X,
            HUD_HINT_Y,
            HUD_FOOTER_SIZE,
            pri,
        );
    } else if world.laser_active {
        txt(
            font,
            i18n.t("controls.laser_hint"),
            HUD_HINT_X,
            HUD_HINT_Y,
            HUD_FOOTER_SIZE,
            acc,
        );
    }

    match world.status {
        // The pause menu draws the paused state.
        SessionStatus::Paused => {}
        SessionStatus::Victory => {
            draw_overlay_box(
                font,
                i18n.t("status.victory"),
                i18n.t(victory_sub_key(victory_outcome, touch_mode)),
                acc,
                pri,
            );
        }
        SessionStatus::GameOver => {
            draw_overlay_box(
                font,
                i18n.t("status.game_over"),
                i18n.t(game_over_sub_key(touch_mode)),
                acc,
                pri,
            );
        }
        SessionStatus::Playing => {}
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

pub(crate) fn draw_overlay_box(
    font: &Font,
    title: &str,
    subtitle: &str,
    title_col: Color,
    sub_col: Color,
) {
    draw_rounded_rect(
        OVERLAY_X,
        OVERLAY_Y,
        OVERLAY_W,
        OVERLAY_H,
        OVERLAY_RADIUS,
        title_col,
    );
    draw_rounded_rect(
        OVERLAY_X + OVERLAY_BORDER,
        OVERLAY_Y + OVERLAY_BORDER,
        OVERLAY_W - 2.0 * OVERLAY_BORDER,
        OVERLAY_H - 2.0 * OVERLAY_BORDER,
        OVERLAY_RADIUS - OVERLAY_BORDER,
        rgba(OVERLAY_COLOR),
    );
    txt(
        font,
        title,
        OVERLAY_X + OVERLAY_TEXT_DX,
        OVERLAY_Y + OVERLAY_TITLE_DY,
        OVERLAY_TITLE_SIZE,
        title_col,
    );
    txt(
        font,
        subtitle,
        OVERLAY_X + OVERLAY_TEXT_DX,
        OVERLAY_Y + OVERLAY_SUB_DY,
        OVERLAY_SUB_SIZE,
        sub_col,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{catalogs, text_width};
    use crate::{RAW_EN, RAW_FONT, RAW_FR, RAW_GAME_CONFIG, RAW_LEVELS, RAW_THEMES};
    use kinetix_app::play_source::PlaySource;
    use kinetix_core::config::{GameConfig, LevelPack, ThemeRegistry};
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
}
