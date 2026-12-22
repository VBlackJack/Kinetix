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

//! Pointer capture, drift protection, and touch-deck gesture handling.

use crate::tuning::*;
use kinetix_core::physics::SessionStatus;
use macroquad::prelude::*;

/// True once the run is over, won or lost.
pub fn is_end_status(status: SessionStatus) -> bool {
    matches!(status, SessionStatus::Victory | SessionStatus::GameOver)
}

/// Keeps an end screen up for a moment, so an input meant for the ball does not skip it.
#[derive(Debug, Default)]
pub struct EndScreenGate {
    ended_at: Option<f64>,
}

impl EndScreenGate {
    /// Records when the end screen appeared. Call after the world update.
    pub fn observe(&mut self, status: SessionStatus, now_sec: f64) {
        if !is_end_status(status) {
            self.ended_at = None;
        } else if self.ended_at.is_none() {
            self.ended_at = Some(now_sec);
        }
    }

    /// True while no input may leave the end screen.
    pub fn locked(&self, status: SessionStatus, now_sec: f64) -> bool {
        is_end_status(status)
            && self
                .ended_at
                .is_some_and(|at| now_sec - at < END_SCREEN_LOCK_SEC)
    }
}

/// Asks for a second [R] before a live run is thrown away.
#[derive(Debug, Default)]
pub struct RestartConfirm {
    armed_at: Option<f64>,
}

impl RestartConfirm {
    /// Handles an [R] press; true when the board must restart now. An end screen restarts at
    /// once, a live run on the second press.
    pub fn press(&mut self, status: SessionStatus, now_sec: f64) -> bool {
        if self.restarts_at_once(status, now_sec) {
            self.armed_at = None;
            true
        } else {
            self.armed_at = Some(now_sec);
            false
        }
    }

    /// True when the next [R] press restarts.
    pub fn restarts_at_once(&self, status: SessionStatus, now_sec: f64) -> bool {
        is_end_status(status)
            || self
                .armed_at
                .is_some_and(|at| now_sec - at <= RESTART_CONFIRM_SEC)
    }

    pub fn disarm(&mut self) {
        self.armed_at = None;
    }
}

/// The editor paints only from a button pressed inside it, never from the press that opened it.
#[derive(Debug, Default)]
pub struct PaintGate {
    ready: bool,
}

impl PaintGate {
    /// `pressed` is a new press of a paint button this frame; returns true when painting is on.
    pub fn update(&mut self, pressed: bool) -> bool {
        self.ready |= pressed;
        self.ready
    }

    pub fn reset(&mut self) {
        self.ready = false;
    }
}

/// Whether the pointer position may move the paddle this frame. Never on the frame play resumes;
/// after keyboard or touch control, or a resume, only once the pointer really moves.
pub fn pointer_drives_paddle(resumed: bool, held: bool, pointer_moved: bool) -> bool {
    !resumed && (pointer_moved || !held)
}

/// Seeds the virtual cursor X when the grab starts. A session that is already running keeps the
/// paddle where it is (the accumulated raw mouse position has drifted from the window); only a
/// session starting from the menu seeds from the real cursor.
pub fn seed_virtual_cursor_x(
    session_live: bool,
    paddle_screen_x: f32,
    mouse_x: f32,
    min_x: f32,
    max_x: f32,
) -> f32 {
    let source = if session_live {
        paddle_screen_x
    } else {
        mouse_x
    };
    source.clamp(min_x, max_x)
}

/// True when a single-frame raw delta is larger than the whole on-screen arena: the device
/// reports absolute coordinates (remote desktop, VM integration, tablet) and the grab is unusable.
pub fn absolute_input_detected(delta: f32, extent: f32) -> bool {
    delta.abs() > extent
}

/// Moves the virtual cursor X by a raw mouse delta, clamped to the on-screen arena extent.
pub fn advance_virtual_cursor_x(current: f32, delta: f32, min_x: f32, max_x: f32) -> f32 {
    (current + delta).clamp(min_x, max_x)
}

/// Confines the OS cursor to the window on native builds. The web build uses its own pointer
/// lock (see `set_pointer_lock`); macroquad's grab would request a second one there.
pub fn set_native_cursor_grab(grab: bool) {
    #[cfg(all(not(target_arch = "wasm32"), not(test)))]
    set_cursor_grab(grab);
    #[cfg(any(target_arch = "wasm32", test))]
    let _ = grab;
}

/// Tracks native OS cursor capture, swallowing post-grab warps and falling back safely on absolute spikes.
#[derive(Debug, Default)]
pub struct NativeGrabState {
    pub last_mouse_x: f32,
    pub virtual_cursor_x: f32,
    pub grab_session_live: bool,
    pub grab_disabled: bool,
    pub grab_just_engaged: bool,
    pub await_clean_pointer: bool,
    pub last_paddle_screen_x: Option<f32>,
}

impl NativeGrabState {
    /// Resolves the logical screen X controlling the paddle for this frame, plus whether the pointer moved.
    pub fn resolve_pointer_x(
        &mut self,
        mx: f32,
        sw: f32,
        cursor_min_x: f32,
        cursor_max_x: f32,
        native_grab_active: bool,
    ) -> (f32, bool) {
        let (screen_x, moved) = if native_grab_active {
            if self.grab_just_engaged {
                self.grab_just_engaged = false;
                self.last_mouse_x = mx;
                (self.virtual_cursor_x, false)
            } else {
                let delta = (mx - self.last_mouse_x) * NATIVE_RAW_MOUSE_SENSITIVITY;
                self.last_mouse_x = mx;
                if absolute_input_detected(delta, cursor_max_x - cursor_min_x) {
                    self.grab_disabled = true;
                    self.await_clean_pointer = true;
                    set_native_cursor_grab(false);
                    (self.virtual_cursor_x, false)
                } else {
                    self.virtual_cursor_x = advance_virtual_cursor_x(
                        self.virtual_cursor_x,
                        delta,
                        cursor_min_x,
                        cursor_max_x,
                    );
                    let moved = match self.last_paddle_screen_x {
                        Some(prev) => (self.virtual_cursor_x - prev).abs() > POINTER_MOVE_EPSILON,
                        None => true,
                    };
                    (self.virtual_cursor_x, moved)
                }
            }
        } else {
            let clean = mx.is_finite() && mx >= 0.0 && mx <= sw;
            let raw_moved = (mx - self.last_mouse_x).abs() > POINTER_MOVE_EPSILON;
            self.last_mouse_x = mx;
            if self.await_clean_pointer {
                if clean && raw_moved {
                    self.await_clean_pointer = false;
                    (mx, true)
                } else {
                    (self.virtual_cursor_x, false)
                }
            } else {
                (mx, self.last_paddle_screen_x.is_none() || raw_moved)
            }
        };

        self.last_paddle_screen_x = Some(screen_x);
        (screen_x, moved)
    }

    /// Synchronises the virtual cursor after keyboard or touch movement so pointer focus does not snap back.
    pub fn sync_from_paddle(
        &mut self,
        paddle_screen_x: f32,
        min_x: f32,
        max_x: f32,
        last_mouse_x: f32,
    ) {
        let clamped = paddle_screen_x.clamp(min_x, max_x);
        self.virtual_cursor_x = clamped;
        self.last_paddle_screen_x = Some(clamped);
        self.last_mouse_x = last_mouse_x;
    }

    pub fn update_lock_state(
        &mut self,
        lock_wanted: bool,
        last_lock_wanted: &mut bool,
        paddle_screen_x: f32,
        mx: f32,
        cursor_min_x: f32,
        cursor_max_x: f32,
    ) {
        if lock_wanted != *last_lock_wanted {
            crate::audio::set_pointer_lock(lock_wanted);
            show_mouse(!lock_wanted);
            let enable_native = lock_wanted && !self.grab_disabled;
            set_native_cursor_grab(enable_native);
            if lock_wanted {
                self.virtual_cursor_x = seed_virtual_cursor_x(
                    self.grab_session_live,
                    paddle_screen_x,
                    mx,
                    cursor_min_x,
                    cursor_max_x,
                );
                self.grab_session_live = true;
                self.grab_just_engaged = cfg!(not(target_arch = "wasm32")) && enable_native;
                self.last_mouse_x = mx;
                self.last_paddle_screen_x = Some(self.virtual_cursor_x);
            } else {
                self.grab_just_engaged = false;
            }
            *last_lock_wanted = lock_wanted;
        }
    }
}

/// Touch point in logical screen coordinates (CSS pixels on web).
#[derive(Debug, Clone, Copy)]
pub struct LogicalTouch {
    pub id: u64,
    pub phase: TouchPhase,
    pub x: f32,
    pub y: f32,
}

/// Collects macroquad `touches()` converted from physical pixels into logical screen pixels.
pub fn logical_touches() -> Vec<LogicalTouch> {
    let dpi = miniquad::window::dpi_scale().max(f32::EPSILON);
    touches()
        .into_iter()
        .map(|t| LogicalTouch {
            id: t.id,
            phase: t.phase,
            x: t.position.x / dpi,
            y: t.position.y / dpi,
        })
        .collect()
}

/// Interactive touch deck geometry in logical screen pixels.
#[derive(Debug, Clone, Copy)]
pub struct TouchDeckLayout {
    pub deck_rect: Rect,
    pub launch_btn: Rect,
    pub vortex_btn: Rect,
    pub pause_btn: Rect,
}

pub fn touch_deck_layout(sw: f32, sh: f32, arena_bottom_y: f32) -> TouchDeckLayout {
    let bottom_space = (sh - arena_bottom_y - 4.0).max(0.0);
    let inner_w = (sw - TOUCH_UI_PAD * 2.0).max(160.0);

    if bottom_space >= TOUCH_TWO_ROW_MIN_H {
        // Portrait / generous bottom margin: full-width swipe pad above a 3-button action row.
        let btn_h = TOUCH_BTN_H.min(bottom_space * 0.38);
        let btn_y = sh - btn_h - TOUCH_UI_PAD;
        let usable_w = (inner_w - TOUCH_BTN_GAP * 2.0).max(120.0);
        let launch_w = usable_w * 0.40;
        let vortex_w = usable_w * 0.36;
        let pause_w = (usable_w - launch_w - vortex_w).max(48.0);
        let launch_btn = Rect::new(TOUCH_UI_PAD, btn_y, launch_w, btn_h);
        let vortex_btn = Rect::new(
            launch_btn.x + launch_w + TOUCH_BTN_GAP,
            btn_y,
            vortex_w,
            btn_h,
        );
        let pause_btn = Rect::new(
            vortex_btn.x + vortex_w + TOUCH_BTN_GAP,
            btn_y,
            pause_w,
            btn_h,
        );

        let pad_avail = (btn_y - arena_bottom_y - 4.0 - TOUCH_BTN_GAP).max(48.0);
        let pad_h = pad_avail.clamp(56.0, 112.0);
        let deck_rect = Rect::new(TOUCH_UI_PAD, btn_y - TOUCH_BTN_GAP - pad_h, inner_w, pad_h);
        TouchDeckLayout {
            deck_rect,
            launch_btn,
            vortex_btn,
            pause_btn,
        }
    } else {
        // Landscape / compact bottom strip: keep every control strictly below `arena_bottom_y`.
        let row_h = (bottom_space - 8.0).clamp(40.0, 64.0);
        let row_y = (arena_bottom_y + 4.0)
            .max(sh - row_h - 6.0)
            .min((sh - row_h).max(0.0));
        let usable_w = (inner_w - TOUCH_BTN_GAP * 3.0).max(140.0);
        let pause_w = (usable_w * 0.12).clamp(46.0, 72.0);
        let vortex_w = (usable_w * 0.20).clamp(64.0, 128.0);
        let launch_w = (usable_w * 0.22).clamp(72.0, 140.0);
        let pad_w = (usable_w - launch_w - vortex_w - pause_w).max(80.0);

        let deck_rect = Rect::new(TOUCH_UI_PAD, row_y, pad_w, row_h);
        let launch_btn = Rect::new(deck_rect.x + pad_w + TOUCH_BTN_GAP, row_y, launch_w, row_h);
        let vortex_btn = Rect::new(
            launch_btn.x + launch_w + TOUCH_BTN_GAP,
            row_y,
            vortex_w,
            row_h,
        );
        let pause_btn = Rect::new(
            vortex_btn.x + vortex_w + TOUCH_BTN_GAP,
            row_y,
            pause_w,
            row_h,
        );
        TouchDeckLayout {
            deck_rect,
            launch_btn,
            vortex_btn,
            pause_btn,
        }
    }
}

/// Output produced by processing multi-touch deck gestures in a single frame.
#[derive(Debug, Default, Clone, Copy)]
pub struct TouchFrameResult {
    pub paddle_delta_screen_x: f32,
    pub launch_pressed: bool,
    pub vortex_held: bool,
    pub pause_pressed: bool,
    pub touch_paddle_moved: bool,
}

#[derive(Debug, Default)]
pub struct TouchDeckState {
    pub drag_touch_id: Option<u64>,
    pub last_drag_x: f32,
    pub touch_seen: bool,
}

impl TouchDeckState {
    /// Processes the frame when the deck is in use; otherwise forgets the dragging finger, whose
    /// release would go unseen.
    pub fn update_if(
        &mut self,
        active: bool,
        touches: &[LogicalTouch],
        layout: &TouchDeckLayout,
        arena_rect: Rect,
    ) -> TouchFrameResult {
        if !active {
            self.drag_touch_id = None;
            return TouchFrameResult::default();
        }
        self.update(touches, layout, arena_rect)
    }

    pub fn update(
        &mut self,
        touches: &[LogicalTouch],
        layout: &TouchDeckLayout,
        arena_rect: Rect,
    ) -> TouchFrameResult {
        let mut res = TouchFrameResult::default();
        if !touches.is_empty() {
            self.touch_seen = true;
        }
        for &t in touches {
            let pt = vec2(t.x, t.y);
            let in_launch = layout.launch_btn.contains(pt);
            let in_vortex = layout.vortex_btn.contains(pt);
            let in_pause = layout.pause_btn.contains(pt);
            let on_button = in_launch || in_vortex || in_pause;
            match t.phase {
                TouchPhase::Started => {
                    if in_pause {
                        res.pause_pressed = true;
                    } else if in_launch {
                        res.launch_pressed = true;
                    } else if in_vortex {
                        res.vortex_held = true;
                    } else if self.drag_touch_id.is_none()
                        && (layout.deck_rect.contains(pt) || arena_rect.contains(pt))
                    {
                        self.drag_touch_id = Some(t.id);
                        self.last_drag_x = t.x;
                    }
                }
                TouchPhase::Stationary => {
                    if in_vortex {
                        res.vortex_held = true;
                    }
                }
                TouchPhase::Moved => {
                    if in_vortex {
                        res.vortex_held = true;
                    }
                    if self.drag_touch_id == Some(t.id) {
                        let dx = (t.x - self.last_drag_x) * TOUCH_DRAG_GAIN;
                        self.last_drag_x = t.x;
                        if dx.abs() > POINTER_MOVE_EPSILON {
                            res.paddle_delta_screen_x += dx;
                            res.touch_paddle_moved = true;
                        }
                    } else if self.drag_touch_id.is_none() && !on_button {
                        self.drag_touch_id = Some(t.id);
                        self.last_drag_x = t.x;
                    }
                }
                TouchPhase::Ended | TouchPhase::Cancelled => {
                    if self.drag_touch_id == Some(t.id) {
                        self.drag_touch_id = None;
                    }
                }
            }
        }
        res
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_grab_swallows_initial_engage_delta_and_holds_virtual_x_on_absolute_spike() {
        let mut grab = NativeGrabState {
            virtual_cursor_x: 500.0,
            grab_just_engaged: true,
            last_mouse_x: 200.0,
            ..Default::default()
        };

        let (x0, _) = grab.resolve_pointer_x(1920.0, 1280.0, 0.0, 1280.0, true);
        assert_eq!(x0, 500.0);
        assert!(!grab.grab_just_engaged);

        let (x1, moved1) = grab.resolve_pointer_x(1930.0, 1280.0, 0.0, 1280.0, true);
        assert_eq!(x1, 510.0);
        assert!(moved1);

        let (x2, _) = grab.resolve_pointer_x(10000.0, 1280.0, 0.0, 1280.0, true);
        assert_eq!(x2, 510.0);
        assert!(grab.grab_disabled);
        assert!(grab.await_clean_pointer);

        let (x3, _) = grab.resolve_pointer_x(10000.0, 1280.0, 0.0, 1280.0, false);
        assert_eq!(x3, 510.0);

        let (x4, moved4) = grab.resolve_pointer_x(640.0, 1280.0, 0.0, 1280.0, false);
        assert_eq!(x4, 640.0);
        assert!(moved4);
        assert!(!grab.await_clean_pointer);
    }

    #[test]
    fn pointer_moved_flag_is_false_when_cursor_is_stationary() {
        let mut grab = NativeGrabState::default();
        let (x1, moved1) = grab.resolve_pointer_x(600.0, 1920.0, 0.0, 1920.0, false);
        assert_eq!(x1, 600.0);
        assert!(moved1);
        let (x2, moved2) = grab.resolve_pointer_x(600.0, 1920.0, 0.0, 1920.0, false);
        assert_eq!(x2, 600.0);
        assert!(!moved2);
    }

    #[test]
    fn touch_deck_supports_relative_drag_and_multitouch_buttons() {
        let layout = touch_deck_layout(390.0, 844.0, 520.0);
        let arena = Rect::new(0.0, 300.0, 390.0, 220.0);
        let mut state = TouchDeckState::default();

        let start = [LogicalTouch {
            id: 1,
            phase: TouchPhase::Started,
            x: layout.deck_rect.x + 20.0,
            y: layout.deck_rect.y + 20.0,
        }];
        let r1 = state.update(&start, &layout, arena);
        assert!(!r1.touch_paddle_moved);
        assert!(state.touch_seen);

        let swipe_and_tap = [
            LogicalTouch {
                id: 1,
                phase: TouchPhase::Moved,
                x: layout.deck_rect.x + 60.0,
                y: layout.deck_rect.y + 20.0,
            },
            LogicalTouch {
                id: 2,
                phase: TouchPhase::Started,
                x: layout.launch_btn.x + 10.0,
                y: layout.launch_btn.y + 10.0,
            },
            LogicalTouch {
                id: 3,
                phase: TouchPhase::Stationary,
                x: layout.vortex_btn.x + 10.0,
                y: layout.vortex_btn.y + 10.0,
            },
        ];
        let r2 = state.update(&swipe_and_tap, &layout, arena);
        assert!(r2.touch_paddle_moved);
        assert!((r2.paddle_delta_screen_x - 40.0 * TOUCH_DRAG_GAIN).abs() < 0.01);
        assert!(r2.launch_pressed);
        assert!(r2.vortex_held);
    }

    #[test]
    fn an_inactive_touch_deck_forgets_the_dragging_finger() {
        let layout = touch_deck_layout(390.0, 844.0, 520.0);
        let arena = Rect::new(0.0, 300.0, 390.0, 220.0);
        let mut state = TouchDeckState {
            drag_touch_id: Some(7),
            ..Default::default()
        };
        state.update_if(false, &[], &layout, arena);
        assert_eq!(state.drag_touch_id, None);
    }

    #[test]
    fn an_end_screen_is_locked_for_a_moment() {
        let mut gate = EndScreenGate::default();
        gate.observe(SessionStatus::Playing, 1.0);
        assert!(!gate.locked(SessionStatus::Playing, 1.0));
        gate.observe(SessionStatus::Victory, 10.0);
        gate.observe(SessionStatus::Victory, 10.4);
        assert!(gate.locked(SessionStatus::Victory, 10.4));
        assert!(!gate.locked(SessionStatus::Victory, 10.0 + END_SCREEN_LOCK_SEC));
        gate.observe(SessionStatus::Playing, 11.0);
        gate.observe(SessionStatus::GameOver, 12.0);
        assert!(gate.locked(SessionStatus::GameOver, 12.1));
    }

    #[test]
    fn a_live_run_restarts_on_the_second_press_only() {
        for status in [SessionStatus::Playing, SessionStatus::Paused] {
            let mut confirm = RestartConfirm::default();
            assert!(!confirm.press(status, 5.0));
            assert!(confirm.restarts_at_once(status, 6.0));
            assert!(confirm.press(status, 6.0));
            assert!(!confirm.press(status, 6.1), "confirmed once only");
            assert!(
                !confirm.press(status, 6.2 + RESTART_CONFIRM_SEC),
                "too late"
            );
            confirm.disarm();
            assert!(!confirm.restarts_at_once(status, 8.3));
        }
        for status in [SessionStatus::Victory, SessionStatus::GameOver] {
            assert!(RestartConfirm::default().press(status, 0.0));
        }
    }

    #[test]
    fn the_editor_waits_for_a_new_press_before_painting() {
        let mut gate = PaintGate::default();
        assert!(!gate.update(false), "button still held from before");
        assert!(gate.update(true));
        assert!(gate.update(false), "the stroke goes on");
        gate.reset();
        assert!(!gate.update(false));
    }

    #[test]
    fn the_pointer_does_not_move_the_paddle_on_resume_or_while_held_still() {
        assert!(!pointer_drives_paddle(true, false, true));
        assert!(!pointer_drives_paddle(false, true, false));
        assert!(pointer_drives_paddle(false, true, true));
        assert!(pointer_drives_paddle(false, false, false));
    }

    #[test]
    fn touch_deck_never_overlaps_arena_in_portrait_or_landscape() {
        for (sw, sh, reserve) in [
            (390.0_f32, 844.0_f32, TOUCH_DECK_PORTRAIT_RESERVE_H),
            (844.0_f32, 390.0_f32, TOUCH_DECK_LANDSCAPE_RESERVE_H),
            (768.0_f32, 1024.0_f32, TOUCH_DECK_PORTRAIT_RESERVE_H),
        ] {
            let arena_bottom = sh - reserve;
            let layout = touch_deck_layout(sw, sh, arena_bottom);
            for rect in [
                layout.deck_rect,
                layout.launch_btn,
                layout.vortex_btn,
                layout.pause_btn,
            ] {
                assert!(
                    rect.y >= arena_bottom,
                    "control overlapped arena on {sw}x{sh}"
                );
                assert!(
                    rect.y + rect.h <= sh,
                    "control overflowed bottom on {sw}x{sh}"
                );
            }
        }
    }

    #[test]
    fn absolute_input_is_detected_by_oversized_deltas() {
        assert!(!absolute_input_detected(120.0, 1000.0));
        assert!(!absolute_input_detected(-1000.0, 1000.0));
        assert!(absolute_input_detected(1500.0, 1000.0));
        assert!(absolute_input_detected(-1500.0, 1000.0));
    }

    #[test]
    fn virtual_cursor_seed_and_advance_are_clamped() {
        // New session: seeded from the mouse. Running session: kept at the paddle.
        assert_eq!(
            seed_virtual_cursor_x(false, 700.0, 500.0, 100.0, 900.0),
            500.0
        );
        assert_eq!(
            seed_virtual_cursor_x(false, 700.0, -40.0, 100.0, 900.0),
            100.0
        );
        assert_eq!(
            seed_virtual_cursor_x(false, 700.0, 5000.0, 100.0, 900.0),
            900.0
        );
        assert_eq!(
            seed_virtual_cursor_x(true, 700.0, 5000.0, 100.0, 900.0),
            700.0
        );
        assert_eq!(
            seed_virtual_cursor_x(true, 50.0, 500.0, 100.0, 900.0),
            100.0
        );
        assert_eq!(advance_virtual_cursor_x(500.0, 30.0, 100.0, 900.0), 530.0);
        assert_eq!(
            advance_virtual_cursor_x(500.0, -9999.0, 100.0, 900.0),
            100.0
        );
        assert_eq!(advance_virtual_cursor_x(500.0, 9999.0, 100.0, 900.0), 900.0);
    }
}
