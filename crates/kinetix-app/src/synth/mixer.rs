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

//! Turns the shared state into samples. No lock and no allocation after `new`.

use super::control::{Effect, SoundControl, QUEUE_SLOTS};
use super::music::{fade_gain, Sequencer};
use super::table::{effect_sweeps, music_sweeps, EFFECT_KINDS};
use super::voice::Voice;
use std::sync::Arc;

/// Voices of the effects and jingles.
const EFFECT_VOICES: usize = 56;
/// Voices kept for the music, so that effects can never take them: 64 voices in all.
const MUSIC_VOICES: usize = 8;
/// Most effects of one kind started in one block; a chain reaction must not pile them up.
const MAX_SAME_KIND_PER_BLOCK: u8 = 4;
/// Time of the master ramp when the window leaves the front or the game closes.
const RAMP_SECONDS: f32 = 0.03;
/// Output level up to which the sum of the voices is left untouched.
const KNEE: f32 = 0.8;
const MIN_SAMPLE_RATE: u32 = 8_000;
const MAX_SAMPLE_RATE: u32 = 768_000;
const PERCENT: f64 = 100.0;
/// Channels the signal goes to, the front pair. The page is stereo: on a surround output the
/// centre, the subwoofer and the others would add to its level.
const SOUND_CHANNELS: usize = 2;

/// Renders the sound. One per opened output; a new one discards the effects still queued.
pub struct Mixer {
    control: Arc<SoundControl>,
    sample_rate: u32,
    effects: [Voice; EFFECT_VOICES],
    music: [Voice; MUSIC_VOICES],
    sequencer: Sequencer,
    /// Master gain, 0 to 1.
    gain: f32,
    gain_step: f32,
}

impl Mixer {
    pub fn new(control: Arc<SoundControl>, sample_rate: u32) -> Self {
        let sample_rate = sample_rate.clamp(MIN_SAMPLE_RATE, MAX_SAMPLE_RATE);
        control.discard_effects();
        let gain = if control.is_muted_down() { 0.0 } else { 1.0 };
        Self {
            control,
            sample_rate,
            effects: [Voice::FREE; EFFECT_VOICES],
            music: [Voice::FREE; MUSIC_VOICES],
            sequencer: Sequencer::new(sample_rate),
            gain,
            gain_step: (RAMP_SECONDS * sample_rate as f32).recip(),
        }
    }

    /// Overwrites `out` (interleaved). No lock, no allocation.
    pub fn render(&mut self, out: &mut [f32], channels: usize) {
        out.fill(0.0);
        if channels == 0 || out.len() < channels {
            return;
        }
        let muted_down = self.control.is_muted_down();
        let engaged = self.control.is_engaged();
        if engaged {
            self.start_effects();
        }
        for frame in out.chunks_exact_mut(channels) {
            if muted_down {
                self.gain = (self.gain - self.gain_step).max(0.0);
                if self.gain <= 0.0 {
                    self.silence();
                    break;
                }
            } else {
                self.gain = (self.gain + self.gain_step).min(1.0);
            }
            if engaged && self.control.music_on() {
                self.play_music();
            }
            let sum: f64 = self
                .effects
                .iter_mut()
                .chain(self.music.iter_mut())
                .map(Voice::next_sample)
                .sum();
            let sample = soft_clip(sum as f32) * self.gain;
            for channel in frame.iter_mut().take(SOUND_CHANNELS) {
                *channel = sample;
            }
        }
    }

    /// Drops everything that was sounding or waiting, once the ramp down is over.
    fn silence(&mut self) {
        self.effects = [Voice::FREE; EFFECT_VOICES];
        self.music = [Voice::FREE; MUSIC_VOICES];
        self.control.discard_effects();
        if self.control.is_fading_out() {
            self.control.set_faded_out();
        }
    }

    fn start_effects(&mut self) {
        let mut started = [0_u8; EFFECT_KINDS as usize + 1];
        // Bounded so that a busy producer cannot keep the audio thread here.
        for _ in 0..QUEUE_SLOTS {
            let Some(Effect {
                kind,
                param,
                percent,
            }) = self.control.pop_effect()
            else {
                break;
            };
            let Some(count) = started.get_mut(kind as usize) else {
                continue;
            };
            if *count >= MAX_SAME_KIND_PER_BLOCK {
                continue;
            }
            *count += 1;
            self.start_effect(kind, param, f64::from(percent) / PERCENT);
        }
    }

    /// Starts all the notes of an effect, or none when the free voices are too few.
    fn start_effect(&mut self, kind: u32, param: u32, level: f64) {
        let sweeps = effect_sweeps(kind, param);
        let free = self.effects.iter().filter(|v| v.is_free()).count();
        if free < sweeps.as_slice().len() {
            return;
        }
        let mut slots = self.effects.iter_mut().filter(|v| v.is_free());
        for sweep in sweeps.as_slice() {
            if let Some(voice) = Voice::start(sweep, level, self.sample_rate) {
                if let Some(slot) = slots.next() {
                    *slot = voice;
                }
            }
        }
    }

    /// Advances the music by one sample, starting the notes of a step when one is due.
    fn play_music(&mut self) {
        let percent = self.control.music_percent();
        let fade = self.control.music_fade();
        if self.sequencer.tick() {
            // The step is counted even at zero volume, as on the page.
            let step = self.control.take_music_step();
            let level = f64::from(percent) / PERCENT * fade_gain(fade);
            let mut slots = self.music.iter_mut().filter(|v| v.is_free());
            for sweep in music_sweeps(step, self.control.intensity()).as_slice() {
                if let Some(voice) = Voice::start(sweep, level, self.sample_rate) {
                    if let Some(slot) = slots.next() {
                        *slot = voice;
                    }
                }
            }
        }
        if percent > 0 && fade < 1.0 {
            self.control.set_music_fade(self.sequencer.faded_in(fade));
        }
    }
}

/// Leaves quiet signals as they are and bends the loud ones so that they never exceed 1.
fn soft_clip(x: f32) -> f32 {
    let level = x.abs();
    if level <= KNEE {
        return x;
    }
    if !level.is_finite() {
        return 0.0;
    }
    let headroom = 1.0 - KNEE;
    (KNEE + headroom * ((level - KNEE) / headroom).tanh())
        .min(1.0)
        .copysign(x)
}

#[cfg(test)]
mod tests;
