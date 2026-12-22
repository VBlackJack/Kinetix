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

//! Pure page layout types: widgets, texts and hit-testing, all in canvas units.

use std::ops::Range;

use kinetix_core::i18n::I18nCatalog;

use super::model::{MenuAction, MenuModel};
use super::pages;
use crate::records::Medals;

// ---- Fonts -------------------------------------------------------------------------------

/// Every font size the menu draws with except the Home title; the application preloads these
/// glyph sizes for the full character set.
pub const MENU_FONT_SIZES: &[u16] = &[21, 22, 24, 28, 30, 32, 40, 48];
/// Size of the Home title: only the title characters are preloaded at this size, and it is the
/// single source for both the menu layout and the glyph atlas prewarm.
pub const SIZE_HOME_TITLE: u16 = 96;
pub const SIZE_PAGE_TITLE: u16 = 48;
pub const SIZE_SUBTITLE: u16 = 32;
pub const SIZE_BUTTON: u16 = 30;
pub const SIZE_VALUE: u16 = 28;
pub const SIZE_SMALL: u16 = 24;
pub const SIZE_CONTROLS: u16 = 22;

// ---- Panel geometry (same frame as the original title screen) ------------------------------

pub const PANEL_X: f32 = 310.0;
pub const PANEL_Y: f32 = 110.0;
pub const PANEL_W: f32 = 1300.0;
pub const PANEL_H: f32 = 860.0;
pub const PANEL_RADIUS: f32 = 26.0;
pub const PANEL_BORDER: f32 = 2.0;

// ---- Paging --------------------------------------------------------------------------------

pub const CHAPTERS_PER_PAGE: usize = 8;
pub const SECTORS_PER_PAGE: usize = 10;
pub const SATISFACTION_PER_PAGE: usize = 8;
pub const LIBRARY_PER_PAGE: usize = 8;

/// Label of an armed library Delete button.
pub const CONFIRM_DELETE_KEY: &str = "menu.library.button.confirm_delete";

/// Locale keys of the read-only controls reference, in display order.
pub const CONTROLS_KEYS: &[&str] = &[
    "controls.launch_hint",
    "controls.laser_hint",
    "controls.theme_hint",
    "controls.lang_hint",
    "controls.level_hint",
    "controls.editor_hint",
    "controls.mute_hint",
    "controls.pause_hint",
    "controls.restart_hint",
    "controls.motion_hint",
];

/// Locale keys of the touch how-to, shown instead of the keys on touch screens.
pub const TOUCH_HELP_KEYS: &[&str] = &[
    "menu.touch_help.move",
    "menu.touch_help.launch",
    "menu.touch_help.vortex",
    "menu.touch_help.pause",
];

/// The line of the reference that only builds with the level cheat show.
const LEVEL_HINT_KEY: &str = "controls.level_hint";

/// The controls listed by a build with or without the level cheat.
pub(super) fn listed_controls(level_cheat: bool) -> impl Iterator<Item = &'static str> {
    CONTROLS_KEYS
        .iter()
        .copied()
        .filter(move |&key| level_cheat || key != LEVEL_HINT_KEY)
}

/// Debug-only "next sector" cheat (F3); release builds neither bind the key nor advertise it.
pub const LEVEL_CHEAT_ENABLED: bool = cfg!(debug_assertions);

/// Pages of the menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageId {
    Home,
    Chapters,
    /// Sectors of the world at this index of `MenuModel::worlds`.
    Sectors(usize),
    Options,
    Controls,
    Pause,
    Satisfaction,
    Library,
    Achievements,
    /// A level received from someone else.
    Shared,
    /// Today's board: its results, replay and sharing.
    Daily,
}

/// Axis-aligned rectangle in arena coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UiRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl UiRect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px < self.x + self.w && py >= self.y && py < self.y + self.h
    }
}

/// Text that is resolved against the locale catalog at draw time.
#[derive(Debug, Clone, PartialEq)]
pub enum Label {
    Key(&'static str),
    Text(String),
    Template {
        key: &'static str,
        args: Vec<(&'static str, String)>,
    },
}

impl Label {
    pub fn resolve(&self, i18n: &I18nCatalog) -> String {
        match self {
            Self::Key(key) => i18n.t(key).to_owned(),
            Self::Text(text) => text.clone(),
            Self::Template { key, args } => substitute(i18n.t(key), args),
        }
    }

    /// The locale key this label reads, if any.
    pub fn key(&self) -> Option<&'static str> {
        match self {
            Self::Key(key) | Self::Template { key, .. } => Some(key),
            Self::Text(_) => None,
        }
    }
}

/// Replaces every `{name}` placeholder of `template` by its value.
pub fn substitute(template: &str, args: &[(&'static str, String)]) -> String {
    let mut out = template.to_owned();
    for (name, value) in args {
        out = out.replace(&format!("{{{name}}}"), value);
    }
    out
}

/// What a widget is, for navigation purposes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// A list row; the value is the absolute item index.
    Item(usize),
    /// The delete button of the library row with this item index.
    Delete(usize),
    Extra,
    Back,
    /// Pointer-only button that shows the previous list page.
    PagePrev,
    /// Pointer-only button that shows the next list page.
    PageNext,
    /// Pointer-only minus / plus button of the option row at this widget index.
    Step(usize),
}

impl Role {
    /// True for the pointer-only paging buttons, which keyboard focus skips.
    pub fn is_page_button(self) -> bool {
        matches!(self, Self::PagePrev | Self::PageNext)
    }

    /// True for every button keyboard focus skips.
    pub fn is_pointer_only(self) -> bool {
        self.is_page_button() || matches!(self, Self::Step(_))
    }
}

/// Direction of a paging button.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageStep {
    Prev,
    Next,
}

/// What activating a widget does.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Activation {
    Navigate(PageId),
    Back,
    Emit(MenuAction),
    /// Shows the previous or next list page.
    Page(PageStep),
}

/// What a chapter card shows besides its name and progress.
#[derive(Debug, Clone, PartialEq)]
pub struct ChapterCard {
    pub cleared: usize,
    pub total: usize,
    /// Medals won and available; `None` when unknown.
    pub medals: Option<(u32, u32)>,
    /// Upper and lower colour of the accent stripe: the look of the world.
    pub stripe: [[u8; 4]; 2],
}

/// What a sector card shows besides its name.
#[derive(Debug, Clone, PartialEq)]
pub struct SectorCard {
    pub number: usize,
    pub boss: bool,
    pub medals: Medals,
    pub best_time: Option<f64>,
}

/// How the inside of a widget is drawn.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum Content {
    /// Label and optional value.
    #[default]
    Plain,
    /// The big first button, with a second line.
    Primary(String),
    Chapter(ChapterCard),
    Sector(SectorCard),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Widget {
    pub rect: UiRect,
    pub label: Label,
    /// Right-aligned secondary text.
    pub value: Option<Label>,
    pub size: u16,
    pub role: Role,
    pub enabled: bool,
    /// True when activating this widget starts play (used for the pointer-lock mask).
    pub starts_play: bool,
    /// True when Left/Right also activate this widget (option rows).
    pub adjust: bool,
    pub activation: Activation,
    /// Distinct actions of Left and Right, for rows that step a value down or up.
    pub sides: Option<(MenuAction, MenuAction)>,
    pub content: Content,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Primary,
    Accent,
    Dim,
}

/// A static text drawn by the page.
#[derive(Debug, Clone, PartialEq)]
pub struct TextItem {
    pub label: Label,
    pub x: f32,
    pub y: f32,
    pub size: u16,
    pub align: Align,
    pub tone: Tone,
    /// Widest the text may be before it shrinks or wraps.
    pub max_w: f32,
    /// Lines the text may wrap onto, centred on `y`.
    pub lines: u8,
}

/// The three medals, drawn with distinct silhouettes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MedalKind {
    Cleared,
    Flawless,
    Fast,
}

/// Shapes drawn under the widgets and texts.
#[derive(Debug, Clone, PartialEq)]
pub enum Decor {
    Card(UiRect),
    Bar {
        rect: UiRect,
        frac: f32,
    },
    Pip {
        cx: f32,
        cy: f32,
        size: f32,
        kind: MedalKind,
        earned: bool,
    },
    /// Key caps of one control, drawn side by side and ending at `right`.
    Keys {
        right: f32,
        cy: f32,
        h: f32,
        max_w: f32,
        size: u16,
        caps: Vec<Label>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct PageLayout {
    pub page: PageId,
    /// Home draws a large logo block instead of a header band.
    pub is_home: bool,
    pub texts: Vec<TextItem>,
    pub widgets: Vec<Widget>,
    /// Total list items (0 for pages that are not lists).
    pub item_count: usize,
    pub page_size: usize,
    pub list_page: usize,
    pub page_count: usize,
    /// List items in one column of the current page.
    pub column_len: usize,
    /// Framed backing of the page, if it has one.
    pub panel: Option<UiRect>,
    pub decor: Vec<Decor>,
}

impl PageLayout {
    /// Index of the widget under the pointer, if any.
    pub fn hit(&self, x: f32, y: f32) -> Option<usize> {
        self.widgets.iter().position(|w| w.rect.contains(x, y))
    }

    /// Index of the widget carrying the list row `item` (not its delete button).
    pub fn widget_for_item(&self, item: usize) -> Option<usize> {
        self.widgets.iter().position(|w| w.role == Role::Item(item))
    }

    /// Index of the delete button of the library row `item`.
    pub fn widget_for_delete(&self, item: usize) -> Option<usize> {
        self.widgets
            .iter()
            .position(|w| w.role == Role::Delete(item))
    }

    /// Number of widgets keyboard focus cycles through (the paging buttons come last and are
    /// pointer-only).
    pub fn focusable_count(&self) -> usize {
        self.widgets
            .iter()
            .take_while(|w| !w.role.is_pointer_only())
            .count()
    }

    /// Absolute index of the first and last list item shown on this page.
    pub fn item_range(&self) -> Range<usize> {
        visible_range(self.item_count, self.page_size, self.list_page)
    }
}

/// Number of pages for `item_count` items (at least one).
pub fn page_count(item_count: usize, page_size: usize) -> usize {
    if page_size == 0 {
        return 1;
    }
    item_count.div_ceil(page_size).max(1)
}

/// Items shown on `list_page`.
pub fn visible_range(item_count: usize, page_size: usize, list_page: usize) -> Range<usize> {
    if page_size == 0 {
        return 0..0;
    }
    let start = (list_page * page_size).min(item_count);
    let end = (start + page_size).min(item_count);
    start..end
}

/// Largest menu font size not above `preferred` whose width fits `limit`; the smallest menu
/// size when none fits. Never returns a size outside `MENU_FONT_SIZES` plus `SIZE_HOME_TITLE`.
pub fn fit_to_sizes(measure: impl Fn(u16) -> f32, preferred: u16, limit: f32) -> u16 {
    let mut fallback = MENU_FONT_SIZES[0];
    let candidates = MENU_FONT_SIZES
        .iter()
        .copied()
        .chain(std::iter::once(SIZE_HOME_TITLE));
    for size in candidates.rev() {
        if size > preferred {
            continue;
        }
        fallback = size;
        if measure(size) <= limit {
            return size;
        }
    }
    fallback
}

/// Side padding of a pill, never more than `PILL_PAD_SHARE` of its width.
pub const PILL_PAD_X: f32 = 24.0;
const PILL_PAD_SHARE: f32 = 0.08;
/// Least room between a label and the value beside it.
pub const PILL_VALUE_GAP: f32 = 20.0;
/// A pill holds two lines when it is this many font sizes tall.
const TWO_LINE_SIZES: f32 = 2.2;

/// How the label (and value) of a plain pill share its room.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PillShape {
    /// Everything on one line.
    Line,
    /// The value under its label.
    Stacked,
    /// A label alone, over two lines.
    Wrapped,
}

/// Room for text inside a pill `width` wide.
pub fn pill_inner_width(width: f32) -> f32 {
    width - 2.0 * PILL_PAD_X.min(width * PILL_PAD_SHARE)
}

/// Shape and font size of a plain pill: one line while it fits at some menu size, else two lines
/// when the pill is tall enough. `measure` gives the width of a text at a size.
pub fn arrange_pill(
    measure: impl Fn(&str, u16) -> f32,
    label: &str,
    value: Option<&str>,
    preferred: u16,
    (width, height): (f32, f32),
) -> (PillShape, u16) {
    let inner = pill_inner_width(width);
    let smallest = MENU_FONT_SIZES[0];
    let line =
        |size: u16| measure(label, size) + value.map_or(0.0, |v| PILL_VALUE_GAP + measure(v, size));
    let two_lines = height >= f32::from(smallest) * TWO_LINE_SIZES;
    if line(smallest) <= inner || !two_lines {
        return (PillShape::Line, fit_to_sizes(line, preferred, inner));
    }
    // The largest size the height allows for two lines.
    let tallest = MENU_FONT_SIZES
        .iter()
        .copied()
        .filter(|&s| s <= preferred && height >= f32::from(s) * TWO_LINE_SIZES)
        .max()
        .unwrap_or(smallest);
    match value {
        Some(value) => {
            let widest = |s| measure(label, s).max(measure(value, s));
            (PillShape::Stacked, fit_to_sizes(widest, tallest, inner))
        }
        None => {
            let longest_word = |s| {
                label
                    .split_whitespace()
                    .map(|word| measure(word, s))
                    .fold(0.0, f32::max)
            };
            // Two lines hold about twice the width of one; words are not split.
            let widest = |s| longest_word(s).max(measure(label, s) * 0.5);
            (PillShape::Wrapped, fit_to_sizes(widest, tallest, inner))
        }
    }
}

/// Builds the layout of `page` on `model.canvas`. `list_page` is clamped to the valid range.
pub fn page_layout(page: PageId, model: &MenuModel, list_page: usize) -> PageLayout {
    let mut layout = PageLayout {
        page,
        is_home: page == PageId::Home,
        texts: Vec::new(),
        widgets: Vec::new(),
        item_count: 0,
        page_size: 0,
        list_page: 0,
        page_count: 1,
        column_len: 0,
        panel: None,
        decor: Vec::new(),
    };
    pages::build(&mut layout, model, list_page);
    layout
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menu::model::{LibraryEntry, SectorRow, WorldRow};

    fn model_with_world(sectors: usize) -> MenuModel {
        let mut model = MenuModel::empty();
        model.worlds.push(WorldRow {
            name: "WORLD".to_owned(),
            unlocked: true,
            cleared: 0,
            total: sectors,
            sectors: (0..sectors)
                .map(|i| SectorRow {
                    index: i,
                    label: format!("S{i}"),
                    unlocked: true,
                })
                .collect(),
            focus_offset: 0,
        });
        model
    }

    #[test]
    fn page_count_is_at_least_one_and_rounds_up() {
        assert_eq!(page_count(0, 10), 1);
        assert_eq!(page_count(10, 10), 1);
        assert_eq!(page_count(11, 10), 2);
        assert_eq!(page_count(5, 0), 1);
    }

    #[test]
    fn visible_range_clamps() {
        assert_eq!(visible_range(25, 10, 2), 20..25);
        assert_eq!(visible_range(25, 10, 9), 25..25);
        assert_eq!(visible_range(0, 10, 0), 0..0);
    }

    #[test]
    fn rect_contains_is_half_open() {
        let r = UiRect::new(10.0, 10.0, 20.0, 20.0);
        assert!(r.contains(10.0, 10.0));
        assert!(r.contains(29.9, 29.9));
        assert!(!r.contains(30.0, 15.0));
        assert!(!r.contains(9.9, 15.0));
    }

    #[test]
    fn hit_test_finds_the_widget_under_the_point() {
        let layout = page_layout(PageId::Pause, &MenuModel::empty(), 0);
        for (i, w) in layout.widgets.iter().enumerate() {
            let cx = w.rect.x + w.rect.w * 0.5;
            let cy = w.rect.y + w.rect.h * 0.5;
            assert_eq!(layout.hit(cx, cy), Some(i));
        }
        assert_eq!(layout.hit(0.0, 0.0), None);
    }

    #[test]
    fn widgets_never_overlap_and_stay_in_the_panel() {
        let mut model = model_with_world(25);
        for i in 0..20 {
            model.library.push(LibraryEntry {
                id: i,
                name: format!("L{i}"),
            });
        }
        model.satisfaction_levels = (0..12).map(|i| format!("Q{i}")).collect();
        model.quit_supported = true;
        let panel = UiRect::new(PANEL_X, PANEL_Y, PANEL_W, PANEL_H);
        let pages = [
            PageId::Home,
            PageId::Chapters,
            PageId::Sectors(0),
            PageId::Options,
            PageId::Controls,
            PageId::Pause,
            PageId::Satisfaction,
            PageId::Library,
        ];
        for page in pages {
            for list_page in 0..3 {
                let layout = page_layout(page, &model, list_page);
                for (i, a) in layout.widgets.iter().enumerate() {
                    assert!(a.rect.x >= panel.x && a.rect.x + a.rect.w <= panel.x + panel.w);
                    assert!(a.rect.y >= panel.y && a.rect.y + a.rect.h <= panel.y + panel.h);
                    for b in layout.widgets.iter().skip(i + 1) {
                        let apart = a.rect.x + a.rect.w <= b.rect.x
                            || b.rect.x + b.rect.w <= a.rect.x
                            || a.rect.y + a.rect.h <= b.rect.y
                            || b.rect.y + b.rect.h <= a.rect.y;
                        assert!(apart, "overlap on {page:?} page {list_page}");
                    }
                }
            }
        }
    }

    #[test]
    fn every_page_except_home_and_pause_has_a_back_widget() {
        let model = model_with_world(3);
        for page in [
            PageId::Chapters,
            PageId::Sectors(0),
            PageId::Options,
            PageId::Controls,
            PageId::Satisfaction,
            PageId::Library,
        ] {
            let layout = page_layout(page, &model, 0);
            assert!(
                layout.widgets.iter().any(|w| w.role == Role::Back),
                "{page:?}"
            );
        }
        for page in [PageId::Home, PageId::Pause] {
            let layout = page_layout(page, &model, 0);
            assert!(layout.widgets.iter().all(|w| w.role != Role::Back));
        }
    }

    #[test]
    fn quit_button_only_when_supported() {
        let mut model = MenuModel::empty();
        let without = page_layout(PageId::Home, &model, 0).widgets.len();
        model.quit_supported = true;
        let with = page_layout(PageId::Home, &model, 0).widgets.len();
        assert_eq!(with, without + 1);
    }

    #[test]
    fn locked_rows_are_disabled() {
        let mut model = model_with_world(3);
        model.worlds[0].sectors[1].unlocked = false;
        model.worlds[0].unlocked = false;
        let sectors = page_layout(PageId::Sectors(0), &model, 0);
        assert!(!sectors.widgets[1].enabled);
        assert!(!sectors.widgets[1].starts_play);
        assert!(sectors.widgets[0].enabled);
        let chapters = page_layout(PageId::Chapters, &model, 0);
        assert!(!chapters.widgets[0].enabled);
    }

    #[test]
    fn sectors_page_shows_one_page_of_rows() {
        let model = model_with_world(25);
        let layout = page_layout(PageId::Sectors(0), &model, 2);
        assert_eq!(layout.page_count, 3);
        assert_eq!(layout.list_page, 2);
        // 5 rows on the last page, Back, then the previous / next paging buttons.
        assert_eq!(layout.widgets.len(), 8);
        assert_eq!(layout.widgets[0].role, Role::Item(20));
        assert_eq!(layout.widgets[5].role, Role::Back);
        assert_eq!(layout.widgets[6].role, Role::PagePrev);
        assert_eq!(layout.widgets[7].role, Role::PageNext);
        assert_eq!(layout.focusable_count(), 6);
        let clamped = page_layout(PageId::Sectors(0), &model, 99);
        assert_eq!(clamped.list_page, 2);
    }

    #[test]
    fn starts_play_flags_follow_the_spec() {
        let mut model = model_with_world(2);
        model.satisfaction_levels = vec!["A".to_owned()];
        model.library.push(LibraryEntry {
            id: 7,
            name: "X".to_owned(),
        });
        let pause = page_layout(PageId::Pause, &model, 0);
        let flags: Vec<bool> = pause.widgets.iter().map(|w| w.starts_play).collect();
        assert_eq!(flags, vec![true, true, false, false]);
        assert!(page_layout(PageId::Satisfaction, &model, 0).widgets[0].starts_play);
        let library = page_layout(PageId::Library, &model, 0);
        assert!(!library.widgets[0].starts_play); // New
        assert!(library.widgets[1].starts_play); // Play
        assert!(!library.widgets[2].starts_play); // Delete
        assert!(page_layout(PageId::Sectors(0), &model, 0).widgets[0].starts_play);
        assert!(page_layout(PageId::Home, &model, 0)
            .widgets
            .iter()
            .all(|w| !w.starts_play));
    }

    #[test]
    fn every_font_size_in_use_is_preloaded() {
        let mut model = model_with_world(12);
        model.library.push(LibraryEntry {
            id: 1,
            name: "X".to_owned(),
        });
        model.satisfaction_levels = vec!["A".to_owned(); 12];
        model.quit_supported = true;
        for page in [
            PageId::Home,
            PageId::Chapters,
            PageId::Sectors(0),
            PageId::Options,
            PageId::Controls,
            PageId::Pause,
            PageId::Satisfaction,
            PageId::Library,
        ] {
            for list_page in 0..2 {
                let layout = page_layout(page, &model, list_page);
                for t in &layout.texts {
                    // Only the Home title uses the title size, preloaded for its own characters.
                    let allowed = MENU_FONT_SIZES.contains(&t.size)
                        || (page == PageId::Home && t.size == SIZE_HOME_TITLE);
                    assert!(allowed, "{page:?} text {}", t.size);
                }
                for w in &layout.widgets {
                    assert!(
                        MENU_FONT_SIZES.contains(&w.size),
                        "{page:?} widget {}",
                        w.size
                    );
                }
            }
        }
        assert!(!MENU_FONT_SIZES.contains(&SIZE_HOME_TITLE));
        for size in [
            SIZE_PAGE_TITLE,
            SIZE_SUBTITLE,
            SIZE_BUTTON,
            SIZE_VALUE,
            SIZE_SMALL,
            SIZE_CONTROLS,
        ] {
            assert!(MENU_FONT_SIZES.contains(&size));
        }
    }

    #[test]
    fn fit_to_sizes_only_returns_menu_sizes() {
        let measure = |size: u16| size as f32 * 10.0;
        for limit in [1.0, 215.0, 250.0, 301.0, 1000.0] {
            for preferred in [21, 22, 25, 30, 48, 96] {
                let size = fit_to_sizes(measure, preferred, limit);
                assert!(MENU_FONT_SIZES.contains(&size) || size == SIZE_HOME_TITLE);
                assert!(size <= preferred.max(MENU_FONT_SIZES[0]));
            }
        }
        assert_eq!(fit_to_sizes(measure, 30, 1000.0), 30);
        // The title size is reachable only when it is asked for.
        assert_eq!(
            fit_to_sizes(measure, SIZE_HOME_TITLE, 10_000.0),
            SIZE_HOME_TITLE
        );
        assert_eq!(fit_to_sizes(measure, 60, 10_000.0), 48);
        assert_eq!(fit_to_sizes(measure, 30, 250.0), 24);
        assert_eq!(fit_to_sizes(measure, 30, 1.0), 21);
    }

    #[test]
    fn paged_lists_get_pointer_only_paging_buttons() {
        let mut model = model_with_world(25);
        model.satisfaction_levels = (0..12).map(|i| format!("Q{i}")).collect();
        model.library = (0..12)
            .map(|id| LibraryEntry {
                id,
                name: format!("L{id}"),
            })
            .collect();
        let template = model.worlds[0].clone();
        model.worlds.extend((0..9).map(|_| template.clone()));
        for page in [
            PageId::Chapters,
            PageId::Sectors(0),
            PageId::Satisfaction,
            PageId::Library,
        ] {
            let layout = page_layout(page, &model, 0);
            assert!(layout.page_count > 1, "{page:?}");
            let n = layout.widgets.len();
            assert_eq!(layout.widgets[n - 2].role, Role::PagePrev, "{page:?}");
            assert_eq!(layout.widgets[n - 1].role, Role::PageNext, "{page:?}");
            assert_eq!(layout.focusable_count(), n - 2, "{page:?}");
            // On the first page there is nothing before; on the last there is nothing after.
            assert!(!layout.widgets[n - 2].enabled);
            assert!(layout.widgets[n - 1].enabled);
            let last = page_layout(page, &model, layout.page_count - 1);
            let m = last.widgets.len();
            assert!(last.widgets[m - 2].enabled);
            assert!(!last.widgets[m - 1].enabled);
            // Each button is hit at its own centre and nowhere else.
            for index in [m - 2, m - 1] {
                let r = last.widgets[index].rect;
                assert_eq!(last.hit(r.x + r.w * 0.5, r.y + r.h * 0.5), Some(index));
            }
        }
    }

    #[test]
    fn short_lists_and_other_pages_have_no_paging_buttons() {
        let mut model = model_with_world(3);
        model.satisfaction_levels = vec!["A".to_owned()];
        for page in [
            PageId::Home,
            PageId::Options,
            PageId::Controls,
            PageId::Pause,
            PageId::Chapters,
            PageId::Sectors(0),
            PageId::Satisfaction,
            PageId::Library,
        ] {
            let layout = page_layout(page, &model, 0);
            assert!(
                layout.widgets.iter().all(|w| !w.role.is_page_button()),
                "{page:?}"
            );
            assert_eq!(layout.focusable_count(), layout.widgets.len());
        }
    }

    #[test]
    fn the_home_page_shows_the_high_score_with_leading_zeros() {
        let mut model = MenuModel::empty();
        model.high_score = 4200;
        let layout = page_layout(PageId::Home, &model, 0);
        let line = layout
            .texts
            .iter()
            .find(|t| t.label.key() == Some("menu.best_score"))
            .expect("high score line");
        assert_eq!(
            line.label,
            Label::Template {
                key: "menu.best_score",
                args: vec![("score", "0004200".to_owned())],
            }
        );
        assert!(MENU_FONT_SIZES.contains(&line.size));
    }

    #[test]
    fn substitute_replaces_named_placeholders() {
        let out = substitute(
            "{done}/{total}",
            &[("done", "3".to_owned()), ("total", "10".to_owned())],
        );
        assert_eq!(out, "3/10");
    }
}
