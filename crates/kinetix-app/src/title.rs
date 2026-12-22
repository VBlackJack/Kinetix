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

//! Title screen: world / sector selection logic, keyboard input and drawing.

use crate::tuning::*;
use crate::AppScreen;
use kinetix_app::daily::{self, DailyState};
use kinetix_app::library::{Library, MAX_LIBRARY_LEVELS};
use kinetix_app::menu::TrailInfo;
use kinetix_app::menu::{
    ContinueInfo, DailyInfo, LibraryEntry as MenuLibraryEntry, LibraryId, Menu, MenuInput,
    MenuModel, NextTrail, PageId, ProgressCard, SectorExtra, SectorRow, WorldExtra, WorldRow,
};
use kinetix_app::records::Records;
use kinetix_app::trails::TrailCatalog;
use kinetix_core::config::{LevelDef, ThemeDef};
use kinetix_core::i18n::{I18nCatalog, Language};
use kinetix_core::physics::SessionStatus;
use macroquad::input::{Touch, TouchPhase};
use macroquad::prelude::*;

/// Worlds in campaign order as `(world id, index of the first level)`; a new entry starts
/// whenever the world id changes along the level list.
pub(crate) fn build_worlds(levels: &[LevelDef]) -> Vec<(usize, usize)> {
    let mut worlds: Vec<(usize, usize)> = Vec::new();
    for (idx, level) in levels.iter().enumerate() {
        if worlds.last().map(|&(id, _)| id) != Some(level.world) {
            worlds.push((level.world, idx));
        }
    }
    worlds
}

/// A sector can be started when its index is not above the highest unlocked one.
pub(crate) fn is_sector_unlocked(sector_idx: usize, max_unlocked: usize) -> bool {
    sector_idx <= max_unlocked
}

/// A world is playable once its first sector is unlocked.
pub(crate) fn is_world_unlocked(first_level_idx: usize, max_unlocked: usize) -> bool {
    is_sector_unlocked(first_level_idx, max_unlocked)
}

/// Ids of the first and last sector of the world at `pos` in `worlds`.
pub(crate) fn world_sector_range(
    worlds: &[(usize, usize)],
    levels: &[LevelDef],
    pos: usize,
) -> Option<(usize, usize)> {
    let &(_, first_idx) = worlds.get(pos)?;
    let last_idx = worlds
        .get(pos + 1)
        .map_or(levels.len(), |&(_, next_first)| next_first)
        .checked_sub(1)?;
    Some((levels.get(first_idx)?.id, levels.get(last_idx)?.id))
}

/// Title menu line naming the highlighted start sector.
pub(crate) fn sector_line(label: &str, sector: &LevelDef) -> String {
    format!(
        "{label}{MENU_SECTOR_ID_PREFIX}{}{MENU_SECTOR_NAME_SEPARATOR}{}",
        sector.id, sector.name
    )
}

/// Fills the sector range placeholders of a locale string.
pub(crate) fn substitute_range(template: &str, first: usize, last: usize) -> String {
    template
        .replace(FIRST_PLACEHOLDER, &first.to_string())
        .replace(LAST_PLACEHOLDER, &last.to_string())
}

/// Label of a world row: its localized name followed by the sector range computed from the data.
pub(crate) fn world_row_label(
    i18n: &I18nCatalog,
    world_id: usize,
    worlds: &[(usize, usize)],
    levels: &[LevelDef],
    pos: usize,
) -> String {
    let key = format!("campaigns.c{world_id}");
    let name = i18n.t(&key);
    match world_sector_range(worlds, levels, pos) {
        Some((first, last)) => format!(
            "{name} {}",
            substitute_range(i18n.t("menu.sector_range"), first, last)
        ),
        None => name.to_string(),
    }
}

/// Everything `build_menu_model` needs to describe the campaign and the settings to the menu.
pub(crate) struct MenuModelSource<'a> {
    pub(crate) i18n: &'a I18nCatalog,
    pub(crate) levels: &'a [LevelDef],
    pub(crate) worlds: &'a [(usize, usize)],
    pub(crate) max_unlocked: usize,
    /// Sector started last, focused first when its world is opened again.
    pub(crate) preferred_sector: Option<usize>,
    pub(crate) satisfaction_names: &'a [String],
    pub(crate) library: &'a Library,
    pub(crate) quit_supported: bool,
    pub(crate) editor_available: bool,
    pub(crate) language: Language,
    pub(crate) renderer_name: String,
    pub(crate) sfx_on: bool,
    pub(crate) music_on: bool,
    /// Best score of the saved campaign progress.
    pub(crate) high_score: u64,
}

/// Row text of a sector: its id and name, without the title screen prefix.
pub(crate) fn sector_row_label(sector: &LevelDef) -> String {
    sector_line("", sector).trim_start().to_owned()
}

/// Offset inside a world (of `count` sectors starting at level `first`) focused when it opens:
/// the sector started last when it belongs to the world and is unlocked, else the furthest
/// unlocked sector of the world.
pub(crate) fn focus_offset(
    first: usize,
    count: usize,
    max_unlocked: usize,
    preferred: Option<usize>,
) -> usize {
    let last_offset = count.saturating_sub(1);
    if let Some(sector) = preferred {
        if sector >= first && sector - first < count && is_sector_unlocked(sector, max_unlocked) {
            return sector - first;
        }
    }
    max_unlocked.saturating_sub(first).min(last_offset)
}

/// Builds the data the menu shows from the campaign, the library and the settings.
pub(crate) fn build_menu_model(source: &MenuModelSource) -> MenuModel {
    let worlds = source
        .worlds
        .iter()
        .enumerate()
        .map(|(pos, &(world_id, first))| {
            let end = source
                .worlds
                .get(pos + 1)
                .map_or(source.levels.len(), |&(_, next_first)| next_first);
            let sectors: Vec<SectorRow> = (first..end)
                .filter_map(|index| {
                    source.levels.get(index).map(|level| SectorRow {
                        index,
                        label: sector_row_label(level),
                        unlocked: is_sector_unlocked(index, source.max_unlocked),
                    })
                })
                .collect();
            let total = sectors.len();
            WorldRow {
                name: world_row_label(source.i18n, world_id, source.worlds, source.levels, pos),
                unlocked: is_world_unlocked(first, source.max_unlocked),
                cleared: source.max_unlocked.saturating_sub(first).min(total),
                total,
                focus_offset: focus_offset(
                    first,
                    total,
                    source.max_unlocked,
                    source.preferred_sector,
                ),
                sectors,
            }
        })
        .collect();
    MenuModel {
        worlds,
        satisfaction_levels: source.satisfaction_names.to_vec(),
        library: source
            .library
            .entries
            .iter()
            .map(|entry| MenuLibraryEntry {
                id: LibraryId::from(entry.id),
                name: entry.name.clone(),
            })
            .collect(),
        library_max: MAX_LIBRARY_LEVELS,
        quit_supported: source.quit_supported,
        editor_available: source.editor_available,
        language: source.language,
        renderer_name: source.renderer_name.clone(),
        sfx_on: source.sfx_on,
        music_on: source.music_on,
        high_score: source.high_score,
        ..MenuModel::empty()
    }
}

/// What the menu shows beyond the campaign rows and the settings.
pub(crate) struct MenuDetails<'a> {
    pub(crate) i18n: &'a I18nCatalog,
    pub(crate) levels: &'a [LevelDef],
    pub(crate) worlds: &'a [(usize, usize)],
    pub(crate) max_unlocked: usize,
    /// Renderers, in world order.
    pub(crate) themes: &'a [ThemeDef],
    pub(crate) records: &'a Records,
}

/// The sector the primary Home button starts: the furthest unlocked one.
pub(crate) fn continue_sector(max_unlocked: usize, level_count: usize) -> usize {
    max_unlocked.min(level_count.saturating_sub(1))
}

/// Name of a sector without the boss marker of the level pack.
pub(crate) fn short_name(level: &LevelDef) -> String {
    let name = level.name.as_str();
    let end = name.find(BOSS_MARKER_OPEN).filter(|_| level.boss);
    name[..end.unwrap_or(name.len())].to_owned()
}

/// What the primary Home button says it will open: sector `target`, taken up again when
/// `resumes_live_run` is set.
pub(crate) fn continue_info(
    i18n: &I18nCatalog,
    levels: &[LevelDef],
    target: usize,
    resumes_live_run: bool,
    fresh: bool,
) -> Option<ContinueInfo> {
    levels.get(target).map(|level| ContinueInfo {
        label: i18n
            .t("menu.home.continue_line")
            .replace("{number}", &level.id.to_string())
            .replace("{name}", &short_name(level)),
        resumes_live_run,
        fresh,
    })
}

/// The trail option of the settings.
pub(crate) fn trail_info(
    i18n: &I18nCatalog,
    catalog: &TrailCatalog,
    total: u32,
    current: &str,
) -> TrailInfo {
    TrailInfo {
        name: i18n.t(current).to_owned(),
        has_other: catalog.unlocked(total).len() > 1,
    }
}

/// Name shown on the page offering a received level.
pub(crate) fn shared_name(i18n: &I18nCatalog, bricks: usize) -> String {
    i18n.t("menu.shared.bricks")
        .replace("{count}", &bricks.to_string())
}

/// What the Home entry and the page of the daily board show.
pub(crate) struct DailyView {
    pub(crate) info: DailyInfo,
    /// Board, streak and best time of today.
    pub(crate) summary: String,
    pub(crate) shareable: bool,
}

/// The latest daily result worth sharing: today's, or yesterday's for a run that was finished
/// around midnight.
pub(crate) fn shareable_day(daily: &DailyState, today: u32) -> Option<u32> {
    daily
        .last_cleared_day()
        .filter(|&day| day.saturating_add(1) >= today && day <= today)
}

/// Describes today's board from the stored daily results.
pub(crate) fn daily_view(
    i18n: &I18nCatalog,
    levels: &[LevelDef],
    daily: &DailyState,
    today: u32,
) -> DailyView {
    let name = levels
        .get(daily::sector_for_day(today, levels))
        .map(short_name)
        .unwrap_or_default();
    let done_today = daily.results(today).is_some();
    let streak = daily.current_streak(today);
    let mut parts = vec![
        name.clone(),
        i18n.t("daily.streak")
            .replace("{count}", &streak.to_string()),
    ];
    if let Some(time) = daily.results(today).and_then(|r| r.best_time()) {
        parts.push(
            i18n.t("daily.best_time")
                .replace("{time}", &daily::format_time(time)),
        );
    } else if daily.best_streak() > 0 {
        parts.push(
            i18n.t("daily.best_streak")
                .replace("{count}", &daily.best_streak().to_string()),
        );
    }
    DailyView {
        info: DailyInfo {
            name,
            done_today,
            streak,
        },
        summary: parts.join(DAILY_SUMMARY_SEPARATOR),
        shareable: shareable_day(daily, today).is_some(),
    }
}

/// The text shared for the daily result of `day`.
pub(crate) fn daily_share_text(
    i18n: &I18nCatalog,
    levels: &[LevelDef],
    daily: &DailyState,
    day: u32,
) -> String {
    let level = levels.get(daily::sector_for_day(day, levels));
    let results = daily.results(day);
    daily::share_text(
        i18n.t("share.daily"),
        &daily::ShareData {
            day,
            sector_name: &level.map(short_name).unwrap_or_default(),
            time_sec: results.and_then(|r| r.best_time()),
            medals: daily.medals(day),
            streak: daily.current_streak(day),
        },
    )
}

/// Adds the continue target, the medals and the best times to a model made by
/// `build_menu_model`.
pub(crate) fn add_menu_details(model: &mut MenuModel, details: &MenuDetails) {
    let &MenuDetails {
        i18n,
        levels,
        worlds,
        max_unlocked,
        themes,
        records,
    } = details;
    let target = continue_sector(max_unlocked, levels.len());
    model.continue_target = continue_info(i18n, levels, target, false, max_unlocked == 0);
    let mut progress = ProgressCard::default();
    for (index, level) in levels.iter().enumerate() {
        let medals = records.medals(index, max_unlocked);
        progress.cleared += u32::from(medals.cleared);
        progress.flawless += u32::from(medals.flawless);
        progress.fast += u32::from(medals.fast);
        model.sector_extras.insert(
            index,
            SectorExtra {
                number: level.id,
                name: short_name(level),
                boss: level.boss,
                medals,
                best_time: records.sector(index).and_then(|r| r.best_time()),
            },
        );
    }
    progress.medals_available = records.totals(0..levels.len(), max_unlocked).available;
    let won = progress.medals_won();
    progress.next_trail = TrailCatalog::builtin()
        .next_unlock(won)
        .map(|trail| NextTrail {
            name: i18n.t(&trail.name_key).to_owned(),
            have: won,
            need: trail.required_medals,
        });
    model.progress = progress;
    model.world_extras = worlds
        .iter()
        .enumerate()
        .map(|(pos, &(world_id, first))| {
            let end = worlds
                .get(pos + 1)
                .map_or(levels.len(), |&(_, next_first)| next_first);
            let total = records.totals(first..end, max_unlocked);
            WorldExtra {
                title: i18n.t(&format!("campaigns.c{world_id}")).to_owned(),
                medals_won: total.won,
                medals_available: total.available,
                band: themes
                    .get(pos % themes.len().max(1))
                    .map_or([0; 4], |theme| theme.border_color),
            }
        })
        .collect();
}

/// Shows `target` with Back leading to Home (see `Menu::open_page`); `pointer` is where the
/// pointer already is, so it does not steal focus until it moves.
pub(crate) fn open_menu_page(
    menu: &mut Menu,
    model: &MenuModel,
    target: PageId,
    pointer: Option<(f32, f32)>,
) {
    menu.open_page(target, model, pointer);
}

/// What the cached menu model depends on: the model is rebuilt only when this changes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MenuModelKey {
    pub(crate) language: Language,
    pub(crate) max_unlocked: usize,
    pub(crate) preferred_sector: Option<usize>,
    pub(crate) theme_idx: usize,
    pub(crate) sfx_on: bool,
    pub(crate) music_on: bool,
    pub(crate) library_len: usize,
    pub(crate) library_next_id: u32,
    pub(crate) high_score: u64,
    pub(crate) editor_available: bool,
}

/// Whether the menu model may be shown this frame. A running board shows no page: pause, the end
/// screens and the title all do, or lead to one.
pub(crate) fn menu_model_needed(screen: AppScreen, status: SessionStatus) -> bool {
    match screen {
        AppScreen::Editor => false,
        AppScreen::TitleMenu => true,
        AppScreen::InGame => status != SessionStatus::Playing,
    }
}

/// The last built menu model and the key it was built for.
pub(crate) struct MenuModelCache {
    key: Option<MenuModelKey>,
    model: MenuModel,
}

impl MenuModelCache {
    pub(crate) fn new() -> Self {
        Self {
            key: None,
            model: MenuModel::empty(),
        }
    }

    /// The model for `key`, built with `build` only when `key` differs from the cached one.
    pub(crate) fn get(
        &mut self,
        key: MenuModelKey,
        build: impl FnOnce() -> MenuModel,
    ) -> &MenuModel {
        if self.key.as_ref() != Some(&key) {
            self.model = build();
            self.key = Some(key);
        }
        &self.model
    }

    /// Forces a rebuild on the next `get`: something outside the key changed.
    pub(crate) fn invalidate(&mut self) {
        self.key = None;
    }

    /// The cached model, for the values that change without a rebuild.
    pub(crate) fn current_mut(&mut self) -> &mut MenuModel {
        &mut self.model
    }

    /// The last model returned by `get` (empty before the first call).
    pub(crate) fn current(&self) -> &MenuModel {
        &self.model
    }
}

/// Pointer state of one frame, in screen coordinates, merged from the mouse and the touches.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct PointerFrame {
    pub(crate) position: Option<(f32, f32)>,
    pub(crate) pressed: bool,
    pub(crate) released: bool,
}

/// Merges the mouse and the touches into one pointer. The pointer is the first touch that
/// starts or ends this frame, else the first touch: `Started` is a press, `Ended` a release at its position and `Cancelled` a release
/// without a position. Touch positions are physical pixels and are scaled by `1 / dpi_scale`
/// like the mouse position.
pub(crate) fn pointer_frame(
    mouse: (f32, f32),
    mouse_pressed: bool,
    mouse_released: bool,
    touches: &[Touch],
    dpi_scale: f32,
) -> PointerFrame {
    let changing = touches
        .iter()
        .find(|t| matches!(t.phase, TouchPhase::Started | TouchPhase::Ended));
    let Some(touch) = changing.or_else(|| touches.first()) else {
        return PointerFrame {
            position: Some(mouse),
            pressed: mouse_pressed,
            released: mouse_released,
        };
    };
    let position = (touch.position.x / dpi_scale, touch.position.y / dpi_scale);
    match touch.phase {
        TouchPhase::Started => PointerFrame {
            position: Some(position),
            pressed: true,
            released: mouse_released,
        },
        TouchPhase::Ended => PointerFrame {
            position: Some(position),
            pressed: mouse_pressed,
            released: true,
        },
        TouchPhase::Cancelled => PointerFrame {
            position: None,
            pressed: false,
            released: true,
        },
        TouchPhase::Moved | TouchPhase::Stationary => PointerFrame {
            position: Some(position),
            pressed: mouse_pressed,
            released: mouse_released,
        },
    }
}

/// Accumulates wheel travel so that a trackpad does not turn a page on every small step.
#[derive(Debug, Default)]
pub(crate) struct WheelPager {
    travel: f32,
}

impl WheelPager {
    /// Adds the travel of this frame; returns 1.0 or -1.0 when it turns one page, else 0.0.
    pub(crate) fn feed(&mut self, delta: f32) -> f32 {
        if delta * self.travel < 0.0 {
            self.travel = 0.0;
        }
        self.travel += delta;
        if self.travel.abs() < WHEEL_PAGE_THRESHOLD {
            return 0.0;
        }
        let step = self.travel.signum();
        self.travel = 0.0;
        step
    }
}

/// Page keys implied by a mouse wheel movement of the frame: wheel up shows the previous list
/// page, wheel down the next one. Returns `(page_up, page_down)`.
pub(crate) fn wheel_paging(wheel_y: f32) -> (bool, bool) {
    (wheel_y > 0.0, wheel_y < 0.0)
}

/// Builds the menu input of the frame: keyboard edges plus the pointer, in canvas coordinates.
/// The mouse wheel counts as Page Up / Page Down. Enter and Escape are dropped when developer
/// sector entry consumed them this frame.
pub(crate) fn read_menu_input(
    pointer: PointerFrame,
    wheel_step: f32,
    to_canvas: impl Fn(f32, f32) -> (f32, f32),
    dev_enter_consumed: bool,
    dev_esc_consumed: bool,
) -> MenuInput {
    let (wheel_up, wheel_down) = wheel_paging(wheel_step);
    let input = MenuInput {
        pointer: pointer.position.map(|(x, y)| to_canvas(x, y)),
        pointer_pressed: pointer.pressed,
        pointer_released: pointer.released,
        up: is_key_pressed(KeyCode::Up),
        down: is_key_pressed(KeyCode::Down),
        left: is_key_pressed(KeyCode::Left),
        right: is_key_pressed(KeyCode::Right),
        page_up: is_key_pressed(KeyCode::PageUp) || wheel_up,
        page_down: is_key_pressed(KeyCode::PageDown) || wheel_down,
        home: is_key_pressed(KeyCode::Home),
        end: is_key_pressed(KeyCode::End),
        enter: is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::Space),
        escape: is_key_pressed(KeyCode::Escape),
    };
    without_dev_keys(input, dev_enter_consumed, dev_esc_consumed)
}

/// Clears the keys that developer sector entry already used this frame.
pub(crate) fn without_dev_keys(
    input: MenuInput,
    dev_enter_consumed: bool,
    dev_esc_consumed: bool,
) -> MenuInput {
    MenuInput {
        enter: input.enter && !dev_enter_consumed,
        escape: input.escape && !dev_esc_consumed,
        ..input
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_running_board_needs_no_menu_model() {
        use kinetix_core::physics::SessionStatus::*;
        assert!(!menu_model_needed(AppScreen::InGame, Playing));
        assert!(!menu_model_needed(AppScreen::Editor, Paused));
        for status in [Paused, Victory, GameOver] {
            assert!(menu_model_needed(AppScreen::InGame, status));
        }
        assert!(menu_model_needed(AppScreen::TitleMenu, Playing));
    }
    use crate::tests::catalogs;
    use crate::RAW_LEVELS;
    use crate::RAW_THEMES;
    use kinetix_core::config::LevelPack;

    fn level(id: usize, world: usize) -> LevelDef {
        LevelDef {
            id,
            world,
            name: String::new(),
            boss: false,
            rows: Vec::new(),
            cell: None,
        }
    }

    fn menu_model_with_content() -> MenuModel {
        let mut model = MenuModel::empty();
        model.satisfaction_levels = vec!["ONE".to_owned(), "TWO".to_owned()];
        model.library = vec![MenuLibraryEntry {
            id: 1,
            name: "LEVEL 1".to_owned(),
        }];
        model.library_max = MAX_LIBRARY_LEVELS;
        model
    }

    #[test]
    fn open_menu_page_reaches_the_satisfaction_and_library_pages() {
        let model = menu_model_with_content();
        let mut menu = Menu::new();
        open_menu_page(&mut menu, &model, PageId::Satisfaction, None);
        assert_eq!(menu.page(), PageId::Satisfaction);
        open_menu_page(&mut menu, &model, PageId::Library, None);
        assert_eq!(menu.page(), PageId::Library);
        assert!(menu.can_go_back(), "Back leads to Home");
    }

    #[test]
    fn open_menu_page_opens_the_pause_page_as_its_own_root() {
        let model = menu_model_with_content();
        let mut menu = Menu::new();
        open_menu_page(&mut menu, &model, PageId::Pause, None);
        assert_eq!(menu.page(), PageId::Pause);
        assert!(!menu.can_go_back());
    }

    #[test]
    fn wheel_movement_maps_to_the_page_keys() {
        assert_eq!(wheel_paging(0.0), (false, false));
        assert_eq!(wheel_paging(1.0), (true, false));
        assert_eq!(wheel_paging(-2.5), (false, true));
    }

    #[test]
    fn small_wheel_steps_add_up_to_one_page() {
        let step = WHEEL_PAGE_THRESHOLD / 4.0;
        let mut pager = WheelPager::default();
        for _ in 0..3 {
            assert_eq!(pager.feed(-step), 0.0);
        }
        assert_eq!(pager.feed(-step), -1.0);
        assert_eq!(pager.feed(-step), 0.0, "the travel starts over");
        // A change of direction drops what was accumulated the other way.
        assert_eq!(pager.feed(step * 3.0), 0.0);
        assert_eq!(pager.feed(step), 1.0);
        assert_eq!(
            pager.feed(WHEEL_PAGE_THRESHOLD * 3.0),
            1.0,
            "one page a frame"
        );
    }

    #[test]
    fn worlds_are_derived_from_the_level_list() {
        let levels = [
            level(1, 1),
            level(2, 1),
            level(3, 2),
            level(4, 2),
            level(5, 5),
        ];
        assert_eq!(build_worlds(&levels), vec![(1, 0), (2, 2), (5, 4)]);
        assert!(build_worlds(&[]).is_empty());
    }

    #[test]
    fn fresh_profile_can_only_start_the_first_sector() {
        let max_unlocked = 0;
        assert!(is_sector_unlocked(0, max_unlocked));
        assert!(!is_sector_unlocked(1, max_unlocked));
    }

    #[test]
    fn world_unlock_boundary_is_its_first_sector() {
        assert!(is_world_unlocked(5, 5));
        assert!(!is_world_unlocked(5, 4));
        assert!(is_world_unlocked(0, 0));
    }

    #[test]
    fn world_rows_show_a_localized_sector_range_computed_from_the_data() {
        let levels = [
            level(1, 1),
            level(2, 1),
            level(3, 2),
            level(4, 2),
            level(5, 2),
        ];
        let worlds = build_worlds(&levels);
        assert_eq!(world_sector_range(&worlds, &levels, 0), Some((1, 2)));
        assert_eq!(world_sector_range(&worlds, &levels, 1), Some((3, 5)));
        assert_eq!(world_sector_range(&worlds, &levels, 2), None);
        let [(_, en), (_, fr)] = catalogs();
        assert_eq!(
            world_row_label(&en, 2, &worlds, &levels, 1),
            "WORLD 2: QUANTUM WARP (Sectors 3-5)"
        );
        assert_eq!(
            world_row_label(&fr, 1, &worlds, &levels, 0),
            "MONDE 1 : GRILLE D'IGNITION (Secteurs 1-2)"
        );
    }

    #[test]
    fn locale_world_names_carry_no_sector_range() {
        let pack: LevelPack = serde_json::from_str(RAW_LEVELS).expect("levels");
        for (code, catalog) in catalogs() {
            assert!(catalog.t("menu.sector_range").contains(FIRST_PLACEHOLDER));
            assert!(catalog.t("menu.sector_range").contains(LAST_PLACEHOLDER));
            for world in 1..=build_worlds(&pack.levels).len() {
                let key = format!("campaigns.c{world}");
                let name = catalog.t(&key);
                assert!(
                    name == key || !name.contains('('),
                    "{code}/{key} must not embed a sector range"
                );
            }
        }
    }

    fn named_level(id: usize, world: usize, name: &str) -> LevelDef {
        LevelDef {
            name: name.to_owned(),
            ..level(id, world)
        }
    }

    fn model_for(max_unlocked: usize, preferred: Option<usize>, library: &Library) -> MenuModel {
        let levels = [
            named_level(1, 1, "ALPHA"),
            named_level(2, 1, "BETA"),
            named_level(3, 2, "GAMMA"),
            named_level(4, 2, "DELTA"),
            named_level(5, 2, "OMEGA"),
        ];
        let worlds = build_worlds(&levels);
        let [(_, en), _] = catalogs();
        let names = vec!["PROTO".to_owned()];
        build_menu_model(&MenuModelSource {
            i18n: &en,
            levels: &levels,
            worlds: &worlds,
            max_unlocked,
            preferred_sector: preferred,
            satisfaction_names: &names,
            library,
            quit_supported: true,
            editor_available: true,
            language: Language::Fr,
            renderer_name: "R".to_owned(),
            sfx_on: false,
            music_on: true,
            high_score: 4200,
        })
    }

    #[test]
    fn menu_model_lists_worlds_sectors_and_progress() {
        let model = model_for(3, None, &Library::default());
        assert_eq!(model.worlds.len(), 2);
        let first = &model.worlds[0];
        assert_eq!((first.total, first.cleared), (2, 2));
        assert!(first.unlocked);
        assert_eq!(first.sectors[0].index, 0);
        assert_eq!(first.sectors[0].label, "#1 - ALPHA");
        let second = &model.worlds[1];
        assert_eq!((second.total, second.cleared), (3, 1));
        assert_eq!(second.sectors[0].index, 2);
        let unlocked: Vec<bool> = second.sectors.iter().map(|s| s.unlocked).collect();
        assert_eq!(unlocked, [true, true, false]);
        assert_eq!(model.satisfaction_levels, ["PROTO"]);
        assert!(model.quit_supported && !model.sfx_on && model.music_on);
        assert_eq!(model.language, Language::Fr);
        assert_eq!(model.renderer_name, "R");
        assert_eq!(model.library_max, MAX_LIBRARY_LEVELS);
        assert_eq!(model.high_score, 4200);
    }

    #[test]
    fn a_fresh_profile_only_unlocks_the_first_sector_and_world() {
        let model = model_for(0, None, &Library::default());
        assert!(model.worlds[0].unlocked);
        assert!(!model.worlds[1].unlocked);
        assert_eq!(model.worlds[0].cleared, 0);
        assert_eq!(model.worlds[1].cleared, 0);
        assert_eq!(
            model.worlds[0]
                .sectors
                .iter()
                .filter(|s| s.unlocked)
                .count(),
            1
        );
    }

    #[test]
    fn library_ids_are_widened_at_the_boundary() {
        let mut library = Library::default();
        let id = library.add("MINE".to_owned(), "KTX1".to_owned()).unwrap();
        let model = model_for(0, None, &library);
        assert_eq!(model.library.len(), 1);
        assert_eq!(model.library[0].id, LibraryId::from(id));
        assert_eq!(model.library[0].name, "MINE");
    }

    #[test]
    fn menu_details_name_the_continue_sector_and_strip_the_boss_marker() {
        let pack: LevelPack = serde_json::from_str(RAW_LEVELS).expect("levels");
        let themes: kinetix_core::config::ThemeRegistry =
            serde_json::from_str(RAW_THEMES).expect("themes");
        let worlds = build_worlds(&pack.levels);
        let [(_, en), _] = catalogs();
        let mut model = MenuModel::empty();
        let boss = pack.levels.iter().position(|l| l.boss).expect("a boss");
        add_menu_details(
            &mut model,
            &MenuDetails {
                i18n: &en,
                levels: &pack.levels,
                worlds: &worlds,
                max_unlocked: boss,
                themes: &themes.themes,
                records: &Records::default(),
            },
        );
        let target = model.continue_target.expect("continue");
        assert!(!target.fresh);
        assert!(!target.label.contains('['), "{}", target.label);
        assert!(model
            .sector_extras
            .values()
            .all(|sector| !sector.name.contains('[')));
        assert!(model.sector_extras[&boss].boss);
        assert_eq!(model.progress.cleared as usize, boss);
        assert_eq!(
            model.progress.medals_available as usize,
            3 * pack.levels.len()
        );
        assert_eq!(model.world_extras.len(), worlds.len());
        assert!(!model.world_extras[0].title.contains('('));
        assert_eq!(continue_sector(usize::MAX, 4), 3);
    }

    #[test]
    fn focus_offset_prefers_the_last_started_sector_then_the_furthest_unlocked() {
        // World of 5 sectors starting at level 10.
        assert_eq!(focus_offset(10, 5, 12, None), 2);
        assert_eq!(focus_offset(10, 5, 99, None), 4);
        assert_eq!(focus_offset(10, 5, 5, None), 0);
        assert_eq!(focus_offset(10, 5, 14, Some(11)), 1);
        // A preferred sector outside the world, locked, or past the end is ignored.
        assert_eq!(focus_offset(10, 5, 12, Some(3)), 2);
        assert_eq!(focus_offset(10, 5, 12, Some(14)), 2);
        assert_eq!(focus_offset(10, 5, 14, Some(15)), 4);
        assert_eq!(focus_offset(10, 0, 14, None), 0);
    }

    #[test]
    fn the_model_cache_rebuilds_only_when_the_key_changes() {
        let key = |max_unlocked| MenuModelKey {
            language: Language::En,
            max_unlocked,
            preferred_sector: None,
            theme_idx: 0,
            sfx_on: true,
            music_on: true,
            library_len: 0,
            library_next_id: 1,
            high_score: 0,
            editor_available: true,
        };
        let mut cache = MenuModelCache::new();
        assert!(cache.current().worlds.is_empty());
        let mut builds = 0;
        for max_unlocked in [0, 0, 1, 1, 0] {
            cache.get(key(max_unlocked), || {
                builds += 1;
                let mut model = MenuModel::empty();
                model.language = Language::Fr;
                model
            });
        }
        assert_eq!(builds, 3);
        assert_eq!(cache.current().language, Language::Fr);
    }

    fn touch(phase: TouchPhase, x: f32, y: f32) -> Touch {
        Touch {
            id: 1,
            phase,
            position: Vec2::new(x, y),
        }
    }

    #[test]
    fn without_a_touch_the_mouse_is_the_pointer() {
        let frame = pointer_frame((10.0, 20.0), true, false, &[], 2.0);
        assert_eq!(
            frame,
            PointerFrame {
                position: Some((10.0, 20.0)),
                pressed: true,
                released: false,
            }
        );
    }

    #[test]
    fn a_touch_start_is_a_press_and_a_touch_end_a_release_at_its_position() {
        let started = pointer_frame(
            (0.0, 0.0),
            false,
            false,
            &[touch(TouchPhase::Started, 200.0, 100.0)],
            2.0,
        );
        assert_eq!(started.position, Some((100.0, 50.0)));
        assert!(started.pressed && !started.released);
        let ended = pointer_frame(
            (0.0, 0.0),
            false,
            false,
            &[touch(TouchPhase::Ended, 300.0, 80.0)],
            2.0,
        );
        assert_eq!(ended.position, Some((150.0, 40.0)));
        assert!(!ended.pressed && ended.released);
        let moved = pointer_frame(
            (0.0, 0.0),
            false,
            false,
            &[touch(TouchPhase::Moved, 40.0, 40.0)],
            1.0,
        );
        assert_eq!(moved.position, Some((40.0, 40.0)));
        assert!(!moved.pressed && !moved.released);
    }

    #[test]
    fn a_cancelled_touch_releases_without_a_position() {
        let frame = pointer_frame(
            (5.0, 5.0),
            true,
            false,
            &[touch(TouchPhase::Cancelled, 1.0, 1.0)],
            1.0,
        );
        assert_eq!(frame.position, None);
        assert!(!frame.pressed && frame.released);
    }

    #[test]
    fn only_the_first_touch_drives_the_pointer() {
        let touches = [
            touch(TouchPhase::Started, 10.0, 10.0),
            touch(TouchPhase::Ended, 99.0, 99.0),
        ];
        let frame = pointer_frame((0.0, 0.0), false, false, &touches, 1.0);
        assert_eq!(frame.position, Some((10.0, 10.0)));
        assert!(frame.pressed && !frame.released);
    }

    #[test]
    fn a_resting_finger_does_not_hide_the_tap_of_another() {
        for phase in [TouchPhase::Started, TouchPhase::Ended] {
            let touches = [
                touch(TouchPhase::Stationary, 10.0, 10.0),
                touch(phase, 99.0, 99.0),
            ];
            let frame = pointer_frame((0.0, 0.0), false, false, &touches, 1.0);
            assert_eq!(frame.position, Some((99.0, 99.0)));
        }
    }

    #[test]
    fn developer_entry_consumes_enter_and_escape_only() {
        let input = MenuInput {
            enter: true,
            escape: true,
            up: true,
            ..MenuInput::default()
        };
        let kept = without_dev_keys(input, false, false);
        assert!(kept.enter && kept.escape && kept.up);
        let no_enter = without_dev_keys(input, true, false);
        assert!(!no_enter.enter && no_enter.escape && no_enter.up);
        let no_escape = without_dev_keys(input, false, true);
        assert!(no_escape.enter && !no_escape.escape && no_escape.up);
    }
}
