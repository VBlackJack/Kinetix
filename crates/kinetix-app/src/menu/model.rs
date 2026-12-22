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

//! Data the application supplies to the menu each frame, and the input/output
//! types of the menu state machine.

use std::collections::BTreeMap;

use kinetix_core::i18n::Language;

use super::canvas::MenuCanvas;
use crate::records::Medals;

/// Identifier of a saved library level (matches the storage layer's record id).
pub type LibraryId = u64;

/// One sector line of a world.
#[derive(Debug, Clone, PartialEq)]
pub struct SectorRow {
    /// Absolute zero-based sector index, passed back in `MenuAction::StartSector`.
    pub index: usize,
    /// Already localised text shown on the row.
    pub label: String,
    pub unlocked: bool,
}

/// One chapter (world) line.
#[derive(Debug, Clone, PartialEq)]
pub struct WorldRow {
    /// Already localised world name.
    pub name: String,
    pub unlocked: bool,
    pub cleared: usize,
    pub total: usize,
    pub sectors: Vec<SectorRow>,
    /// Offset inside `sectors` that is focused when the world is opened.
    pub focus_offset: usize,
}

/// One saved level of the player's library.
#[derive(Debug, Clone, PartialEq)]
pub struct LibraryEntry {
    pub id: LibraryId,
    pub name: String,
}

/// Volume bounds and the step of one Left / Right or minus / plus activation, in percent.
pub const VOLUME_MAX: u8 = 100;
pub const VOLUME_STEP: u8 = 10;

/// What the primary button of the Home page starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContinueInfo {
    /// Already localised second line naming the sector.
    pub label: String,
    /// True when a run is still alive and would be taken up again.
    pub resumes_live_run: bool,
    /// True on a profile that never cleared a sector: the button reads "Play".
    pub fresh: bool,
}

/// The daily board.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DailyInfo {
    /// Already localised name of today's board.
    pub name: String,
    pub done_today: bool,
    pub streak: u32,
}

/// The next ball trail to unlock.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NextTrail {
    /// Already localised trail name.
    pub name: String,
    pub have: u32,
    pub need: u32,
}

/// Medal and unlock figures of the Home progress card.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProgressCard {
    /// Medals held of each kind.
    pub cleared: u32,
    pub flawless: u32,
    pub fast: u32,
    /// Medals that exist in total; zero hides the medal lines.
    pub medals_available: u32,
    pub next_trail: Option<NextTrail>,
}

impl ProgressCard {
    pub fn medals_won(&self) -> u32 {
        self.cleared + self.flawless + self.fast
    }
}

/// Additional data of one campaign sector, keyed by the sector index.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SectorExtra {
    /// Number shown to the player.
    pub number: usize,
    /// Sector name without any marker.
    pub name: String,
    pub boss: bool,
    pub medals: Medals,
    /// Best time in seconds.
    pub best_time: Option<f64>,
}

/// Additional data of one world, in the order of `MenuModel::worlds`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WorldExtra {
    /// World name without its sector range.
    pub title: String,
    pub medals_won: u32,
    pub medals_available: u32,
    /// Colour of the renderer of the world.
    pub band: [u8; 4],
}

/// One achievement line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AchievementRow {
    pub name_key: &'static str,
    pub desc_key: &'static str,
    pub progress: u32,
    pub goal: u32,
}

impl AchievementRow {
    pub fn earned(&self) -> bool {
        self.progress >= self.goal
    }
}

/// The selected ball trail.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrailInfo {
    /// Already localised trail name.
    pub name: String,
    /// True when another trail is unlocked and can be chosen.
    pub has_other: bool,
}

/// Everything the menu needs to know about the application.
#[derive(Debug, Clone, PartialEq)]
pub struct MenuModel {
    pub worlds: Vec<WorldRow>,
    /// Names of the satisfaction pack levels.
    pub satisfaction_levels: Vec<String>,
    pub library: Vec<LibraryEntry>,
    pub library_max: usize,
    /// True when the application can quit (native builds).
    pub quit_supported: bool,
    /// False on touch screens: the level editor needs a keyboard, its entries are hidden.
    pub editor_available: bool,
    pub language: Language,
    /// Already localised name of the active renderer.
    pub renderer_name: String,
    pub sfx_on: bool,
    pub music_on: bool,
    /// Best score of the saved campaign progress, shown on the Home page.
    pub high_score: u64,
    /// The space the menu is laid out in.
    pub canvas: MenuCanvas,
    /// True when the player plays by touch.
    pub touch: bool,
    /// The primary Home button; `None` hides it.
    pub continue_target: Option<ContinueInfo>,
    /// `None` hides the daily board entry.
    pub daily: Option<DailyInfo>,
    /// Already localised line of the daily page: board, streak and best time.
    pub daily_summary: String,
    /// True when there is a recent daily result to share.
    pub daily_shareable: bool,
    pub progress: ProgressCard,
    /// Keyed by `SectorRow::index`.
    pub sector_extras: BTreeMap<usize, SectorExtra>,
    pub world_extras: Vec<WorldExtra>,
    /// Empty hides the achievements entry.
    pub achievements: Vec<AchievementRow>,
    /// `None` hides the trail option.
    pub trail: Option<TrailInfo>,
    /// Volume in percent; `None` shows a plain on / off switch.
    pub sfx_volume: Option<u8>,
    pub music_volume: Option<u8>,
    pub reduce_motion: bool,
    /// True when the renderer follows the world being played.
    pub renderer_auto: bool,
    /// Name of a level received from someone else.
    pub shared_level: Option<String>,
    /// Playing the received level would end a game in progress.
    pub shared_warns: bool,
}

impl MenuModel {
    /// An empty model: no worlds, no levels, defaults for every setting.
    pub fn empty() -> Self {
        Self {
            worlds: Vec::new(),
            satisfaction_levels: Vec::new(),
            library: Vec::new(),
            library_max: 0,
            quit_supported: false,
            editor_available: true,
            language: Language::En,
            renderer_name: String::new(),
            sfx_on: true,
            music_on: true,
            high_score: 0,
            canvas: MenuCanvas::default(),
            touch: false,
            continue_target: None,
            daily: None,
            daily_summary: String::new(),
            daily_shareable: false,
            progress: ProgressCard::default(),
            sector_extras: BTreeMap::new(),
            world_extras: Vec::new(),
            achievements: Vec::new(),
            trail: None,
            sfx_volume: None,
            music_volume: None,
            reduce_motion: false,
            renderer_auto: false,
            shared_level: None,
            shared_warns: false,
        }
    }
}

/// Per-frame input. Mouse and touch both arrive as the pointer.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct MenuInput {
    /// Pointer position in arena coordinates; `None` when there is no pointer.
    /// On the release frame it must be the position at release.
    pub pointer: Option<(f32, f32)>,
    pub pointer_pressed: bool,
    pub pointer_released: bool,
    pub up: bool,
    pub down: bool,
    pub left: bool,
    pub right: bool,
    pub page_up: bool,
    pub page_down: bool,
    pub home: bool,
    pub end: bool,
    pub enter: bool,
    pub escape: bool,
}

/// What the menu asks the application to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuAction {
    None,
    StartSector(usize),
    StartSatisfaction(usize),
    OpenEditor,
    PlayLibrary(LibraryId),
    DeleteLibrary(LibraryId),
    SetLanguage(Language),
    /// Preview the next renderer immediately; not persisted yet.
    CycleRenderer,
    /// The renderer choice must now be saved (page left).
    PersistRenderer,
    ToggleSfx,
    ToggleMusic,
    /// Start what the primary Home button names.
    Continue,
    StartDaily,
    /// Share the latest daily result.
    ShareDaily,
    SetSfxVolume(u8),
    SetMusicVolume(u8),
    ToggleReduceMotion,
    /// Select the next unlocked ball trail.
    CycleTrail,
    PlayShared,
    SaveShared,
    DismissShared,
    Resume,
    Restart,
    QuitToTitle,
    QuitApp,
}
