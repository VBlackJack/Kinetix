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

//! The player's profile while the game runs: stored results, what the end screen says about the
//! board and the single warning owed when a save fails.

use crate::audio::SoundBank;
use crate::dev::DevState;
use crate::effects::Effects;
use crate::persist_audio_settings;
use crate::render::hud::{CardMedals, ResultCard};
use crate::render::{fit_ui_size, rgba, text_width, txt_centered, MALUS_COLOR};
use crate::session::{SaveTracker, Session};
use crate::tuning::*;
use crate::vfx::draw_rounded_rect;
use kinetix_app::achievements::{self, Achievement};
use kinetix_app::announce::Announcements;
use kinetix_app::daily::{self, DailyState};
use kinetix_app::prefs::{next_renderer, volume_or_max, Prefs};
use kinetix_app::records::Records;
use kinetix_app::run_record::Cached;
use kinetix_app::run_record::{
    ledger, report_board_on, BoardEnd, BoardReport, BoardTracker, Ledger,
};
use kinetix_app::storage::SaveError;
use kinetix_app::trails::{TrailCatalog, TrailDef, TrailSelection};
use kinetix_core::config::{LevelDef, ThemeDef};
use kinetix_core::i18n::I18nCatalog;
use kinetix_core::physics::GameWorld;
use macroquad::prelude::*;

/// Stored results and what is derived from them for the current board.
pub(crate) struct Profile {
    pub(crate) records: Records,
    pub(crate) daily: DailyState,
    pub(crate) trails: TrailCatalog,
    trail: TrailSelection,
    prefs: Prefs,
    /// The renderer follows the world of the sector.
    pub(crate) auto_renderer: bool,
    /// Messages about what was just unlocked.
    pub(crate) announcements: Announcements,
    pub(crate) tracker: BoardTracker,
    card: ResultCard,
    /// Something the menu shows from the profile changed.
    menu_changed: bool,
    /// Counts the changes of the records and daily results.
    revision: u64,
    /// Scans of the whole campaign, shown every frame.
    scans: Cached<(u64, usize), (u32, Vec<Achievement>)>,
    /// A save failed and the player has not been told yet.
    save_failed: bool,
    /// The warning is shown once per session.
    warned: bool,
}

/// The day number of the real clock, read each time: a page may stay open for days.
fn today() -> u32 {
    daily::day_number(miniquad::date::now() as u64)
}

impl Profile {
    /// Loads the stored results once, at start-up, and applies the stored choices to `sfx`.
    /// `saved_theme` is the renderer saved by the older settings.
    /// An unreadable or newer document starts empty
    /// in memory; storage refuses to overwrite it.
    pub(crate) fn load(sfx: &mut SoundBank, saved_theme: usize, reduce_motion: bool) -> Self {
        let mut prefs = Prefs::load().unwrap_or_default();
        let first_run = prefs.auto_renderer.is_none();
        let auto_renderer = prefs.auto_or_migrated(saved_theme);
        sfx.sfx_volume = volume_or_max(prefs.sfx_volume);
        sfx.music_volume = volume_or_max(prefs.music_volume);
        // Muted effects used to silence the music as well. The two are separate now: a player
        // who had the sound off keeps hearing nothing.
        if first_run && sfx.muted && sfx.music_enabled {
            sfx.music_enabled = false;
            persist_audio_settings(sfx, reduce_motion);
        }
        let mut save_failed = false;
        if first_run {
            prefs = Prefs {
                auto_renderer: Some(auto_renderer),
                sfx_volume: Some(sfx.sfx_volume),
                music_volume: Some(sfx.music_volume),
            };
            save_failed = prefs.save().is_err();
        }
        sfx.apply_volumes();
        let mut daily = DailyState::load().unwrap_or_default();
        daily.reconcile(today());
        Self {
            trails: TrailCatalog::builtin(),
            trail: TrailSelection::load().unwrap_or_default(),
            prefs,
            auto_renderer,
            announcements: Announcements::default(),
            records: Records::load().unwrap_or_default(),
            daily,
            tracker: BoardTracker::default(),
            card: ResultCard::default(),
            menu_changed: false,
            revision: 0,
            scans: Cached::default(),
            save_failed,
            warned: false,
        }
    }

    /// Saves the renderer mode and the volume levels.
    pub(crate) fn save_prefs(&mut self, sfx: &SoundBank) {
        let chosen = Prefs {
            auto_renderer: Some(self.auto_renderer),
            sfx_volume: Some(sfx.sfx_volume),
            music_volume: Some(sfx.music_volume),
        };
        if chosen != self.prefs {
            self.prefs = chosen;
            let saved = self.prefs.save();
            self.note_save(saved);
        }
    }

    /// Saves what the older settings and the newer document keep of the player's choices. The
    /// renderer is split between the two (forced theme, Auto flag): they are written together.
    pub(crate) fn save_choices(
        &mut self,
        tracker: &mut SaveTracker,
        sfx: &SoundBank,
        world: &GameWorld,
        theme_idx: usize,
        lang_fr: bool,
        now_sec: f64,
    ) {
        tracker.persist(world, theme_idx, lang_fr, now_sec);
        self.save_prefs(sfx);
    }

    /// Moves to the next renderer choice: Auto, then every theme.
    pub(crate) fn cycle_renderer(&mut self, forced: &mut usize, theme_count: usize) {
        (self.auto_renderer, *forced) = next_renderer(self.auto_renderer, *forced, theme_count);
        self.menu_changed = true;
    }

    /// Medals won over the whole campaign.
    pub(crate) fn medal_total(&self, sectors: usize, unlocked: usize) -> u32 {
        self.records.totals(0..sectors, unlocked).won
    }

    /// Medals won and achievements, scanned again only after a result or an unlock.
    pub(crate) fn scans(
        &mut self,
        unlocked: usize,
        levels: &[LevelDef],
    ) -> &(u32, Vec<Achievement>) {
        let (records, daily) = (&self.records, &self.daily);
        self.scans.get((self.revision, unlocked), || {
            (
                records.totals(0..levels.len(), unlocked).won,
                achievements::status(records, unlocked, levels, daily),
            )
        })
    }

    /// The trail to draw with `total` medals.
    pub(crate) fn trail(&self, total: u32) -> &TrailDef {
        self.trails.resolve(&self.trail, total)
    }

    /// Selects the next unlocked trail.
    pub(crate) fn cycle_trail(&mut self, total: u32) {
        let unlocked = self.trails.unlocked(total);
        let current = self.trail(total).id.clone();
        let at = unlocked.iter().position(|t| t.id == current).unwrap_or(0);
        self.trail.id = unlocked
            .get((at + 1) % unlocked.len().max(1))
            .map(|t| t.id.clone());
        let saved = self.trail.save();
        self.note_save(saved);
        self.menu_changed = true;
    }

    /// Every achievement as the stored results give it.
    pub(crate) fn achievements(&self, unlocked: usize, levels: &[LevelDef]) -> Vec<Achievement> {
        achievements::status(&self.records, unlocked, levels, &self.daily)
    }

    /// Announces the achievements earned since `before` was taken.
    fn announce_achievements(
        &mut self,
        i18n: &I18nCatalog,
        before: &[Achievement],
        unlocked: usize,
        levels: &[LevelDef],
    ) {
        for achievement in achievements::newly_earned(before, &self.achievements(unlocked, levels))
        {
            let text = i18n
                .t("announce.achievement")
                .replace("{name}", i18n.t(achievement.name_key));
            self.announcements.push(text);
        }
    }

    /// Announces the trails that `after` medals unlock and `before` did not.
    fn announce_trails(&mut self, i18n: &I18nCatalog, before: u32, after: u32) {
        let had = self.trails.unlocked(before).len();
        for trail in self.trails.unlocked(after).iter().skip(had) {
            let text = i18n
                .t("announce.trail")
                .replace("{name}", i18n.t(&trail.name_key));
            self.announcements.push(text);
        }
    }

    /// Draws `toasts`, then the announcements, at the top of the window, above everything else.
    pub(crate) fn draw_announcements<'t>(
        &mut self,
        dt: f32,
        font: &Font,
        theme: &ThemeDef,
        toasts: impl Iterator<Item = (&'t str, Color)>,
    ) {
        self.announcements
            .update(dt, ANNOUNCE_MAX_SHOWN, ANNOUNCE_LIFE_SEC);
        let accent = rgba(theme.text_accent);
        let unlocked = self.announcements.visible().map(|(text, left)| {
            let mut color = accent;
            color.a = (left / ANNOUNCE_FADE_SEC).min(1.0);
            (text, color)
        });
        let width = screen_width();
        let base = if width < ANNOUNCE_SMALL_BELOW_W {
            ANNOUNCE_SMALL_FONT_SIZE
        } else {
            ANNOUNCE_FONT_SIZE
        };
        let mut y = screen_height() * ANNOUNCE_TOP_SHARE;
        let mut lines: Vec<(&str, Color)> = toasts.collect();
        lines.extend(unlocked);
        for (text, color) in lines {
            let size = fit_ui_size(
                font,
                text,
                base,
                TOUCH_TEXT_MIN_SIZE,
                width - 4.0 * ANNOUNCE_PAD_X,
            );
            let w = text_width(font, text, size) + 2.0 * ANNOUNCE_PAD_X;
            let h = f32::from(size) * 1.8;
            let x = (width - w) * 0.5;
            let mut back = rgba(TOAST_BG_COLOR);
            back.a *= color.a;
            draw_rounded_rect(x, y, w, h, h * 0.25, color);
            draw_rounded_rect(x + 2.0, y + 2.0, w - 4.0, h - 4.0, h * 0.25, back);
            let baseline = y + h * 0.5 + f32::from(size) * 0.35;
            txt_centered(font, text, width * 0.5, baseline, size, color);
            y += h + ANNOUNCE_GAP;
        }
    }

    /// True once after something the menu shows from the profile changed.
    pub(crate) fn take_menu_change(&mut self) -> bool {
        std::mem::take(&mut self.menu_changed)
    }

    /// What the end screen shows.
    pub(crate) fn card(&self) -> ResultCard {
        self.card
    }

    /// Call once per frame after the game logic: registers a board that just ended.
    pub(crate) fn observe(
        &mut self,
        world: &GameWorld,
        session: &Session,
        dev: &DevState,
        levels: &[LevelDef],
        i18n: &I18nCatalog,
    ) {
        let Some(end) = self.tracker.observe(world.status) else {
            return;
        };
        let ledger = ledger(
            session.source,
            dev.tainted,
            world.is_campaign_board(),
            world.current_level_idx,
        );
        let run = self.tracker.run_result(world);
        let unlocked = self.tracker.unlocked_before();
        let sectors = levels.len();
        let medals_before = self.medal_total(sectors, unlocked);
        let achieved_before = self.achievements(unlocked, levels);
        self.revision += 1;
        let report = report_board_on(
            today(),
            end,
            ledger,
            &run,
            unlocked,
            &mut self.records,
            &mut self.daily,
        );
        self.card = card_from(&report);
        if end == BoardEnd::Won {
            match ledger {
                Ledger::Campaign(_) => {
                    let saved = self.records.save();
                    self.note_save(saved);
                }
                Ledger::Daily(_) => {
                    let saved = self.daily.save();
                    self.note_save(saved);
                }
                Ledger::None => {}
            }
        }
        // A board without a ledger unlocks nothing that is kept.
        if end == BoardEnd::Won && ledger != Ledger::None {
            let unlocked_after = match ledger {
                Ledger::Campaign(_) => world.max_unlocked_level.max(unlocked),
                _ => unlocked,
            };
            let medals_after = self.medal_total(sectors, unlocked_after);
            self.announce_trails(i18n, medals_before, medals_after);
            self.announce_achievements(i18n, &achieved_before, unlocked_after, levels);
        }
        self.menu_changed = true;
    }

    /// Remembers a failed save; the data stays in memory and the game goes on.
    pub(crate) fn note_save(&mut self, saved: Result<(), SaveError>) {
        self.save_failed |= saved.is_err();
    }

    /// Shows the save warning when one is owed.
    pub(crate) fn warn(&mut self, effects: &mut Effects, i18n: &I18nCatalog) {
        if self.save_failed && !self.warned {
            self.warned = true;
            effects.push_toast(i18n.t("storage.toast.save_failed"), MALUS_COLOR);
        }
    }
}

fn card_from(report: &BoardReport) -> ResultCard {
    ResultCard {
        time_sec: Some(report.time_sec),
        best_time_sec: report.best_time_sec,
        points: Some(report.points),
        lives_lost: Some(report.lives_lost),
        medals: report.medals.map(|medals| CardMedals {
            won_now: medals.won_now,
            owned: medals.owned,
        }),
        new_time_record: report.new_time_record,
        new_score_record: report.new_score_record,
        streak: report.streak,
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_save_of_the_choices_also_saves_the_renderer_mode() {
        for (name, source) in [
            ("main.rs", include_str!("main.rs")),
            ("hotkeys.rs", include_str!("hotkeys.rs")),
        ] {
            assert!(
                !source.contains(".persist("),
                "{name} bypasses save_choices"
            );
            // A new choice is saved at once: a closed tab runs no more code.
            for (at, _) in source.match_indices(".cycle_renderer(") {
                let after: String = source[at..].chars().take(400).collect();
                assert!(after.contains("save_choices("), "{name}: choice not saved");
            }
        }
    }
}
