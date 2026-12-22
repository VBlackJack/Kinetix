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

use crate::dev::DevState;
use crate::effects::Effects;
use crate::render::hud::{CardMedals, ResultCard};
use crate::render::MALUS_COLOR;
use crate::session::Session;
use kinetix_app::daily::DailyState;
use kinetix_app::records::Records;
use kinetix_app::run_record::{ledger, report_board, BoardEnd, BoardReport, BoardTracker, Ledger};
use kinetix_app::storage::SaveError;
use kinetix_core::i18n::I18nCatalog;
use kinetix_core::physics::GameWorld;

/// Stored results and what is derived from them for the current board.
pub(crate) struct Profile {
    pub(crate) records: Records,
    pub(crate) daily: DailyState,
    pub(crate) tracker: BoardTracker,
    card: ResultCard,
    /// Something the menu shows from the profile changed.
    menu_changed: bool,
    /// A save failed and the player has not been told yet.
    save_failed: bool,
    /// The warning is shown once per session.
    warned: bool,
}

impl Profile {
    /// Loads the stored results once, at start-up. An unreadable or newer document starts empty
    /// in memory; storage refuses to overwrite it.
    pub(crate) fn load() -> Self {
        Self {
            records: Records::load().unwrap_or_default(),
            daily: DailyState::load().unwrap_or_default(),
            tracker: BoardTracker::default(),
            card: ResultCard::default(),
            menu_changed: false,
            save_failed: false,
            warned: false,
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
    pub(crate) fn observe(&mut self, world: &GameWorld, session: &Session, dev: &DevState) {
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
        let report = report_board(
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
