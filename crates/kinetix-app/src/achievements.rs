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

//! Achievements, all derived from the records, the unlock index, the level list and the daily
//! state: nothing is stored.

use std::collections::BTreeMap;

use kinetix_core::config::LevelDef;

use crate::daily::DailyState;
use crate::records::{Records, MEDALS_PER_SECTOR};

/// Bosses to beat for the first boss achievement.
const BOSS_GOAL: u32 = 1;
/// Flawless medals to collect.
const FLAWLESS_GOAL: u32 = 25;
/// Fast medals to collect.
const FAST_GOAL: u32 = 50;
/// Daily streak to reach.
const STREAK_GOAL: u32 = 7;

/// State of one achievement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Achievement {
    /// Stable identifier.
    pub id: &'static str,
    /// Locale key of the name.
    pub name_key: &'static str,
    /// Locale key of the description.
    pub desc_key: &'static str,
    /// Current progress, never above `goal`.
    pub progress: u32,
    /// Value at which the achievement is earned.
    pub goal: u32,
}

impl Achievement {
    /// True when the goal is reached.
    pub fn earned(&self) -> bool {
        self.progress >= self.goal
    }
}

macro_rules! achievement {
    ($id:literal, $progress:expr, $goal:expr) => {{
        let goal: u32 = $goal;
        Achievement {
            id: $id,
            name_key: concat!("achievements.", $id, ".name"),
            desc_key: concat!("achievements.", $id, ".desc"),
            progress: $progress.min(goal),
            goal,
        }
    }};
}

/// Cleared and total sectors of the world closest to completion.
fn best_world(records: &Records, unlocked: usize, levels: &[LevelDef]) -> (u32, u32) {
    let mut worlds: BTreeMap<usize, (u32, u32)> = BTreeMap::new();
    for (idx, level) in levels.iter().enumerate() {
        let entry = worlds.entry(level.world).or_default();
        entry.0 += u32::from(records.medals(idx, unlocked).cleared);
        entry.1 += 1;
    }
    worlds
        .into_values()
        .max_by(|a, b| (u64::from(a.0) * u64::from(b.1)).cmp(&(u64::from(b.0) * u64::from(a.1))))
        .unwrap_or((0, 1))
}

/// Achievements earned in `after` and not yet in `before`.
pub fn newly_earned<'a>(before: &[Achievement], after: &'a [Achievement]) -> Vec<&'a Achievement> {
    after
        .iter()
        .filter(|a| a.earned() && !before.iter().any(|b| b.id == a.id && b.earned()))
        .collect()
}

/// Status of every achievement, in display order. `levels` is the campaign, indexed by sector.
pub fn status(
    records: &Records,
    unlocked: usize,
    levels: &[LevelDef],
    daily: &DailyState,
) -> Vec<Achievement> {
    let (mut flawless, mut fast, mut bosses, mut boss_medals) = (0, 0, 0, 0);
    for (idx, level) in levels.iter().enumerate() {
        let medals = records.medals(idx, unlocked);
        flawless += u32::from(medals.flawless);
        fast += u32::from(medals.fast);
        if level.boss {
            bosses += u32::from(medals.cleared);
            boss_medals = boss_medals.max(medals.count());
        }
    }
    let (world_done, world_size) = best_world(records, unlocked, levels);
    vec![
        achievement!("first_boss", bosses, BOSS_GOAL),
        achievement!("flawless", flawless, FLAWLESS_GOAL),
        achievement!("fast", fast, FAST_GOAL),
        achievement!("world_cleared", world_done, world_size),
        achievement!("boss_master", boss_medals, MEDALS_PER_SECTOR),
        achievement!("streak", daily.best_streak(), STREAK_GOAL),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::records::RunResult;

    const WORLD_SIZE: usize = 40;

    /// Two worlds of 40 sectors, a boss every 20th sector.
    fn levels() -> Vec<LevelDef> {
        (0..WORLD_SIZE * 2)
            .map(|i| LevelDef {
                id: i + 1,
                world: 1 + i / WORLD_SIZE,
                name: String::new(),
                boss: i % 20 == 19,
                rows: Vec::new(),
                cell: None,
            })
            .collect()
    }

    fn perfect() -> RunResult {
        RunResult {
            time_sec: 1.0,
            score: 1,
            lives_lost: 0,
            fast_target_sec: 2.0,
        }
    }

    fn find(list: &[Achievement], id: &str) -> Achievement {
        *list.iter().find(|a| a.id == id).unwrap()
    }

    #[test]
    fn a_new_player_has_six_unearned_achievements() {
        let list = status(&Records::default(), 0, &levels(), &DailyState::default());
        assert_eq!(list.len(), 6);
        assert!(list.iter().all(|a| !a.earned() && a.progress == 0));
        let empty = status(&Records::default(), 0, &[], &DailyState::default());
        assert!(empty.iter().all(|a| !a.earned()));
    }

    #[test]
    fn unlocked_sectors_count_for_clears_but_not_for_other_medals() {
        let list = status(
            &Records::default(),
            WORLD_SIZE,
            &levels(),
            &DailyState::default(),
        );
        assert!(find(&list, "first_boss").earned());
        assert!(find(&list, "world_cleared").earned());
        assert_eq!(find(&list, "flawless").progress, 0);
        assert_eq!(find(&list, "boss_master").progress, 1);
    }

    #[test]
    fn medals_and_streak_earn_the_rest() {
        let mut records = Records::default();
        for idx in 0..50 {
            records.register(idx, &perfect());
        }
        let mut daily = DailyState::default();
        for day in 100..107 {
            daily.register(day, &perfect());
        }
        let list = status(&records, 0, &levels(), &daily);
        assert!(list.iter().all(Achievement::earned), "{list:?}");
        assert!(list.iter().all(|a| a.progress == a.goal));
    }

    #[test]
    fn every_locale_key_exists_in_both_languages() {
        use kinetix_core::i18n::I18nCatalog;
        for raw in [
            include_str!("../../../assets/locales/en.json"),
            include_str!("../../../assets/locales/fr.json"),
        ] {
            let catalog = I18nCatalog::from_json_str(raw).unwrap();
            for a in status(&Records::default(), 0, &[], &DailyState::default()) {
                for key in [a.name_key, a.desc_key] {
                    assert_ne!(catalog.t(key), key);
                }
            }
        }
    }

    #[test]
    fn only_what_was_just_earned_is_new() {
        let item = |id, progress| Achievement {
            id,
            name_key: "n",
            desc_key: "d",
            progress,
            goal: 2,
        };
        let before = [item("a", 2), item("b", 1), item("c", 0)];
        let after = [item("a", 2), item("b", 2), item("c", 1)];
        let new: Vec<_> = newly_earned(&before, &after).iter().map(|a| a.id).collect();
        assert_eq!(new, ["b"]);
    }
}
