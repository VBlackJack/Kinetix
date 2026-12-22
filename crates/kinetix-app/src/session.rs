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

//! Play session helpers: starting, restarting and advancing a run, and keeping saved progress
//! out of reach of developer mode and non-campaign sources.

use crate::dev::{DevState, ProgressGuard};
use crate::tuning::{HIGH_SCORE_SAVE_INTERVAL_SEC, LIBRARY_NAME_PLACEHOLDER};
use kinetix_app::daily;
use kinetix_app::library::{sanitize_name, Library, LibraryEntry, LibraryError, SaveError};
use kinetix_app::menu::{MenuAction, PageId};
use kinetix_app::persistence::{high_score_save_due, save_progress};
use kinetix_app::play_source::{progress_frozen, PlaySource};
use kinetix_app::shared_level::{offer, SharedOffer};
use kinetix_core::config::{GameConfig, LevelDef};
use kinetix_core::level_code::{parse_level_code, LevelCodeError};
use kinetix_core::physics::{GameWorld, SessionStatus};

/// State of the current play session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Session {
    /// Where the board being played comes from.
    pub(crate) source: PlaySource,
    /// Share code of the custom board in play (an editor test or a shared level): restarting it
    /// imports the code again instead of loading a campaign sector.
    pub(crate) editor_snapshot: Option<String>,
}

impl Session {
    /// A session playing the main campaign.
    pub(crate) fn campaign() -> Self {
        Self {
            source: PlaySource::Campaign,
            editor_snapshot: None,
        }
    }
}

/// Enters the level editor: the board edited from here on belongs to an editor test, whatever
/// was being played before, so it can never reach the campaign progress. Fresh paddle and ball.
/// A fine grid cannot be edited: entering from one starts from an empty coarse board.
/// Coming back from a test play restores the board as it was drawn, not as the play left it.
pub(crate) fn enter_editor(session: &mut Session, world: &mut GameWorld) {
    if session.source == PlaySource::EditorTest {
        if let Some(code) = session.editor_snapshot.take() {
            // A snapshot with nothing to destroy does not import: the board stays as it is.
            let _ = world.import_level_code(&code);
        }
    }
    session.source = PlaySource::EditorTest;
    session.editor_snapshot = None;
    if world.is_fine_board() {
        world.clear_bricks();
    }
    world.reset_paddle_and_ball();
    world.status = SessionStatus::Playing;
}

/// Called when play resumes from the title screen (Tab): an editor test that has no snapshot yet
/// (the editor was left through Tab, not through the test-play key) remembers the board now.
/// An editor test that already has one keeps it, so a damaged board is never snapshotted.
pub(crate) fn resume_play_from_title(session: &mut Session, world: &GameWorld) {
    if session.source == PlaySource::EditorTest && session.editor_snapshot.is_none() {
        session.editor_snapshot = Some(world.export_level_code());
    }
}

/// Starts a test play of the editor board: the board is remembered so a restart replays it, and
/// loaded afresh so nothing of an earlier run is left. A board with nothing to destroy is
/// refused and nothing changes.
pub(crate) fn start_editor_test(
    session: &mut Session,
    world: &mut GameWorld,
) -> Result<(), LevelCodeError> {
    let code = world.export_level_code();
    world.import_level_code(&code)?;
    world.lives = world.config.gameplay.initial_lives;
    world.score = 0;
    world.combo = 0;
    world.last_powerup_timer = 0.0;
    session.source = PlaySource::EditorTest;
    session.editor_snapshot = Some(code);
    Ok(())
}

/// Starts a fresh run from the title menu: the only transition that ends a developer taint,
/// because it is the only one that checks the sector against the saved unlock.
pub(crate) fn start_run_from_title(
    world: &mut GameWorld,
    dev: &mut DevState,
    levels: &[LevelDef],
    sector_idx: usize,
    source: PlaySource,
) {
    world.lives = world.config.gameplay.initial_lives;
    world.score = 0;
    world.load_pack_level(sector_idx, levels, source.pack_rules());
    dev.level_loaded_normally();
}

/// The campaign sector of a run that can be taken up again: one that was started, is still the
/// board in play and is either going on (playing or paused) or won with another sector to follow.
pub(crate) fn live_campaign_sector(
    run_started: bool,
    source: PlaySource,
    world: &GameWorld,
    campaign_len: usize,
) -> Option<usize> {
    let going_on = match world.status {
        SessionStatus::Playing | SessionStatus::Paused => true,
        SessionStatus::Victory => victory_continues(source, world, campaign_len, 0),
        SessionStatus::GameOver => false,
    };
    (run_started && source == PlaySource::Campaign && world.is_campaign_board() && going_on)
        .then_some(world.current_level_idx)
}

/// Whether a game or a drawn board waits behind the menus, so that playing something else would
/// lose it: any started board that has not ended, a campaign run that goes on to its next sector,
/// and any board drawn in the editor, played or not.
pub(crate) fn kept_behind_menus(
    board_started: bool,
    run_started: bool,
    source: PlaySource,
    session_snapshot: bool,
    world: &GameWorld,
    campaign_len: usize,
) -> bool {
    if source == PlaySource::EditorTest {
        return session_snapshot || !world.bricks.is_empty();
    }
    let unfinished = matches!(world.status, SessionStatus::Playing | SessionStatus::Paused);
    board_started
        && (unfinished || live_campaign_sector(run_started, source, world, campaign_len).is_some())
}

/// Takes a live run up again from the title: a paused one plays, anything else is left as it is.
pub(crate) fn resume_live_run(world: &mut GameWorld) {
    if world.status == SessionStatus::Paused {
        world.status = SessionStatus::Playing;
    }
}

/// Restarts the current sector (R key or game-over restart). It never clears a taint.
pub(crate) fn restart_level(
    world: &mut GameWorld,
    dev: &mut DevState,
    levels: &[LevelDef],
    source: PlaySource,
) {
    debug_assert!(!dev.active || dev.tainted);
    world.lives = world.config.gameplay.initial_lives;
    world.score = 0;
    world.load_pack_level(world.current_level_idx, levels, source.pack_rules());
}

/// Campaign sector list for a source that plays it; satisfaction levels for the satisfaction
/// source. Library and editor boards have no level list.
pub(crate) fn levels_for<'a>(
    source: PlaySource,
    campaign: &'a [LevelDef],
    satisfaction: &'a [LevelDef],
) -> &'a [LevelDef] {
    match source {
        PlaySource::Satisfaction => satisfaction,
        PlaySource::Campaign
        | PlaySource::Library(_)
        | PlaySource::EditorTest
        | PlaySource::Daily { .. }
        | PlaySource::Shared => campaign,
    }
}

/// Starts, or starts again, the daily board of `day`: the power-ups are reseeded from the day
/// before the board loads, so that everybody meets the same ones on every attempt.
pub(crate) fn start_daily(
    session: &mut Session,
    world: &mut GameWorld,
    dev: &mut DevState,
    campaign: &[LevelDef],
    day: u32,
) {
    let source = PlaySource::Daily { day };
    session.source = source;
    world.reseed(daily::seed_for_day(day));
    world.lives = world.config.gameplay.initial_lives;
    world.score = 0;
    world.combo = 0;
    world.load_pack_level(
        daily::sector_for_day(day, campaign),
        campaign,
        source.pack_rules(),
    );
    dev.level_loaded_normally();
}

/// Starts satisfaction level `idx` as a fresh run. It does not touch the developer taint (only a
/// campaign start from the title does) and returns false, leaving everything as it was, when
/// the index is out of range.
pub(crate) fn start_satisfaction(
    session: &mut Session,
    world: &mut GameWorld,
    satisfaction: &[LevelDef],
    idx: usize,
) -> bool {
    if idx >= satisfaction.len() {
        return false;
    }
    session.source = PlaySource::Satisfaction;
    world.lives = world.config.gameplay.initial_lives;
    world.score = 0;
    world.load_pack_level(idx, satisfaction, PlaySource::Satisfaction.pack_rules());
    true
}

/// Starts a saved library level as a fresh run on a custom board. On a code that no longer
/// imports, the world and the session are left untouched.
pub(crate) fn start_library_level(
    session: &mut Session,
    world: &mut GameWorld,
    entry: &LibraryEntry,
) -> Result<(), LevelCodeError> {
    world.import_level_code(&entry.code)?;
    session.source = PlaySource::Library(entry.id);
    world.lives = world.config.gameplay.initial_lives;
    world.score = 0;
    Ok(())
}

/// Starts a level received through a share link as a fresh run on a custom board. On a code
/// that no longer imports, the world and the session are left untouched.
pub(crate) fn start_shared_level(
    session: &mut Session,
    world: &mut GameWorld,
    code: &str,
) -> Result<(), LevelCodeError> {
    world.import_level_code(code)?;
    session.source = PlaySource::Shared;
    session.editor_snapshot = Some(code.to_owned());
    world.lives = world.config.gameplay.initial_lives;
    world.score = 0;
    Ok(())
}

/// Where leaving a board for `page` really leads. The offer page of a shared level is rebuilt
/// from the board that was played, whatever other link was looked at in the meantime; with
/// nothing to offer, it is Home.
pub(crate) fn page_after_board(
    page: PageId,
    session: &Session,
    shared: &mut Option<SharedOffer>,
    config: &GameConfig,
    levels: &[LevelDef],
) -> PageId {
    if page != PageId::Shared {
        return page;
    }
    *shared = session
        .editor_snapshot
        .clone()
        .and_then(|code| offer(code, config, levels).ok());
    if shared.is_some() {
        page
    } else {
        PageId::Home
    }
}

/// What restarting the current board did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RestartOutcome {
    /// The board was reloaded and play goes on.
    Restarted,
    /// There is nothing to restart: back to the title screen, opened on this page.
    ToTitle(PageId),
    /// The editor test has no remembered board: back to the editor.
    ToEditor,
}

/// Restarts the current board of the session: the same satisfaction level, the same library
/// code, the editor test snapshot, or the current sector. Score and lives reset; a taint is never
/// cleared. A library entry deleted in the meantime sends the player back to the library page.
pub(crate) fn restart_current(
    session: &Session,
    world: &mut GameWorld,
    dev: &mut DevState,
    campaign: &[LevelDef],
    satisfaction: &[LevelDef],
    library: &Library,
) -> RestartOutcome {
    match session.source {
        PlaySource::Library(id) => {
            let Some(entry) = library.get(id) else {
                return RestartOutcome::ToTitle(PageId::Library);
            };
            reload_custom_board(world, &entry.code);
        }
        PlaySource::EditorTest => {
            let Some(code) = &session.editor_snapshot else {
                return RestartOutcome::ToEditor;
            };
            reload_custom_board(world, code);
        }
        PlaySource::Shared => {
            let Some(code) = &session.editor_snapshot else {
                return RestartOutcome::ToTitle(PageId::Home);
            };
            reload_custom_board(world, code);
        }
        PlaySource::Daily { day } => {
            world.reseed(daily::seed_for_day(day));
            world.lives = world.config.gameplay.initial_lives;
            world.score = 0;
            world.combo = 0;
            world.load_pack_level(
                daily::sector_for_day(day, campaign),
                campaign,
                session.source.pack_rules(),
            );
        }
        PlaySource::Campaign | PlaySource::Satisfaction => restart_level(
            world,
            dev,
            levels_for(session.source, campaign, satisfaction),
            session.source,
        ),
    }
    RestartOutcome::Restarted
}

/// Imports `code` again with fresh lives and score; a code that no longer imports changes nothing.
fn reload_custom_board(world: &mut GameWorld, code: &str) {
    if world.import_level_code(code).is_ok() {
        world.lives = world.config.gameplay.initial_lives;
        world.score = 0;
    }
}

/// Where the game goes after a victory is acknowledged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum VictoryOutcome {
    /// The next board is loaded and play goes on.
    NextLevel,
    /// Back to the title screen, opened on this page.
    ToTitle(PageId),
    /// Back to the level editor.
    ToEditor,
}

/// Applies a victory according to the source: the campaign moves to the next sector, the
/// satisfaction pack to its next level (title when it was the last), a library level returns to
/// the library page and an editor test to the editor. A campaign sector is never loaded while
/// the source is satisfaction or library.
pub(crate) fn advance_after_victory(
    session: &Session,
    world: &mut GameWorld,
    dev: &mut DevState,
    campaign: &[LevelDef],
    satisfaction: &[LevelDef],
) -> VictoryOutcome {
    let outcome = victory_outcome(session.source, world, campaign.len(), satisfaction.len());
    if outcome == VictoryOutcome::NextLevel {
        if session.source == PlaySource::Satisfaction {
            world.load_pack_level(
                world.current_level_idx + 1,
                satisfaction,
                PlaySource::Satisfaction.pack_rules(),
            );
        } else {
            next_sector(world, dev, campaign, PlaySource::Campaign);
        }
    }
    outcome
}

/// Where acknowledging a victory on the current board leads. Winning the last campaign sector
/// leads back to the chapters page.
pub(crate) fn victory_outcome(
    source: PlaySource,
    world: &GameWorld,
    campaign_len: usize,
    satisfaction_len: usize,
) -> VictoryOutcome {
    let has_next = |len: usize| world.current_level_idx + 1 < len;
    match source {
        PlaySource::Campaign if world.is_campaign_board() => {
            if has_next(campaign_len) {
                VictoryOutcome::NextLevel
            } else {
                VictoryOutcome::ToTitle(PageId::Chapters)
            }
        }
        PlaySource::Campaign | PlaySource::EditorTest => VictoryOutcome::ToEditor,
        PlaySource::Satisfaction if has_next(satisfaction_len) => VictoryOutcome::NextLevel,
        PlaySource::Satisfaction => VictoryOutcome::ToTitle(PageId::Satisfaction),
        PlaySource::Library(_) => VictoryOutcome::ToTitle(PageId::Library),
        PlaySource::Daily { .. } => VictoryOutcome::ToTitle(PageId::Daily),
        PlaySource::Shared => VictoryOutcome::ToTitle(PageId::Shared),
    }
}

/// True when a victory on the current board goes on to another board (no title or editor
/// screen in between).
pub(crate) fn victory_continues(
    source: PlaySource,
    world: &GameWorld,
    campaign_len: usize,
    satisfaction_len: usize,
) -> bool {
    victory_outcome(source, world, campaign_len, satisfaction_len) == VictoryOutcome::NextLevel
}

/// Number and name shown by the HUD for the board being played. A test play from the editor shows
/// `editor_label`, never the name of a campaign sector.
pub(crate) fn level_label<'a>(
    source: PlaySource,
    current_idx: usize,
    campaign: &'a [LevelDef],
    satisfaction: &'a [LevelDef],
    library: &'a Library,
    editor_label: &'a str,
) -> (usize, &'a str) {
    match source {
        PlaySource::EditorTest | PlaySource::Shared => (1, editor_label),
        PlaySource::Library(id) => library
            .entries
            .iter()
            .position(|entry| entry.id == id)
            .map_or((1, ""), |pos| (pos + 1, library.entries[pos].name.as_str())),
        PlaySource::Satisfaction | PlaySource::Campaign | PlaySource::Daily { .. } => {
            let levels = levels_for(source, campaign, satisfaction);
            (
                current_idx + 1,
                levels.get(current_idx).map_or("", |l| l.name.as_str()),
            )
        }
    }
}

/// What a library change did, for the toast that follows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum LibraryOutcome {
    Saved,
    Full,
    InvalidBoard(LevelCodeError),
    Deleted,
    Missing,
    /// The storage refused the change, or could not be read before it.
    SaveFailed,
}

impl LibraryOutcome {
    /// Locale key of the toast shown for this outcome, if any.
    pub(crate) fn toast_key(&self) -> Option<&'static str> {
        match self {
            Self::Saved => Some("menu.library.toast.saved"),
            Self::Full => Some("menu.library.toast.full"),
            Self::InvalidBoard(err) => Some(err.i18n_key()),
            Self::Deleted => Some("menu.library.toast.deleted"),
            Self::Missing => None,
            Self::SaveFailed => Some("storage.toast.save_failed"),
        }
    }

    /// True for outcomes shown as a warning rather than a confirmation.
    pub(crate) fn is_failure(&self) -> bool {
        matches!(self, Self::Full | Self::InvalidBoard(_) | Self::SaveFailed)
    }
}

/// Name given to a level saved from the editor: the locale template with its number filled in,
/// reduced to printable ASCII plus the letters of the template itself (all of which are
/// preloaded in the glyph atlas).
pub(crate) fn default_library_name(template: &str, id: u32) -> String {
    let name = template.replace(LIBRARY_NAME_PLACEHOLDER, &id.to_string());
    sanitize_name(&name, |c| {
        c == ' ' || c.is_ascii_graphic() || (c.is_alphabetic() && template.contains(c))
    })
}

/// Saves the board `code` as a new library entry named from `name_template`, then writes the
/// library through `persist`. A code that does not import is rejected before the library is
/// touched.
pub(crate) fn save_board_to_library(
    library: &mut Library,
    loaded: bool,
    code: String,
    name_template: &str,
    persist: impl FnOnce(&Library) -> Result<(), SaveError>,
) -> LibraryOutcome {
    if !loaded {
        return LibraryOutcome::SaveFailed;
    }
    if let Err(err) = parse_level_code(&code) {
        return LibraryOutcome::InvalidBoard(err);
    }
    let name = default_library_name(name_template, library.next_id);
    match library.add(name, code) {
        Err(LibraryError::Full) => LibraryOutcome::Full,
        Ok(_) => match persist(library) {
            Ok(()) => LibraryOutcome::Saved,
            Err(_) => LibraryOutcome::SaveFailed,
        },
    }
}

/// Deletes library entry `id`, then writes the library through `persist`. A refused write puts
/// the entry back, so that the list keeps matching the storage.
pub(crate) fn delete_library_level(
    library: &mut Library,
    id: u32,
    persist: impl FnOnce(&Library) -> Result<(), SaveError>,
) -> LibraryOutcome {
    let before = library.entries.clone();
    if !library.delete(id) {
        return LibraryOutcome::Missing;
    }
    match persist(library) {
        Ok(()) => LibraryOutcome::Deleted,
        Err(_) => {
            library.entries = before;
            LibraryOutcome::SaveFailed
        }
    }
}

/// What a pause menu action changed outside the world.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PauseOutcome {
    /// Nothing for the pause flow to do (settings actions are handled by the caller).
    None,
    /// The run goes on (resumed or restarted).
    Resumed,
    /// The player left for the title screen; the world is left exactly as it is.
    ToTitle,
    /// The board cannot be restarted any more: the title screen opens on this page.
    ToTitlePage(PageId),
    /// The editor test cannot be restarted: back to the editor.
    ToEditor,
}

/// Applies the pause menu actions that do not reload a board. Resume puts the world back to
/// playing; Quit to menu leaves the world, the progress and the developer taint untouched, like
/// the Tab key does. Restart belongs to `apply_session_pause_action`.
fn apply_pause_action(action: MenuAction, world: &mut GameWorld) -> PauseOutcome {
    match action {
        MenuAction::Resume => {
            world.status = SessionStatus::Playing;
            PauseOutcome::Resumed
        }
        MenuAction::QuitToTitle => PauseOutcome::ToTitle,
        _ => PauseOutcome::None,
    }
}

/// Applies a pause menu action to the session of any source: Restart reloads the board of the
/// source (never a campaign sector for satisfaction, library or editor), the rest is
/// `apply_pause_action`.
pub(crate) fn apply_session_pause_action(
    action: MenuAction,
    session: &Session,
    world: &mut GameWorld,
    dev: &mut DevState,
    campaign: &[LevelDef],
    satisfaction: &[LevelDef],
    library: &Library,
) -> PauseOutcome {
    if action == MenuAction::Restart {
        return match restart_current(session, world, dev, campaign, satisfaction, library) {
            RestartOutcome::Restarted => {
                world.status = SessionStatus::Playing;
                PauseOutcome::Resumed
            }
            RestartOutcome::ToTitle(page) => PauseOutcome::ToTitlePage(page),
            RestartOutcome::ToEditor => PauseOutcome::ToEditor,
        };
    }
    apply_pause_action(action, world)
}

/// Moves on to the sector after a win. The score carries over and a taint is never cleared.
pub(crate) fn next_sector(
    world: &mut GameWorld,
    dev: &mut DevState,
    levels: &[LevelDef],
    source: PlaySource,
) {
    debug_assert!(!dev.active || dev.tainted);
    let next_lvl = (world.current_level_idx + 1) % levels.len();
    world.load_pack_level(next_lvl, levels, source.pack_rules());
}

/// Keeps the saved progress out of reach of developer mode and of boards that are not the
/// campaign: while the level is tainted, the source is not the campaign, or the board in play is
/// not a campaign sector (a custom board under a campaign source), the live high score and
/// unlock marker are rolled back to the genuine ones.
pub(crate) fn sync_progress(
    guard: &mut ProgressGuard,
    dev: &DevState,
    world: &mut GameWorld,
    source: PlaySource,
) {
    guard.sync(
        progress_frozen(source, dev.tainted) || !world.is_campaign_board(),
        &mut world.high_score,
        &mut world.max_unlocked_level,
    );
}

/// Tracks the last persisted high score and save time to throttle automatic saves.
pub(crate) struct SaveTracker {
    last_saved_high_score: u64,
    last_save_sec: f64,
}

impl SaveTracker {
    pub(crate) fn new(saved_high_score: u64) -> Self {
        Self {
            last_saved_high_score: saved_high_score,
            last_save_sec: f64::NEG_INFINITY,
        }
    }

    /// Saves unconditionally and records the saved high score and time.
    pub(crate) fn persist(
        &mut self,
        world: &GameWorld,
        theme_idx: usize,
        lang_fr: bool,
        now_sec: f64,
    ) {
        save_progress(
            world.high_score,
            world.max_unlocked_level,
            theme_idx,
            lang_fr,
        );
        self.last_saved_high_score = world.high_score;
        self.last_save_sec = now_sec;
    }

    /// Saves only when a new high score is due according to the throttle.
    pub(crate) fn persist_if_due(
        &mut self,
        world: &GameWorld,
        theme_idx: usize,
        lang_fr: bool,
        now_sec: f64,
    ) {
        if high_score_save_due(
            world.high_score,
            self.last_saved_high_score,
            now_sec,
            self.last_save_sec,
            HIGH_SCORE_SAVE_INTERVAL_SEC,
        ) {
            self.persist(world, theme_idx, lang_fr, now_sec);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{RAW_GAME_CONFIG, RAW_LEVELS};
    use kinetix_core::config::{GameConfig, LevelPack};
    use kinetix_core::physics::SessionStatus;

    #[test]
    fn a_developer_win_never_unlocks_or_scores_into_the_saved_progress() {
        let config: GameConfig = serde_json::from_str(RAW_GAME_CONFIG).expect("config");
        let pack: LevelPack = serde_json::from_str(RAW_LEVELS).expect("levels");
        assert!(pack.levels.len() > 2);
        let mut world = GameWorld::new(config, &pack.levels);
        world.high_score = 1;
        let mut guard = ProgressGuard::new(world.high_score, world.max_unlocked_level);
        let mut dev = DevState::default();
        dev.toggle();

        world.load_level(0, &pack.levels);
        world.apply_powerup(kinetix_core::physics::PowerUpKind::ExtraLife);
        world.bricks.clear();
        world.boss = None;
        let mut events = Vec::new();
        world.update(0.016, &mut events);
        assert_eq!(world.status, SessionStatus::Victory);
        assert!(world.max_unlocked_level > 0, "the core unlocks on a win");
        assert!(world.high_score > 1);

        sync_progress(&mut guard, &dev, &mut world, PlaySource::Campaign);
        assert_eq!(world.max_unlocked_level, 0);
        assert_eq!(world.high_score, 1);

        // Switching the mode off keeps the level tainted until a normal load.
        dev.toggle();
        sync_progress(&mut guard, &dev, &mut world, PlaySource::Campaign);
        assert_eq!(world.max_unlocked_level, 0);
        dev.level_loaded_normally();
        world.load_level(0, &pack.levels);
        world.bricks.clear();
        world.boss = None;
        world.update(0.016, &mut events);
        sync_progress(&mut guard, &dev, &mut world, PlaySource::Campaign);
        assert_eq!(world.max_unlocked_level, 1, "a genuine win still unlocks");
    }

    fn dev_test_world() -> (GameWorld, LevelPack) {
        let config: GameConfig = serde_json::from_str(RAW_GAME_CONFIG).expect("config");
        let pack: LevelPack = serde_json::from_str(RAW_LEVELS).expect("levels");
        let mut world = GameWorld::new(config, &pack.levels);
        world.high_score = 1;
        (world, pack)
    }

    fn win_current_level(world: &mut GameWorld) {
        world.bricks.clear();
        world.boss = None;
        world.update(0.016, &mut Vec::new());
    }

    #[test]
    fn entering_the_editor_from_a_fine_board_starts_from_an_empty_coarse_board() {
        let (mut world, pack) = dev_test_world();
        let fine = kinetix_app::satisfaction::fine_pack().levels;
        let mut session = Session::campaign();
        start_run_from_title(
            &mut world,
            &mut DevState::default(),
            &fine,
            0,
            PlaySource::Satisfaction,
        );
        session.source = PlaySource::Satisfaction;
        assert!(world.is_fine_board());
        assert!(!world.bricks.is_empty());

        enter_editor(&mut session, &mut world);
        assert_eq!(session.source, PlaySource::EditorTest);
        assert!(!world.is_fine_board());
        assert!(world.bricks.is_empty());

        // A coarse board keeps its bricks when the editor is entered.
        start_run_from_title(
            &mut world,
            &mut DevState::default(),
            &pack.levels,
            0,
            PlaySource::Campaign,
        );
        let count = world.bricks.len();
        enter_editor(&mut session, &mut world);
        assert_eq!(world.bricks.len(), count);
    }

    #[test]
    fn dev_score_then_next_sector_leaves_the_high_score_unchanged() {
        let (mut world, pack) = dev_test_world();
        let mut guard = ProgressGuard::new(world.high_score, world.max_unlocked_level);
        let mut dev = DevState::default();
        start_run_from_title(&mut world, &mut dev, &pack.levels, 0, PlaySource::Campaign);
        dev.toggle();
        world.apply_powerup(kinetix_core::physics::PowerUpKind::ExtraLife);
        dev.toggle();
        win_current_level(&mut world);
        sync_progress(&mut guard, &dev, &mut world, PlaySource::Campaign);
        next_sector(&mut world, &mut dev, &pack.levels, PlaySource::Campaign);
        assert!(world.score > 1, "the dev score carries over");
        win_current_level(&mut world);
        sync_progress(&mut guard, &dev, &mut world, PlaySource::Campaign);
        assert!(dev.tainted);
        assert_eq!(world.high_score, 1);
        assert_eq!(world.max_unlocked_level, 0);
    }

    #[test]
    fn dev_jump_to_a_locked_sector_stays_locked_after_restart_or_game_over() {
        for game_over_restart in [false, true] {
            let (mut world, pack) = dev_test_world();
            let mut guard = ProgressGuard::new(world.high_score, world.max_unlocked_level);
            let mut dev = DevState::default();
            start_run_from_title(&mut world, &mut dev, &pack.levels, 0, PlaySource::Campaign);
            dev.toggle();
            world.load_level(5, &pack.levels);
            dev.toggle();
            if game_over_restart {
                world.status = SessionStatus::GameOver;
            }
            restart_level(&mut world, &mut dev, &pack.levels, PlaySource::Campaign);
            win_current_level(&mut world);
            assert_eq!(world.max_unlocked_level, 6, "the core alone would unlock");
            sync_progress(&mut guard, &dev, &mut world, PlaySource::Campaign);
            assert_eq!(world.max_unlocked_level, 0);
        }
    }

    #[test]
    fn only_a_title_start_clears_the_taint_and_then_wins_count() {
        let (mut world, pack) = dev_test_world();
        let mut guard = ProgressGuard::new(world.high_score, world.max_unlocked_level);
        let mut dev = DevState::default();
        dev.toggle();
        dev.toggle();
        restart_level(&mut world, &mut dev, &pack.levels, PlaySource::Campaign);
        next_sector(&mut world, &mut dev, &pack.levels, PlaySource::Campaign);
        assert!(dev.tainted);
        start_run_from_title(&mut world, &mut dev, &pack.levels, 0, PlaySource::Campaign);
        assert!(!dev.tainted);
        win_current_level(&mut world);
        sync_progress(&mut guard, &dev, &mut world, PlaySource::Campaign);
        assert_eq!(world.max_unlocked_level, 1);
    }

    #[test]
    fn a_non_campaign_source_never_writes_progress_even_without_a_taint() {
        let (mut world, _) = dev_test_world();
        let satisfaction = coarse_satisfaction();
        let mut guard = ProgressGuard::new(world.high_score, world.max_unlocked_level);
        let dev = DevState::default();
        let mut session = Session::campaign();
        assert!(start_satisfaction(
            &mut session,
            &mut world,
            &satisfaction,
            0
        ));
        assert!(!world.is_campaign_board());
        world.high_score = 9_999;
        win_current_level(&mut world);
        sync_progress(&mut guard, &dev, &mut world, session.source);
        assert_eq!(world.max_unlocked_level, 0);
        assert_eq!(world.high_score, 1);
    }

    fn paused_world(dev: &mut DevState) -> (GameWorld, LevelPack) {
        let (mut world, pack) = dev_test_world();
        start_run_from_title(&mut world, dev, &pack.levels, 2, PlaySource::Campaign);
        world.status = SessionStatus::Paused;
        (world, pack)
    }

    #[test]
    fn resume_puts_a_paused_world_back_to_playing() {
        let mut dev = DevState::default();
        let (mut world, _) = paused_world(&mut dev);
        world.score = 700;
        let outcome = apply_pause_action(MenuAction::Resume, &mut world);
        assert_eq!(outcome, PauseOutcome::Resumed);
        assert_eq!(world.status, SessionStatus::Playing);
        assert_eq!(world.score, 700, "resume keeps the score");
    }

    #[test]
    fn restart_reloads_the_current_sector_with_a_fresh_score() {
        let mut dev = DevState::default();
        let (mut world, pack) = paused_world(&mut dev);
        world.score = 700;
        let outcome = apply_session_pause_action(
            MenuAction::Restart,
            &Session::campaign(),
            &mut world,
            &mut dev,
            &pack.levels,
            &coarse_satisfaction(),
            &Library::default(),
        );
        assert_eq!(outcome, PauseOutcome::Resumed);
        assert_eq!(world.status, SessionStatus::Playing);
        assert_eq!(world.score, 0);
        assert_eq!(world.current_level_idx, 2);
    }

    #[test]
    fn restart_from_the_pause_menu_keeps_the_developer_taint() {
        let mut dev = DevState::default();
        let (mut world, pack) = paused_world(&mut dev);
        dev.toggle();
        dev.toggle();
        assert!(dev.tainted);
        apply_session_pause_action(
            MenuAction::Restart,
            &Session::campaign(),
            &mut world,
            &mut dev,
            &pack.levels,
            &coarse_satisfaction(),
            &Library::default(),
        );
        assert!(dev.tainted);
    }

    #[test]
    fn quit_to_menu_leaves_the_world_and_the_taint_alone() {
        let mut dev = DevState::default();
        let (mut world, _) = paused_world(&mut dev);
        dev.toggle();
        dev.toggle();
        world.score = 700;
        let outcome = apply_pause_action(MenuAction::QuitToTitle, &mut world);
        assert_eq!(outcome, PauseOutcome::ToTitle);
        assert_eq!(world.status, SessionStatus::Paused);
        assert_eq!(world.score, 700);
        assert_eq!(world.current_level_idx, 2);
        assert!(dev.tainted);
    }

    #[test]
    fn settings_and_unrelated_actions_are_left_to_the_caller() {
        let mut dev = DevState::default();
        let (mut world, _) = paused_world(&mut dev);
        for action in [
            MenuAction::None,
            MenuAction::ToggleSfx,
            MenuAction::CycleRenderer,
            MenuAction::PersistRenderer,
            MenuAction::StartSector(0),
            MenuAction::QuitApp,
        ] {
            let outcome = apply_pause_action(action, &mut world);
            assert_eq!(outcome, PauseOutcome::None);
            assert_eq!(world.status, SessionStatus::Paused);
        }
    }

    fn coarse_satisfaction() -> Vec<LevelDef> {
        kinetix_app::satisfaction::satisfaction_pack().levels
    }

    const LAST_COARSE_LEVEL_IDX: usize = 4;
    const LAST_SATISFACTION_LEVEL_IDX: usize = 7;

    #[test]
    fn winning_the_last_coarse_level_loads_the_first_fine_board() {
        let (mut world, campaign) = dev_test_world();
        let all = kinetix_app::satisfaction::satisfaction_levels().levels;
        let mut session = Session::campaign();
        let mut dev = DevState::default();
        assert!(start_satisfaction(
            &mut session,
            &mut world,
            &all,
            LAST_COARSE_LEVEL_IDX
        ));
        assert!(!world.is_fine_board());
        win_current_level(&mut world);
        let outcome = advance_after_victory(&session, &mut world, &mut dev, &campaign.levels, &all);
        assert_eq!(outcome, VictoryOutcome::NextLevel);
        assert_eq!(world.current_level_idx, LAST_COARSE_LEVEL_IDX + 1);
        assert!(world.is_fine_board());
    }

    #[test]
    fn winning_the_last_fine_level_returns_to_the_satisfaction_page() {
        let (mut world, campaign) = dev_test_world();
        let all = kinetix_app::satisfaction::satisfaction_levels().levels;
        assert_eq!(all.len(), LAST_SATISFACTION_LEVEL_IDX + 1);
        let mut session = Session::campaign();
        let mut dev = DevState::default();
        assert!(start_satisfaction(
            &mut session,
            &mut world,
            &all,
            LAST_SATISFACTION_LEVEL_IDX
        ));
        assert!(world.is_fine_board());
        win_current_level(&mut world);
        let outcome = advance_after_victory(&session, &mut world, &mut dev, &campaign.levels, &all);
        assert_eq!(outcome, VictoryOutcome::ToTitle(PageId::Satisfaction));
    }

    fn library_with_current_board(world: &GameWorld) -> (Library, u32) {
        let mut library = Library::default();
        let id = library
            .add("LEVEL 1".to_owned(), world.export_level_code())
            .expect("room in the library");
        (library, id)
    }

    #[test]
    fn a_satisfaction_start_resets_the_run_and_keeps_the_taint_alone() {
        let (mut world, _) = dev_test_world();
        let satisfaction = coarse_satisfaction();
        let mut session = Session::campaign();
        world.lives = 0;
        world.score = 900;
        let mut dev = DevState::default();
        dev.toggle();
        dev.toggle();
        assert!(dev.tainted);

        assert!(start_satisfaction(
            &mut session,
            &mut world,
            &satisfaction,
            2
        ));
        assert_eq!(session.source, PlaySource::Satisfaction);
        assert_eq!(world.current_level_idx, 2);
        assert_eq!(world.lives, world.config.gameplay.initial_lives);
        assert_eq!(world.score, 0);
        assert!(!world.is_campaign_board());
        assert!(dev.tainted, "only a campaign title start clears the taint");
    }

    #[test]
    fn a_satisfaction_start_out_of_range_changes_nothing() {
        let (mut world, _) = dev_test_world();
        let satisfaction = coarse_satisfaction();
        let mut session = Session::campaign();
        world.score = 900;
        assert!(!start_satisfaction(
            &mut session,
            &mut world,
            &satisfaction,
            satisfaction.len()
        ));
        assert_eq!(session.source, PlaySource::Campaign);
        assert_eq!(world.score, 900);
    }

    #[test]
    fn a_satisfaction_win_never_changes_the_saved_high_score_or_unlock() {
        let (mut world, _) = dev_test_world();
        let satisfaction = coarse_satisfaction();
        let mut session = Session::campaign();
        let saved_high_score = world.high_score;
        let saved_unlocked = world.max_unlocked_level;
        let mut guard = ProgressGuard::new(saved_high_score, saved_unlocked);
        let dev = DevState::default();
        assert!(start_satisfaction(
            &mut session,
            &mut world,
            &satisfaction,
            0
        ));
        world.score = 50_000;
        world.high_score = 50_000;
        win_current_level(&mut world);
        assert_eq!(world.status, SessionStatus::Victory);

        sync_progress(&mut guard, &dev, &mut world, session.source);
        assert_eq!(world.high_score, saved_high_score);
        assert_eq!(world.max_unlocked_level, saved_unlocked);
        assert!(
            !high_score_save_due(
                world.high_score,
                saved_high_score,
                f64::MAX,
                f64::NEG_INFINITY,
                HIGH_SCORE_SAVE_INTERVAL_SEC
            ),
            "nothing new to save after a satisfaction win"
        );
    }

    #[test]
    fn a_satisfaction_victory_moves_through_the_pack_and_ends_on_its_page() {
        let (mut world, campaign) = dev_test_world();
        let satisfaction = coarse_satisfaction();
        let mut session = Session::campaign();
        let mut dev = DevState::default();
        assert!(start_satisfaction(
            &mut session,
            &mut world,
            &satisfaction,
            0
        ));
        for expected in 1..satisfaction.len() {
            win_current_level(&mut world);
            let outcome = advance_after_victory(
                &session,
                &mut world,
                &mut dev,
                &campaign.levels,
                &satisfaction,
            );
            assert_eq!(outcome, VictoryOutcome::NextLevel);
            assert_eq!(world.current_level_idx, expected);
            assert!(!world.is_campaign_board(), "never a campaign sector");
            assert_eq!(world.status, SessionStatus::Playing);
        }
        win_current_level(&mut world);
        let outcome = advance_after_victory(
            &session,
            &mut world,
            &mut dev,
            &campaign.levels,
            &satisfaction,
        );
        assert_eq!(outcome, VictoryOutcome::ToTitle(PageId::Satisfaction));
    }

    #[test]
    fn restart_and_game_over_replay_the_same_satisfaction_level() {
        let (mut world, campaign) = dev_test_world();
        let satisfaction = coarse_satisfaction();
        let library = Library::default();
        let mut session = Session::campaign();
        let mut dev = DevState::default();
        assert!(start_satisfaction(
            &mut session,
            &mut world,
            &satisfaction,
            3
        ));
        let fresh_bricks = world.bricks.len();
        world.bricks.truncate(1);
        world.score = 400;
        world.status = SessionStatus::GameOver;

        restart_current(
            &session,
            &mut world,
            &mut dev,
            &campaign.levels,
            &satisfaction,
            &library,
        );
        assert_eq!(world.current_level_idx, 3);
        assert_eq!(world.bricks.len(), fresh_bricks);
        assert_eq!(world.score, 0);
        assert!(!world.is_campaign_board());
        assert_eq!(world.status, SessionStatus::Playing);
    }

    #[test]
    fn the_pause_restart_follows_the_source() {
        let (mut world, campaign) = dev_test_world();
        let satisfaction = coarse_satisfaction();
        let library = Library::default();
        let mut session = Session::campaign();
        let mut dev = DevState::default();
        assert!(start_satisfaction(
            &mut session,
            &mut world,
            &satisfaction,
            1
        ));
        world.status = SessionStatus::Paused;
        world.score = 300;
        let outcome = apply_session_pause_action(
            MenuAction::Restart,
            &session,
            &mut world,
            &mut dev,
            &campaign.levels,
            &satisfaction,
            &library,
        );
        assert_eq!(outcome, PauseOutcome::Resumed);
        assert_eq!(world.current_level_idx, 1);
        assert!(!world.is_campaign_board());
        assert_eq!(world.score, 0);
        assert_eq!(world.status, SessionStatus::Playing);

        // The other pause actions keep their behavior.
        world.status = SessionStatus::Paused;
        let outcome = apply_session_pause_action(
            MenuAction::QuitToTitle,
            &session,
            &mut world,
            &mut dev,
            &campaign.levels,
            &satisfaction,
            &library,
        );
        assert_eq!(outcome, PauseOutcome::ToTitle);
    }

    #[test]
    fn a_library_level_plays_on_a_custom_board_and_a_win_returns_to_the_library() {
        let (mut world, campaign) = dev_test_world();
        let satisfaction = coarse_satisfaction();
        let mut session = Session::campaign();
        let mut dev = DevState::default();
        let mut guard = ProgressGuard::new(world.high_score, world.max_unlocked_level);
        world.load_pack_level(0, &satisfaction, PlaySource::Satisfaction.pack_rules());
        let (library, id) = library_with_current_board(&world);
        let entry = library.get(id).expect("entry").clone();
        world.score = 700;

        start_library_level(&mut session, &mut world, &entry).expect("valid code");
        assert_eq!(session.source, PlaySource::Library(id));
        assert!(!world.is_campaign_board());
        assert_eq!(world.score, 0);
        assert_eq!(world.lives, world.config.gameplay.initial_lives);

        world.score = 50_000;
        world.high_score = 50_000;
        win_current_level(&mut world);
        sync_progress(&mut guard, &dev, &mut world, session.source);
        assert_eq!(world.high_score, 1, "a library win saves no high score");
        assert_eq!(world.max_unlocked_level, 0, "a library win unlocks nothing");
        let outcome = advance_after_victory(
            &session,
            &mut world,
            &mut dev,
            &campaign.levels,
            &satisfaction,
        );
        assert_eq!(outcome, VictoryOutcome::ToTitle(PageId::Library));
    }

    #[test]
    fn restarting_a_library_level_imports_the_same_code_again() {
        let (mut world, campaign) = dev_test_world();
        let satisfaction = coarse_satisfaction();
        let mut session = Session::campaign();
        let mut dev = DevState::default();
        world.load_pack_level(1, &satisfaction, PlaySource::Satisfaction.pack_rules());
        let (library, id) = library_with_current_board(&world);
        let entry = library.get(id).expect("entry").clone();
        start_library_level(&mut session, &mut world, &entry).expect("valid code");
        let fresh_bricks = world.bricks.len();
        world.bricks.truncate(1);
        world.score = 400;

        restart_current(
            &session,
            &mut world,
            &mut dev,
            &campaign.levels,
            &satisfaction,
            &library,
        );
        assert_eq!(world.bricks.len(), fresh_bricks);
        assert_eq!(world.score, 0);
        assert!(!world.is_campaign_board());
    }

    #[test]
    fn a_library_entry_that_no_longer_imports_leaves_the_session_alone() {
        let (mut world, _) = dev_test_world();
        let mut session = Session::campaign();
        let entry = LibraryEntry {
            id: 9,
            name: "BAD".to_owned(),
            code: "KTX1:nonsense".to_owned(),
        };
        world.score = 123;
        assert!(start_library_level(&mut session, &mut world, &entry).is_err());
        assert_eq!(session.source, PlaySource::Campaign);
        assert_eq!(world.score, 123);
    }

    #[test]
    fn an_editor_test_and_a_campaign_with_a_custom_board_go_back_to_the_editor() {
        let (mut world, campaign) = dev_test_world();
        let satisfaction = coarse_satisfaction();
        let mut dev = DevState::default();
        let editor = Session {
            source: PlaySource::EditorTest,
            editor_snapshot: None,
        };
        let outcome = advance_after_victory(
            &editor,
            &mut world,
            &mut dev,
            &campaign.levels,
            &satisfaction,
        );
        assert_eq!(outcome, VictoryOutcome::ToEditor);

        let session = Session::campaign();
        world.clear_bricks();
        let outcome = advance_after_victory(
            &session,
            &mut world,
            &mut dev,
            &campaign.levels,
            &satisfaction,
        );
        assert_eq!(outcome, VictoryOutcome::ToEditor);

        start_run_from_title(&mut world, &mut dev, &campaign.levels, 0, session.source);
        let outcome = advance_after_victory(
            &session,
            &mut world,
            &mut dev,
            &campaign.levels,
            &satisfaction,
        );
        assert_eq!(outcome, VictoryOutcome::NextLevel);
        assert_eq!(world.current_level_idx, 1);
        assert!(world.is_campaign_board());
    }

    #[test]
    fn the_hud_label_names_the_board_of_the_source() {
        let (_, campaign) = dev_test_world();
        let satisfaction = coarse_satisfaction();
        let mut library = Library::default();
        library
            .add("FIRST".to_owned(), "KTX1:".to_owned())
            .expect("room");
        let second = library
            .add("SECOND".to_owned(), "KTX1:".to_owned())
            .expect("room");

        let (number, name) = level_label(
            PlaySource::Satisfaction,
            2,
            &campaign.levels,
            &satisfaction,
            &library,
            EDITOR_LABEL,
        );
        assert_eq!((number, name), (3, satisfaction[2].name.as_str()));
        let (number, name) = level_label(
            PlaySource::Campaign,
            0,
            &campaign.levels,
            &satisfaction,
            &library,
            EDITOR_LABEL,
        );
        assert_eq!((number, name), (1, campaign.levels[0].name.as_str()));
        let (number, name) = level_label(
            PlaySource::Library(second),
            0,
            &campaign.levels,
            &satisfaction,
            &library,
            EDITOR_LABEL,
        );
        assert_eq!((number, name), (2, "SECOND"));
        let (number, name) = level_label(
            PlaySource::Library(999),
            0,
            &campaign.levels,
            &satisfaction,
            &library,
            EDITOR_LABEL,
        );
        assert_eq!((number, name), (1, ""));
        let (number, name) = level_label(
            PlaySource::EditorTest,
            7,
            &campaign.levels,
            &satisfaction,
            &library,
            EDITOR_LABEL,
        );
        assert_eq!(
            (number, name),
            (1, EDITOR_LABEL),
            "an editor test never shows a campaign sector name"
        );
    }

    const EDITOR_LABEL: &str = "EDITOR";
    const NAME_TEMPLATE: &str = "LEVEL {n}";

    #[test]
    fn a_saved_board_is_named_from_the_template_and_written_once() {
        let (world, _) = dev_test_world();
        let mut library = Library::default();
        let mut writes = 0;
        let outcome = save_board_to_library(
            &mut library,
            true,
            world.export_level_code(),
            NAME_TEMPLATE,
            |_| {
                writes += 1;
                Ok(())
            },
        );
        assert_eq!(outcome, LibraryOutcome::Saved);
        assert_eq!(writes, 1);
        assert_eq!(library.entries.len(), 1);
        assert_eq!(library.entries[0].name, "LEVEL 1");
        assert_eq!(outcome.toast_key(), Some("menu.library.toast.saved"));
        assert!(!outcome.is_failure());

        let outcome = save_board_to_library(
            &mut library,
            true,
            world.export_level_code(),
            NAME_TEMPLATE,
            |_| Ok(()),
        );
        assert_eq!(outcome, LibraryOutcome::Saved);
        assert_eq!(library.entries[1].name, "LEVEL 2");
    }

    #[test]
    fn an_empty_board_is_rejected_before_the_library_is_touched() {
        let (mut world, _) = dev_test_world();
        world.clear_bricks();
        let mut library = Library::default();
        let outcome = save_board_to_library(
            &mut library,
            true,
            world.export_level_code(),
            NAME_TEMPLATE,
            |_| panic!("nothing to write"),
        );
        assert!(matches!(outcome, LibraryOutcome::InvalidBoard(_)));
        assert!(outcome.is_failure());
        assert!(library.entries.is_empty());
        assert_eq!(library.next_id, Library::default().next_id);
    }

    #[test]
    fn a_full_library_refuses_a_new_level_without_writing() {
        let (world, _) = dev_test_world();
        let mut library = Library::default();
        for _ in 0..kinetix_app::library::MAX_LIBRARY_LEVELS {
            library
                .add("X".to_owned(), world.export_level_code())
                .expect("room");
        }
        let outcome = save_board_to_library(
            &mut library,
            true,
            world.export_level_code(),
            NAME_TEMPLATE,
            |_| panic!("nothing to write"),
        );
        assert_eq!(outcome, LibraryOutcome::Full);
        assert_eq!(outcome.toast_key(), Some("menu.library.toast.full"));
        assert_eq!(
            library.entries.len(),
            kinetix_app::library::MAX_LIBRARY_LEVELS
        );
    }

    #[test]
    fn a_refused_write_is_reported_as_a_failed_save() {
        let (world, _) = dev_test_world();
        let mut library = Library::default();
        let outcome = save_board_to_library(
            &mut library,
            true,
            world.export_level_code(),
            NAME_TEMPLATE,
            |_| Err(SaveError::Failed),
        );
        assert_eq!(outcome, LibraryOutcome::SaveFailed);
        assert_eq!(outcome.toast_key(), Some("storage.toast.save_failed"));
        assert!(outcome.is_failure());

        let id = library.entries[0].id;
        let outcome = delete_library_level(&mut library, id, |_| Err(SaveError::Unavailable));
        assert_eq!(outcome, LibraryOutcome::SaveFailed);
    }

    #[test]
    fn deleting_a_level_saves_the_library_and_a_missing_id_does_nothing() {
        let (world, _) = dev_test_world();
        let mut library = Library::default();
        let id = library
            .add("X".to_owned(), world.export_level_code())
            .expect("room");
        let outcome = delete_library_level(&mut library, id + 1, |_| panic!("nothing to write"));
        assert_eq!(outcome, LibraryOutcome::Missing);
        assert_eq!(outcome.toast_key(), None);
        assert_eq!(library.entries.len(), 1);

        let mut writes = 0;
        let outcome = delete_library_level(&mut library, id, |saved| {
            writes += 1;
            assert!(saved.entries.is_empty());
            Ok(())
        });
        assert_eq!(outcome, LibraryOutcome::Deleted);
        assert_eq!(writes, 1);
        assert_eq!(outcome.toast_key(), Some("menu.library.toast.deleted"));
    }

    #[test]
    fn a_delete_that_cannot_be_saved_keeps_the_entry_in_place() {
        let (world, _) = dev_test_world();
        let mut library = Library::default();
        for name in ["A", "B", "C"] {
            library
                .add(name.to_owned(), world.export_level_code())
                .expect("room");
        }
        let stored = library.clone();
        let id = library.entries[1].id;
        let outcome = delete_library_level(&mut library, id, |_| Err(SaveError::Failed));
        assert_eq!(outcome, LibraryOutcome::SaveFailed);
        assert_eq!(library, stored, "the list still matches the storage");
    }

    #[test]
    fn default_names_keep_only_printable_characters() {
        assert_eq!(default_library_name("LEVEL {n}", 12), "LEVEL 12");
        assert_eq!(default_library_name("NIVEAU {n}", 3), "NIVEAU 3");
        assert_eq!(
            default_library_name("LEVEL\u{7} {n}\u{202e}", 4),
            "LEVEL 4",
            "control and direction characters are dropped"
        );
        assert_eq!(default_library_name("N\u{e9}o {n}", 5), "N\u{e9}o 5");
    }

    #[test]
    fn a_custom_board_edited_from_a_campaign_run_never_saves_progress() {
        let (mut world, pack) = dev_test_world();
        let mut guard = ProgressGuard::new(world.high_score, world.max_unlocked_level);
        let mut dev = DevState::default();
        let mut session = Session::campaign();
        start_run_from_title(&mut world, &mut dev, &pack.levels, 0, session.source);
        let code = world.export_level_code();

        // F4 into the editor, import a board, F4 back into test play.
        enter_editor(&mut session, &mut world);
        assert_eq!(session.source, PlaySource::EditorTest);
        world.import_level_code(&code).expect("valid code");
        start_editor_test(&mut session, &mut world).expect("playable board");
        world.high_score = 5_000;
        win_current_level(&mut world);
        sync_progress(&mut guard, &dev, &mut world, session.source);
        assert_eq!(world.high_score, 1, "the editor test saved no high score");
        assert_eq!(world.max_unlocked_level, 0, "and unlocked nothing");
    }

    #[test]
    fn a_custom_board_under_a_campaign_source_is_frozen_on_its_own() {
        let (mut world, pack) = dev_test_world();
        let mut guard = ProgressGuard::new(world.high_score, world.max_unlocked_level);
        let dev = DevState::default();
        start_run_from_title(
            &mut world,
            &mut DevState::default(),
            &pack.levels,
            0,
            PlaySource::Campaign,
        );
        let code = world.export_level_code();
        world.import_level_code(&code).expect("valid code");
        assert!(!world.is_campaign_board());
        world.high_score = 5_000;
        win_current_level(&mut world);
        sync_progress(&mut guard, &dev, &mut world, PlaySource::Campaign);
        assert_eq!(world.high_score, 1);
        assert_eq!(world.max_unlocked_level, 0);

        // A campaign sector started afterwards counts again.
        start_run_from_title(
            &mut world,
            &mut DevState::default(),
            &pack.levels,
            0,
            PlaySource::Campaign,
        );
        win_current_level(&mut world);
        sync_progress(&mut guard, &dev, &mut world, PlaySource::Campaign);
        assert_eq!(world.max_unlocked_level, 1);
    }

    #[test]
    fn restarting_an_editor_test_replays_its_snapshot_not_a_campaign_sector() {
        let (mut world, campaign) = dev_test_world();
        let satisfaction = coarse_satisfaction();
        let library = Library::default();
        let mut dev = DevState::default();
        let mut session = Session::campaign();
        world.load_pack_level(2, &satisfaction, PlaySource::Satisfaction.pack_rules());
        let snapshot_bricks = world.bricks.len();
        start_editor_test(&mut session, &mut world).expect("playable board");
        assert!(session.editor_snapshot.is_some());
        world.bricks.truncate(1);
        world.score = 400;
        world.status = SessionStatus::GameOver;

        let outcome = restart_current(
            &session,
            &mut world,
            &mut dev,
            &campaign.levels,
            &satisfaction,
            &library,
        );
        assert_eq!(outcome, RestartOutcome::Restarted);
        assert_eq!(world.bricks.len(), snapshot_bricks);
        assert_eq!(world.score, 0);
        assert!(!world.is_campaign_board());
        assert_eq!(world.status, SessionStatus::Playing);
    }

    #[test]
    fn the_pause_restart_of_an_editor_test_replays_the_snapshot() {
        let (mut world, campaign) = dev_test_world();
        let satisfaction = coarse_satisfaction();
        let mut dev = DevState::default();
        let mut session = Session::campaign();
        world.load_pack_level(1, &satisfaction, PlaySource::Satisfaction.pack_rules());
        let snapshot_bricks = world.bricks.len();
        start_editor_test(&mut session, &mut world).expect("playable board");
        world.bricks.truncate(1);
        world.status = SessionStatus::Paused;
        let outcome = apply_session_pause_action(
            MenuAction::Restart,
            &session,
            &mut world,
            &mut dev,
            &campaign.levels,
            &satisfaction,
            &Library::default(),
        );
        assert_eq!(outcome, PauseOutcome::Resumed);
        assert_eq!(world.bricks.len(), snapshot_bricks);
        assert!(!world.is_campaign_board());
    }

    #[test]
    fn restarting_a_deleted_library_level_returns_to_the_library_page() {
        let (mut world, campaign) = dev_test_world();
        let satisfaction = coarse_satisfaction();
        let mut dev = DevState::default();
        world.load_pack_level(0, &satisfaction, PlaySource::Satisfaction.pack_rules());
        let (mut library, id) = library_with_current_board(&world);
        let entry = library.get(id).expect("entry").clone();
        let mut session = Session::campaign();
        start_library_level(&mut session, &mut world, &entry).expect("valid code");
        assert!(library.delete(id));
        world.score = 300;

        let outcome = restart_current(
            &session,
            &mut world,
            &mut dev,
            &campaign.levels,
            &satisfaction,
            &library,
        );
        assert_eq!(outcome, RestartOutcome::ToTitle(PageId::Library));
        assert_eq!(world.score, 300, "nothing was reloaded");

        world.status = SessionStatus::Paused;
        let outcome = apply_session_pause_action(
            MenuAction::Restart,
            &session,
            &mut world,
            &mut dev,
            &campaign.levels,
            &satisfaction,
            &library,
        );
        assert_eq!(outcome, PauseOutcome::ToTitlePage(PageId::Library));
        assert_eq!(world.status, SessionStatus::Paused);
    }

    #[test]
    fn victory_continues_matches_what_advancing_does() {
        let (mut world, campaign) = dev_test_world();
        let satisfaction = coarse_satisfaction();
        let mut dev = DevState::default();
        let sources = [
            PlaySource::Campaign,
            PlaySource::Satisfaction,
            PlaySource::Library(1),
            PlaySource::EditorTest,
        ];
        for source in sources {
            for idx in [0, satisfaction.len() - 1] {
                match source {
                    PlaySource::Campaign => {
                        world.load_pack_level(idx, &campaign.levels, source.pack_rules())
                    }
                    PlaySource::Satisfaction => {
                        world.load_pack_level(idx, &satisfaction, source.pack_rules())
                    }
                    _ => world
                        .import_level_code(&world.export_level_code())
                        .expect("valid code"),
                }
                let expected =
                    victory_continues(source, &world, campaign.levels.len(), satisfaction.len());
                let session = Session {
                    source,
                    editor_snapshot: None,
                };
                let outcome = advance_after_victory(
                    &session,
                    &mut world,
                    &mut dev,
                    &campaign.levels,
                    &satisfaction,
                );
                assert_eq!(
                    expected,
                    outcome == VictoryOutcome::NextLevel,
                    "{source:?} at {idx}"
                );
            }
        }
    }

    #[test]
    fn a_campaign_board_under_a_non_campaign_source_stays_frozen() {
        for source in [
            PlaySource::Satisfaction,
            PlaySource::Library(1),
            PlaySource::EditorTest,
        ] {
            let (mut world, pack) = dev_test_world();
            let mut guard = ProgressGuard::new(world.high_score, world.max_unlocked_level);
            let dev = DevState::default();
            start_run_from_title(
                &mut world,
                &mut DevState::default(),
                &pack.levels,
                0,
                PlaySource::Campaign,
            );
            assert!(world.is_campaign_board(), "the board itself is a sector");
            world.high_score = 5_000;
            win_current_level(&mut world);
            sync_progress(&mut guard, &dev, &mut world, source);
            assert_eq!(world.high_score, 1, "{source:?}");
            assert_eq!(world.max_unlocked_level, 0, "{source:?}");
        }
    }

    #[test]
    fn leaving_the_editor_through_tab_still_snapshots_the_tested_board() {
        let (mut world, campaign) = dev_test_world();
        let satisfaction = coarse_satisfaction();
        let library = Library::default();
        let mut dev = DevState::default();
        let mut session = Session::campaign();
        world.load_pack_level(0, &satisfaction, PlaySource::Satisfaction.pack_rules());

        // Editor entered, board edited, then Tab (title) and Tab again (play).
        enter_editor(&mut session, &mut world);
        let edited_bricks = world.bricks.len();
        resume_play_from_title(&mut session, &world);
        assert!(session.editor_snapshot.is_some());
        world.bricks.truncate(1);
        world.status = SessionStatus::GameOver;
        let outcome = restart_current(
            &session,
            &mut world,
            &mut dev,
            &campaign.levels,
            &satisfaction,
            &library,
        );
        assert_eq!(outcome, RestartOutcome::Restarted);
        assert_eq!(world.bricks.len(), edited_bricks);

        // Tab out and back during the same test play keeps the same snapshot.
        world.bricks.truncate(1);
        resume_play_from_title(&mut session, &world);
        restart_current(
            &session,
            &mut world,
            &mut dev,
            &campaign.levels,
            &satisfaction,
            &library,
        );
        assert_eq!(world.bricks.len(), edited_bricks, "no damaged snapshot");
    }

    #[test]
    fn a_new_visit_to_the_editor_drops_the_stale_snapshot() {
        let (mut world, campaign) = dev_test_world();
        let satisfaction = coarse_satisfaction();
        let library = Library::default();
        let mut dev = DevState::default();
        let mut session = Session::campaign();
        world.load_pack_level(0, &satisfaction, PlaySource::Satisfaction.pack_rules());
        start_editor_test(&mut session, &mut world).expect("playable board");
        let old_bricks = world.bricks.len();

        enter_editor(&mut session, &mut world);
        assert!(session.editor_snapshot.is_none());
        world.bricks.truncate(2);
        let new_bricks = world.bricks.len();
        assert_ne!(old_bricks, new_bricks);
        resume_play_from_title(&mut session, &world);
        world.bricks.truncate(1);
        restart_current(
            &session,
            &mut world,
            &mut dev,
            &campaign.levels,
            &satisfaction,
            &library,
        );
        assert_eq!(
            world.bricks.len(),
            new_bricks,
            "the newer board, not the old one"
        );
    }

    #[test]
    fn an_editor_test_without_a_snapshot_returns_to_the_editor() {
        let (mut world, campaign) = dev_test_world();
        let satisfaction = coarse_satisfaction();
        let mut dev = DevState::default();
        let mut session = Session::campaign();
        enter_editor(&mut session, &mut world);
        world.status = SessionStatus::Paused;
        let outcome = restart_current(
            &session,
            &mut world,
            &mut dev,
            &campaign.levels,
            &satisfaction,
            &Library::default(),
        );
        assert_eq!(outcome, RestartOutcome::ToEditor);
        let outcome = apply_session_pause_action(
            MenuAction::Restart,
            &session,
            &mut world,
            &mut dev,
            &campaign.levels,
            &satisfaction,
            &Library::default(),
        );
        assert_eq!(outcome, PauseOutcome::ToEditor);
        assert_eq!(world.status, SessionStatus::Paused);
    }

    #[test]
    fn coming_back_from_a_test_play_shows_the_board_as_drawn() {
        let (mut world, pack) = dev_test_world();
        let mut session = Session::campaign();
        start_run_from_title(
            &mut world,
            &mut DevState::default(),
            &pack.levels,
            0,
            PlaySource::Campaign,
        );
        enter_editor(&mut session, &mut world);
        start_editor_test(&mut session, &mut world).expect("playable board");
        let drawn = world.export_level_code();
        world.bricks.truncate(1);
        enter_editor(&mut session, &mut world);
        assert_eq!(world.export_level_code(), drawn);
        assert!(session.editor_snapshot.is_none());
    }

    #[test]
    fn a_test_play_starts_from_a_clean_run() {
        let (mut world, pack) = dev_test_world();
        let mut session = Session::campaign();
        start_run_from_title(
            &mut world,
            &mut DevState::default(),
            &pack.levels,
            0,
            PlaySource::Campaign,
        );
        world.lives = 1;
        world.score = 900;
        world.level_elapsed = 40.0;
        world.status = SessionStatus::GameOver;
        start_editor_test(&mut session, &mut world).expect("playable board");
        assert_eq!(world.lives, world.config.gameplay.initial_lives);
        assert_eq!(world.score, 0);
        assert!(world.level_elapsed.abs() < f32::EPSILON);
        assert!(world.boss.is_none() && world.capsules.is_empty() && world.lasers.is_empty());
        assert_eq!(world.status, SessionStatus::Playing);
    }

    #[test]
    fn a_board_with_nothing_to_destroy_cannot_be_test_played() {
        let (mut world, _) = dev_test_world();
        let mut session = Session::campaign();
        enter_editor(&mut session, &mut world);
        world.clear_bricks();
        world.score = 900;
        assert_eq!(
            start_editor_test(&mut session, &mut world),
            Err(LevelCodeError::NoDestructibleBricks)
        );
        assert!(session.editor_snapshot.is_none());
        assert_eq!(world.score, 900);
    }

    #[test]
    fn winning_the_last_campaign_sector_opens_the_chapters_page() {
        let (mut world, campaign) = dev_test_world();
        let last = campaign.levels.len() - 1;
        let mut dev = DevState::default();
        start_run_from_title(
            &mut world,
            &mut dev,
            &campaign.levels,
            last,
            PlaySource::Campaign,
        );
        let outcome = advance_after_victory(
            &Session::campaign(),
            &mut world,
            &mut dev,
            &campaign.levels,
            &coarse_satisfaction(),
        );
        assert_eq!(outcome, VictoryOutcome::ToTitle(PageId::Chapters));
        assert_eq!(world.current_level_idx, last, "sector 1 is not loaded");
    }

    #[test]
    fn nothing_is_added_to_a_library_that_is_not_loaded() {
        let (world, _) = dev_test_world();
        let mut library = Library::default();
        let outcome = save_board_to_library(
            &mut library,
            false,
            world.export_level_code(),
            NAME_TEMPLATE,
            |_| panic!("nothing to write"),
        );
        assert_eq!(outcome, LibraryOutcome::SaveFailed);
        assert_eq!(outcome.toast_key(), Some("storage.toast.save_failed"));
        assert!(library.entries.is_empty());
        assert_eq!(library.next_id, Library::default().next_id);
    }

    #[test]
    fn only_a_started_campaign_run_that_goes_on_can_be_taken_up_again() {
        let config: kinetix_core::config::GameConfig =
            serde_json::from_str(include_str!("../../../assets/config/game_config.json"))
                .expect("config");
        let pack: kinetix_core::config::LevelPack =
            serde_json::from_str(include_str!("../../../assets/config/levels.json"))
                .expect("levels");
        let len = pack.levels.len();
        let mut world = GameWorld::new(config, &pack.levels);
        world.load_pack_level(3, &pack.levels, PlaySource::Campaign.pack_rules());
        let live = |started, world: &GameWorld| {
            live_campaign_sector(started, PlaySource::Campaign, world, len)
        };
        assert_eq!(live(false, &world), None, "nothing was started yet");
        assert_eq!(live(true, &world), Some(3));
        world.status = SessionStatus::Paused;
        assert_eq!(live(true, &world), Some(3));
        assert_eq!(
            live_campaign_sector(true, PlaySource::Satisfaction, &world, len),
            None
        );
        world.score = 1234;
        world.lives = 2;
        resume_live_run(&mut world);
        assert_eq!(world.status, SessionStatus::Playing);
        assert_eq!((world.score, world.lives), (1234, 2), "resumed as it is");
        world.status = SessionStatus::Victory;
        assert_eq!(live(true, &world), Some(3));
        world.status = SessionStatus::GameOver;
        assert_eq!(live(true, &world), None);
        world.load_pack_level(len - 1, &pack.levels, PlaySource::Campaign.pack_rules());
        world.status = SessionStatus::Victory;
        assert_eq!(live(true, &world), None, "the campaign is over");
    }

    #[test]
    fn a_daily_board_meets_the_same_capsules_on_every_start_and_restart() {
        let config: kinetix_core::config::GameConfig =
            serde_json::from_str(include_str!("../../../assets/config/game_config.json"))
                .expect("config");
        let pack: kinetix_core::config::LevelPack =
            serde_json::from_str(include_str!("../../../assets/config/levels.json"))
                .expect("levels");
        let day = 20_444;
        // Everything that happens when the board just started is played without touching it.
        let drops = |world: &mut GameWorld| {
            let mut events = Vec::new();
            world.launch_or_fire(&mut events);
            for _ in 0..2_000 {
                world.update(1.0 / 60.0, &mut events);
            }
            format!("{events:?}")
        };
        let mut world = GameWorld::new(config.clone(), &pack.levels);
        let mut session = Session::campaign();
        let mut dev = DevState::default();
        world.reseed(1);
        start_daily(&mut session, &mut world, &mut dev, &pack.levels, day);
        assert_eq!(session.source, PlaySource::Daily { day });
        assert_eq!(
            world.current_level_idx,
            daily::sector_for_day(day, &pack.levels)
        );
        assert!(!world.is_campaign_board() && world.sudden_death_enabled());
        let first = drops(&mut world);

        let mut other = GameWorld::new(config, &pack.levels);
        other.reseed(99);
        start_daily(&mut session, &mut other, &mut dev, &pack.levels, day);
        assert_eq!(drops(&mut other), first, "another player, the same day");

        world.score = 500;
        world.reseed(7);
        let outcome = restart_current(
            &session,
            &mut world,
            &mut dev,
            &pack.levels,
            &[],
            &Library::default(),
        );
        assert_eq!(outcome, RestartOutcome::Restarted);
        assert_eq!(world.score, 0);
        assert_eq!(drops(&mut world), first, "a restart replays the same board");
        assert_eq!(world.max_unlocked_level, 0);
    }

    #[test]
    fn a_shared_level_restarts_from_its_code_and_never_saves_progress() {
        let config: kinetix_core::config::GameConfig =
            serde_json::from_str(include_str!("../../../assets/config/game_config.json"))
                .expect("config");
        let pack: kinetix_core::config::LevelPack =
            serde_json::from_str(include_str!("../../../assets/config/levels.json"))
                .expect("levels");
        let mut world = GameWorld::new(config, &pack.levels);
        let mut session = Session::campaign();
        let mut dev = DevState::default();
        world.score = 900;
        start_shared_level(&mut session, &mut world, "KTX1:111").expect("valid code");
        assert_eq!(session.source, PlaySource::Shared);
        assert_eq!((world.score, world.bricks.len()), (0, 3));
        assert!(!world.is_campaign_board());
        world.bricks.clear();
        let outcome = restart_current(
            &session,
            &mut world,
            &mut dev,
            &pack.levels,
            &[],
            &Library::default(),
        );
        assert_eq!(outcome, RestartOutcome::Restarted);
        assert_eq!(world.bricks.len(), 3);
        assert_eq!(
            victory_outcome(session.source, &world, pack.levels.len(), 0),
            VictoryOutcome::ToTitle(PageId::Shared)
        );
    }

    #[test]
    fn a_left_shared_level_is_offered_again_after_another_link() {
        let config: GameConfig = serde_json::from_str(RAW_GAME_CONFIG).expect("config");
        let pack: LevelPack = serde_json::from_str(RAW_LEVELS).expect("levels");
        let mut world = GameWorld::new(config.clone(), &pack.levels);
        let mut session = Session::campaign();
        start_shared_level(&mut session, &mut world, "KTX1:111").expect("level A");
        // Level B was offered then dismissed, or is still the last one offered.
        let other = offer("KTX1:11".to_owned(), &config, &pack.levels).expect("level B");
        for mut shared in [None, Some(other)] {
            let page =
                page_after_board(PageId::Shared, &session, &mut shared, &config, &pack.levels);
            assert_eq!(page, PageId::Shared);
            assert_eq!(
                shared.map(|o| (o.code, o.bricks)),
                Some(("KTX1:111".to_owned(), 3))
            );
        }
        session.editor_snapshot = None;
        let mut shared = None;
        let page = page_after_board(PageId::Shared, &session, &mut shared, &config, &pack.levels);
        assert_eq!((page, shared), (PageId::Home, None));
    }

    #[test]
    fn every_unfinished_or_drawn_board_is_kept_behind_the_menus() {
        let config: GameConfig = serde_json::from_str(RAW_GAME_CONFIG).expect("config");
        let pack: LevelPack = serde_json::from_str(RAW_LEVELS).expect("levels");
        let len = pack.levels.len();
        let mut world = GameWorld::new(config, &pack.levels);
        world.status = SessionStatus::Paused;
        for source in [
            PlaySource::Campaign,
            PlaySource::Daily { day: 1 },
            PlaySource::Satisfaction,
            PlaySource::Library(1),
            PlaySource::Shared,
        ] {
            assert!(
                kept_behind_menus(true, false, source, false, &world, len),
                "{source:?}"
            );
            assert!(!kept_behind_menus(false, false, source, false, &world, len));
        }
        // A drawn board that was never played, then an empty one.
        let editor = PlaySource::EditorTest;
        assert!(kept_behind_menus(false, false, editor, false, &world, len));
        world.clear_bricks();
        assert!(!kept_behind_menus(true, false, editor, false, &world, len));
        assert!(kept_behind_menus(true, false, editor, true, &world, len));
        world.status = SessionStatus::GameOver;
        let source = PlaySource::Satisfaction;
        assert!(!kept_behind_menus(true, false, source, false, &world, len));
    }
}
