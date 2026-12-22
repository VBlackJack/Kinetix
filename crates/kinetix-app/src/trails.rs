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

//! Cosmetic ball trails, unlocked by the total number of medals.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::storage::{
    load_document, open_envelope, save_document, Doc, Envelope, LoadError, NewerVersion, SaveError,
    StoredDocument,
};

/// Trail definitions shipped with the game.
const TRAILS_JSON: &str = include_str!("../../../assets/config/trails.json");
const SELECTION_VERSION: u64 = 1;
const SELECTION_FIELD: &str = "trail";

/// How a trail is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrailStyle {
    /// Continuous fading band.
    Ribbon,
    /// Scattered particles.
    Sparks,
    /// Wide head with a long thinning tail.
    Comet,
    /// Cycling multicolour band.
    Prism,
}

/// One trail.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrailDef {
    /// Stable identifier, stored as the selection.
    pub id: String,
    /// Locale key of the name.
    pub name_key: String,
    /// Total medals needed to unlock it.
    pub required_medals: u32,
    /// RGBA colours along the trail; empty means the theme colour.
    #[serde(default)]
    pub colors: Vec<[u8; 4]>,
    /// Drawing style.
    pub style: TrailStyle,
}

/// The ordered list of trails. The first one is the default and is always unlocked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrailCatalog {
    trails: Vec<TrailDef>,
}

impl TrailCatalog {
    /// Parses a catalog. It must start with a trail requiring no medal and be sorted by
    /// requirement.
    pub fn from_json(raw: &str) -> Option<Self> {
        let catalog: Self = serde_json::from_str(raw).ok()?;
        let free_default = catalog.trails.first()?.required_medals == 0;
        let sorted = catalog
            .trails
            .windows(2)
            .all(|w| w[0].required_medals <= w[1].required_medals);
        (free_default && sorted).then_some(catalog)
    }

    /// The catalog shipped with the game.
    pub fn builtin() -> Self {
        Self::from_json(TRAILS_JSON).expect("Invalid trails.json")
    }

    /// Every trail, in unlock order.
    pub fn all(&self) -> &[TrailDef] {
        &self.trails
    }

    /// Trails available with `total` medals.
    pub fn unlocked(&self, total: u32) -> &[TrailDef] {
        let count = self.trails.partition_point(|t| t.required_medals <= total);
        &self.trails[..count]
    }

    /// The next trail to unlock, if any is left.
    pub fn next_unlock(&self, total: u32) -> Option<&TrailDef> {
        self.trails.get(self.unlocked(total).len())
    }

    /// The trail to draw: the chosen one when it is known and unlocked, else the default.
    pub fn resolve(&self, selection: &TrailSelection, total: u32) -> &TrailDef {
        self.unlocked(total)
            .iter()
            .find(|t| Some(t.id.as_str()) == selection.id.as_deref())
            .unwrap_or(&self.trails[0])
    }
}

/// The player's chosen trail.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TrailSelection {
    /// Identifier of the chosen trail, if one was ever chosen.
    pub id: Option<String>,
}

impl TrailSelection {
    /// Loads the stored selection.
    pub fn load() -> Result<Self, LoadError> {
        load_document()
    }

    /// Writes the selection, replacing the stored one.
    pub fn save(&mut self) -> Result<(), SaveError> {
        save_document(self)
    }
}

impl StoredDocument for TrailSelection {
    const DOC: Doc = Doc::Trail;

    fn from_text(text: &str) -> Result<Self, NewerVersion> {
        match open_envelope(text, SELECTION_VERSION) {
            Envelope::Newer => Err(NewerVersion),
            Envelope::Corrupt => Ok(Self::default()),
            Envelope::Supported(value) => Ok(Self {
                id: value
                    .get(SELECTION_FIELD)
                    .and_then(Value::as_str)
                    .map(str::to_owned),
            }),
        }
    }

    fn to_text(&self) -> String {
        json!({ "v": SELECTION_VERSION, SELECTION_FIELD: self.id }).to_string()
    }

    /// The latest choice wins: only a selection never made takes the stored one.
    fn merge_stored(&mut self, stored: &Self) {
        if self.id.is_none() {
            self.id.clone_from(&stored.id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kinetix_core::i18n::I18nCatalog;

    const EXPECTED_STEPS: [u32; 8] = [0, 5, 20, 50, 100, 200, 400, 800];

    fn pick(id: &str) -> TrailSelection {
        TrailSelection {
            id: Some(id.to_owned()),
        }
    }

    #[test]
    fn builtin_catalog_has_the_expected_steps_and_names() {
        let catalog = TrailCatalog::builtin();
        let steps: Vec<u32> = catalog.all().iter().map(|t| t.required_medals).collect();
        assert_eq!(steps, EXPECTED_STEPS);
        let first = &catalog.all()[0];
        assert!(first.colors.is_empty() && first.style == TrailStyle::Ribbon);
        assert!(catalog.all()[1..].iter().all(|t| !t.colors.is_empty()));
        let ids: std::collections::BTreeSet<_> = catalog.all().iter().map(|t| &t.id).collect();
        assert_eq!(ids.len(), catalog.all().len());
        for raw in [
            include_str!("../../../assets/locales/en.json"),
            include_str!("../../../assets/locales/fr.json"),
        ] {
            let i18n = I18nCatalog::from_json_str(raw).unwrap();
            for trail in catalog.all() {
                assert_ne!(i18n.t(&trail.name_key), trail.name_key);
            }
        }
    }

    #[test]
    fn invalid_catalogs_are_refused() {
        for raw in [
            "",
            r#"{"trails":[]}"#,
            r#"{"trails":[{"id":"a","name_key":"a","required_medals":1,"style":"ribbon"}]}"#,
        ] {
            assert!(TrailCatalog::from_json(raw).is_none(), "{raw}");
        }
    }

    #[test]
    fn unlocks_follow_the_medal_total() {
        let catalog = TrailCatalog::builtin();
        assert_eq!(catalog.unlocked(0).len(), 1);
        assert_eq!(catalog.unlocked(4).len(), 1);
        assert_eq!(catalog.unlocked(5).len(), 2);
        assert_eq!(catalog.next_unlock(5).unwrap().required_medals, 20);
        assert_eq!(catalog.unlocked(800).len(), catalog.all().len());
        assert!(catalog.next_unlock(800).is_none());
    }

    #[test]
    fn unknown_or_locked_choices_fall_back_to_the_default() {
        let catalog = TrailCatalog::builtin();
        let default = &catalog.all()[0];
        let second = &catalog.all()[1];
        assert_eq!(catalog.resolve(&pick(&second.id), 5), second);
        assert_eq!(catalog.resolve(&pick(&second.id), 4), default);
        assert_eq!(catalog.resolve(&pick("nope"), 800), default);
        assert_eq!(catalog.resolve(&TrailSelection::default(), 800), default);
    }

    #[test]
    fn selection_round_trip_and_latest_choice_wins() {
        for selection in [TrailSelection::default(), pick("comet")] {
            assert_eq!(
                TrailSelection::from_text(&selection.to_text()),
                Ok(selection)
            );
        }
        assert_eq!(TrailSelection::from_text(r#"{"v":2}"#), Err(NewerVersion));
        let mut chosen = pick("a");
        chosen.merge_stored(&pick("b"));
        assert_eq!(chosen, pick("a"));
        let mut unset = TrailSelection::default();
        unset.merge_stored(&pick("b"));
        assert_eq!(unset, pick("b"));
    }
}
