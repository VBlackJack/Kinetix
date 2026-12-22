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

//! The music clock and fade-in, counted in samples so that the block size changes nothing.

use super::table::MUSIC_STEP_MS;

/// Time the music takes to reach its level the first time it is heard.
const FADE_IN_SECONDS: f32 = 1.5;
/// Share of the level the very first note already has, so that the first step is not lost.
const FADE_IN_FLOOR: f32 = 0.1;
const MS_PER_SECOND: u64 = 1000;

pub(super) struct Sequencer {
    /// Time since the last step, in samples times `MS_PER_SECOND`: exact at every sample rate.
    elapsed: u64,
    period: u64,
    /// Fade-in advance per sample.
    fade_step: f32,
}

impl Sequencer {
    pub fn new(sample_rate: u32) -> Self {
        let period = (u64::from(sample_rate) * u64::from(MUSIC_STEP_MS)).max(MS_PER_SECOND);
        Self {
            // The first step is due on the first sample.
            elapsed: period - MS_PER_SECOND,
            period,
            fade_step: (FADE_IN_SECONDS * sample_rate.max(1) as f32).recip(),
        }
    }

    /// Advances by one sample; true when a step is due on it.
    pub fn tick(&mut self) -> bool {
        self.elapsed = self.elapsed.saturating_add(MS_PER_SECOND);
        if self.elapsed < self.period {
            return false;
        }
        self.elapsed -= self.period;
        true
    }

    /// The fade position (0 to 1) after one more audible sample.
    pub fn faded_in(&self, position: f32) -> f32 {
        (position + self.fade_step).min(1.0)
    }
}

/// Gain factor of a note that starts at the fade position `position`.
pub(super) fn fade_gain(position: f32) -> f64 {
    f64::from(FADE_IN_FLOOR + (1.0 - FADE_IN_FLOOR) * position.clamp(0.0, 1.0))
}
