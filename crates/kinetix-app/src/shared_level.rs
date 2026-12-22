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

//! Levels received from someone else: the URL fragment of a share link, and what may be typed in
//! the import field. Both are untrusted: their size is bounded before anything reads them.

use kinetix_core::config::{GameConfig, LevelDef};
use kinetix_core::level_code::{LevelCodeError, LEVEL_CODE_MAX_LEN};
use kinetix_core::physics::GameWorld;

use crate::share_link;

/// Room for the other parameters of a fragment around the percent-encoded level code.
const FRAGMENT_EXTRA_LEN: usize = 64;
/// Longest URL fragment that is read at all: every byte of the code percent-encoded.
pub const MAX_FRAGMENT_LEN: usize = LEVEL_CODE_MAX_LEN * 3 + FRAGMENT_EXTRA_LEN;
/// Room for the address of the page in a pasted link.
const ADDRESS_MAX_LEN: usize = 1024;
/// Longest text the import field may hand over: a whole share link.
pub const MAX_IMPORT_LEN: usize = ADDRESS_MAX_LEN + MAX_FRAGMENT_LEN;
const FRAGMENT_MARK: char = '#';

/// A level waiting for the player to decide.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SharedOffer {
    /// Canonical level code.
    pub code: String,
    /// Bricks of the board.
    pub bricks: usize,
}

fn too_long(len: usize, max: usize) -> LevelCodeError {
    LevelCodeError::TooLong { len, max }
}

/// Checks that the code gives a playable board, without touching the game in progress.
pub fn offer(
    code: String,
    config: &GameConfig,
    levels: &[LevelDef],
) -> Result<SharedOffer, LevelCodeError> {
    let mut probe = GameWorld::new(config.clone(), levels);
    probe.import_level_code(&code)?;
    Ok(SharedOffer {
        bricks: probe.bricks.len(),
        code,
    })
}

/// Reads the fragment of the page address. `None` when it carries no level.
pub fn from_fragment(
    fragment: &str,
    config: &GameConfig,
    levels: &[LevelDef],
) -> Option<Result<SharedOffer, LevelCodeError>> {
    if fragment.len() > MAX_FRAGMENT_LEN {
        return Some(Err(too_long(fragment.len(), MAX_FRAGMENT_LEN)));
    }
    share_link::parse(fragment).map(|code| code.and_then(|code| offer(code, config, levels)))
}

/// The level code of what was typed in the import field: a code, or a whole share link.
pub fn code_from_input(text: &str) -> Result<String, LevelCodeError> {
    if text.len() > MAX_IMPORT_LEN {
        return Err(too_long(text.len(), MAX_IMPORT_LEN));
    }
    match text.find(FRAGMENT_MARK) {
        Some(at) => share_link::parse(&text[at..]).unwrap_or(Err(LevelCodeError::Empty)),
        None => Ok(text.to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kinetix_core::config::LevelPack;

    fn data() -> (GameConfig, LevelPack) {
        (
            serde_json::from_str(include_str!("../../../assets/config/game_config.json"))
                .expect("config"),
            serde_json::from_str(include_str!("../../../assets/config/levels.json"))
                .expect("levels"),
        )
    }

    #[test]
    fn a_shared_link_gives_an_offer_with_its_bricks() {
        let (config, pack) = data();
        let link = share_link::build("https://example.test/kinetix/?x=1", "KTX1:111");
        let at = link.find('#').expect("fragment");
        let offer = from_fragment(&link[at..], &config, &pack.levels)
            .expect("a level")
            .expect("valid");
        assert_eq!(offer.bricks, 3);
        assert_eq!(code_from_input(&link).expect("link"), offer.code);
        assert_eq!(code_from_input("KTX1:111").as_deref(), Ok("KTX1:111"));
    }

    #[test]
    fn untrusted_fragments_never_panic_and_never_give_a_board() {
        let (config, pack) = data();
        let huge = format!("#level={}", "%41".repeat(100_000));
        let garbage = [
            "#level=",
            "#level=%",
            "#level=%ZZ%2",
            "#level=%FF%FE%00",
            "#level=KTX1%3A",
            "#level=KTX1%3A000",
            "#level=%E2%9C%93%F0%9F%8E%AE",
            "#level=<script>alert(1)</script>",
            "#level=KTX9:111",
            "#level=&level=1",
            huge.as_str(),
        ];
        for fragment in garbage {
            assert!(
                matches!(from_fragment(fragment, &config, &pack.levels), Some(Err(_))),
                "{}",
                &fragment[..fragment.len().min(40)]
            );
        }
        for fragment in ["", "#", "#section", "#other=1", "level", "#%%%"] {
            assert_eq!(from_fragment(fragment, &config, &pack.levels), None);
        }
        assert!(code_from_input(&"1".repeat(1_000_000)).is_err());
        assert!(code_from_input("https://example.test/#nothing").is_err());
    }
}
