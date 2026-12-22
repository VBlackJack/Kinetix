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

//! The coordinate space the menu is laid out, drawn and hit-tested in. One canvas serves all
//! three, so what is seen is what is hit.

use super::widgets::UiRect;

/// Desktop reference space.
pub const DESKTOP_W: f32 = 1920.0;
pub const DESKTOP_H: f32 = 1080.0;
/// Below this scale of the desktop space a mouse window gets a compact profile.
pub const DESKTOP_MIN_SCALE: f32 = 0.55;
/// Smallest canvas of the compact profiles, in canvas units.
const LANDSCAPE_MIN_H: f32 = 440.0;
const LANDSCAPE_MIN_W: f32 = 900.0;
const PORTRAIT_MIN_W: f32 = 600.0;
const PORTRAIT_MIN_H: f32 = 1000.0;
/// Smallest tap target and smallest space between two of them, in CSS pixels.
pub const MIN_TAP_CSS: f32 = 44.0;
pub const MIN_GAP_CSS: f32 = 8.0;
/// Square kept free at the top right for the fullscreen button of the page, in CSS pixels.
pub const FULLSCREEN_RESERVE_CSS: f32 = 56.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CanvasProfile {
    #[default]
    Desktop,
    CompactLandscape,
    CompactPortrait,
}

/// A canvas of `w` x `h` units, `unit` CSS pixels per unit, placed at `origin` in the window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MenuCanvas {
    pub profile: CanvasProfile,
    pub w: f32,
    pub h: f32,
    pub unit: f32,
    pub origin: (f32, f32),
}

impl Default for MenuCanvas {
    fn default() -> Self {
        Self {
            profile: CanvasProfile::Desktop,
            w: DESKTOP_W,
            h: DESKTOP_H,
            unit: 1.0,
            origin: (0.0, 0.0),
        }
    }
}

impl MenuCanvas {
    /// The canvas of a `sw` x `sh` window (CSS pixels).
    pub fn new(sw: f32, sh: f32, touch: bool) -> Self {
        let sw = sw.max(1.0);
        let sh = sh.max(1.0);
        let scale = (sw / DESKTOP_W).min(sh / DESKTOP_H);
        if !touch && scale >= DESKTOP_MIN_SCALE {
            return Self {
                unit: scale,
                origin: (
                    (sw - DESKTOP_W * scale) * 0.5,
                    (sh - DESKTOP_H * scale) * 0.5,
                ),
                ..Self::default()
            };
        }
        let (profile, unit) = if sh > sw {
            (
                CanvasProfile::CompactPortrait,
                (sw / PORTRAIT_MIN_W).min(sh / PORTRAIT_MIN_H),
            )
        } else {
            (
                CanvasProfile::CompactLandscape,
                (sh / LANDSCAPE_MIN_H).min(sw / LANDSCAPE_MIN_W),
            )
        };
        Self {
            profile,
            w: sw / unit,
            h: sh / unit,
            unit,
            origin: (0.0, 0.0),
        }
    }

    pub fn is_desktop(&self) -> bool {
        self.profile == CanvasProfile::Desktop
    }

    /// Maps a window position (CSS pixels) to canvas units.
    pub fn to_canvas(&self, x: f32, y: f32) -> (f32, f32) {
        (
            (x - self.origin.0) / self.unit,
            (y - self.origin.1) / self.unit,
        )
    }

    /// The whole window, in canvas units.
    pub fn window_rect(&self) -> UiRect {
        let sw = self.w * self.unit + 2.0 * self.origin.0;
        let sh = self.h * self.unit + 2.0 * self.origin.1;
        UiRect::new(
            -self.origin.0 / self.unit,
            -self.origin.1 / self.unit,
            sw / self.unit,
            sh / self.unit,
        )
    }

    /// Area of the page's own fullscreen button (compact profiles only).
    pub fn fullscreen_reserve(&self) -> Option<UiRect> {
        (!self.is_desktop()).then(|| {
            let side = FULLSCREEN_RESERVE_CSS / self.unit;
            UiRect::new(self.w - side, 0.0, side, side)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EPS: f32 = 1e-3;

    #[test]
    fn a_large_mouse_window_keeps_the_letterboxed_desktop_space() {
        let canvas = MenuCanvas::new(2560.0, 1080.0, false);
        assert_eq!(canvas.profile, CanvasProfile::Desktop);
        assert!((canvas.unit - 1.0).abs() < EPS);
        assert_eq!(canvas.to_canvas(320.0, 0.0), (0.0, 0.0));
        let window = canvas.window_rect();
        assert!((window.x + 320.0).abs() < EPS && (window.w - 2560.0).abs() < EPS);
        assert!(canvas.fullscreen_reserve().is_none());
    }

    #[test]
    fn touch_and_small_windows_get_a_compact_canvas_over_the_whole_window() {
        for (sw, sh, touch, profile) in [
            (844.0, 390.0, true, CanvasProfile::CompactLandscape),
            (1024.0, 768.0, true, CanvasProfile::CompactLandscape),
            (900.0, 500.0, false, CanvasProfile::CompactLandscape),
            (390.0, 844.0, true, CanvasProfile::CompactPortrait),
            (768.0, 1024.0, true, CanvasProfile::CompactPortrait),
        ] {
            let canvas = MenuCanvas::new(sw, sh, touch);
            assert_eq!(canvas.profile, profile, "{sw}x{sh}");
            assert!((canvas.w * canvas.unit - sw).abs() < EPS);
            assert!((canvas.h * canvas.unit - sh).abs() < EPS);
            assert_eq!(canvas.to_canvas(0.0, 0.0), (0.0, 0.0));
        }
    }
}
