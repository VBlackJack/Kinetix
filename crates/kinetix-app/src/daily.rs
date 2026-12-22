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

//! The daily board: the same campaign board for everyone during each UTC day, with its own best
//! results and a streak of cleared days.

use kinetix_core::config::LevelDef;
use serde_json::{json, Value};

use crate::records::{Medals, Outcome, RunResult, SectorRecord, MEDALS_PER_SECTOR};
use crate::storage::{
    load_document, open_envelope, save_document, Doc, Envelope, LoadError, NewerVersion, SaveError,
    StoredDocument,
};

/// Worlds whose non-boss sectors can be the daily board.
pub const DAILY_WORLDS: [usize; 4] = [1, 2, 3, 4];
const SECONDS_PER_DAY: u64 = 86_400;
/// Salt of the fixed shuffle that orders the daily pool.
const SCHEDULE_SALT: u64 = 0x4B49_4E45_5449_5831;
/// Salt of the per-day power-up seed.
const SEED_SALT: u64 = 0x4441_494C_5944_524F;
const DAILY_VERSION: u64 = 1;
/// Longest streak accepted from storage.
const MAX_STREAK: u64 = 1_000_000;
const SECONDS_PER_MINUTE: u64 = 60;
const TENTHS_PER_SEC: f64 = 10.0;
/// Shown in the share text when there is no time.
const NO_TIME: &str = "-";

/// Days elapsed since 1970-01-01 UTC.
pub fn day_number(unix_seconds: u64) -> u32 {
    u32::try_from(unix_seconds / SECONDS_PER_DAY).unwrap_or(u32::MAX)
}

/// `YYYY-MM-DD` of a day number (proleptic Gregorian calendar).
pub fn iso_date(day: u32) -> String {
    // Civil-from-days: count from 0000-03-01 in 400-year eras so leap days end each year.
    let z = i64::from(day) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

fn splitmix64(value: u64) -> u64 {
    let mut z = value.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Sector index of the daily board. The pool is shuffled once with a fixed salt and walked one
/// entry per day, so a board returns only after the whole pool was played (far beyond 30 days).
/// Returns 0 when no level qualifies.
pub fn sector_for_day(day: u32, levels: &[LevelDef]) -> usize {
    let mut pool: Vec<usize> = levels
        .iter()
        .enumerate()
        .filter(|(_, l)| !l.boss && DAILY_WORLDS.contains(&l.world))
        .map(|(idx, _)| idx)
        .collect();
    if pool.is_empty() {
        return 0;
    }
    pool.sort_by_key(|&idx| splitmix64(SCHEDULE_SALT ^ idx as u64));
    pool[day as usize % pool.len()]
}

/// Seed for the power-up generator on a given day. It gives everyone the same board and the same
/// starting state, not the same drops: those also depend on the order bricks are broken in.
pub fn seed_for_day(day: u32) -> u64 {
    splitmix64(SEED_SALT ^ u64::from(day))
}

/// What a registered daily run changed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DailyOutcome {
    /// Changes of the day's best results.
    pub results: Outcome,
    /// The streak grew or restarted with this run.
    pub streak_advanced: bool,
}

/// Best results of the latest played day, and the streak.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DailyState {
    day: u32,
    today: SectorRecord,
    /// Zero when no day was ever cleared.
    streak: u32,
    best_streak: u32,
    last_cleared: u32,
    /// Today as the clock gave it, zero until [`Self::reconcile`] was called. Not stored.
    clock: u32,
}

impl DailyState {
    /// Loads the stored state.
    pub fn load() -> Result<Self, LoadError> {
        load_document()
    }

    /// Merges with the stored state and writes it.
    pub fn save(&mut self) -> Result<(), SaveError> {
        save_document(self)
    }

    /// Tells the state what day it is. Results dated after tomorrow come from a clock that was
    /// ahead: they would block every daily until that date, so only the best streak is kept.
    /// A clock moved back by one day changes nothing. Stored states merged later are treated
    /// the same way.
    pub fn reconcile(&mut self, today: u32) {
        self.clock = today;
        self.drop_future(today);
    }

    fn drop_future(&mut self, today: u32) {
        let latest = today.saturating_add(1);
        if self.day > latest || self.last_cleared > latest {
            *self = Self {
                best_streak: self.best_streak,
                clock: self.clock,
                ..Self::default()
            };
        }
    }

    /// Results of `day`, if it is the latest played one.
    pub fn results(&self, day: u32) -> Option<&SectorRecord> {
        (self.day == day && self.streak > 0).then_some(&self.today)
    }

    /// Medals earned on `day`.
    pub fn medals(&self, day: u32) -> Medals {
        self.results(day)
            .map(SectorRecord::medals)
            .unwrap_or_default()
    }

    /// Longest streak ever reached.
    pub fn best_streak(&self) -> u32 {
        self.best_streak
    }

    /// Latest cleared day.
    pub fn last_cleared_day(&self) -> Option<u32> {
        (self.streak > 0).then_some(self.last_cleared)
    }

    /// Streak as seen on `today`: zero once a whole day was missed.
    pub fn current_streak(&self, today: u32) -> u32 {
        if today > self.last_cleared.saturating_add(1) {
            0
        } else {
            self.streak
        }
    }

    /// Records a cleared daily board. A day older than the latest one (clock moved backwards)
    /// changes nothing.
    pub fn register(&mut self, day: u32, run: &RunResult) -> DailyOutcome {
        if self.clock != 0 {
            // A session may cross midnight.
            self.clock = self.clock.max(day);
            self.drop_future(self.clock);
        }
        if self.streak > 0 && day < self.day {
            return DailyOutcome {
                results: Outcome {
                    new_medals: Medals::default(),
                    time_improved: false,
                    previous_best_time: None,
                    score_improved: false,
                },
                streak_advanced: false,
            };
        }
        if day != self.day {
            self.day = day;
            self.today = SectorRecord::default();
        }
        let results = self.today.register(run);
        let streak_advanced = self.streak == 0 || day > self.last_cleared;
        if streak_advanced {
            let consecutive = self.streak > 0 && day == self.last_cleared.saturating_add(1);
            self.streak = if consecutive {
                self.streak.saturating_add(1)
            } else {
                1
            };
            self.last_cleared = day;
            self.best_streak = self.best_streak.max(self.streak);
        }
        DailyOutcome {
            results,
            streak_advanced,
        }
    }

    /// Combines two states of the same player. Commutative and idempotent. Overlapping or
    /// adjacent streaks are joined, so a tab holding an old state cannot cut a streak.
    pub fn merge(&mut self, other: &Self) {
        let mut other = *other;
        if self.clock != 0 {
            other.drop_future(self.clock);
        }
        match other.day.cmp(&self.day) {
            std::cmp::Ordering::Greater => {
                self.day = other.day;
                self.today = other.today;
            }
            std::cmp::Ordering::Equal => self.today.merge(&other.today),
            std::cmp::Ordering::Less => {}
        }
        if other.streak > 0 {
            if self.streak == 0 {
                self.streak = other.streak;
                self.last_cleared = other.last_cleared;
            } else {
                let mine = (self.last_cleared, self.streak);
                let theirs = (other.last_cleared, other.streak);
                let (late, early) = if mine >= theirs {
                    (mine, theirs)
                } else {
                    (theirs, mine)
                };
                let first = |(last, len): (u32, u32)| last.saturating_sub(len - 1);
                let joined = first(late) <= early.0.saturating_add(1);
                self.last_cleared = late.0;
                self.streak = if joined {
                    late.0 - first(late).min(first(early)) + 1
                } else {
                    late.1
                };
            }
        }
        self.best_streak = self.best_streak.max(other.best_streak).max(self.streak);
    }
}

impl StoredDocument for DailyState {
    const DOC: Doc = Doc::Daily;

    fn from_text(text: &str) -> Result<Self, NewerVersion> {
        let value = match open_envelope(text, DAILY_VERSION) {
            Envelope::Newer => return Err(NewerVersion),
            Envelope::Corrupt => return Ok(Self::default()),
            Envelope::Supported(value) => value,
        };
        let number = |key: &str| value.get(key).and_then(Value::as_u64).unwrap_or(0);
        let day = |key: &str| u32::try_from(number(key)).unwrap_or(0);
        let streak = number("streak").min(MAX_STREAK) as u32;
        let today = SectorRecord::from_stored(
            Medals::from_bits(number("medals")),
            number("time_ms"),
            number("score"),
        );
        Ok(Self {
            day: day("day"),
            today,
            streak,
            best_streak: (number("best").min(MAX_STREAK) as u32).max(streak),
            last_cleared: day("last"),
            clock: 0,
        })
    }

    fn to_text(&self) -> String {
        json!({
            "v": DAILY_VERSION,
            "day": self.day,
            "medals": self.today.medals().to_bits(),
            "time_ms": self.today.time_ms(),
            "score": self.today.best_score(),
            "streak": self.streak,
            "best": self.best_streak,
            "last": self.last_cleared,
        })
        .to_string()
    }

    fn merge_stored(&mut self, stored: &Self) {
        self.merge(stored);
    }
}

/// Values shown in the shared result of a day.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShareData<'a> {
    /// Day number of the board.
    pub day: u32,
    /// Name of the sector.
    pub sector_name: &'a str,
    /// Best time of the day, in seconds.
    pub time_sec: Option<f64>,
    /// Medals of the day.
    pub medals: Medals,
    /// Current streak.
    pub streak: u32,
}

/// `m:ss.t` rendering of a duration.
pub fn format_time(seconds: f64) -> String {
    let tenths = (seconds.max(0.0) * TENTHS_PER_SEC).round() as u64;
    let whole = tenths / TENTHS_PER_SEC as u64;
    format!(
        "{}:{:02}.{}",
        whole / SECONDS_PER_MINUTE,
        whole % SECONDS_PER_MINUTE,
        tenths % TENTHS_PER_SEC as u64
    )
}

/// Fills the `{date}`, `{sector}`, `{time}`, `{medals}` and `{streak}` placeholders of a locale
/// template in one pass; other braces are kept as written.
pub fn share_text(template: &str, data: &ShareData<'_>) -> String {
    let mut out = String::new();
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        rest = &rest[open..];
        let name = rest.find('}').map(|close| &rest[1..close]);
        let filled = name.and_then(|name| match name {
            "date" => Some(iso_date(data.day)),
            "sector" => Some(data.sector_name.to_owned()),
            "time" => Some(
                data.time_sec
                    .map_or_else(|| NO_TIME.to_owned(), format_time),
            ),
            "medals" => Some(format!("{}/{MEDALS_PER_SECTOR}", data.medals.count())),
            "streak" => Some(data.streak.to_string()),
            _ => None,
        });
        match (filled, name) {
            (Some(value), Some(name)) => {
                out.push_str(&value);
                rest = &rest[name.len() + 2..];
            }
            _ => {
                out.push('{');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_state_from_a_clock_that_was_ahead_does_not_block_the_daily() {
        let run = run(40.0, 900);
        let mut ahead = DailyState::default();
        ahead.register(5000, &run);
        ahead.register(5001, &run);

        let mut state = ahead;
        state.reconcile(100);
        assert_eq!(state.current_streak(100), 0);
        assert_eq!(state.last_cleared_day(), None);
        assert_eq!(state.results(100), None);
        assert_eq!(state.best_streak(), 2);
        assert!(state.register(100, &run).streak_advanced);
        // Another tab, or the file, still holds the future days.
        state.merge(&ahead);
        assert_eq!(state.current_streak(100), 1);
        assert!(state.results(100).is_some());
        assert_eq!(state.best_streak(), 2);

        // One day of difference is a time zone or a small correction: nothing changes.
        let mut near = DailyState::default();
        near.register(101, &run);
        let before = near.current_streak(100);
        near.reconcile(100);
        assert_eq!(near.current_streak(100), before);
        assert!(near.results(101).is_some());
    }

    const RAW_LEVELS: &str = include_str!("../../../assets/config/levels.json");
    const NO_REPEAT_DAYS: usize = 30;
    /// A day in 2026, start of the schedule checks.
    const DAY: u32 = 20_800;

    fn levels() -> Vec<LevelDef> {
        serde_json::from_str::<kinetix_core::config::LevelPack>(RAW_LEVELS)
            .unwrap()
            .levels
    }

    fn run(time_sec: f64, score: u64) -> RunResult {
        RunResult {
            time_sec,
            score,
            lives_lost: 0,
            fast_target_sec: 60.0,
        }
    }

    #[test]
    fn days_and_dates() {
        assert_eq!(day_number(0), 0);
        assert_eq!(day_number(SECONDS_PER_DAY - 1), 0);
        assert_eq!(day_number(SECONDS_PER_DAY), 1);
        assert_eq!(iso_date(0), "1970-01-01");
        assert_eq!(iso_date(11_016), "2000-02-29");
        assert_eq!(iso_date(11_017), "2000-03-01");
        assert_eq!(iso_date(20_818), "2026-12-31");
        assert_eq!(iso_date(20_819), "2027-01-01");
    }

    #[test]
    fn schedule_uses_the_pool_without_repeats_within_thirty_days() {
        let levels = levels();
        let picks: Vec<usize> = (DAY..DAY + 900)
            .map(|d| sector_for_day(d, &levels))
            .collect();
        for &idx in &picks {
            assert!(!levels[idx].boss && DAILY_WORLDS.contains(&levels[idx].world));
        }
        for window in picks.windows(NO_REPEAT_DAYS + 1) {
            let unique: std::collections::BTreeSet<_> = window.iter().collect();
            assert_eq!(unique.len(), window.len());
        }
        assert!(picks.windows(2).any(|w| w[1] != w[0] + 1));
        assert_eq!(sector_for_day(DAY, &[]), 0);
        assert_ne!(seed_for_day(DAY), seed_for_day(DAY + 1));
    }

    #[test]
    fn streak_grows_restarts_and_ignores_repeats() {
        let mut state = DailyState::default();
        assert_eq!(state.current_streak(DAY), 0);
        assert!(state.register(DAY, &run(70.0, 5)).streak_advanced);
        assert!(!state.register(DAY, &run(50.0, 1)).streak_advanced);
        assert_eq!(state.current_streak(DAY), 1);
        state.register(DAY + 1, &run(50.0, 1));
        assert_eq!(state.current_streak(DAY + 2), 2);
        assert_eq!(state.current_streak(DAY + 3), 0);
        state.register(DAY + 5, &run(50.0, 1));
        assert_eq!((state.current_streak(DAY + 5), state.best_streak()), (1, 2));
        assert_eq!(state.last_cleared_day(), Some(DAY + 5));
    }

    #[test]
    fn a_clock_moved_backwards_changes_nothing() {
        let mut state = DailyState::default();
        state.register(DAY, &run(70.0, 5));
        state.register(DAY + 1, &run(70.0, 5));
        let before = state;
        let outcome = state.register(DAY - 3, &run(1.0, 999));
        assert!(!outcome.streak_advanced && !outcome.results.score_improved);
        assert_eq!(state, before);
        assert_eq!(state.current_streak(DAY - 3), 2);
    }

    #[test]
    fn a_new_day_resets_the_results_of_the_day() {
        let mut state = DailyState::default();
        state.register(DAY, &run(30.0, 5));
        assert_eq!(state.medals(DAY).count(), MEDALS_PER_SECTOR);
        assert_eq!(state.medals(DAY + 1), Medals::default());
        let outcome = state.register(DAY + 1, &run(90.0, 2));
        assert_eq!(outcome.results.previous_best_time, None);
        assert_eq!(state.results(DAY + 1).unwrap().best_score(), 2);
        assert!(state.results(DAY).is_none());
    }

    #[test]
    fn merge_is_commutative_idempotent_and_joins_streaks() {
        let mut stored = DailyState::default();
        for d in DAY..DAY + 5 {
            stored.register(d, &run(40.0, 3));
        }
        let mut stale = DailyState::default();
        stale.register(DAY + 5, &run(90.0, 9));
        let mut a = stored;
        a.merge(&stale);
        let mut b = stale;
        b.merge(&stored);
        assert_eq!(a, b);
        assert_eq!(a.current_streak(DAY + 5), 6);
        assert_eq!(a.results(DAY + 5).unwrap().best_score(), 9);
        let once = a;
        a.merge(&stored);
        a.merge(&once);
        assert_eq!(a, once);

        let mut apart = DailyState::default();
        apart.register(DAY + 20, &run(40.0, 1));
        a.merge(&apart);
        assert_eq!((a.current_streak(DAY + 20), a.best_streak()), (1, 6));

        let mut empty = DailyState::default();
        empty.merge(&once);
        assert_eq!(empty, once);
    }

    #[test]
    fn text_round_trip_and_versions() {
        let mut state = DailyState::default();
        state.register(DAY, &run(61.234, 500));
        state.register(DAY + 1, &run(12.5, 700));
        assert_eq!(DailyState::from_text(&state.to_text()), Ok(state));
        let empty = DailyState::default();
        assert_eq!(DailyState::from_text(&empty.to_text()), Ok(empty));
        assert_eq!(DailyState::from_text("junk"), Ok(empty));
        assert_eq!(DailyState::from_text(r#"{"v":2}"#), Err(NewerVersion));
    }

    #[test]
    fn share_text_fills_named_placeholders_once() {
        let data = ShareData {
            day: 0,
            sector_name: "{streak} SPARK",
            time_sec: Some(65.34),
            medals: Medals {
                cleared: true,
                fast: true,
                flawless: false,
            },
            streak: 4,
        };
        assert_eq!(
            share_text("{date} {sector} {time} {medals} {streak} {x} {", &data),
            "1970-01-01 {streak} SPARK 1:05.3 2/3 4 {x} {"
        );
        let none = ShareData {
            time_sec: None,
            ..data
        };
        assert_eq!(share_text("{time}", &none), NO_TIME);
        assert_eq!(format_time(59.96), "1:00.0");
    }
}
