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

//! The builder of every page, for the desktop space and the compact ones.

use std::sync::OnceLock;

use serde_json::Value;

use super::canvas::{CanvasProfile, MIN_GAP_CSS, MIN_TAP_CSS};
use super::model::{MenuAction, MenuModel, VOLUME_MAX, VOLUME_STEP};
use super::widgets::{
    listed_controls, page_count, Activation, Align, ChapterCard, Content, Decor, Label, MedalKind,
    PageId, PageLayout, PageStep, Role, SectorCard, TextItem, Tone, UiRect, Widget,
    CHAPTERS_PER_PAGE, LEVEL_CHEAT_ENABLED, LIBRARY_PER_PAGE, PANEL_H, PANEL_W, PANEL_X, PANEL_Y,
    SATISFACTION_PER_PAGE, SECTORS_PER_PAGE, SIZE_BUTTON, SIZE_CONTROLS, SIZE_HOME_TITLE,
    SIZE_PAGE_TITLE, SIZE_SMALL, SIZE_SUBTITLE, SIZE_VALUE, TOUCH_HELP_KEYS,
};
use crate::records::Medals;

/// Digits of the high score shown on the Home page.
const HIGH_SCORE_DIGITS: usize = 7;

/// The theme colours that make the stripe of each look, as JSON pointers into its theme.
const STRIPES: [(&str, [&str; 2]); 8] = [
    ("cyber_neon", ["/border_color", "/paddle_accent"]),
    ("hologram_matrix", ["/border_color", "/border_color"]),
    ("industrial_forge", ["/text_accent", "/text_accent"]),
    ("arctic_cryo", ["/border_color", "/border_color"]),
    ("solar_magma", ["/brick_palette/0", "/brick_palette/0"]),
    ("crystal_prism", ["/border_color", "/border_color"]),
    ("synth_sunset", ["/border_color", "/paddle_accent"]),
    ("retro_arcade", ["/border_color", "/paddle_core"]),
];
const WORLDS_CONFIG: &str = include_str!("../../../../assets/config/worlds.json");
const THEMES_CONFIG: &str = include_str!("../../../../assets/config/themes.json");

/// Stripe colours of every world, in campaign order.
fn world_stripes() -> &'static [[[u8; 4]; 2]] {
    static STRIPE_CACHE: OnceLock<Vec<[[u8; 4]; 2]>> = OnceLock::new();
    STRIPE_CACHE.get_or_init(|| read_stripes(WORLDS_CONFIG, THEMES_CONFIG).unwrap_or_default())
}

fn read_stripes(worlds: &str, themes: &str) -> Option<Vec<[[u8; 4]; 2]>> {
    let worlds: Value = serde_json::from_str(worlds).ok()?;
    let themes: Value = serde_json::from_str(themes).ok()?;
    let themes = themes.get("themes")?.as_array()?;
    worlds
        .get("worlds")?
        .as_array()?
        .iter()
        .map(|world| {
            let renderer = world.get("renderer")?.as_str()?;
            let theme = themes
                .iter()
                .find(|t| t.get("id").and_then(Value::as_str) == Some(renderer))?;
            let (_, pointers) = STRIPES.iter().find(|(id, _)| *id == renderer)?;
            let colour = |pointer: &str| {
                serde_json::from_value::<[u8; 4]>(theme.pointer(pointer)?.clone()).ok()
            };
            Some([colour(pointers[0])?, colour(pointers[1])?])
        })
        .collect()
}

/// Stripe of the world at `item` of the chapter list, or `fallback` for one without a look.
fn world_stripe(item: usize, fallback: [u8; 4]) -> [[u8; 4]; 2] {
    world_stripes()
        .get(item)
        .copied()
        .unwrap_or([fallback, fallback])
}

// ---- Desktop space -----------------------------------------------------------------------------

const PAGE_TITLE_Y: f32 = 186.0;
const SUBTITLE_Y: f32 = 228.0;
const CONTENT_X: f32 = PANEL_X + 40.0;
const CONTENT_W: f32 = PANEL_W - 80.0;
const CONTENT_Y: f32 = 252.0;
const BACK_W: f32 = 320.0;
const BACK_H: f32 = 60.0;
const BACK_Y: f32 = PANEL_Y + PANEL_H - 90.0;
const CONTENT_H: f32 = BACK_Y - 24.0 - CONTENT_Y;
const PAGE_BUTTON_W: f32 = 160.0;
const PAGE_BUTTON_GAP: f32 = 24.0;
const DESKTOP_GAP: f32 = 16.0;
const INDICATOR_GAP: f32 = 40.0;
const INDICATOR_DY: f32 = 40.0;
/// The Home column keeps to the calm left side of the title painting.
const HOME_LEFT_X: f32 = PANEL_X;
const HOME_LEFT_W: f32 = 580.0;

// ---- Compact profiles --------------------------------------------------------------------------

const MARGIN: f32 = 12.0;
const COMPACT_MIN_GAP: f32 = 10.0;
const COMPACT_HEADER_MIN_H: f32 = 72.0;
const COMPACT_FOOTER_MIN_H: f32 = 52.0;
const COMPACT_TITLE_Y: f32 = 38.0;
const COMPACT_SUBTITLE_Y: f32 = 66.0;
/// Share of its size a wrapping subtitle moves down, to clear the title above it.
const SUBTITLE_WRAP_DROP: f32 = 0.6;
const COMPACT_BACK_W: f32 = 200.0;
const COMPACT_PAGE_W: f32 = 150.0;
/// Share of the width of the left column of a landscape Home page.
const LANDSCAPE_LEFT_SHARE: f32 = 0.55;
/// The progress strip of a landscape Home sits low on the right, under the painted subject.
const LANDSCAPE_STRIP_W: f32 = 460.0;
const STRIP_BUTTON_W: f32 = 230.0;
const STRIP_H: f32 = 124.0;
/// Height the next trail line and its bar add to a progress strip.
const STRIP_TRAIL_H: f32 = 52.0;
const STRIP_TRAIL_LINE_H: f32 = 28.0;
/// Widest a column of buttons gets on a compact canvas.
const COMPACT_COLUMN_MAX_W: f32 = 640.0;

// ---- Row heights -------------------------------------------------------------------------------

const BUTTON_W: f32 = 640.0;
const BUTTON_H: f32 = 72.0;
const OPTION_H: f32 = 64.0;
const OPTION_GAP: f32 = 14.0;
const CHAPTER_H: f32 = 136.0;
const SECTOR_H: f32 = 100.0;
const ROW_H: f32 = 64.0;
const ACHIEVEMENT_H: f32 = 132.0;
const LIBRARY_DESKTOP_ROW_H: f32 = 84.0;
const DELETE_W_DESKTOP: f32 = 164.0;
const DELETE_W_COMPACT: f32 = 140.0;
const DELETE_GAP: f32 = 12.0;

/// Measures of the canvas the page is built on.
#[derive(Debug, Clone, Copy)]
struct Space {
    profile: CanvasProfile,
    w: f32,
    h: f32,
    /// Smallest side of a tap target (zero on the desktop space).
    tap: f32,
    gap: f32,
    /// Area between the header and the footer.
    content: UiRect,
    footer_y: f32,
    footer_h: f32,
}

impl Space {
    fn new(model: &MenuModel) -> Self {
        let canvas = model.canvas;
        if canvas.is_desktop() {
            return Self {
                profile: canvas.profile,
                w: canvas.w,
                h: canvas.h,
                tap: 0.0,
                gap: DESKTOP_GAP,
                content: UiRect::new(CONTENT_X, CONTENT_Y, CONTENT_W, CONTENT_H),
                footer_y: BACK_Y,
                footer_h: BACK_H,
            };
        }
        let tap = MIN_TAP_CSS / canvas.unit;
        let gap = (MIN_GAP_CSS / canvas.unit).max(COMPACT_MIN_GAP);
        let header = canvas
            .fullscreen_reserve()
            .map_or(0.0, |r| r.h)
            .max(COMPACT_HEADER_MIN_H);
        let footer_h = tap.max(COMPACT_FOOTER_MIN_H);
        let footer_y = canvas.h - MARGIN - footer_h;
        Self {
            profile: canvas.profile,
            w: canvas.w,
            h: canvas.h,
            tap,
            gap,
            content: UiRect::new(
                MARGIN,
                header,
                canvas.w - 2.0 * MARGIN,
                footer_y - gap - header,
            ),
            footer_y,
            footer_h,
        }
    }

    fn desktop(&self) -> bool {
        self.profile == CanvasProfile::Desktop
    }

    fn portrait(&self) -> bool {
        self.profile == CanvasProfile::CompactPortrait
    }

    fn center_x(&self) -> f32 {
        if self.desktop() {
            PANEL_X + PANEL_W * 0.5
        } else {
            self.w * 0.5
        }
    }

    /// Columns of a list: two side by side unless the canvas is narrow.
    fn columns(&self) -> usize {
        if self.portrait() {
            1
        } else {
            2
        }
    }

    /// Widest a centred header line may be without reaching the fullscreen button.
    fn header_w(&self) -> f32 {
        if self.desktop() {
            CONTENT_W
        } else {
            self.w - 2.0 * self.content.y
        }
    }
}

/// Cells filled column by column, so that "next item" is always the one below.
#[derive(Debug, Clone, Copy)]
struct Grid {
    area: UiRect,
    cols: usize,
    rows: usize,
    row_h: f32,
    gap_x: f32,
    gap_y: f32,
}

impl Grid {
    /// A grid of `count` cells in `area`, rows no taller than `max_h` (or the tap size).
    fn new(space: &Space, area: UiRect, count: usize, cols: usize, max_h: f32) -> Self {
        let rows = count.div_ceil(cols).max(1);
        let gap_y = space.gap;
        let room = (area.h - gap_y * (rows - 1) as f32) / rows as f32;
        Self {
            area,
            cols,
            rows,
            row_h: room.min(max_h.max(space.tap)),
            gap_x: space.gap,
            gap_y,
        }
    }

    fn height(&self) -> f32 {
        self.rows as f32 * self.row_h + (self.rows - 1) as f32 * self.gap_y
    }

    /// Moves the grid to the vertical middle of its area.
    fn centred(mut self) -> Self {
        self.area.y += ((self.area.h - self.height()) * 0.5).max(0.0);
        self
    }

    fn cell(&self, index: usize) -> UiRect {
        let w = (self.area.w - self.gap_x * (self.cols - 1) as f32) / self.cols as f32;
        let (col, row) = (index / self.rows, index % self.rows);
        UiRect::new(
            self.area.x + col as f32 * (w + self.gap_x),
            self.area.y + row as f32 * (self.row_h + self.gap_y),
            w,
            self.row_h,
        )
    }
}

/// A centred column no wider than `max_w` inside `area`.
fn narrowed(area: UiRect, max_w: f32) -> UiRect {
    let w = area.w.min(max_w);
    UiRect::new(area.x + (area.w - w) * 0.5, area.y, w, area.h)
}

fn widget(rect: UiRect, label: Label, size: u16, role: Role, activation: Activation) -> Widget {
    Widget {
        rect,
        label,
        value: None,
        size,
        role,
        enabled: true,
        starts_play: false,
        adjust: false,
        activation,
        sides: None,
        content: Content::Plain,
    }
}

fn text(label: Label, x: f32, y: f32, size: u16, align: Align, tone: Tone, max_w: f32) -> TextItem {
    TextItem {
        label,
        x,
        y,
        size,
        align,
        tone,
        max_w,
        lines: 1,
    }
}

/// Title (and optional second line) of a page.
fn header(layout: &mut PageLayout, space: &Space, title: Label, sub: Option<Label>) {
    let (title_y, sub_y, size, sub_size) = if space.desktop() {
        (PAGE_TITLE_Y, SUBTITLE_Y, SIZE_PAGE_TITLE, SIZE_SMALL)
    } else {
        (
            COMPACT_TITLE_Y,
            COMPACT_SUBTITLE_Y,
            SIZE_SUBTITLE,
            SIZE_CONTROLS,
        )
    };
    let x = space.center_x();
    layout.texts.push(text(
        title,
        x,
        title_y,
        size,
        Align::Center,
        Tone::Accent,
        space.header_w(),
    ));
    if let Some(sub) = sub {
        let mut item = text(
            sub,
            x,
            sub_y,
            sub_size,
            Align::Center,
            Tone::Primary,
            space.header_w(),
        );
        // A narrow header wraps the sentence instead of cutting it.
        if space.portrait() {
            item.lines = 2;
            item.y += f32::from(sub_size) * SUBTITLE_WRAP_DROP;
        }
        layout.texts.push(item);
    }
}

fn desktop_panel(layout: &mut PageLayout, space: &Space) {
    if space.desktop() {
        layout.panel = Some(UiRect::new(PANEL_X, PANEL_Y, PANEL_W, PANEL_H));
    }
}

pub(super) fn build(layout: &mut PageLayout, model: &MenuModel, list_page: usize) {
    let space = Space::new(model);
    match layout.page {
        PageId::Home => build_home(layout, &space, model),
        PageId::Pause => build_pause(layout, &space),
        PageId::Chapters => build_chapters(layout, &space, model, list_page),
        PageId::Sectors(world) => build_sectors(layout, &space, model, world, list_page),
        PageId::Options => build_options(layout, &space, model),
        PageId::Controls => build_controls(layout, &space, model),
        PageId::Satisfaction => build_satisfaction(layout, &space, model, list_page),
        PageId::Library => build_library(layout, &space, model, list_page),
        PageId::Achievements => build_achievements(layout, &space, model),
        PageId::Shared => build_shared(layout, &space, model),
        PageId::Daily => build_daily(layout, &space, model),
    }
}

// ---- Home --------------------------------------------------------------------------------------

/// The line under the daily entry: a player without a streak is invited, not told "0".
fn daily_line_key(done_today: bool, streak: u32) -> &'static str {
    match (done_today, streak) {
        (true, _) => "menu.home.daily.done",
        (false, 0) => "menu.home.daily.play_today",
        (false, _) => "menu.home.daily.streak",
    }
}

/// The actions of the Home page, the primary one excluded.
fn home_entries(model: &MenuModel) -> Vec<(Label, Option<Label>, Activation)> {
    let entry = |key, activation| (Label::Key(key), None, activation);
    let mut entries = vec![entry(
        "menu.home.button.campaign",
        Activation::Navigate(PageId::Chapters),
    )];
    if let Some(daily) = &model.daily {
        let key = daily_line_key(daily.done_today, daily.streak);
        entries.push((
            Label::Key("menu.home.button.daily"),
            Some(Label::Template {
                key,
                args: vec![("count", daily.streak.to_string())],
            }),
            Activation::Emit(MenuAction::StartDaily),
        ));
    }
    entries.push(entry(
        "menu.home.button.satisfaction",
        Activation::Navigate(PageId::Satisfaction),
    ));
    // Without a keyboard there is no editor, but saved levels can still be played.
    if model.editor_available || !model.library.is_empty() {
        entries.push(entry(
            "menu.home.button.library",
            Activation::Navigate(PageId::Library),
        ));
    }
    entries.push(entry(
        "menu.home.button.options",
        Activation::Navigate(PageId::Options),
    ));
    if model.quit_supported {
        entries.push(entry(
            "menu.home.button.quit",
            Activation::Emit(MenuAction::QuitApp),
        ));
    }
    entries
}

fn primary_widget(model: &MenuModel, rect: UiRect) -> Option<Widget> {
    let target = model.continue_target.as_ref()?;
    let key = if target.fresh && !target.resumes_live_run {
        "menu.home.button.play"
    } else {
        "menu.home.button.continue"
    };
    let mut w = widget(
        rect,
        Label::Key(key),
        SIZE_PAGE_TITLE - 8,
        Role::Extra,
        Activation::Emit(MenuAction::Continue),
    );
    w.content = Content::Primary(target.label.clone());
    w.starts_play = true;
    Some(w)
}

fn push_entry(layout: &mut PageLayout, rect: UiRect, entry: (Label, Option<Label>, Activation)) {
    let (label, value, activation) = entry;
    let mut w = widget(rect, label, SIZE_BUTTON, Role::Extra, activation);
    w.value = value;
    w.starts_play = activation == Activation::Emit(MenuAction::StartDaily);
    layout.widgets.push(w);
}

fn logo(layout: &mut PageLayout, x: f32, title_y: f32, tagline_y: f32, max_w: f32) {
    layout.texts.push(text(
        Label::Key("app.title"),
        x,
        title_y,
        SIZE_HOME_TITLE,
        Align::Center,
        Tone::Accent,
        max_w,
    ));
    layout.texts.push(text(
        Label::Key("app.subtitle"),
        x,
        tagline_y,
        SIZE_SMALL,
        Align::Center,
        Tone::Primary,
        max_w,
    ));
}

fn build_home(layout: &mut PageLayout, space: &Space, model: &MenuModel) {
    match space.profile {
        CanvasProfile::Desktop => home_desktop(layout, space, model),
        CanvasProfile::CompactLandscape => home_landscape(layout, space, model),
        CanvasProfile::CompactPortrait => home_portrait(layout, space, model),
    }
}

fn home_desktop(layout: &mut PageLayout, space: &Space, model: &MenuModel) {
    const LOGO_H: f32 = 170.0;
    const PRIMARY_H: f32 = 112.0;
    const HOME_GAP: f32 = 10.0;
    const HOME_ROW_H: f32 = 66.0;
    let entries = home_entries(model);
    let primary_h = if model.continue_target.is_some() {
        PRIMARY_H + HOME_GAP
    } else {
        0.0
    };
    let rows_h = entries.len() as f32 * (HOME_ROW_H + HOME_GAP) - HOME_GAP;
    let strip_h = strip_height(model, space, STRIP_H);
    let top = ((space.h - (LOGO_H + primary_h + rows_h + HOME_GAP + strip_h)) * 0.5).max(0.0);
    logo(
        layout,
        HOME_LEFT_X + HOME_LEFT_W * 0.5,
        top + 90.0,
        top + 138.0,
        HOME_LEFT_W,
    );
    let mut y = top + LOGO_H;
    if let Some(w) = primary_widget(model, UiRect::new(HOME_LEFT_X, y, HOME_LEFT_W, PRIMARY_H)) {
        layout.widgets.push(w);
        y += primary_h;
    }
    for entry in entries {
        push_entry(
            layout,
            UiRect::new(HOME_LEFT_X, y, HOME_LEFT_W, HOME_ROW_H),
            entry,
        );
        y += HOME_ROW_H + HOME_GAP;
    }
    let area = UiRect::new(HOME_LEFT_X, y, HOME_LEFT_W, strip_h);
    progress_strip(layout, space, model, area, Some(STRIP_BUTTON_W));
}

/// Places the Home entries column by column in `area`.
fn push_grid_entries(
    layout: &mut PageLayout,
    space: &Space,
    area: UiRect,
    entries: Vec<(Label, Option<Label>, Activation)>,
    cols: usize,
    row_h: f32,
) {
    let grid = Grid::new(space, area, entries.len(), cols, row_h);
    let rows = grid.rows;
    let odd = cols == 2 && entries.len() % 2 == 1;
    for (i, entry) in entries.into_iter().enumerate() {
        let mut rect = grid.cell(i);
        // An odd entry ends the first column; it takes the empty cell beside it too.
        if odd && i + 1 == rows {
            rect.w = area.w;
        }
        push_entry(layout, rect, entry);
        // Half a column: a smaller size lets a label and its value stack.
        if let Some(w) = layout
            .widgets
            .last_mut()
            .filter(|w| cols == 2 && w.value.is_some())
        {
            w.size = SIZE_SMALL;
        }
    }
}

fn home_landscape(layout: &mut PageLayout, space: &Space, model: &MenuModel) {
    const LOGO_H: f32 = 112.0;
    const PRIMARY_H: f32 = 86.0;
    const ENTRY_H: f32 = 64.0;
    let gap = space.gap;
    let left_w = space.w * LANDSCAPE_LEFT_SHARE - MARGIN;
    let entries = home_entries(model);
    let rows = entries.len().div_ceil(2);
    let primary_h = if model.continue_target.is_some() {
        PRIMARY_H.max(space.tap)
    } else {
        0.0
    };
    let primary_step = if primary_h > 0.0 {
        primary_h + gap
    } else {
        0.0
    };
    let room = space.h - 2.0 * MARGIN - LOGO_H - primary_step - gap * (rows - 1) as f32;
    let row_h = (room / rows as f32).min(ENTRY_H.max(space.tap));
    let block = LOGO_H + primary_step + rows as f32 * (row_h + gap) - gap;
    let top = ((space.h - block) * 0.5).max(0.0);
    logo(
        layout,
        MARGIN + left_w * 0.5,
        top + 74.0,
        top + 102.0,
        left_w,
    );
    let mut y = top + LOGO_H;
    if let Some(w) = primary_widget(model, UiRect::new(MARGIN, y, left_w, primary_h)) {
        layout.widgets.push(w);
        y += primary_step;
    }
    let area = UiRect::new(MARGIN, y, left_w, rows as f32 * (row_h + gap) - gap);
    push_grid_entries(layout, space, area, entries, 2, row_h);

    let strip_w = (space.w - MARGIN - (MARGIN + left_w + gap)).min(LANDSCAPE_STRIP_W);
    let button_h = if model.achievements.is_empty() {
        0.0
    } else {
        stacked_button_h(space) + gap
    };
    let strip_h = strip_height(model, space, STRIP_H.max(space.tap + 2.0 * gap)) + button_h;
    let area = UiRect::new(
        space.w - MARGIN - strip_w,
        space.h - MARGIN - strip_h,
        strip_w,
        strip_h,
    );
    progress_strip(layout, space, model, area, None);
}

fn home_portrait(layout: &mut PageLayout, space: &Space, model: &MenuModel) {
    const LOGO_H: f32 = 156.0;
    const PRIMARY_H: f32 = 108.0;
    const ENTRY_H: f32 = 82.0;
    let gap = space.gap;
    let column = narrowed(space.content, COMPACT_COLUMN_MAX_W);
    let entries = home_entries(model);
    let strip_h = strip_height(model, space, STRIP_H.max(space.tap + 2.0 * gap));
    let primary_h = if model.continue_target.is_some() {
        PRIMARY_H.max(space.tap)
    } else {
        0.0
    };
    let primary_step = if primary_h > 0.0 {
        primary_h + gap
    } else {
        0.0
    };
    let room = space.h - MARGIN - LOGO_H - strip_h - gap - primary_step;
    // A short window sets the entries two by two rather than below the tap size.
    let cols = if rows_that_fit(space, room) < entries.len() {
        2
    } else {
        1
    };
    let rows = entries.len().div_ceil(cols);
    let row_h = ((room - gap * (rows - 1) as f32) / rows as f32).min(ENTRY_H.max(space.tap));
    let block = LOGO_H + strip_h + gap + primary_step + rows as f32 * (row_h + gap) - gap;
    let top = ((space.h - block) * 0.4).max(0.0);
    logo(layout, space.w * 0.5, top + 100.0, top + 136.0, column.w);
    let mut y = top + LOGO_H;
    progress_strip(
        layout,
        space,
        model,
        UiRect::new(column.x, y, column.w, strip_h),
        Some(STRIP_BUTTON_W),
    );
    y += strip_h + gap;
    if let Some(w) = primary_widget(model, UiRect::new(column.x, y, column.w, primary_h)) {
        layout.widgets.push(w);
        y += primary_step;
    }
    let area = UiRect::new(column.x, y, column.w, rows as f32 * (row_h + gap) - gap);
    push_grid_entries(layout, space, area, entries, cols, row_h);
    // Keyboard order follows the screen, but the achievements entry of the strip comes last so
    // that the first widget stays the primary action.
    if let Some(i) = layout
        .widgets
        .iter()
        .position(|w| w.activation == Activation::Navigate(PageId::Achievements))
    {
        let w = layout.widgets.remove(i);
        layout.widgets.push(w);
    }
}

// ---- Progress strip ----------------------------------------------------------------------------

fn high_score_label(model: &MenuModel) -> Label {
    Label::Template {
        key: "menu.best_score",
        args: vec![(
            "score",
            format!("{:0width$}", model.high_score, width = HIGH_SCORE_DIGITS),
        )],
    }
}

fn medal_total_label(model: &MenuModel) -> Label {
    Label::Template {
        key: "medals.total",
        args: vec![
            ("won", model.progress.medals_won().to_string()),
            ("total", model.progress.medals_available.to_string()),
        ],
    }
}

const KINDS: [MedalKind; 3] = [MedalKind::Cleared, MedalKind::Flawless, MedalKind::Fast];
const BAR_H: f32 = 10.0;

/// The three medal pips with their counts, in three equal cells of `area`.
fn medal_counts(layout: &mut PageLayout, model: &MenuModel, area: UiRect, pip: f32, size: u16) {
    let cell = area.w / KINDS.len() as f32;
    let counts = [
        model.progress.cleared,
        model.progress.flawless,
        model.progress.fast,
    ];
    for (i, (kind, count)) in KINDS.into_iter().zip(counts).enumerate() {
        let x = area.x + i as f32 * cell;
        let cy = area.y + area.h * 0.5;
        layout.decor.push(Decor::Pip {
            cx: x + pip * 0.5,
            cy,
            size: pip,
            kind,
            earned: true,
        });
        layout.texts.push(text(
            Label::Text(count.to_string()),
            x + pip + 10.0,
            cy + size as f32 * 0.35,
            size,
            Align::Left,
            Tone::Primary,
            cell - pip - 16.0,
        ));
    }
}

fn achievements_widget(model: &MenuModel, rect: UiRect, size: u16) -> Widget {
    let won = model.achievements.iter().filter(|a| a.earned()).count();
    let mut w = widget(
        rect,
        Label::Key("achievements.title"),
        size,
        Role::Extra,
        Activation::Navigate(PageId::Achievements),
    );
    w.value = Some(Label::Text(format!("{won}/{}", model.achievements.len())));
    w
}

/// Height of an achievements button set under the lines of a narrow strip.
fn stacked_button_h(space: &Space) -> f32 {
    space.tap.max(52.0)
}

/// Height of a progress strip whose medal lines take `lines_h`.
fn strip_height(model: &MenuModel, space: &Space, lines_h: f32) -> f32 {
    match model.progress.next_trail {
        Some(_) if splits_trail_line(space) => lines_h + STRIP_TRAIL_H + STRIP_TRAIL_LINE_H,
        Some(_) => lines_h + STRIP_TRAIL_H,
        None => lines_h,
    }
}

/// A landscape strip is half of a low canvas wide: the next trail and its medal count take a line
/// each.
fn splits_trail_line(space: &Space) -> bool {
    space.profile == CanvasProfile::CompactLandscape
}

fn progress_strip(
    layout: &mut PageLayout,
    space: &Space,
    model: &MenuModel,
    area: UiRect,
    side_button_w: Option<f32>,
) {
    const PAD: f32 = 18.0;
    layout.decor.push(Decor::Card(area));
    // Without a width to sit beside the lines, the button takes a row under them.
    let has_button = !model.achievements.is_empty();
    let button_w = side_button_w
        .filter(|_| has_button)
        .map_or(0.0, |w| w + PAD);
    let below_h = if has_button && side_button_w.is_none() {
        stacked_button_h(space) + space.gap
    } else {
        0.0
    };
    let x = area.x + PAD;
    let w = area.w - 2.0 * PAD - button_w;
    let trail_h = strip_height(model, space, 0.0);
    let lines_h = area.h - trail_h - below_h;
    let line_h = lines_h / 3.0;
    let at = |row: f32| area.y + line_h * row + line_h * 0.5 + SIZE_CONTROLS as f32 * 0.35;
    if model.progress.medals_available > 0 {
        layout.texts.push(text(
            medal_total_label(model),
            x,
            at(0.0) + 4.0,
            SIZE_SMALL,
            Align::Left,
            Tone::Accent,
            w,
        ));
        medal_counts(
            layout,
            model,
            UiRect::new(x, area.y + line_h, w, line_h),
            26.0,
            SIZE_SMALL,
        );
    }
    layout.texts.push(text(
        high_score_label(model),
        x,
        at(2.0) - 4.0,
        SIZE_CONTROLS,
        Align::Left,
        Tone::Primary,
        area.w - 2.0 * PAD,
    ));
    if let Some(trail) = &model.progress.next_trail {
        let top = area.y + lines_h;
        let inner_w = area.w - 2.0 * PAD;
        let count = vec![
            ("have", trail.have.to_string()),
            ("need", trail.need.to_string()),
        ];
        let name = ("name", trail.name.clone());
        let lines = if splits_trail_line(space) {
            vec![
                ("menu.home.progress.next_trail_name", vec![name]),
                ("menu.home.progress.next_trail_count", count),
            ]
        } else {
            let mut args = vec![name];
            args.extend(count);
            vec![("menu.home.progress.next_trail", args)]
        };
        let mut baseline = top + SIZE_CONTROLS as f32 - STRIP_TRAIL_LINE_H;
        for (key, args) in lines {
            baseline += STRIP_TRAIL_LINE_H;
            layout.texts.push(text(
                Label::Template { key, args },
                x,
                baseline,
                SIZE_CONTROLS,
                Align::Left,
                Tone::Primary,
                inner_w,
            ));
        }
        layout.decor.push(Decor::Bar {
            rect: UiRect::new(x, baseline + 12.0, inner_w, BAR_H),
            frac: trail.have as f32 / trail.need.max(1) as f32,
        });
    }
    if has_button {
        let rect = match side_button_w {
            Some(button) => {
                let h = space.tap.max(72.0);
                UiRect::new(
                    area.x + area.w - PAD - button,
                    // Beside the two medal lines, so that the lines below keep the whole width.
                    area.y + (line_h * 2.0 - h).max(0.0) * 0.5,
                    button,
                    h,
                )
            }
            None => {
                let h = stacked_button_h(space);
                UiRect::new(
                    area.x + PAD,
                    area.y + area.h - h - space.gap,
                    area.w - 2.0 * PAD,
                    h,
                )
            }
        };
        layout
            .widgets
            .push(achievements_widget(model, rect, SIZE_CONTROLS));
    }
}

// ---- Pause and shared level --------------------------------------------------------------------

/// A column of buttons under a header; on the desktop space a panel hugs it.
fn button_stack(
    layout: &mut PageLayout,
    space: &Space,
    title: Label,
    sub: Option<Label>,
    buttons: Vec<(&'static str, Activation, bool)>,
) {
    const STACK_GAP: f32 = 16.0;
    let count = buttons.len() as f32;
    let (x, w, top, h, gap) = if space.desktop() {
        let h = BUTTON_H;
        let block = count * (h + STACK_GAP) - STACK_GAP;
        let panel = UiRect::new(
            (space.w - BUTTON_W - 160.0) * 0.5,
            (space.h - block - 260.0) * 0.5,
            BUTTON_W + 160.0,
            block + 260.0,
        );
        layout.panel = Some(panel);
        (
            (space.w - BUTTON_W) * 0.5,
            BUTTON_W,
            panel.y + 190.0,
            h,
            STACK_GAP,
        )
    } else {
        let column = narrowed(space.content, COMPACT_COLUMN_MAX_W);
        let room = space.h - column.y - MARGIN - space.gap * (count - 1.0);
        let h = (room / count).min(BUTTON_H.max(space.tap));
        let block = count * (h + space.gap) - space.gap;
        let top = ((space.h - block) * 0.5).max(column.y);
        (column.x, column.w, top, h, space.gap)
    };
    let (title_y, sub_y, size) = if space.desktop() {
        (top - 100.0, top - 46.0, SIZE_PAGE_TITLE)
    } else if space.portrait() {
        (top - 70.0, top - 28.0, SIZE_PAGE_TITLE)
    } else {
        (COMPACT_TITLE_Y, COMPACT_SUBTITLE_Y, SIZE_SUBTITLE)
    };
    let max_w = if space.desktop() {
        BUTTON_W
    } else if space.portrait() {
        w
    } else {
        space.header_w()
    };
    layout.texts.push(text(
        title,
        space.w * 0.5,
        title_y,
        size,
        Align::Center,
        Tone::Accent,
        max_w,
    ));
    if let Some(sub) = sub {
        layout.texts.push(text(
            sub,
            space.w * 0.5,
            sub_y,
            SIZE_SMALL,
            Align::Center,
            Tone::Primary,
            max_w,
        ));
    }
    for (i, (key, activation, starts_play)) in buttons.into_iter().enumerate() {
        let mut b = widget(
            UiRect::new(x, top + i as f32 * (h + gap), w, h),
            Label::Key(key),
            SIZE_BUTTON,
            Role::Extra,
            activation,
        );
        b.starts_play = starts_play;
        layout.widgets.push(b);
    }
}

fn build_pause(layout: &mut PageLayout, space: &Space) {
    let buttons = vec![
        (
            "menu.pause.button.resume",
            Activation::Emit(MenuAction::Resume),
            true,
        ),
        (
            "menu.pause.button.restart",
            Activation::Emit(MenuAction::Restart),
            true,
        ),
        (
            "menu.pause.button.options",
            Activation::Navigate(PageId::Options),
            false,
        ),
        (
            "menu.pause.button.quit",
            Activation::Emit(MenuAction::QuitToTitle),
            false,
        ),
    ];
    button_stack(layout, space, Label::Key("menu.pause.title"), None, buttons);
}

/// Distance from the last button to the warning under it.
const SHARED_WARNING_DROP: f32 = 28.0;

fn build_shared(layout: &mut PageLayout, space: &Space, model: &MenuModel) {
    let buttons = vec![
        (
            "menu.shared.button.play",
            Activation::Emit(MenuAction::PlayShared),
            true,
        ),
        (
            "menu.shared.button.save",
            Activation::Emit(MenuAction::SaveShared),
            false,
        ),
        (
            "menu.shared.button.dismiss",
            Activation::Emit(MenuAction::DismissShared),
            false,
        ),
    ];
    let name = model.shared_level.clone().unwrap_or_default();
    button_stack(
        layout,
        space,
        Label::Key("menu.shared.title"),
        Some(Label::Text(name)),
        buttons,
    );
    if model.shared_warns {
        if let Some(last) = layout.widgets.last() {
            let below = last.rect.y + last.rect.h + SHARED_WARNING_DROP;
            let max_w = space.w - 2.0 * MARGIN;
            layout.texts.push(text(
                Label::Key("menu.shared.paused"),
                space.w * 0.5,
                below,
                SIZE_SMALL,
                Align::Center,
                Tone::Primary,
                max_w,
            ));
        }
    }
}

fn build_daily(layout: &mut PageLayout, space: &Space, model: &MenuModel) {
    let mut buttons = vec![("daily.play", Activation::Emit(MenuAction::StartDaily), true)];
    if model.daily_shareable {
        buttons.push((
            "share.button",
            Activation::Emit(MenuAction::ShareDaily),
            false,
        ));
    }
    buttons.push(("menu.common.button.back", Activation::Back, false));
    button_stack(
        layout,
        space,
        Label::Key("daily.title"),
        Some(Label::Text(model.daily_summary.clone())),
        buttons,
    );
}

// ---- Lists -------------------------------------------------------------------------------------

/// Rows of at least the tap size that fit in `height`; the desktop space has no tap size and
/// keeps its full pages.
fn rows_that_fit(space: &Space, height: f32) -> usize {
    if space.tap <= 0.0 {
        return usize::MAX;
    }
    (((height + space.gap) / (space.tap + space.gap)) as usize).max(1)
}

/// Entries of one list page: `most`, or fewer when the room is short.
fn page_size(space: &Space, area: UiRect, cols: usize, most: usize) -> usize {
    rows_that_fit(space, area.h).saturating_mul(cols).min(most)
}

fn set_paging(layout: &mut PageLayout, item_count: usize, page_size: usize, list_page: usize) {
    layout.item_count = item_count;
    layout.page_size = page_size;
    layout.page_count = page_count(item_count, page_size);
    layout.list_page = list_page.min(layout.page_count - 1);
}

fn back_widget(space: &Space) -> Widget {
    let w = if space.desktop() {
        BACK_W
    } else {
        COMPACT_BACK_W
    };
    widget(
        UiRect::new(
            space.center_x() - w * 0.5,
            space.footer_y,
            w,
            space.footer_h,
        ),
        Label::Key("menu.common.button.back"),
        SIZE_BUTTON,
        Role::Back,
        Activation::Back,
    )
}

fn page_button(space: &Space, step: PageStep, enabled: bool) -> Widget {
    let (back_w, w, gap) = if space.desktop() {
        (BACK_W, PAGE_BUTTON_W, PAGE_BUTTON_GAP)
    } else {
        (COMPACT_BACK_W, COMPACT_PAGE_W, space.gap)
    };
    let back_x = space.center_x() - back_w * 0.5;
    let (x, key, role) = match step {
        PageStep::Prev => (
            back_x - gap - w,
            "menu.common.button.prev_page",
            Role::PagePrev,
        ),
        PageStep::Next => (
            back_x + back_w + gap,
            "menu.common.button.next_page",
            Role::PageNext,
        ),
    };
    let mut button = widget(
        UiRect::new(x, space.footer_y, w, space.footer_h),
        Label::Key(key),
        SIZE_BUTTON,
        role,
        Activation::Page(step),
    );
    button.enabled = enabled;
    button
}

fn indicator_label(layout: &PageLayout) -> Label {
    Label::Template {
        key: "menu.sectors.label.page",
        args: vec![
            ("page", (layout.list_page + 1).to_string()),
            ("pages", layout.page_count.to_string()),
        ],
    }
}

/// Adds the Back button and, on a multi-page list, the paging buttons (last, pointer-only) and
/// the page indicator.
fn finish_list_page(layout: &mut PageLayout, space: &Space) {
    layout.widgets.push(back_widget(space));
    if layout.page_count <= 1 {
        return;
    }
    let prev = page_button(space, PageStep::Prev, layout.list_page > 0);
    layout.widgets.push(prev);
    let next = page_button(
        space,
        PageStep::Next,
        layout.list_page + 1 < layout.page_count,
    );
    let next_end = next.rect.x + next.rect.w;
    layout.widgets.push(next);
    let label = indicator_label(layout);
    // Beside the buttons where the footer has room, else at the top left of the header.
    let room = space.w - next_end - MARGIN;
    let item = if space.desktop() {
        text(
            label,
            next_end + INDICATOR_GAP,
            space.footer_y + INDICATOR_DY,
            SIZE_SMALL,
            Align::Left,
            Tone::Primary,
            PAGE_BUTTON_W,
        )
    } else if room >= COMPACT_PAGE_W * 0.5 {
        text(
            label,
            next_end + room * 0.5,
            space.footer_y + space.footer_h * 0.5 + SIZE_SMALL as f32 * 0.35,
            SIZE_SMALL,
            Align::Center,
            Tone::Primary,
            room,
        )
    } else {
        text(
            label,
            MARGIN,
            COMPACT_TITLE_Y,
            SIZE_CONTROLS,
            Align::Left,
            Tone::Dim,
            space.content.y - MARGIN,
        )
    };
    layout.texts.push(item);
}

fn build_chapters(layout: &mut PageLayout, space: &Space, model: &MenuModel, list_page: usize) {
    desktop_panel(layout, space);
    header(layout, space, Label::Key("menu.chapters.title"), None);
    let area = narrowed_list(space);
    let per_page = page_size(space, area, space.columns(), CHAPTERS_PER_PAGE);
    set_paging(layout, model.worlds.len(), per_page, list_page);
    let grid = Grid::new(space, area, per_page, space.columns(), CHAPTER_H).centred();
    layout.column_len = grid.rows;
    for item in layout.item_range() {
        let world = &model.worlds[item];
        let extra = model.world_extras.get(item);
        let title = extra.map_or_else(|| world.name.clone(), |e| e.title.clone());
        let mut w = widget(
            grid.cell(item - layout.list_page * per_page),
            Label::Text(title),
            if space.desktop() {
                SIZE_VALUE
            } else {
                SIZE_SMALL
            },
            Role::Item(item),
            Activation::Navigate(PageId::Sectors(item)),
        );
        w.enabled = world.unlocked;
        w.value = Some(if world.unlocked {
            Label::Template {
                key: "menu.chapters.label.progress",
                args: vec![
                    ("done", world.cleared.to_string()),
                    ("total", world.total.to_string()),
                ],
            }
        } else {
            Label::Key("menu.chapters.label.locked")
        });
        w.content = Content::Chapter(ChapterCard {
            cleared: world.cleared,
            total: world.total,
            medals: extra
                .filter(|e| e.medals_available > 0)
                .map(|e| (e.medals_won, e.medals_available)),
            stripe: world_stripe(item, extra.map_or([0; 4], |e| e.band)),
        });
        layout.widgets.push(w);
    }
    finish_list_page(layout, space);
}

/// The list area: single column lists stay a readable width.
fn narrowed_list(space: &Space) -> UiRect {
    if space.portrait() {
        narrowed(space.content, COMPACT_COLUMN_MAX_W)
    } else {
        space.content
    }
}

fn build_sectors(
    layout: &mut PageLayout,
    space: &Space,
    model: &MenuModel,
    world: usize,
    list_page: usize,
) {
    desktop_panel(layout, space);
    let sectors = model
        .worlds
        .get(world)
        .map(|w| w.sectors.as_slice())
        .unwrap_or(&[]);
    let name = model
        .world_extras
        .get(world)
        .map(|e| e.title.clone())
        .or_else(|| model.worlds.get(world).map(|w| w.name.clone()))
        .unwrap_or_default();
    header(
        layout,
        space,
        Label::Template {
            key: "menu.sectors.title",
            args: vec![("world", name)],
        },
        None,
    );
    let area = narrowed_list(space);
    let per_page = page_size(space, area, space.columns(), SECTORS_PER_PAGE);
    set_paging(layout, sectors.len(), per_page, list_page);
    let grid = Grid::new(space, area, per_page, space.columns(), SECTOR_H).centred();
    layout.column_len = grid.rows;
    for item in layout.item_range() {
        let sector = &sectors[item];
        let extra = model.sector_extras.get(&sector.index);
        let mut w = widget(
            grid.cell(item - layout.list_page * per_page),
            Label::Text(extra.map_or_else(|| sector.label.clone(), |e| e.name.clone())),
            if space.desktop() {
                SIZE_VALUE
            } else {
                SIZE_SMALL
            },
            Role::Item(item),
            Activation::Emit(MenuAction::StartSector(sector.index)),
        );
        w.enabled = sector.unlocked;
        w.starts_play = sector.unlocked;
        if !sector.unlocked {
            w.value = Some(Label::Key("menu.sectors.label.locked"));
        }
        w.content = Content::Sector(SectorCard {
            number: extra.map_or(sector.index + 1, |e| e.number),
            boss: extra.is_some_and(|e| e.boss),
            medals: extra.map_or_else(Medals::default, |e| e.medals),
            best_time: extra.and_then(|e| e.best_time),
        });
        layout.widgets.push(w);
    }
    finish_list_page(layout, space);
}

fn build_satisfaction(layout: &mut PageLayout, space: &Space, model: &MenuModel, list_page: usize) {
    desktop_panel(layout, space);
    header(
        layout,
        space,
        Label::Key("menu.satisfaction.title"),
        Some(Label::Key("menu.satisfaction.label.subtitle")),
    );
    let area = narrowed_list(space);
    let per_page = page_size(space, area, space.columns(), SATISFACTION_PER_PAGE);
    set_paging(layout, model.satisfaction_levels.len(), per_page, list_page);
    let grid = Grid::new(
        space,
        area,
        per_page,
        space.columns(),
        if space.desktop() { CHAPTER_H } else { ROW_H },
    )
    .centred();
    layout.column_len = grid.rows;
    for item in layout.item_range() {
        let mut w = widget(
            grid.cell(item - layout.list_page * per_page),
            Label::Text(model.satisfaction_levels[item].clone()),
            SIZE_BUTTON,
            Role::Item(item),
            Activation::Emit(MenuAction::StartSatisfaction(item)),
        );
        w.starts_play = true;
        layout.widgets.push(w);
    }
    finish_list_page(layout, space);
}

fn build_library(layout: &mut PageLayout, space: &Space, model: &MenuModel, list_page: usize) {
    desktop_panel(layout, space);
    header(
        layout,
        space,
        Label::Key("menu.library.title"),
        Some(Label::Template {
            key: "menu.library.label.count",
            args: vec![
                ("count", model.library.len().to_string()),
                ("max", model.library_max.to_string()),
            ],
        }),
    );
    let cols = space.columns();
    let new_rows = usize::from(model.editor_available);
    let area = narrowed_list(space);
    // The "new level" button takes one of the rows.
    let item_rows = LIBRARY_PER_PAGE
        .div_ceil(cols)
        .min(rows_that_fit(space, area.h).saturating_sub(new_rows).max(1));
    let per_page = item_rows.saturating_mul(cols).min(LIBRARY_PER_PAGE);
    set_paging(layout, model.library.len(), per_page, list_page);
    // One height for the "new level" button and the entries.
    let max_h = if space.desktop() {
        LIBRARY_DESKTOP_ROW_H
    } else {
        ROW_H
    };
    let lines = Grid::new(space, area, item_rows + new_rows, 1, max_h);
    let mut list = area;
    if model.editor_available {
        let button_w = if space.desktop() { BUTTON_W } else { area.w };
        let rect = narrowed(UiRect::new(area.x, area.y, area.w, lines.row_h), button_w);
        layout.widgets.push(widget(
            rect,
            Label::Key("menu.library.button.new"),
            SIZE_BUTTON,
            Role::Extra,
            Activation::Emit(MenuAction::OpenEditor),
        ));
        let used = lines.row_h + space.gap;
        list = UiRect::new(area.x, area.y + used, area.w, area.h - used);
    }
    if model.library.is_empty() {
        let mut empty = text(
            Label::Key("menu.library.label.empty"),
            space.center_x(),
            list.y + list.h * 0.4,
            SIZE_VALUE,
            Align::Center,
            Tone::Dim,
            list.w,
        );
        empty.lines = 2;
        layout.texts.push(empty);
    }
    let grid = Grid {
        row_h: lines.row_h,
        ..Grid::new(space, list, per_page, cols, max_h)
    };
    layout.column_len = grid.rows;
    let delete_w = if space.desktop() {
        DELETE_W_DESKTOP
    } else {
        DELETE_W_COMPACT.max(space.tap)
    };
    let delete_gap = DELETE_GAP.max(space.gap);
    for item in layout.item_range() {
        let entry = &model.library[item];
        let row = grid.cell(item - layout.list_page * per_page);
        let play_rect = UiRect::new(row.x, row.y, row.w - delete_w - delete_gap, row.h);
        let delete_rect = UiRect::new(row.x + row.w - delete_w, row.y, delete_w, row.h);
        let mut play = widget(
            play_rect,
            Label::Text(entry.name.clone()),
            SIZE_VALUE,
            Role::Item(item),
            Activation::Emit(MenuAction::PlayLibrary(entry.id)),
        );
        play.value = Some(Label::Key("menu.library.button.play"));
        play.starts_play = true;
        layout.widgets.push(play);
        layout.widgets.push(widget(
            delete_rect,
            Label::Key("menu.library.button.delete"),
            SIZE_CONTROLS,
            Role::Delete(item),
            Activation::Emit(MenuAction::DeleteLibrary(entry.id)),
        ));
    }
    finish_list_page(layout, space);
}

// ---- Options and controls ----------------------------------------------------------------------

/// Builds the action that sets a volume.
type SetVolume = fn(u8) -> MenuAction;

/// One option line before it is placed.
struct OptionRow {
    key: &'static str,
    value: Option<Label>,
    activation: Activation,
    adjust: bool,
    enabled: bool,
    /// Current volume of a stepped row, with the action that sets it.
    volume: Option<(u8, SetVolume)>,
}

impl OptionRow {
    fn switch(key: &'static str, value: Label, action: MenuAction) -> Self {
        Self {
            key,
            value: Some(value),
            activation: Activation::Emit(action),
            adjust: true,
            enabled: true,
            volume: None,
        }
    }
}

fn on_off(on: bool) -> Label {
    Label::Key(if on {
        "menu.options.value.on"
    } else {
        "menu.options.value.off"
    })
}

fn volume_row(
    key: &'static str,
    volume: Option<u8>,
    on: bool,
    set: SetVolume,
    toggle: MenuAction,
) -> OptionRow {
    let Some(volume) = volume else {
        return OptionRow::switch(key, on_off(on), toggle);
    };
    let value = if volume == 0 {
        on_off(false)
    } else {
        Label::Text(volume.to_string())
    };
    // Activating the row itself steps up and wraps to silence.
    let next = if volume >= VOLUME_MAX {
        0
    } else {
        (volume + VOLUME_STEP).min(VOLUME_MAX)
    };
    OptionRow {
        volume: Some((volume, set)),
        ..OptionRow::switch(key, value, set(next))
    }
}

fn option_rows(model: &MenuModel) -> Vec<OptionRow> {
    let renderer = if model.renderer_auto {
        Label::Key("menu.options.value.auto")
    } else {
        Label::Text(model.renderer_name.clone())
    };
    let mut rows = vec![
        OptionRow::switch(
            "menu.options.label.language",
            Label::Text(model.language.code().to_owned()),
            MenuAction::SetLanguage(model.language.next()),
        ),
        OptionRow::switch(
            "menu.options.label.renderer",
            renderer,
            MenuAction::CycleRenderer,
        ),
        volume_row(
            "menu.options.label.sfx",
            model.sfx_volume,
            model.sfx_on,
            MenuAction::SetSfxVolume,
            MenuAction::ToggleSfx,
        ),
        volume_row(
            "menu.options.label.music",
            model.music_volume,
            model.music_on,
            MenuAction::SetMusicVolume,
            MenuAction::ToggleMusic,
        ),
        OptionRow::switch(
            "menu.options.label.reduce_motion",
            on_off(model.reduce_motion),
            MenuAction::ToggleReduceMotion,
        ),
    ];
    if let Some(trail) = &model.trail {
        rows.push(OptionRow {
            enabled: trail.has_other,
            ..OptionRow::switch(
                "menu.options.label.trail",
                Label::Text(trail.name.clone()),
                MenuAction::CycleTrail,
            )
        });
    }
    rows.push(OptionRow {
        key: "menu.options.button.controls",
        value: None,
        activation: Activation::Navigate(PageId::Controls),
        adjust: false,
        enabled: true,
        volume: None,
    });
    rows
}

/// Cells of the compact options. A portrait window too short for one column lets neighbouring
/// rows without volume buttons share a line, starting from the last ones.
fn compact_option_cells(space: &Space, rows: &[OptionRow]) -> Vec<UiRect> {
    let area = narrowed_list(space);
    let cols = space.columns();
    let mut spare = if cols == 1 {
        rows.len().saturating_sub(rows_that_fit(space, area.h))
    } else {
        0
    };
    // Whether each row shares its line with the one before it.
    let mut joined = vec![false; rows.len()];
    let mut i = rows.len();
    while spare > 0 && i >= 2 {
        if rows[i - 1].volume.is_none() && rows[i - 2].volume.is_none() {
            joined[i - 1] = true;
            spare -= 1;
            i -= 2;
        } else {
            i -= 1;
        }
    }
    let lines = joined.iter().filter(|&&j| !j).count();
    let count = if cols == 1 { lines } else { rows.len() };
    let grid = Grid::new(space, area, count, cols, BUTTON_H).centred();
    if cols > 1 {
        return (0..rows.len()).map(|i| grid.cell(i)).collect();
    }
    let mut cells: Vec<UiRect> = Vec::with_capacity(rows.len());
    let mut line = 0;
    for &join in &joined {
        match cells.last_mut().filter(|_| join) {
            Some(first) => {
                first.w = (first.w - space.gap) * 0.5;
                let second = UiRect::new(first.x + first.w + space.gap, first.y, first.w, first.h);
                cells.push(second);
            }
            None => {
                cells.push(grid.cell(line));
                line += 1;
            }
        }
    }
    cells
}

fn build_options(layout: &mut PageLayout, space: &Space, model: &MenuModel) {
    desktop_panel(layout, space);
    header(layout, space, Label::Key("menu.options.title"), None);
    let rows = option_rows(model);
    let cells: Vec<UiRect> = if space.desktop() {
        let area = narrowed(space.content, 1000.0);
        let grid = Grid {
            row_h: OPTION_H,
            gap_y: OPTION_GAP,
            ..Grid::new(space, area, rows.len(), 1, OPTION_H)
        }
        .centred();
        (0..rows.len()).map(|i| grid.cell(i)).collect()
    } else {
        compact_option_cells(space, &rows)
    };
    let mut steps = Vec::new();
    for (i, row) in rows.into_iter().enumerate() {
        let mut rect: UiRect = cells[i];
        if let Some((volume, set)) = row.volume {
            let side = space.tap.max(rect.h);
            let plus = UiRect::new(rect.x + rect.w - side, rect.y, side, rect.h);
            let minus = UiRect::new(plus.x - space.gap - side, rect.y, side, rect.h);
            rect.w -= 2.0 * (side + space.gap);
            let down = set(volume.saturating_sub(VOLUME_STEP));
            let up = set(volume.saturating_add(VOLUME_STEP).min(VOLUME_MAX));
            for (rect, key, action, enabled) in [
                (minus, "menu.options.button.minus", down, volume > 0),
                (plus, "menu.options.button.plus", up, volume < VOLUME_MAX),
            ] {
                let mut step = widget(
                    rect,
                    Label::Key(key),
                    SIZE_PAGE_TITLE,
                    Role::Step(i),
                    Activation::Emit(action),
                );
                step.enabled = enabled;
                steps.push(step);
            }
        }
        let mut w = widget(
            rect,
            Label::Key(row.key),
            if space.desktop() {
                SIZE_BUTTON
            } else {
                SIZE_SMALL
            },
            Role::Extra,
            row.activation,
        );
        w.value = row.value;
        w.adjust = row.adjust;
        w.enabled = row.enabled;
        w.sides = row.volume.map(|(volume, set)| {
            let side = |next: u8| {
                if next == volume {
                    MenuAction::None
                } else {
                    set(next)
                }
            };
            (
                side(volume.saturating_sub(VOLUME_STEP)),
                side(volume.saturating_add(VOLUME_STEP).min(VOLUME_MAX)),
            )
        });
        layout.widgets.push(w);
    }
    layout.widgets.push(back_widget(space));
    layout.widgets.extend(steps);
}

/// Heading of a group of the desktop controls table and its rows.
struct ControlGroup {
    title: &'static str,
    rows: &'static [ControlRow],
}

struct ControlRow {
    /// Entry of `CONTROLS_KEYS` that the row explains; it is listed only when that one is.
    source: &'static str,
    caps: &'static [Cap],
    action: &'static str,
}

/// A key cap: a localised word, or the name printed on the key in every language.
#[derive(Clone, Copy)]
enum Cap {
    Word(&'static str),
    Name(&'static str),
}

const fn row(source: &'static str, caps: &'static [Cap], action: &'static str) -> ControlRow {
    ControlRow {
        source,
        caps,
        action,
    }
}

const CONTROL_GROUPS: &[ControlGroup] = &[
    ControlGroup {
        title: "menu.controls.group.play",
        rows: &[
            row(
                "controls.launch_hint",
                &[
                    Cap::Word("menu.controls.key.space"),
                    Cap::Word("menu.controls.key.left_click"),
                ],
                "menu.controls.action.launch",
            ),
            row(
                "controls.launch_hint",
                &[
                    Cap::Word("menu.controls.key.shift"),
                    Cap::Word("menu.controls.key.right_click"),
                ],
                "menu.controls.action.vortex",
            ),
            row(
                "controls.pause_hint",
                &[Cap::Name("P"), Cap::Word("menu.controls.key.esc")],
                "menu.controls.action.pause",
            ),
            row(
                "controls.restart_hint",
                &[Cap::Name("R")],
                "menu.controls.action.restart",
            ),
            row(
                "controls.launch_hint",
                &[Cap::Name("Tab")],
                "menu.controls.action.title_menu",
            ),
        ],
    },
    ControlGroup {
        title: "menu.controls.group.display",
        rows: &[
            row(
                "controls.mute_hint",
                &[Cap::Name("M")],
                "menu.controls.action.sounds",
            ),
            row(
                "controls.mute_hint",
                &[Cap::Name("B")],
                "menu.controls.action.music",
            ),
            row(
                "controls.theme_hint",
                &[Cap::Name("F1")],
                "menu.controls.action.theme",
            ),
            row(
                "controls.lang_hint",
                &[Cap::Name("F2")],
                "menu.controls.action.language",
            ),
            row(
                "controls.motion_hint",
                &[Cap::Name("F6")],
                "menu.controls.action.motion",
            ),
        ],
    },
    ControlGroup {
        title: "menu.controls.group.tools",
        rows: &[
            row(
                "controls.editor_hint",
                &[Cap::Name("F4")],
                "menu.controls.action.editor",
            ),
            row(
                "controls.level_hint",
                &[Cap::Name("F3")],
                "menu.controls.action.next_sector",
            ),
        ],
    },
];

const TABLE_LINE_MAX_H: f32 = 46.0;
const TABLE_MAX_W: f32 = 940.0;
const TABLE_GUTTER: f32 = 22.0;
/// Share of the table width given to the key caps.
const CAPS_SHARE: f32 = 0.42;
const CAPS_SHARE_PORTRAIT: f32 = 0.5;
/// Side by side tables: the width of the first one (two caps a row) and the caps share of each.
const SPLIT_FIRST_SHARE: f32 = 0.57;
const SPLIT_CAPS_SHARES: [f32; 2] = [0.56, 0.18];
/// Height of a key cap, as a share of its line.
const CAP_H_SHARE: f32 = 0.84;
/// Extra room above a group heading, in lines.
const GROUP_SPACING: f32 = 0.35;

/// The desktop controls: key caps on the left, the action on the right, by group. A wide and low
/// canvas shows the groups in two tables side by side.
fn controls_table(layout: &mut PageLayout, space: &Space) {
    let listed: Vec<&str> = listed_controls(LEVEL_CHEAT_ENABLED).collect();
    let split = space.profile == CanvasProfile::CompactLandscape;
    let tables: &[&[ControlGroup]] = if split {
        &[CONTROL_GROUPS.split_at(1).0, CONTROL_GROUPS.split_at(1).1]
    } else {
        &[CONTROL_GROUPS]
    };
    let lines = |groups: &[ControlGroup]| -> f32 {
        let rows: usize = groups
            .iter()
            .map(|g| 1 + g.rows.iter().filter(|r| listed.contains(&r.source)).count())
            .sum();
        rows as f32 + GROUP_SPACING * groups.len().saturating_sub(1) as f32
    };
    let area = space.content;
    let tallest = tables.iter().map(|t| lines(t)).fold(1.0, f32::max);
    let line_h = (area.h / tallest).min(TABLE_LINE_MAX_H);
    let size = if line_h >= TABLE_LINE_MAX_H * 0.8 {
        SIZE_CONTROLS
    } else {
        SIZE_SMALL.min(SIZE_CONTROLS)
    };
    // Left edge and width of the slot of a table, and the caps share inside it.
    let slot = |column: usize| -> (f32, f32, f32) {
        let first_w = area.w * SPLIT_FIRST_SHARE;
        match (split, column) {
            (true, 0) => (area.x, first_w, SPLIT_CAPS_SHARES[0]),
            (true, _) => (area.x + first_w, area.w - first_w, SPLIT_CAPS_SHARES[1]),
            (false, _) if space.portrait() => (area.x, area.w, CAPS_SHARE_PORTRAIT),
            (false, _) => (area.x, area.w, CAPS_SHARE),
        }
    };
    let top = area.y + (area.h - line_h * tallest) * 0.5;
    for (column, groups) in tables.iter().enumerate() {
        let (slot_x, slot_w, share) = slot(column);
        let table_w = (slot_w - TABLE_GUTTER).min(TABLE_MAX_W);
        let caps_w = table_w * share;
        let action_w = table_w - caps_w - TABLE_GUTTER;
        let left = slot_x + (slot_w - table_w) * 0.5;
        let right = left + caps_w;
        let action_x = right + TABLE_GUTTER;
        let mut y = top;
        for (i, group) in groups.iter().enumerate() {
            if i > 0 {
                y += line_h * GROUP_SPACING;
            }
            layout.texts.push(text(
                Label::Key(group.title),
                action_x,
                y + line_h * 0.5 + f32::from(size) * 0.35,
                size,
                Align::Left,
                Tone::Accent,
                action_w,
            ));
            y += line_h;
            for entry in group.rows.iter().filter(|r| listed.contains(&r.source)) {
                let cy = y + line_h * 0.5;
                layout.decor.push(Decor::Keys {
                    right,
                    cy,
                    h: line_h * CAP_H_SHARE,
                    max_w: caps_w,
                    size,
                    caps: entry
                        .caps
                        .iter()
                        .map(|cap| match *cap {
                            Cap::Word(key) => Label::Key(key),
                            Cap::Name(name) => Label::Text(name.to_owned()),
                        })
                        .collect(),
                });
                layout.texts.push(text(
                    Label::Key(entry.action),
                    action_x,
                    cy + f32::from(size) * 0.35,
                    size,
                    Align::Left,
                    Tone::Primary,
                    action_w,
                ));
                y += line_h;
            }
        }
    }
}

fn build_controls(layout: &mut PageLayout, space: &Space, model: &MenuModel) {
    const TOUCH_LINE_MAX_H: f32 = 110.0;
    desktop_panel(layout, space);
    header(layout, space, Label::Key("menu.controls.title"), None);
    if model.touch {
        let area = space.content;
        let line_h = (area.h / TOUCH_HELP_KEYS.len() as f32).min(TOUCH_LINE_MAX_H);
        let top = area.y + (area.h - line_h * TOUCH_HELP_KEYS.len() as f32) * 0.5;
        for (i, &key) in TOUCH_HELP_KEYS.iter().enumerate() {
            let mut item = text(
                Label::Key(key),
                space.center_x(),
                top + (i as f32 + 0.5) * line_h + SIZE_CONTROLS as f32 * 0.35,
                SIZE_SMALL,
                Align::Center,
                Tone::Primary,
                area.w,
            );
            item.lines = 2;
            layout.texts.push(item);
        }
    } else {
        controls_table(layout, space);
    }
    layout.widgets.push(back_widget(space));
}

// ---- Achievements ------------------------------------------------------------------------------

fn build_achievements(layout: &mut PageLayout, space: &Space, model: &MenuModel) {
    desktop_panel(layout, space);
    header(layout, space, Label::Key("achievements.title"), None);
    let grid = Grid::new(
        space,
        narrowed_list(space),
        model.achievements.len().max(1),
        space.columns(),
        ACHIEVEMENT_H,
    )
    .centred();
    for (i, row) in model.achievements.iter().enumerate() {
        let card = grid.cell(i);
        layout.decor.push(Decor::Card(card));
        let pad = 18.0;
        let count_w = 90.0;
        let w = card.w - 2.0 * pad;
        let tone = if row.earned() {
            Tone::Accent
        } else {
            Tone::Primary
        };
        layout.texts.push(text(
            Label::Key(row.name_key),
            card.x + pad,
            card.y + card.h * 0.32,
            SIZE_SMALL,
            Align::Left,
            tone,
            w - count_w,
        ));
        layout.texts.push(text(
            Label::Text(format!("{}/{}", row.progress, row.goal)),
            card.x + card.w - pad,
            card.y + card.h * 0.32,
            SIZE_CONTROLS,
            Align::Right,
            tone,
            count_w,
        ));
        layout.texts.push(text(
            Label::Key(row.desc_key),
            card.x + pad,
            card.y + card.h * 0.66,
            SIZE_CONTROLS,
            Align::Left,
            Tone::Dim,
            w,
        ));
        layout.decor.push(Decor::Bar {
            rect: UiRect::new(card.x + pad, card.y + card.h - 14.0, w, 6.0),
            frac: row.progress as f32 / row.goal.max(1) as f32,
        });
    }
    layout.widgets.push(back_widget(space));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_player_without_a_streak_is_invited_to_play_the_daily() {
        assert_eq!(daily_line_key(false, 0), "menu.home.daily.play_today");
        assert_eq!(daily_line_key(false, 2), "menu.home.daily.streak");
        assert_eq!(daily_line_key(true, 1), "menu.home.daily.done");
    }
    use crate::menu::canvas::MenuCanvas;
    use crate::menu::model::{
        AchievementRow, ContinueInfo, DailyInfo, LibraryEntry, NextTrail, SectorRow, TrailInfo,
        WorldRow,
    };
    use crate::menu::render::wrap;
    use crate::menu::widgets::{
        arrange_pill, page_layout, pill_inner_width, PillShape, MENU_FONT_SIZES, PILL_PAD_X,
        PILL_VALUE_GAP,
    };
    use kinetix_core::i18n::I18nCatalog;

    /// Window sizes (CSS pixels) of the compact profiles.
    const WINDOWS: [(f32, f32); 11] = [
        (844.0, 340.0),
        (667.0, 331.0),
        (360.0, 560.0),
        (320.0, 568.0),
        (320.0, 454.0),
        (390.0, 844.0),
        (360.0, 640.0),
        (844.0, 390.0),
        (667.0, 375.0),
        (1024.0, 768.0),
        (768.0, 1024.0),
    ];
    const EPS: f32 = 0.01;

    fn pages() -> [PageId; 11] {
        [
            PageId::Home,
            PageId::Chapters,
            PageId::Sectors(0),
            PageId::Options,
            PageId::Controls,
            PageId::Pause,
            PageId::Satisfaction,
            PageId::Library,
            PageId::Achievements,
            PageId::Shared,
            PageId::Daily,
        ]
    }

    fn full_model() -> MenuModel {
        let mut model = MenuModel::empty();
        model.worlds = (0..9)
            .map(|w| WorldRow {
                name: format!("W{w}"),
                unlocked: true,
                cleared: 3,
                total: 25,
                sectors: (0..25)
                    .map(|i| SectorRow {
                        index: i,
                        label: format!("S{i}"),
                        unlocked: true,
                    })
                    .collect(),
                focus_offset: 0,
            })
            .collect();
        model.satisfaction_levels = vec!["Q".to_owned(); 20];
        model.library = (0..20)
            .map(|id| LibraryEntry {
                id,
                name: format!("L{id}"),
            })
            .collect();
        model.quit_supported = true;
        model.continue_target = Some(ContinueInfo {
            label: "S".to_owned(),
            resumes_live_run: false,
            fresh: false,
        });
        model.daily = Some(DailyInfo {
            name: "D".to_owned(),
            done_today: true,
            streak: 3,
        });
        model.progress.medals_available = 300;
        model.progress.next_trail = Some(NextTrail {
            name: "T".to_owned(),
            have: 1,
            need: 5,
        });
        model.achievements = vec![
            AchievementRow {
                name_key: "achievements.fast.name",
                desc_key: "achievements.fast.desc",
                progress: 1,
                goal: 5,
            };
            6
        ];
        model.trail = Some(TrailInfo {
            name: "T".to_owned(),
            has_other: true,
        });
        model.sfx_volume = Some(50);
        model.music_volume = Some(0);
        model.shared_level = Some("X".to_owned());
        model
    }

    /// Every variant of the data that changes what a page lays out.
    fn models() -> Vec<MenuModel> {
        let full = full_model();
        let mut touch = full.clone();
        touch.touch = true;
        touch.editor_available = false;
        touch.quit_supported = false;
        let mut bare = MenuModel::empty();
        bare.editor_available = false;
        vec![full, touch, bare, MenuModel::empty()]
    }

    fn check(canvas: MenuCanvas, mut model: MenuModel, min_side: f32, min_gap: f32) {
        model.canvas = canvas;
        let size = format!("{}x{}", canvas.w * canvas.unit, canvas.h * canvas.unit);
        for page in pages() {
            for list_page in 0..page_layout(page, &model, 0).page_count {
                let layout = page_layout(page, &model, list_page);
                for (i, a) in layout.widgets.iter().enumerate() {
                    let r = a.rect;
                    let at = format!("{size} {page:?}/{list_page} widget {i} {r:?}");
                    assert!(r.w * canvas.unit >= min_side - EPS, "narrow: {at}");
                    assert!(r.h * canvas.unit >= min_side - EPS, "low: {at}");
                    assert!(r.x >= -EPS && r.x + r.w <= canvas.w + EPS, "out: {at}");
                    assert!(r.y >= -EPS && r.y + r.h <= canvas.h + EPS, "out: {at}");
                    if let Some(f) = canvas.fullscreen_reserve() {
                        let clear = r.x + r.w <= f.x + EPS || r.y >= f.y + f.h - EPS;
                        assert!(clear, "under the fullscreen button: {at}");
                    }
                    for (j, b) in layout.widgets.iter().enumerate().skip(i + 1) {
                        let s = b.rect;
                        let dx = (s.x - r.x - r.w).max(r.x - s.x - s.w);
                        let dy = (s.y - r.y - r.h).max(r.y - s.y - s.h);
                        assert!(
                            dx.max(dy) * canvas.unit >= min_gap - EPS,
                            "too close to widget {j}: {at} and {s:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn compact_widgets_are_thumb_sized_apart_and_on_the_canvas() {
        for (sw, sh) in WINDOWS {
            for model in models() {
                check(
                    MenuCanvas::new(sw, sh, true),
                    model,
                    MIN_TAP_CSS,
                    MIN_GAP_CSS,
                );
            }
        }
    }

    #[test]
    fn desktop_widgets_never_overlap_with_every_entry_shown() {
        for model in models() {
            check(MenuCanvas::default(), model, 1.0, 1.0);
        }
    }

    #[test]
    fn a_touch_library_is_reachable_once_it_holds_a_level() {
        let mut model = MenuModel::empty();
        model.editor_available = false;
        let reaches = |model: &MenuModel| {
            page_layout(PageId::Home, model, 0)
                .widgets
                .iter()
                .any(|w| w.activation == Activation::Navigate(PageId::Library))
        };
        assert!(!reaches(&model));
        model.library.push(LibraryEntry {
            id: 1,
            name: "X".to_owned(),
        });
        assert!(reaches(&model));
        // Only the "new level" button needs the editor.
        let library = page_layout(PageId::Library, &model, 0);
        assert!(library
            .widgets
            .iter()
            .all(|w| w.activation != Activation::Emit(MenuAction::OpenEditor)));
    }

    #[test]
    fn the_entries_that_start_play_say_so() {
        let model = full_model();
        for (page, expected) in [
            (
                PageId::Home,
                vec![MenuAction::Continue, MenuAction::StartDaily],
            ),
            (PageId::Shared, vec![MenuAction::PlayShared]),
        ] {
            let actions: Vec<MenuAction> = page_layout(page, &model, 0)
                .widgets
                .iter()
                .filter(|w| w.starts_play)
                .filter_map(|w| match w.activation {
                    Activation::Emit(a) => Some(a),
                    _ => None,
                })
                .collect();
            assert_eq!(actions, expected, "{page:?}");
        }
    }

    #[test]
    fn every_key_of_a_full_model_exists_in_both_languages() {
        use kinetix_core::i18n::I18nCatalog;
        for raw in [
            include_str!("../../../../assets/locales/en.json"),
            include_str!("../../../../assets/locales/fr.json"),
        ] {
            let catalog = I18nCatalog::from_json_str(raw).unwrap();
            for mut model in models() {
                for (sw, sh) in [(1920.0, 1080.0), (390.0, 844.0), (844.0, 390.0)] {
                    model.canvas = MenuCanvas::new(sw, sh, model.touch);
                    for page in pages() {
                        let layout = page_layout(page, &model, 0);
                        let keys = layout
                            .texts
                            .iter()
                            .filter_map(|t| t.label.key())
                            .chain(layout.widgets.iter().filter_map(|w| w.label.key()))
                            .chain(
                                layout
                                    .widgets
                                    .iter()
                                    .filter_map(|w| w.value.as_ref().and_then(Label::key)),
                            );
                        for key in keys {
                            assert_ne!(catalog.t(key), key, "missing {key}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn every_world_has_its_own_stripe() {
        let worlds: Value = serde_json::from_str(WORLDS_CONFIG).unwrap();
        let stripes = world_stripes();
        assert_eq!(stripes.len(), worlds["worlds"].as_array().unwrap().len());
        for (i, a) in stripes.iter().enumerate() {
            for b in &stripes[i + 1..] {
                assert_ne!(a, b, "world {}", i + 1);
            }
        }
    }

    #[test]
    fn the_controls_table_explains_every_listed_control_in_both_languages() {
        let rows = || CONTROL_GROUPS.iter().flat_map(|g| g.rows.iter());
        for source in listed_controls(true) {
            // The laser line is the launch line while the lasers are on: one row says both.
            let explained = source == "controls.laser_hint" || rows().any(|r| r.source == source);
            assert!(explained, "{source}");
        }
        let words = rows()
            .flat_map(|r| r.caps.iter())
            .filter_map(|cap| match cap {
                Cap::Word(key) => Some(*key),
                Cap::Name(_) => None,
            })
            .chain(rows().map(|r| r.action))
            .chain(CONTROL_GROUPS.iter().map(|g| g.title));
        for raw in [
            include_str!("../../../../assets/locales/en.json"),
            include_str!("../../../../assets/locales/fr.json"),
        ] {
            let catalog: Value = serde_json::from_str(raw).unwrap();
            for key in words.clone() {
                let pointer = format!("/{}", key.replace('.', "/"));
                assert!(
                    catalog.pointer(&pointer).is_some_and(Value::is_string),
                    "{key}"
                );
            }
        }
    }

    /// Sizes of the windows that must show every label of Home whole.
    const HOME_WINDOWS: [(f32, f32); 11] = [
        (390.0, 844.0),
        (360.0, 640.0),
        (360.0, 560.0),
        (320.0, 568.0),
        (320.0, 454.0),
        (844.0, 390.0),
        (844.0, 340.0),
        (667.0, 375.0),
        (667.0, 331.0),
        (1024.0, 768.0),
        (768.0, 1024.0),
    ];

    const FONT: &[u8] = include_bytes!("../../../../assets/fonts/ui_font.ttf");

    /// Every optional entry of Home on or off, by the bits of `mask`.
    fn home_model(mask: u32) -> MenuModel {
        let on = |bit: u32| mask & (1 << bit) != 0;
        let mut model = MenuModel::empty();
        model.editor_available = false;
        model.continue_target = on(0).then(|| ContinueInfo {
            label: "Sector 800 - SINGULARITY THRONE".to_owned(),
            resumes_live_run: false,
            fresh: false,
        });
        model.daily = on(1).then(|| DailyInfo {
            name: "D".to_owned(),
            done_today: on(6),
            streak: 999,
        });
        if on(2) {
            model.library = vec![LibraryEntry {
                id: 0,
                name: "L".to_owned(),
            }];
        }
        model.quit_supported = on(3);
        model.high_score = 9_999_999;
        model.progress.cleared = 800;
        model.progress.flawless = 800;
        model.progress.fast = 800;
        model.progress.medals_available = 2400;
        if on(4) {
            model.achievements = vec![AchievementRow {
                name_key: "achievements.fast.name",
                desc_key: "achievements.fast.desc",
                progress: 50,
                goal: 50,
            }];
        }
        model.progress.next_trail = on(5).then(|| NextTrail {
            name: "COMET".to_owned(),
            have: 2399,
            need: 2400,
        });
        model
    }

    #[test]
    fn no_label_of_home_is_cut() {
        let face = ttf_parser::Face::parse(FONT, 0).unwrap();
        let measure = |text: &str, size: u16| -> f32 {
            let scale = f32::from(size) / f32::from(face.units_per_em());
            text.chars()
                .filter_map(|c| face.glyph_index(c))
                .filter_map(|g| face.glyph_hor_advance(g))
                .map(|a| f32::from(a) * scale)
                .sum()
        };
        let smallest = MENU_FONT_SIZES[0];
        let catalogs = [
            include_str!("../../../../assets/locales/en.json"),
            include_str!("../../../../assets/locales/fr.json"),
        ]
        .map(|raw| I18nCatalog::from_json_str(raw).unwrap());
        let canvases: Vec<MenuCanvas> = HOME_WINDOWS
            .iter()
            .map(|&(w, h)| MenuCanvas::new(w, h, true))
            .chain([MenuCanvas::default()])
            .collect();
        for canvas in canvases {
            for mask in 0..128 {
                let mut model = home_model(mask);
                model.canvas = canvas;
                let layout = page_layout(PageId::Home, &model, 0);
                for i18n in &catalogs {
                    let at = format!("{}x{} mask {mask}", canvas.w, canvas.h);
                    for t in &layout.texts {
                        let text = t.label.resolve(i18n);
                        let size = if t.size == SIZE_HOME_TITLE {
                            t.size
                        } else {
                            smallest
                        };
                        let room = t.max_w * f32::from(t.lines.max(1));
                        assert!(measure(&text, size) <= room, "{at}: {text}");
                    }
                    for w in &layout.widgets {
                        let label = w.label.resolve(i18n);
                        let value = w.value.as_ref().map(|v| v.resolve(i18n));
                        let inner = pill_inner_width(w.rect.w);
                        if let Content::Primary(second) = &w.content {
                            let inner = w.rect.w - 2.0 * PILL_PAD_X;
                            assert!(measure(&label, smallest) <= inner, "{at}: {label}");
                            assert!(measure(second, 22) <= inner, "{at}: {second}");
                            continue;
                        }
                        let (shape, size) = arrange_pill(
                            measure,
                            &label,
                            value.as_deref(),
                            w.size,
                            (w.rect.w, w.rect.h),
                        );
                        let value_w = value.as_deref().map_or(0.0, |v| measure(v, size));
                        let fits = match shape {
                            PillShape::Line => {
                                let gap = value.as_ref().map_or(0.0, |_| PILL_VALUE_GAP);
                                measure(&label, size) + gap + value_w <= inner
                            }
                            PillShape::Stacked => {
                                measure(&label, size) <= inner && value_w <= inner
                            }
                            PillShape::Wrapped => {
                                let lines = wrap(|s| measure(s, size), &label, inner, 2);
                                lines.iter().all(|l| measure(l, size) <= inner)
                                    && lines.join(" ") == label
                            }
                        };
                        assert!(fits, "{at}: {label} {value:?} in {:?}", w.rect);
                    }
                }
            }
        }
    }
}
