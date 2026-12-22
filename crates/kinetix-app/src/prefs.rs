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

//! Choices kept beside the older settings, in a document of their own: the renderer mode and the
//! volume levels.

use kinetix_core::i18n::Language;
use serde_json::{json, Value};

use crate::menu::{MenuAction, VOLUME_MAX};
use crate::storage::{
    load_document, open_envelope, save_document, Doc, Envelope, LoadError, NewerVersion, SaveError,
    StoredDocument,
};

const PREFS_VERSION: u64 = 1;
const AUTO_FIELD: &str = "auto";
const SFX_FIELD: &str = "sfx";
const MUSIC_FIELD: &str = "music";

/// Stored choices; a field is `None` until it was ever chosen.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Prefs {
    /// The renderer follows the world of the sector.
    pub auto_renderer: Option<bool>,
    /// Last audible level of the sound effects, in percent.
    pub sfx_volume: Option<u8>,
    /// Last audible level of the music, in percent.
    pub music_volume: Option<u8>,
}

impl Prefs {
    /// Loads the stored choices.
    pub fn load() -> Result<Self, LoadError> {
        load_document()
    }

    /// Writes the choices.
    pub fn save(&mut self) -> Result<(), SaveError> {
        save_document(self)
    }

    /// Whether the renderer follows the world. Without a stored choice it does for a player who
    /// never picked a renderer (saved theme zero); any other saved theme stays forced.
    pub fn auto_or_migrated(&self, saved_theme: usize) -> bool {
        self.auto_renderer.unwrap_or(saved_theme == 0)
    }
}

/// The level a channel comes back to: a stored one inside 1..=100, else the maximum.
pub fn volume_or_max(stored: Option<u8>) -> u8 {
    stored
        .filter(|&v| v > 0 && v <= VOLUME_MAX)
        .unwrap_or(VOLUME_MAX)
}

/// The next renderer choice as `(auto, forced theme)`: Auto, then every theme in turn, then
/// Auto again. In Auto the last forced theme is kept.
pub fn next_renderer(auto: bool, forced: usize, count: usize) -> (bool, usize) {
    if auto {
        (false, 0)
    } else if forced + 1 < count {
        (false, forced + 1)
    } else {
        (true, forced)
    }
}

/// A change of the settings, which the Options page offers on the title and in pause alike.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Setting {
    Language(Language),
    /// Preview of the next renderer.
    NextRenderer,
    /// The renderer page was left.
    KeepRenderer,
    ToggleSfx,
    ToggleMusic,
    SfxVolume(u8),
    MusicVolume(u8),
    ReduceMotion,
    NextTrail,
}

/// The setting a menu action changes, `None` for every other action. Exhaustive, so that a new
/// action has to be sorted here.
pub fn setting(action: MenuAction) -> Option<Setting> {
    Some(match action {
        MenuAction::SetLanguage(language) => Setting::Language(language),
        MenuAction::CycleRenderer => Setting::NextRenderer,
        MenuAction::PersistRenderer => Setting::KeepRenderer,
        MenuAction::ToggleSfx => Setting::ToggleSfx,
        MenuAction::ToggleMusic => Setting::ToggleMusic,
        MenuAction::SetSfxVolume(volume) => Setting::SfxVolume(volume),
        MenuAction::SetMusicVolume(volume) => Setting::MusicVolume(volume),
        MenuAction::ToggleReduceMotion => Setting::ReduceMotion,
        MenuAction::CycleTrail => Setting::NextTrail,
        MenuAction::None
        | MenuAction::StartSector(_)
        | MenuAction::StartSatisfaction(_)
        | MenuAction::OpenEditor
        | MenuAction::PlayLibrary(_)
        | MenuAction::DeleteLibrary(_)
        | MenuAction::Continue
        | MenuAction::StartDaily
        | MenuAction::ShareDaily
        | MenuAction::PlayShared
        | MenuAction::SaveShared
        | MenuAction::DismissShared
        | MenuAction::Resume
        | MenuAction::Restart
        | MenuAction::QuitToTitle
        | MenuAction::QuitApp => return None,
    })
}

impl StoredDocument for Prefs {
    const DOC: Doc = Doc::Prefs;

    fn from_text(text: &str) -> Result<Self, NewerVersion> {
        let value = match open_envelope(text, PREFS_VERSION) {
            Envelope::Newer => return Err(NewerVersion),
            Envelope::Corrupt => return Ok(Self::default()),
            Envelope::Supported(value) => value,
        };
        let volume = |key: &str| {
            value
                .get(key)
                .and_then(Value::as_u64)
                .and_then(|v| u8::try_from(v).ok())
        };
        Ok(Self {
            auto_renderer: value.get(AUTO_FIELD).and_then(Value::as_bool),
            sfx_volume: volume(SFX_FIELD),
            music_volume: volume(MUSIC_FIELD),
        })
    }

    fn to_text(&self) -> String {
        json!({
            "v": PREFS_VERSION,
            AUTO_FIELD: self.auto_renderer,
            SFX_FIELD: self.sfx_volume,
            MUSIC_FIELD: self.music_volume,
        })
        .to_string()
    }

    /// The latest choice wins: only what was never chosen takes the stored value.
    fn merge_stored(&mut self, stored: &Self) {
        self.auto_renderer = self.auto_renderer.or(stored.auto_renderer);
        self.sfx_volume = self.sfx_volume.or(stored.sfx_volume);
        self.music_volume = self.music_volume.or(stored.music_volume);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menu::{page_layout, Activation, MenuModel, PageId, TrailInfo};

    #[test]
    fn without_a_stored_choice_only_the_default_theme_becomes_auto() {
        let none = Prefs::default();
        assert!(none.auto_or_migrated(0));
        for theme in 1..8 {
            assert!(!none.auto_or_migrated(theme));
        }
        let forced_first = Prefs {
            auto_renderer: Some(false),
            ..none
        };
        assert!(!forced_first.auto_or_migrated(0));
    }

    #[test]
    fn the_renderer_cycle_goes_through_auto_and_every_theme() {
        let mut state = (true, 5);
        let mut seen = Vec::new();
        for _ in 0..4 {
            state = next_renderer(state.0, state.1, 3);
            seen.push(state);
        }
        assert_eq!(seen, [(false, 0), (false, 1), (false, 2), (true, 2)]);
    }

    #[test]
    fn every_action_of_the_options_page_is_a_setting() {
        let mut model = MenuModel::empty();
        model.sfx_volume = Some(50);
        model.music_volume = Some(50);
        model.trail = Some(TrailInfo {
            name: "Ember".to_owned(),
            has_other: true,
        });
        let layout = page_layout(PageId::Options, &model, 0);
        let actions: Vec<MenuAction> = layout
            .widgets
            .iter()
            .filter_map(|widget| match widget.activation {
                Activation::Emit(action) => Some(action),
                _ => None,
            })
            .collect();
        assert!(actions.contains(&MenuAction::CycleTrail), "{actions:?}");
        for action in actions.into_iter().chain([MenuAction::PersistRenderer]) {
            assert!(setting(action).is_some(), "{action:?}");
        }
    }

    #[test]
    fn choices_survive_a_round_trip_and_bad_volumes_fall_back() {
        let prefs = Prefs {
            auto_renderer: Some(true),
            sfx_volume: Some(30),
            music_volume: None,
        };
        assert_eq!(Prefs::from_text(&prefs.to_text()), Ok(prefs));
        assert_eq!(Prefs::from_text("junk"), Ok(Prefs::default()));
        assert_eq!(Prefs::from_text(r#"{"v":2}"#), Err(NewerVersion));
        assert_eq!(volume_or_max(Some(30)), 30);
        for bad in [None, Some(0), Some(200)] {
            assert_eq!(volume_or_max(bad), VOLUME_MAX);
        }
    }
}
