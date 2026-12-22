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
/// Marks a share link wherever it was copied from.
const LEVEL_MARK: &str = "#level=";
const WEB_SCHEMES: [&str; 2] = ["http://", "https://"];

/// Where the player is when an offer wants to show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    Menus,
    /// A board is on screen, playing, paused or just ended.
    Board,
    Editor,
}

/// How the offer page is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Showing {
    /// "Not now" and "Save" go back to the board on screen.
    pub return_to_board: bool,
    /// Playing the level would end a game or lose a drawn board: the page says so.
    pub warn: bool,
}

/// Whether the offer may show now. It waits over the editor and over an editor test.
/// `resumable` says that a run or a drawn board is kept behind the menus.
pub fn present(place: Place, editor_test: bool, resumable: bool) -> Option<Showing> {
    match place {
        Place::Editor => None,
        Place::Board if editor_test => None,
        Place::Board => Some(Showing {
            return_to_board: true,
            warn: true,
        }),
        Place::Menus => Some(Showing {
            return_to_board: false,
            warn: resumable,
        }),
    }
}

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
    // The mark of a level wins over any `#` before it, such as the number in a title pasted
    // along with the link.
    if let Some(code) = text
        .find(LEVEL_MARK)
        .and_then(|at| share_link::parse(&text[at..]))
    {
        return code;
    }
    // `#` is also the steel cell of a level code, so it alone does not make a link.
    let start = text.trim_start();
    let address = WEB_SCHEMES.iter().any(|scheme| start.starts_with(scheme));
    if !(address || start.starts_with(FRAGMENT_MARK)) {
        return Ok(text.to_owned());
    }
    match text
        .find(FRAGMENT_MARK)
        .and_then(|at| share_link::parse(&text[at..]))
    {
        Some(code) => code,
        None if address => Err(LevelCodeError::Empty),
        // Not a link after all: the importer says what is wrong with it.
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
    fn a_link_pasted_with_a_numbered_title_is_read() {
        let link = share_link::build("https://example.test/kinetix/", "KTX1:1#1");
        assert!(code_from_input(&link).is_ok_and(|code| code.starts_with("KTX1:1#1")));
        for typed in [
            format!("Level #3 {link}"),
            format!("#3: my board {link}"),
            format!("https://example.test/#news {link}"),
        ] {
            assert_eq!(code_from_input(&typed), code_from_input(&link), "{typed}");
        }
    }

    #[test]
    fn a_raw_code_with_any_cell_symbol_goes_to_the_importer_as_typed() {
        for symbol in [
            '0', '1', '2', '3', '4', '5', '6', 'E', '#', 'T', 'G', 'M', 'B', 'R',
        ] {
            let code = format!("KTX1:1{symbol}1");
            assert_eq!(code_from_input(&code).as_deref(), Ok(code.as_str()));
        }
        for code in ["1#1", "KTX1:#1/1#"] {
            assert_eq!(code_from_input(code).as_deref(), Ok(code));
        }
    }

    #[test]
    fn a_board_with_steel_survives_export_and_import() {
        let (config, pack) = data();
        let mut world = GameWorld::new(config.clone(), &pack.levels);
        world.import_level_code("KTX1:1#1/#E#").expect("valid");
        let code = world.export_level_code();
        let link = share_link::build("https://example.test/", &code);
        for typed in [code.clone(), link] {
            let read = code_from_input(&typed).expect("accepted");
            let mut again = GameWorld::new(config.clone(), &pack.levels);
            again.import_level_code(&read).expect("imports");
            assert_eq!(again.export_level_code(), code, "{typed}");
        }
    }

    #[test]
    fn an_offer_waits_over_the_editor_and_remembers_the_board_it_interrupted() {
        assert_eq!(present(Place::Editor, true, true), None);
        assert_eq!(present(Place::Board, true, false), None);
        let over_run = present(Place::Board, false, false).expect("shown");
        assert!(over_run.return_to_board && over_run.warn);
        let kept = present(Place::Menus, false, true).expect("shown");
        assert!(!kept.return_to_board && kept.warn);
        assert!(!present(Place::Menus, false, false).expect("shown").warn);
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
