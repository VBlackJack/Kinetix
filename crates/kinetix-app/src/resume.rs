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

//! Which gestures of the page will make the pointer lock wanted (see `RESUME_*` in `tuning.rs`).

use crate::tuning::*;
use crate::AppScreen;
use kinetix_core::physics::SessionStatus;

/// Which menu gestures start play (from the title or the pause menu): a click on the widget
/// under the pointer, and Enter / Space on the focused widget.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct MenuPlay {
    pub(crate) click: bool,
    pub(crate) key: bool,
}

/// Input gestures that will make the pointer lock wanted from the given state (see
/// `lock_wanted` in the main loop); the page uses it to request the lock inside the gesture.
/// `victory_continues` is true when a win goes on to another board: only then does a click or a
/// Space press after the win start play again.
pub(crate) fn resume_mask_for(
    screen: AppScreen,
    status: SessionStatus,
    menu_play: MenuPlay,
    victory_continues: bool,
) -> u32 {
    match screen {
        AppScreen::TitleMenu => {
            let mut base = RESUME_CHEAT_MASK;
            // A click or a key only counts when it would start play from the menu.
            if menu_play.click {
                base |= RESUME_CLICK;
            }
            if menu_play.key {
                base |= RESUME_SPACE | RESUME_ENTER;
            }
            // Tab from the title enters the game and wants the lock when the world is playing.
            if status == SessionStatus::Playing {
                base | RESUME_TAB
            } else {
                base
            }
        }
        AppScreen::Editor => RESUME_F4 | RESUME_CHEAT_MASK,
        AppScreen::InGame => match status {
            SessionStatus::Playing => 0,
            // Escape is never listed: the browser uses it to release the pointer lock. A click
            // or a key only counts when it hits Resume or Restart in the pause menu.
            SessionStatus::Paused => {
                let mut base = RESUME_P | RESUME_R | RESUME_CHEAT_MASK;
                if menu_play.click {
                    base |= RESUME_CLICK;
                }
                if menu_play.key {
                    base |= RESUME_SPACE | RESUME_ENTER;
                }
                base
            }
            SessionStatus::Victory if !victory_continues => RESUME_R | RESUME_CHEAT_MASK,
            SessionStatus::Victory | SessionStatus::GameOver => {
                RESUME_CLICK | RESUME_SPACE | RESUME_R | RESUME_CHEAT_MASK
            }
        },
    }
}

/// Removes the restart bit while one [R] press does not restart yet.
pub(crate) fn mask_restart_confirm(mask: u32, restarts_at_once: bool) -> u32 {
    if restarts_at_once {
        mask
    } else {
        mask & !RESUME_R
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_resume_mask_follows_the_widget_that_would_start_play() {
        let mask = |click, key| {
            resume_mask_for(
                AppScreen::TitleMenu,
                SessionStatus::Paused,
                MenuPlay { click, key },
                true,
            )
        };
        let none = mask(false, false);
        assert_eq!(none, RESUME_CHEAT_MASK);
        let click = mask(true, false);
        assert_ne!(click & RESUME_CLICK, 0);
        assert_eq!(click & (RESUME_SPACE | RESUME_ENTER), 0);
        let key = mask(false, true);
        assert_eq!(key & RESUME_CLICK, 0);
        assert_eq!(
            key & (RESUME_SPACE | RESUME_ENTER),
            RESUME_SPACE | RESUME_ENTER
        );
        assert_eq!(mask(true, true), click | key);
        // Tab from the title only counts while the world is playing, whatever the widget.
        assert_ne!(
            resume_mask_for(
                AppScreen::TitleMenu,
                SessionStatus::Playing,
                MenuPlay::default(),
                true
            ) & RESUME_TAB,
            0
        );
    }

    #[test]
    fn resume_mask_matches_the_inputs_that_start_play() {
        assert_eq!(
            resume_mask_for(
                AppScreen::InGame,
                SessionStatus::Playing,
                MenuPlay::default(),
                true
            ),
            0
        );
        let paused = resume_mask_for(
            AppScreen::InGame,
            SessionStatus::Paused,
            MenuPlay::default(),
            true,
        );
        assert_eq!(paused, RESUME_P | RESUME_R | RESUME_CHEAT_MASK);
        let over = resume_mask_for(
            AppScreen::InGame,
            SessionStatus::GameOver,
            MenuPlay::default(),
            true,
        );
        assert_eq!(
            over,
            resume_mask_for(
                AppScreen::InGame,
                SessionStatus::Victory,
                MenuPlay::default(),
                true
            )
        );
        assert_eq!(over & RESUME_P, 0);
        let click_play = MenuPlay {
            click: true,
            key: false,
        };
        let key_play = MenuPlay {
            click: false,
            key: true,
        };
        assert_ne!(
            resume_mask_for(
                AppScreen::TitleMenu,
                SessionStatus::Playing,
                click_play,
                true
            ) & RESUME_CLICK,
            0
        );
        assert_ne!(
            resume_mask_for(AppScreen::TitleMenu, SessionStatus::Playing, key_play, true)
                & RESUME_TAB,
            0
        );
        assert_eq!(
            resume_mask_for(AppScreen::TitleMenu, SessionStatus::Paused, key_play, true)
                & RESUME_TAB,
            0
        );
        assert_eq!(
            resume_mask_for(
                AppScreen::Editor,
                SessionStatus::Playing,
                MenuPlay::default(),
                true
            ),
            RESUME_F4 | RESUME_CHEAT_MASK
        );
    }

    #[test]
    fn paused_resume_mask_follows_the_pause_widget_and_has_no_escape_bit() {
        let mask = |click, key| {
            resume_mask_for(
                AppScreen::InGame,
                SessionStatus::Paused,
                MenuPlay { click, key },
                true,
            )
        };
        let base = RESUME_P | RESUME_R | RESUME_CHEAT_MASK;
        assert_eq!(mask(false, false), base);
        assert_eq!(mask(true, false), base | RESUME_CLICK);
        assert_eq!(mask(false, true), base | RESUME_SPACE | RESUME_ENTER);
        assert_eq!(
            mask(true, true),
            base | RESUME_CLICK | RESUME_SPACE | RESUME_ENTER
        );
    }

    #[test]
    fn a_victory_that_returns_to_the_title_does_not_ask_for_the_pointer_lock() {
        let mask = |status, continues| {
            resume_mask_for(AppScreen::InGame, status, MenuPlay::default(), continues)
        };
        let to_next = mask(SessionStatus::Victory, true);
        assert_eq!(
            to_next & (RESUME_CLICK | RESUME_SPACE),
            RESUME_CLICK | RESUME_SPACE
        );
        let to_title = mask(SessionStatus::Victory, false);
        assert_eq!(to_title & (RESUME_CLICK | RESUME_SPACE), 0);
        assert_eq!(to_title, RESUME_R | RESUME_CHEAT_MASK);
        // A game over always restarts the board, whatever the source.
        assert_eq!(
            mask(SessionStatus::GameOver, false),
            mask(SessionStatus::GameOver, true)
        );
        assert_ne!(mask(SessionStatus::GameOver, false) & RESUME_CLICK, 0);
    }

    #[test]
    fn the_restart_key_asks_for_no_lock_until_one_press_restarts() {
        let paused = resume_mask_for(
            AppScreen::InGame,
            SessionStatus::Paused,
            MenuPlay::default(),
            true,
        );
        assert_eq!(mask_restart_confirm(paused, false) & RESUME_R, 0);
        assert_eq!(mask_restart_confirm(paused, true), paused);
        assert_eq!(
            mask_restart_confirm(paused, false) | RESUME_R,
            paused,
            "no other bit is touched"
        );
    }
}
