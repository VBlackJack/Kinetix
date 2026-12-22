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

//! Identity of the campaign worlds (`assets/config/worlds.json`): renderer, painted background
//! and boss look of each world.

use kinetix_core::config::ThemeRegistry;
use serde::Deserialize;
use std::sync::OnceLock;

const RAW_WORLDS: &str = include_str!("../../../../assets/config/worlds.json");

/// Shape drawn for the boss of a world.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum BossShape {
    Warden,
    Lattice,
    Anvil,
    Glacier,
    Titan,
    Prism,
    Horizon,
    Invader,
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct WorldDef {
    pub(crate) world: usize,
    /// Theme id of `themes.json`.
    pub(crate) renderer: String,
    /// Painted background file under `art/`.
    pub(crate) background: String,
    /// Boss silhouette used while there is no boss image.
    pub(crate) boss: BossShape,
    /// Boss sprite file under `art/`.
    pub(crate) boss_image: String,
    /// Opacity of the black veil over the background inside the arena.
    pub(crate) dim: f32,
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct Worlds {
    pub(crate) title_background: String,
    pub(crate) title_dim: f32,
    pub(crate) worlds: Vec<WorldDef>,
}

impl Worlds {
    /// Definition of a world; `None` outside the campaign worlds.
    pub(crate) fn get(&self, world: usize) -> Option<&WorldDef> {
        self.worlds.iter().find(|def| def.world == world)
    }
}

/// The embedded world table.
pub(crate) fn worlds() -> &'static Worlds {
    static WORLDS: OnceLock<Worlds> = OnceLock::new();
    WORLDS.get_or_init(|| serde_json::from_str(RAW_WORLDS).expect("Invalid worlds.json"))
}

/// Theme index to draw `world` with: the renderer the player forced, else the renderer of the
/// world, else the first theme.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn theme_for(world: usize, forced: Option<usize>) -> usize {
    static THEME_IDS: OnceLock<Vec<String>> = OnceLock::new();
    let ids = THEME_IDS.get_or_init(|| {
        let registry: ThemeRegistry =
            serde_json::from_str(crate::RAW_THEMES).expect("Invalid themes.json");
        registry.themes.into_iter().map(|theme| theme.id).collect()
    });
    if let Some(forced) = forced {
        return forced % ids.len().max(1);
    }
    worlds()
        .get(world)
        .and_then(|def| ids.iter().position(|id| *id == def.renderer))
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{RAW_LEVELS, RAW_THEMES};
    use kinetix_core::config::LevelPack;
    use std::collections::BTreeSet;

    const WORLD_COUNT: usize = 8;

    #[test]
    fn the_eight_worlds_exist_and_are_distinct() {
        let table = worlds();
        let themes: ThemeRegistry = serde_json::from_str(RAW_THEMES).expect("themes");
        assert_eq!(table.worlds.len(), WORLD_COUNT);
        let ids: Vec<usize> = table.worlds.iter().map(|w| w.world).collect();
        assert_eq!(ids, (1..=WORLD_COUNT).collect::<Vec<_>>());
        let distinct = |values: Vec<String>| values.iter().collect::<BTreeSet<_>>().len();
        let renderers: Vec<String> = table.worlds.iter().map(|w| w.renderer.clone()).collect();
        for renderer in &renderers {
            assert!(
                themes.themes.iter().any(|t| &t.id == renderer),
                "{renderer}"
            );
        }
        assert_eq!(distinct(renderers), WORLD_COUNT);
        let images = table
            .worlds
            .iter()
            .flat_map(|w| [w.background.clone(), w.boss_image.clone()])
            .chain([table.title_background.clone()])
            .collect();
        assert_eq!(distinct(images), 2 * WORLD_COUNT + 1);
        let shapes = table
            .worlds
            .iter()
            .map(|w| format!("{:?}", w.boss))
            .collect();
        assert_eq!(distinct(shapes), WORLD_COUNT);
        for def in &table.worlds {
            assert!((0.0..1.0).contains(&def.dim), "world {}", def.world);
        }
    }

    #[test]
    fn every_campaign_level_belongs_to_a_known_world() {
        let pack: LevelPack = serde_json::from_str(RAW_LEVELS).expect("levels");
        assert!(pack.levels.iter().all(|l| worlds().get(l.world).is_some()));
    }

    #[test]
    fn a_world_has_its_renderer_unless_the_player_forced_one() {
        let themes: ThemeRegistry = serde_json::from_str(RAW_THEMES).expect("themes");
        for def in &worlds().worlds {
            assert_eq!(themes.themes[theme_for(def.world, None)].id, def.renderer);
            assert_eq!(theme_for(def.world, Some(2)), 2);
        }
        assert_eq!(theme_for(99, None), 0);
        assert_eq!(theme_for(1, Some(themes.themes.len() + 1)), 1);
    }
}
