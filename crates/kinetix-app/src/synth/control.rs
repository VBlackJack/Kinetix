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

//! What the game thread tells the audio thread: atomics only, so neither ever waits.

use super::table::EFFECT_KINDS;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};

/// Effects that can wait for the next rendered block; further ones are dropped.
pub(super) const QUEUE_SLOTS: usize = 64;
const PERCENT_MAX: u32 = 100;

const KIND_BITS: u32 = 8;
const LEVEL_BITS: u32 = 8;
const PARAM_MAX: u32 = u16::MAX as u32;
const BYTE_MASK: u32 = u8::MAX as u32;

/// An effect taken from the queue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Effect {
    pub kind: u32,
    pub param: u32,
    /// Level of the effects when it was asked for, in percent.
    pub percent: u32,
}

impl Effect {
    fn pack(self) -> u32 {
        self.kind | (self.percent << KIND_BITS) | (self.param << (KIND_BITS + LEVEL_BITS))
    }

    fn unpack(packed: u32) -> Self {
        Self {
            kind: packed & BYTE_MASK,
            percent: (packed >> KIND_BITS) & BYTE_MASK,
            param: packed >> (KIND_BITS + LEVEL_BITS),
        }
    }
}

/// State and effect queue shared by the game thread and the audio thread. Every method takes
/// `&self`, never blocks and never allocates. The queue has one producer (the game) and one
/// consumer (the open mixer).
pub struct SoundControl {
    started: AtomicBool,
    active: AtomicBool,
    fading_out: AtomicBool,
    faded_out: AtomicBool,
    sfx_enabled: AtomicBool,
    music_enabled: AtomicBool,
    sfx_percent: AtomicU32,
    music_percent: AtomicU32,
    intensity: AtomicU32,
    /// Music steps played so far; kept here so that a reopened output goes on from there.
    music_step: AtomicU32,
    /// Position of the music fade-in, as the bits of an `f32`.
    music_fade: AtomicU32,
    slots: [AtomicU32; QUEUE_SLOTS],
    /// Effects taken so far (wrapping).
    head: AtomicUsize,
    /// Effects queued so far (wrapping).
    tail: AtomicUsize,
}

impl Default for SoundControl {
    fn default() -> Self {
        Self::new()
    }
}

impl SoundControl {
    /// Silent until `start()`.
    pub fn new() -> Self {
        Self {
            started: AtomicBool::new(false),
            active: AtomicBool::new(true),
            fading_out: AtomicBool::new(false),
            faded_out: AtomicBool::new(false),
            sfx_enabled: AtomicBool::new(true),
            music_enabled: AtomicBool::new(true),
            sfx_percent: AtomicU32::new(PERCENT_MAX),
            music_percent: AtomicU32::new(PERCENT_MAX),
            intensity: AtomicU32::new(0),
            music_step: AtomicU32::new(0),
            music_fade: AtomicU32::new(0.0_f32.to_bits()),
            slots: std::array::from_fn(|_| AtomicU32::new(0)),
            head: AtomicUsize::new(0),
            tail: AtomicUsize::new(0),
        }
    }

    /// To be called once the saved settings are applied.
    pub fn start(&self) {
        self.started.store(true, Ordering::Release);
    }

    pub fn set_volumes(&self, sfx_percent: u8, music_percent: u8) {
        let clamp = |percent: u8| u32::from(percent).min(PERCENT_MAX);
        self.sfx_percent
            .store(clamp(sfx_percent), Ordering::Relaxed);
        self.music_percent
            .store(clamp(music_percent), Ordering::Relaxed);
    }

    pub fn set_music(&self, enabled: bool, intensity: u32) {
        self.music_enabled.store(enabled, Ordering::Relaxed);
        self.intensity.store(intensity, Ordering::Relaxed);
    }

    pub fn set_sfx_enabled(&self, enabled: bool) {
        self.sfx_enabled.store(enabled, Ordering::Relaxed);
    }

    /// Whether the window is in front.
    pub fn set_active(&self, active: bool) {
        self.active.store(active, Ordering::Relaxed);
    }

    /// Queues an effect. False when it is dropped: queue full, unknown kind, effects off, or
    /// nothing can be played at the moment.
    pub fn push_effect(&self, kind: u32, param: u32) -> bool {
        let percent = self.sfx_percent.load(Ordering::Relaxed);
        if !(1..=EFFECT_KINDS).contains(&kind) || !self.is_engaged() || !self.sfx_on() {
            return false;
        }
        let tail = self.tail.load(Ordering::Relaxed);
        if tail.wrapping_sub(self.head.load(Ordering::Acquire)) >= QUEUE_SLOTS {
            return false;
        }
        let Some(slot) = self.slots.get(tail % QUEUE_SLOTS) else {
            return false;
        };
        let effect = Effect {
            kind,
            param: param.min(PARAM_MAX),
            percent,
        };
        slot.store(effect.pack(), Ordering::Relaxed);
        self.tail.store(tail.wrapping_add(1), Ordering::Release);
        true
    }

    /// The game is closing: the sound ramps down for good.
    pub fn fade_out(&self) {
        self.fading_out.store(true, Ordering::Relaxed);
        // Nothing was ever played: there is no ramp to wait for.
        if !self.started.load(Ordering::Acquire) {
            self.set_faded_out();
        }
    }

    pub fn is_faded_out(&self) -> bool {
        self.faded_out.load(Ordering::Acquire)
    }

    /// False when nothing can be heard now.
    pub fn wants_output(&self) -> bool {
        self.started.load(Ordering::Acquire)
            && self.active.load(Ordering::Relaxed)
            && !self.is_faded_out()
            && (self.sfx_on() || (self.music_on() && self.music_percent() > 0))
    }

    /// True while new sounds may start.
    pub(super) fn is_engaged(&self) -> bool {
        self.started.load(Ordering::Acquire)
            && self.active.load(Ordering::Relaxed)
            && !self.fading_out.load(Ordering::Relaxed)
    }

    /// True while the master gain must be, or ramp to, zero.
    pub(super) fn is_muted_down(&self) -> bool {
        !self.active.load(Ordering::Relaxed) || self.fading_out.load(Ordering::Relaxed)
    }

    pub(super) fn is_fading_out(&self) -> bool {
        self.fading_out.load(Ordering::Relaxed)
    }

    pub(super) fn set_faded_out(&self) {
        self.faded_out.store(true, Ordering::Release);
    }

    fn sfx_on(&self) -> bool {
        self.sfx_enabled.load(Ordering::Relaxed) && self.sfx_percent.load(Ordering::Relaxed) > 0
    }

    pub(super) fn music_on(&self) -> bool {
        self.music_enabled.load(Ordering::Relaxed)
    }

    pub(super) fn music_percent(&self) -> u32 {
        self.music_percent.load(Ordering::Relaxed)
    }

    pub(super) fn intensity(&self) -> u32 {
        self.intensity.load(Ordering::Relaxed)
    }

    /// The number of the step to play now; the next call gets the following one.
    pub(super) fn take_music_step(&self) -> u32 {
        self.music_step.fetch_add(1, Ordering::Relaxed)
    }

    pub(super) fn music_fade(&self) -> f32 {
        f32::from_bits(self.music_fade.load(Ordering::Relaxed))
    }

    pub(super) fn set_music_fade(&self, position: f32) {
        self.music_fade.store(position.to_bits(), Ordering::Relaxed);
    }

    pub(super) fn pop_effect(&self) -> Option<Effect> {
        let head = self.head.load(Ordering::Relaxed);
        if head == self.tail.load(Ordering::Acquire) {
            return None;
        }
        let packed = self.slots.get(head % QUEUE_SLOTS)?.load(Ordering::Relaxed);
        self.head.store(head.wrapping_add(1), Ordering::Release);
        Some(Effect::unpack(packed))
    }

    pub(super) fn discard_effects(&self) {
        self.head
            .store(self.tail.load(Ordering::Acquire), Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PADDLE: u32 = 1;

    fn started() -> SoundControl {
        let control = SoundControl::new();
        control.start();
        control
    }

    #[test]
    fn the_queue_keeps_order_and_drops_when_full() {
        let control = started();
        for param in 0..QUEUE_SLOTS as u32 {
            assert!(control.push_effect(PADDLE, param));
        }
        assert!(!control.push_effect(PADDLE, 0));
        for param in 0..QUEUE_SLOTS as u32 {
            assert_eq!(control.pop_effect().map(|e| e.param), Some(param));
        }
        assert_eq!(control.pop_effect(), None);
        assert!(control.push_effect(PADDLE, PARAM_MAX + 1));
        assert_eq!(
            control.pop_effect(),
            Some(Effect {
                kind: PADDLE,
                param: PARAM_MAX,
                percent: PERCENT_MAX
            })
        );
    }

    #[test]
    fn effects_are_refused_when_they_cannot_be_heard() {
        let control = SoundControl::new();
        assert!(!control.push_effect(PADDLE, 0), "before start");
        control.start();
        assert!(!control.push_effect(0, 0));
        assert!(!control.push_effect(EFFECT_KINDS + 1, 0));
        control.set_sfx_enabled(false);
        assert!(!control.push_effect(PADDLE, 0));
        control.set_sfx_enabled(true);
        control.set_volumes(0, 100);
        assert!(!control.push_effect(PADDLE, 0));
        control.set_volumes(100, 100);
        control.set_active(false);
        assert!(!control.push_effect(PADDLE, 0));
        control.set_active(true);
        control.fade_out();
        assert!(!control.push_effect(PADDLE, 0));
    }

    #[test]
    fn output_is_wanted_only_when_something_can_be_heard() {
        let control = SoundControl::new();
        assert!(!control.wants_output());
        control.start();
        assert!(control.wants_output());
        control.set_active(false);
        assert!(!control.wants_output());
        control.set_active(true);
        control.set_sfx_enabled(false);
        assert!(control.wants_output(), "music alone");
        control.set_music(false, 0);
        assert!(!control.wants_output());
        control.set_sfx_enabled(true);
        assert!(control.wants_output(), "effects alone");
        control.set_volumes(0, 100);
        assert!(!control.wants_output());
        control.set_music(true, 0);
        assert!(control.wants_output());
        control.set_volumes(0, 0);
        assert!(!control.wants_output());
    }

    #[test]
    fn fading_out_before_start_is_immediate() {
        let control = SoundControl::new();
        control.fade_out();
        assert!(control.is_faded_out());
        control.start();
        assert!(!control.wants_output());
    }

    #[test]
    fn shared_between_threads() {
        fn shareable<T: Send + Sync>() {}
        shareable::<SoundControl>();
    }
}
