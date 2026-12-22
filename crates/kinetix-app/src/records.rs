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

//! Best results per campaign sector, keyed by zero-based sector index. Only untainted campaign
//! boards may be registered; that rule belongs to the caller.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::ops::Range;

use serde_json::Value;

use crate::storage::{
    load_document, open_envelope, save_document, Doc, Envelope, LoadError, NewerVersion, SaveError,
    StoredDocument,
};

/// Newest records format understood.
const RECORDS_VERSION: u64 = 1;
/// Field holding the sector map.
const SECTORS_FIELD: &str = "s";
/// Sector indices at or above this are rejected when parsing.
pub const MAX_RECORD_SECTORS: usize = 4096;
/// Number of medals a sector can award.
pub const MEDALS_PER_SECTOR: u32 = 3;
/// Largest stored time, in milliseconds.
const MAX_TIME_MS: u32 = 999_999_999;
/// Largest stored score.
const MAX_SCORE: u64 = 999_999_999;
const MS_PER_SEC: f64 = 1000.0;

const FLAG_CLEARED: u64 = 1;
const FLAG_FLAWLESS: u64 = 2;
const FLAG_FAST: u64 = 4;

/// Three independent medals, which can come from different runs.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Medals {
    /// The board was cleared.
    pub cleared: bool,
    /// The board was cleared without losing a life.
    pub flawless: bool,
    /// The board was cleared within the target time.
    pub fast: bool,
}

impl Medals {
    /// Number of medals held.
    pub fn count(self) -> u32 {
        u32::from(self.cleared) + u32::from(self.flawless) + u32::from(self.fast)
    }

    /// Medals held by either side.
    pub fn union(self, other: Self) -> Self {
        Self {
            cleared: self.cleared || other.cleared,
            flawless: self.flawless || other.flawless,
            fast: self.fast || other.fast,
        }
    }

    /// Medals held by `self` and not by `other`.
    pub fn without(self, other: Self) -> Self {
        Self {
            cleared: self.cleared && !other.cleared,
            flawless: self.flawless && !other.flawless,
            fast: self.fast && !other.fast,
        }
    }

    /// Medals earned by one cleared board.
    pub fn from_run(run: &RunResult) -> Self {
        Self {
            cleared: true,
            flawless: run.lives_lost == 0,
            fast: run.time_ms().is_some() && run.time_sec <= run.fast_target_sec,
        }
    }

    /// Compact bit representation.
    pub fn to_bits(self) -> u64 {
        (if self.cleared { FLAG_CLEARED } else { 0 })
            | (if self.flawless { FLAG_FLAWLESS } else { 0 })
            | (if self.fast { FLAG_FAST } else { 0 })
    }

    /// Reads the bit representation; unknown bits are ignored.
    pub fn from_bits(bits: u64) -> Self {
        Self {
            cleared: bits & FLAG_CLEARED != 0,
            flawless: bits & FLAG_FLAWLESS != 0,
            fast: bits & FLAG_FAST != 0,
        }
    }
}

/// Result of one cleared board.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RunResult {
    /// Time spent on the board, in seconds.
    pub time_sec: f64,
    /// Points won on this board alone.
    pub score: u64,
    /// Lives lost on this board.
    pub lives_lost: u32,
    /// Time to beat for the fast medal, in seconds.
    pub fast_target_sec: f64,
}

impl RunResult {
    /// Time in stored units; `None` when the time is not a positive finite number.
    pub fn time_ms(&self) -> Option<u32> {
        if !self.time_sec.is_finite() || self.time_sec <= 0.0 {
            return None;
        }
        Some(
            (self.time_sec * MS_PER_SEC)
                .round()
                .clamp(1.0, f64::from(MAX_TIME_MS)) as u32,
        )
    }
}

/// What a registered run changed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Outcome {
    /// Medals not held before this run. The legacy `cleared` of unlocked sectors is not known
    /// here: compare with [`Records::medals`] taken before registering when it matters.
    pub new_medals: Medals,
    /// The stored best time changed (also true for the first one).
    pub time_improved: bool,
    /// Best time before this run, in seconds.
    pub previous_best_time: Option<f64>,
    /// The stored best score went up.
    pub score_improved: bool,
}

/// Stored best results of one sector. Time and score are kept separately.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SectorRecord {
    medals: Medals,
    /// Zero means no time yet.
    time_ms: u32,
    score: u64,
}

impl SectorRecord {
    /// Medals earned by recorded runs.
    pub fn medals(&self) -> Medals {
        self.medals
    }

    /// Best time in seconds.
    pub fn best_time(&self) -> Option<f64> {
        (self.time_ms > 0).then(|| f64::from(self.time_ms) / MS_PER_SEC)
    }

    /// Best score (zero when none).
    pub fn best_score(&self) -> u64 {
        self.score
    }

    /// Restores stored values, clamped to the accepted range.
    pub(crate) fn from_stored(medals: Medals, time_ms: u64, score: u64) -> Self {
        Self {
            medals,
            time_ms: time_ms.min(u64::from(MAX_TIME_MS)) as u32,
            score: score.min(MAX_SCORE),
        }
    }

    /// Best time in stored units (zero when none).
    pub(crate) fn time_ms(&self) -> u32 {
        self.time_ms
    }

    /// Records one run.
    pub fn register(&mut self, run: &RunResult) -> Outcome {
        let before = *self;
        self.merge(&Self {
            medals: Medals::from_run(run),
            time_ms: run.time_ms().unwrap_or(0),
            score: run.score.min(MAX_SCORE),
        });
        Outcome {
            new_medals: self.medals.without(before.medals),
            time_improved: self.time_ms != before.time_ms,
            previous_best_time: before.best_time(),
            score_improved: self.score > before.score,
        }
    }

    /// Keeps the best of each field.
    pub fn merge(&mut self, other: &Self) {
        self.medals = self.medals.union(other.medals);
        self.time_ms = match (self.time_ms, other.time_ms) {
            (0, t) | (t, 0) => t,
            (a, b) => a.min(b),
        };
        self.score = self.score.max(other.score);
    }
}

/// Medals won and available over a range of sectors.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MedalTotal {
    /// Medals held.
    pub won: u32,
    /// Medals that can be held.
    pub available: u32,
}

/// Best results of every played sector.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Records {
    sectors: BTreeMap<usize, SectorRecord>,
}

impl Records {
    /// Loads the stored records.
    pub fn load() -> Result<Self, LoadError> {
        load_document()
    }

    /// Merges with the stored records and writes them.
    pub fn save(&mut self) -> Result<(), SaveError> {
        save_document(self)
    }

    /// Records a cleared board of the sector at `idx`.
    pub fn register(&mut self, idx: usize, run: &RunResult) -> Outcome {
        self.sectors.entry(idx).or_default().register(run)
    }

    /// Stored results of a sector, if it was ever recorded.
    pub fn sector(&self, idx: usize) -> Option<&SectorRecord> {
        self.sectors.get(&idx)
    }

    /// Medals of a sector. Every sector below the saved unlock index counts as cleared, since
    /// players from before records existed have none.
    pub fn medals(&self, idx: usize, unlocked: usize) -> Medals {
        let mut medals = self
            .sector(idx)
            .map(SectorRecord::medals)
            .unwrap_or_default();
        medals.cleared |= idx < unlocked;
        medals
    }

    /// Keeps the best of each field of both sides.
    pub fn merge(&mut self, other: &Self) {
        for (&idx, record) in &other.sectors {
            self.sectors.entry(idx).or_default().merge(record);
        }
    }

    /// Medals won and available over `range`.
    pub fn totals(&self, range: Range<usize>, unlocked: usize) -> MedalTotal {
        range.fold(MedalTotal::default(), |total, idx| MedalTotal {
            won: total.won + self.medals(idx, unlocked).count(),
            available: total.available + MEDALS_PER_SECTOR,
        })
    }
}

fn parse_entry(value: &Value) -> Option<SectorRecord> {
    let [flags, time, score] = value.as_array()?.as_slice() else {
        return None;
    };
    Some(SectorRecord::from_stored(
        Medals::from_bits(flags.as_u64()?),
        time.as_u64()?,
        score.as_u64()?,
    ))
}

impl StoredDocument for Records {
    const DOC: Doc = Doc::Records;

    fn from_text(text: &str) -> Result<Self, NewerVersion> {
        let value = match open_envelope(text, RECORDS_VERSION) {
            Envelope::Newer => return Err(NewerVersion),
            Envelope::Corrupt => return Ok(Self::default()),
            Envelope::Supported(value) => value,
        };
        let mut records = Self::default();
        let Some(map) = value.get(SECTORS_FIELD).and_then(Value::as_object) else {
            return Ok(records);
        };
        for (key, entry) in map {
            let Ok(idx) = key.parse::<usize>() else {
                continue;
            };
            if idx >= MAX_RECORD_SECTORS {
                continue;
            }
            if let Some(record) = parse_entry(entry) {
                records.sectors.entry(idx).or_default().merge(&record);
            }
        }
        Ok(records)
    }

    fn to_text(&self) -> String {
        let mut text = format!(r#"{{"v":{RECORDS_VERSION},"{SECTORS_FIELD}":{{"#);
        for (n, (idx, r)) in self.sectors.iter().enumerate() {
            let sep = if n == 0 { "" } else { "," };
            // Writing to a String cannot fail.
            let _ = write!(
                text,
                r#"{sep}"{idx}":[{},{},{}]"#,
                r.medals.to_bits(),
                r.time_ms,
                r.score
            );
        }
        text.push_str("}}");
        text
    }

    fn merge_stored(&mut self, stored: &Self) {
        self.merge(stored);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECTORS: usize = 800;
    const SIZE_BUDGET: usize = 30 * 1024;

    fn run(time_sec: f64, score: u64, lives_lost: u32) -> RunResult {
        RunResult {
            time_sec,
            score,
            lives_lost,
            fast_target_sec: 60.0,
        }
    }

    #[test]
    fn medals_are_independent_and_come_from_different_runs() {
        let mut records = Records::default();
        let first = records.register(3, &run(90.0, 500, 0));
        assert!(first.new_medals.cleared && first.new_medals.flawless && !first.new_medals.fast);
        assert!(first.time_improved && first.score_improved);
        assert_eq!(first.previous_best_time, None);
        let second = records.register(3, &run(60.0, 100, 2));
        assert_eq!(
            second.new_medals,
            Medals {
                fast: true,
                ..Medals::default()
            }
        );
        assert_eq!(second.previous_best_time, Some(90.0));
        assert!(second.time_improved && !second.score_improved);
        assert_eq!(records.medals(3, 0).count(), MEDALS_PER_SECTOR);
        let sector = records.sector(3).unwrap();
        assert_eq!((sector.best_time(), sector.best_score()), (Some(60.0), 500));
    }

    #[test]
    fn a_slower_run_and_an_invalid_time_change_no_time() {
        let mut records = Records::default();
        records.register(0, &run(30.0, 1, 0));
        assert!(!records.register(0, &run(40.0, 1, 0)).time_improved);
        for time in [f64::NAN, -1.0, 0.0, f64::INFINITY] {
            let outcome = records.register(0, &run(time, 1, 0));
            assert!(!outcome.time_improved);
            assert!(!Medals::from_run(&run(time, 1, 0)).fast);
        }
        assert_eq!(records.sector(0).unwrap().best_time(), Some(30.0));
    }

    #[test]
    fn sectors_below_the_unlock_index_count_as_cleared() {
        let records = Records::default();
        assert!(records.medals(4, 5).cleared);
        assert!(!records.medals(5, 5).cleared);
        assert_eq!(
            records.totals(0..10, 5),
            MedalTotal {
                won: 5,
                available: 30
            }
        );
    }

    #[test]
    fn merge_is_per_field_commutative_and_idempotent() {
        let mut a = Records::default();
        a.register(1, &run(50.0, 10, 1));
        a.register(2, &run(70.0, 90, 0));
        let mut b = Records::default();
        b.register(1, &run(80.0, 99, 0));
        let mut ab = a.clone();
        ab.merge(&b);
        let mut ba = b.clone();
        ba.merge(&a);
        assert_eq!(ab, ba);
        let again = ab.clone();
        ab.merge(&b);
        ab.merge(&again);
        assert_eq!(ab, again);
        let one = ab.sector(1).unwrap();
        assert_eq!((one.best_time(), one.best_score()), (Some(50.0), 99));
        assert_eq!(one.medals().count(), MEDALS_PER_SECTOR);
    }

    #[test]
    fn full_campaign_stays_within_the_size_budget() {
        let mut records = Records::default();
        for idx in 0..SECTORS {
            records.register(idx, &run(1.0e12, u64::MAX, 0));
        }
        let text = records.to_text();
        assert!(text.len() < SIZE_BUDGET, "{}", text.len());
        assert_eq!(Records::from_text(&text), Ok(records));
    }

    #[test]
    fn bad_entries_are_skipped_and_newer_versions_refused() {
        let text = r#"{"v":1,"s":{"0":[1,5,5],"x":[1,1,1],"1":[1],"2":"no","3":[-1,1,1],"99999":[1,1,1]}}"#;
        let records = Records::from_text(text).unwrap();
        assert!(records.sector(0).is_some());
        assert_eq!(records.sectors.len(), 1);
        for corrupt in ["", "[1]", r#"{"v":1,"s":5}"#] {
            assert_eq!(Records::from_text(corrupt), Ok(Records::default()));
        }
        assert_eq!(Records::from_text(r#"{"v":2,"s":{}}"#), Err(NewerVersion));
    }

    #[test]
    fn empty_records_round_trip() {
        let records = Records::default();
        assert_eq!(Records::from_text(&records.to_text()), Ok(records));
    }
}
