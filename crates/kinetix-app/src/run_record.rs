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

//! What the end of a board means for the stored results: one place that observes the end, builds
//! the result of the board and decides what may be written.

use kinetix_core::physics::{GameWorld, SessionStatus};

use crate::daily::DailyState;
use crate::play_source::{progress_frozen, PlaySource};
use crate::records::{Medals, Records, RunResult};

/// How a board ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoardEnd {
    Won,
    Lost,
}

/// A value kept until the key it was computed for changes.
#[derive(Debug, Default)]
pub struct Cached<K, V>(Option<(K, V)>);

impl<K: PartialEq, V> Cached<K, V> {
    /// The value for `key`, computed only when `key` differs from the last one.
    pub fn get(&mut self, key: K, compute: impl FnOnce() -> V) -> &V {
        if self.0.as_ref().is_some_and(|(kept, _)| *kept != key) {
            self.0 = None;
        }
        &self.0.get_or_insert_with(|| (key, compute())).1
    }
}

/// Follows the board in play: the score it started with, the unlock index before it was won and
/// the status seen last.
#[derive(Debug, Clone, Copy)]
pub struct BoardTracker {
    start_score: u64,
    unlocked: usize,
    last: SessionStatus,
}

impl Default for BoardTracker {
    fn default() -> Self {
        Self {
            start_score: 0,
            unlocked: 0,
            last: SessionStatus::Playing,
        }
    }
}

impl BoardTracker {
    /// Call right before the world update. The score is taken while the board clock has not
    /// started, so it is read after every way of starting a board has finished resetting it.
    pub fn before_update(&mut self, world: &GameWorld) {
        if world.level_elapsed == 0.0 {
            self.start_score = world.score;
        }
        self.unlocked = world.max_unlocked_level;
    }

    /// Reports the end of a board once, on the frame the status changes.
    pub fn observe(&mut self, status: SessionStatus) -> Option<BoardEnd> {
        let changed = status != self.last;
        self.last = status;
        match status {
            SessionStatus::Victory if changed => Some(BoardEnd::Won),
            SessionStatus::GameOver if changed => Some(BoardEnd::Lost),
            _ => None,
        }
    }

    /// Unlock index as it was before the last world update.
    pub fn unlocked_before(&self) -> usize {
        self.unlocked
    }

    /// Result of the board in play: the points are those won on this board alone.
    pub fn run_result(&self, world: &GameWorld) -> RunResult {
        RunResult {
            time_sec: f64::from(world.level_elapsed),
            score: world.score.saturating_sub(self.start_score),
            lives_lost: world.lives_lost_this_level,
            fast_target_sec: f64::from(world.fast_target_sec()),
        }
    }
}

/// The stored results a board may write to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ledger {
    /// The campaign records of this sector.
    Campaign(usize),
    /// The daily results of this day.
    Daily(u32),
    /// Nothing is ever written.
    None,
}

/// Only an untainted campaign board writes campaign records and only an untainted daily run
/// writes daily results; developer mode writes nothing.
pub fn ledger(source: PlaySource, tainted: bool, campaign_board: bool, sector: usize) -> Ledger {
    match source {
        PlaySource::Daily { day } if !tainted => Ledger::Daily(day),
        _ if !progress_frozen(source, tainted) && campaign_board => Ledger::Campaign(sector),
        _ => Ledger::None,
    }
}

/// Medals as the result card shows them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ReportMedals {
    /// Medals won for the first time by this board.
    pub won_now: Medals,
    /// Medals held before it.
    pub owned: Medals,
}

/// What the end screen says about a board.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct BoardReport {
    pub time_sec: f64,
    pub points: u64,
    pub lives_lost: u32,
    pub best_time_sec: Option<f64>,
    pub medals: Option<ReportMedals>,
    pub new_time_record: bool,
    pub new_score_record: bool,
    /// Streak of cleared daily boards, for a daily board that was won.
    pub streak: Option<u32>,
}

/// [`report_board`] once the daily state knows what day it is now. A page left open over
/// midnight, or a run finished days after it started, would otherwise take the days another tab
/// has stored since for future ones, and drop them when they are merged.
pub fn report_board_on(
    today: u32,
    end: BoardEnd,
    ledger: Ledger,
    run: &RunResult,
    unlocked: usize,
    records: &mut Records,
    daily: &mut DailyState,
) -> BoardReport {
    daily.reconcile(today);
    report_board(end, ledger, run, unlocked, records, daily)
}

/// Registers a finished board in the ledger it belongs to and describes it. A lost board is
/// described and never registered. `unlocked` is the unlock index from before the board was won,
/// so that a first clear counts as a new medal.
pub fn report_board(
    end: BoardEnd,
    ledger: Ledger,
    run: &RunResult,
    unlocked: usize,
    records: &mut Records,
    daily: &mut DailyState,
) -> BoardReport {
    let mut report = BoardReport {
        time_sec: run.time_sec,
        points: run.score,
        lives_lost: run.lives_lost,
        ..BoardReport::default()
    };
    match ledger {
        Ledger::Campaign(sector) => {
            let owned = records.medals(sector, unlocked);
            let mut won_now = Medals::default();
            if end == BoardEnd::Won {
                let had_score = records.sector(sector).is_some_and(|r| r.best_score() > 0);
                let outcome = records.register(sector, run);
                won_now = Medals::from_run(run).without(owned);
                report.new_time_record =
                    outcome.time_improved && outcome.previous_best_time.is_some();
                report.new_score_record = outcome.score_improved && had_score;
            }
            report.medals = Some(ReportMedals { won_now, owned });
            report.best_time_sec = records.sector(sector).and_then(|r| r.best_time());
        }
        Ledger::Daily(day) => {
            let owned = daily.medals(day);
            let mut won_now = Medals::default();
            if end == BoardEnd::Won {
                let had_score = daily.results(day).is_some_and(|r| r.best_score() > 0);
                let outcome = daily.register(day, run).results;
                won_now = Medals::from_run(run).without(owned);
                report.new_time_record =
                    outcome.time_improved && outcome.previous_best_time.is_some();
                report.new_score_record = outcome.score_improved && had_score;
                report.streak = Some(daily.current_streak(day));
            }
            report.medals = Some(ReportMedals { won_now, owned });
            report.best_time_sec = daily.results(day).and_then(|r| r.best_time());
        }
        Ledger::None => {}
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cached_value_is_computed_once_per_key() {
        let mut cache = Cached::default();
        let mut computed = 0;
        for key in [1, 1, 1, 2, 2, 1] {
            let value = *cache.get(key, || {
                computed += 1;
                key * 10
            });
            assert_eq!(value, key * 10);
        }
        assert_eq!(computed, 3);
    }
    use kinetix_core::config::{GameConfig, LevelPack};
    use kinetix_core::physics::PackRules;

    fn campaign() -> (GameWorld, LevelPack) {
        let config: GameConfig =
            serde_json::from_str(include_str!("../../../assets/config/game_config.json"))
                .expect("config");
        let pack: LevelPack =
            serde_json::from_str(include_str!("../../../assets/config/levels.json"))
                .expect("levels");
        let world = GameWorld::new(config, &pack.levels);
        (world, pack)
    }

    /// Plays the loaded board to a win worth `points`, as the main loop sees it.
    fn win(tracker: &mut BoardTracker, world: &mut GameWorld, points: u64) -> RunResult {
        tracker.before_update(world);
        assert_eq!(tracker.observe(world.status), None);
        world.level_elapsed = 10.0;
        tracker.before_update(world);
        world.score += points;
        world.status = SessionStatus::Victory;
        assert_eq!(tracker.observe(world.status), Some(BoardEnd::Won));
        assert_eq!(tracker.observe(world.status), None, "reported once");
        tracker.run_result(world)
    }

    #[test]
    fn points_are_those_of_the_board_alone_across_sectors_and_restarts() {
        let (mut world, pack) = campaign();
        let mut tracker = BoardTracker::default();
        world.load_pack_level(0, &pack.levels, PackRules::CAMPAIGN);
        assert_eq!(win(&mut tracker, &mut world, 500).score, 500);
        // The score carries over to the next sector.
        world.load_pack_level(1, &pack.levels, PackRules::CAMPAIGN);
        assert_eq!(world.score, 500);
        assert_eq!(win(&mut tracker, &mut world, 300).score, 300);
        // A restart resets the score after the load.
        world.load_pack_level(1, &pack.levels, PackRules::CAMPAIGN);
        world.score = 0;
        assert_eq!(win(&mut tracker, &mut world, 200).score, 200);
        // And again right after that victory.
        world.score = 0;
        world.load_pack_level(1, &pack.levels, PackRules::CAMPAIGN);
        assert_eq!(win(&mut tracker, &mut world, 70).score, 70);
    }

    #[test]
    fn only_an_untainted_campaign_board_has_a_ledger() {
        assert_eq!(
            ledger(PlaySource::Campaign, false, true, 4),
            Ledger::Campaign(4)
        );
        assert_eq!(ledger(PlaySource::Campaign, true, true, 4), Ledger::None);
        assert_eq!(ledger(PlaySource::Campaign, false, false, 4), Ledger::None);
        for source in [
            PlaySource::Satisfaction,
            PlaySource::Library(1),
            PlaySource::EditorTest,
        ] {
            assert_eq!(ledger(source, false, true, 4), Ledger::None);
        }
    }

    fn run(time_sec: f64, score: u64, lives_lost: u32) -> RunResult {
        RunResult {
            time_sec,
            score,
            lives_lost,
            fast_target_sec: 60.0,
        }
    }

    #[test]
    fn a_first_clear_wins_the_medal_although_it_unlocks_the_next_sector() {
        let mut records = Records::default();
        let report = report_board(
            BoardEnd::Won,
            Ledger::Campaign(0),
            &run(30.0, 100, 1),
            0,
            &mut records,
            &mut DailyState::default(),
        );
        let medals = report.medals.expect("campaign medals");
        assert!(medals.won_now.cleared && medals.won_now.fast && !medals.won_now.flawless);
        assert!(!report.new_time_record && !report.new_score_record);
        let again = report_board(
            BoardEnd::Won,
            Ledger::Campaign(0),
            &run(20.0, 200, 0),
            1,
            &mut records,
            &mut DailyState::default(),
        );
        let medals = again.medals.expect("campaign medals");
        assert!(medals.won_now.flawless && !medals.won_now.cleared);
        assert!(again.new_time_record && again.new_score_record);
        assert_eq!(again.best_time_sec, Some(20.0));
    }

    #[test]
    fn a_lost_board_and_a_board_without_a_ledger_write_nothing() {
        let mut records = Records::default();
        let lost = report_board(
            BoardEnd::Lost,
            Ledger::Campaign(2),
            &run(30.0, 100, 3),
            3,
            &mut records,
            &mut DailyState::default(),
        );
        assert_eq!(records, Records::default());
        let medals = lost.medals.expect("owned medals are shown");
        assert!(medals.owned.cleared && !medals.won_now.cleared);
        let free = report_board(
            BoardEnd::Won,
            Ledger::None,
            &run(30.0, 100, 0),
            3,
            &mut records,
            &mut DailyState::default(),
        );
        assert_eq!(records, Records::default());
        assert_eq!(free.medals, None);
    }

    #[test]
    fn a_daily_win_writes_the_daily_results_only_and_keeps_the_streak() {
        assert_eq!(
            ledger(PlaySource::Daily { day: 9 }, false, false, 4),
            Ledger::Daily(9)
        );
        assert_eq!(
            ledger(PlaySource::Daily { day: 9 }, true, false, 4),
            Ledger::None
        );
        let mut records = Records::default();
        let mut daily = DailyState::default();
        for (day, streak) in [(9, 1), (10, 2), (10, 2)] {
            let report = report_board(
                BoardEnd::Won,
                Ledger::Daily(day),
                &run(30.0, 100, 0),
                0,
                &mut records,
                &mut daily,
            );
            assert_eq!(report.streak, Some(streak));
        }
        assert_eq!(records, Records::default());
        let lost = report_board(
            BoardEnd::Lost,
            Ledger::Daily(11),
            &run(30.0, 100, 3),
            0,
            &mut records,
            &mut daily,
        );
        assert_eq!(lost.streak, None);
        assert_eq!(daily.last_cleared_day(), Some(10));
    }

    #[test]
    fn a_run_finished_days_later_keeps_the_streak_another_tab_stored() {
        const DAY: u32 = 20_800;
        const BEFORE: u32 = 10;
        let cleared = run(40.0, 900, 0);
        let mut stored = DailyState::default();
        for day in DAY - BEFORE..DAY {
            stored.register(day, &cleared);
        }
        // Two midnights, then several: the page stays open and its run is of the first day.
        for midnights in [2, 6] {
            let today = DAY + midnights;
            let mut paused = stored;
            paused.reconcile(DAY);
            let mut other_tab = stored;
            for day in DAY..=today {
                other_tab.reconcile(day);
                other_tab.register(day, &cleared);
            }
            let report = report_board_on(
                today,
                BoardEnd::Won,
                Ledger::Daily(DAY),
                &cleared,
                0,
                &mut Records::default(),
                &mut paused,
            );
            assert!(report.streak.is_some());
            // What saving does: the stored document is merged into the one of the page.
            paused.merge(&other_tab);
            assert_eq!(paused.current_streak(today), BEFORE + midnights + 1);
            assert_eq!(paused.last_cleared_day(), Some(today));
            assert!(paused.results(today).is_some(), "{midnights}");
        }
    }
}
