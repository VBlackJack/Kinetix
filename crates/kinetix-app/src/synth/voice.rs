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

//! One oscillator with an exponential glide and an exponential decay, as the page builds it.

use super::table::{Sweep, Wave};
use std::f64::consts::TAU;

/// Gain every note decays to, whatever its start gain.
const END_GAIN: f64 = 0.001;
/// Chrome normalises its square and sawtooth waves; band-limited ones need this to match.
const BAND_LIMITED_LEVEL: f64 = 0.85;
/// Highest phase advance per sample: above it a note would be past the Nyquist frequency.
const MAX_PHASE_STEP: f64 = 0.5;

#[derive(Debug, Clone, Copy)]
pub(super) struct Voice {
    wave: Wave,
    /// Samples to wait before the note starts.
    delay: u32,
    /// Samples left to play; zero marks a free voice.
    remaining: u32,
    phase: f64,
    phase_step: f64,
    step_ratio: f64,
    gain: f64,
    gain_ratio: f64,
}

impl Voice {
    pub const FREE: Self = Self {
        wave: Wave::Sine,
        delay: 0,
        remaining: 0,
        phase: 0.0,
        phase_step: 0.0,
        step_ratio: 1.0,
        gain: 0.0,
        gain_ratio: 1.0,
    };

    /// A voice for `sweep` with `level` baked into its start gain. `None` when it would be
    /// silent: the page does not play such a note.
    pub fn start(sweep: &Sweep, level: f64, sample_rate: u32) -> Option<Self> {
        let peak = sweep.gain * level;
        if peak.is_nan() || peak <= 0.0 || sample_rate == 0 || sweep.from <= 0.0 {
            return None;
        }
        let rate = f64::from(sample_rate);
        // Float to integer casts saturate, so no rate can overflow them.
        let remaining = ((sweep.seconds * rate).round() as u32).max(1);
        let per_sample = f64::from(remaining).recip();
        Some(Self {
            wave: sweep.wave,
            delay: (sweep.delay * rate).round() as u32,
            remaining,
            phase: 0.0,
            phase_step: sweep.from / rate,
            step_ratio: (sweep.to / sweep.from).powf(per_sample),
            gain: peak,
            gain_ratio: (END_GAIN / peak).powf(per_sample),
        })
    }

    pub fn is_free(&self) -> bool {
        self.remaining == 0
    }

    /// The next sample; zero while waiting and once finished.
    pub fn next_sample(&mut self) -> f64 {
        if self.remaining == 0 {
            return 0.0;
        }
        if self.delay > 0 {
            self.delay -= 1;
            return 0.0;
        }
        let step = self.phase_step.min(MAX_PHASE_STEP);
        let sample = shape(self.wave, self.phase, step) * self.gain;
        self.phase = (self.phase + step).fract();
        self.phase_step *= self.step_ratio;
        self.gain *= self.gain_ratio;
        self.remaining -= 1;
        sample
    }
}

/// The waveform at `phase` (0 to 1), `step` being the phase advance per sample.
fn shape(wave: Wave, phase: f64, step: f64) -> f64 {
    let half_later = (phase + 0.5).fract();
    match wave {
        Wave::Sine => (phase * TAU).sin(),
        // Rises from 0 to 1 at a quarter period, down to -1 at three quarters.
        Wave::Triangle => 1.0 - 4.0 * ((phase + 0.25).fract() - 0.5).abs(),
        Wave::Square => {
            let naive = if phase < 0.5 { 1.0 } else { -1.0 };
            BAND_LIMITED_LEVEL * (naive + poly_blep(phase, step) - poly_blep(half_later, step))
        }
        // Starts at 0 and jumps from 1 to -1 at half a period.
        Wave::Sawtooth => {
            BAND_LIMITED_LEVEL * (2.0 * half_later - 1.0 - poly_blep(half_later, step))
        }
    }
}

/// Polynomial correction that smooths the jump of a waveform located at phase 0.
fn poly_blep(phase: f64, step: f64) -> f64 {
    if step <= 0.0 {
        0.0
    } else if phase < step {
        let x = phase / step;
        x + x - x * x - 1.0
    } else if phase > 1.0 - step {
        let x = (phase - 1.0) / step;
        x * x + x + x + 1.0
    } else {
        0.0
    }
}
