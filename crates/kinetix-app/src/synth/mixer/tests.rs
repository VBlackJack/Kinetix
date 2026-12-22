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

//! Offline rendering tests: nothing here reaches an audio device.

use super::*;
use crate::synth::table::{Wave, MUSIC_STEP_MS};

const RATES: [u32; 2] = [44_100, 48_000];
const RATE: u32 = 48_000;
const BLOCKS: [usize; 4] = [1, 441, 480, 970];
const PADDLE: u32 = 1;
const BRICK: u32 = 3;
const EXPLOSION: u32 = 4;
const PORTAL: u32 = 8;
const GAME_OVER: u32 = 11;
const BRICK_COMBO: u32 = 8;
/// Accepted error on the start level, relative to the envelope.
const LEVEL_TOLERANCE: f64 = 0.08;
/// Accepted error on the number of cycles of a note.
const CYCLE_TOLERANCE: f64 = 2.0;
/// Cycles over which the start level is measured.
const START_CYCLES: f64 = 2.0;
const END_GAIN: f64 = 0.001;
const BAND_LIMITED_LEVEL: f64 = 0.85;
/// Accepted rounding between two renderings that must be equal.
const SAMPLE_TOLERANCE: f32 = 1e-6;

fn control() -> Arc<SoundControl> {
    let control = Arc::new(SoundControl::new());
    control.start();
    control
}

/// A started control with the music off, so that only effects sound.
fn effects_only() -> Arc<SoundControl> {
    let control = control();
    control.set_music(false, 0);
    control
}

/// A started control with the effects off and the music fully faded in.
fn music_only(intensity: u32) -> Arc<SoundControl> {
    let control = control();
    control.set_sfx_enabled(false);
    control.set_music(true, intensity);
    control.set_music_fade(1.0);
    control
}

fn render(mixer: &mut Mixer, frames: usize, block: usize) -> Vec<f32> {
    let mut out = vec![f32::NAN; frames];
    for chunk in out.chunks_mut(block.max(1)) {
        mixer.render(chunk, 1);
    }
    out
}

fn seconds(rate: u32, seconds: f64) -> usize {
    (seconds * f64::from(rate)).round() as usize
}

fn peak(samples: &[f32]) -> f32 {
    samples.iter().fold(0.0, |max, s| max.max(s.abs()))
}

/// Number of samples up to the last audible one.
fn length(samples: &[f32]) -> usize {
    samples.iter().rposition(|&s| s != 0.0).map_or(0, |i| i + 1)
}

fn rising_crossings(samples: &[f32]) -> usize {
    samples
        .windows(2)
        .filter(|w| w[0] <= 0.0 && w[1] > 0.0)
        .count()
}

/// Checks the start level and the pitch of one rendered note.
fn check_note(samples: &[f32], sweep: &crate::synth::table::Sweep, rate: u32, context: &str) {
    let ratio = sweep.to / sweep.from;
    let cycles = sweep.seconds * (sweep.to - sweep.from) / ratio.ln();
    let cycles = if (ratio - 1.0).abs() < f64::EPSILON {
        sweep.seconds * sweep.from
    } else {
        cycles
    };
    let measured = rising_crossings(samples) as f64;
    assert!(
        (measured - cycles).abs() <= CYCLE_TOLERANCE,
        "{context}: {measured} cycles instead of {cycles}"
    );

    let factor = match sweep.wave {
        Wave::Sine | Wave::Triangle => 1.0,
        Wave::Square | Wave::Sawtooth => BAND_LIMITED_LEVEL,
    };
    let total = sweep.seconds * f64::from(rate);
    let window = seconds(rate, START_CYCLES / sweep.from);
    let level = samples
        .iter()
        .take(window)
        .enumerate()
        .map(|(i, &s)| {
            let envelope = sweep.gain * (END_GAIN / sweep.gain).powf(i as f64 / total);
            f64::from(s.abs()) / envelope
        })
        .fold(0.0, f64::max);
    assert!(
        (level - factor).abs() <= LEVEL_TOLERANCE,
        "{context}: level {level} instead of {factor}"
    );
}

#[test]
fn every_effect_has_the_length_level_and_pitch_of_the_page() {
    for rate in RATES {
        for kind in 1..=EFFECT_KINDS {
            let sweeps = effect_sweeps(kind, BRICK_COMBO);
            let control = effects_only();
            let mut mixer = Mixer::new(control.clone(), rate);
            assert!(control.push_effect(kind, BRICK_COMBO));
            let out = render(&mut mixer, seconds(rate, 1.5), 480);
            let end = sweeps
                .as_slice()
                .iter()
                .map(|s| seconds(rate, s.delay) + seconds(rate, s.seconds))
                .max()
                .expect("notes");
            let context = format!("kind {kind} at {rate}");
            assert!(
                length(&out).abs_diff(end) <= 1,
                "{context}: {} samples instead of {end}",
                length(&out)
            );
            for sweep in sweeps.as_slice() {
                // Jingle notes overlap in the mix: each is measured on its own voice.
                let mut alone = *sweep;
                alone.delay = 0.0;
                let mut voice = Voice::start(&alone, 1.0, rate).expect("audible");
                let note: Vec<f32> = (0..seconds(rate, sweep.seconds))
                    .map(|_| voice.next_sample() as f32)
                    .collect();
                assert!(voice.is_free(), "{context}");
                check_note(&note, sweep, rate, &context);
                if sweeps.as_slice().len() == 1 {
                    check_note(&out[..end], sweep, rate, &context);
                }
            }
        }
    }
}

#[test]
fn the_volume_is_baked_into_a_note_when_it_is_asked_for() {
    let reference = {
        let control = effects_only();
        let mut mixer = Mixer::new(control.clone(), RATE);
        control.push_effect(PORTAL, 0);
        peak(&render(&mut mixer, 480, 480))
    };
    for percent in [10_u8, 50, 100] {
        let control = effects_only();
        control.set_volumes(percent, 100);
        let mut mixer = Mixer::new(control.clone(), RATE);
        control.push_effect(PORTAL, 0);
        let first = render(&mut mixer, 480, 480);
        let share = f32::from(percent) / 100.0;
        assert!(
            (peak(&first) / reference - share).abs() < 0.01,
            "{percent}%"
        );
        control.set_volumes(0, 0);
        let rest = render(&mut mixer, 480, 480);
        assert!(peak(&rest) > 0.0, "a started note goes on");
    }
}

#[test]
fn zero_volume_plays_nothing() {
    let control = control();
    control.set_volumes(0, 0);
    let mut mixer = Mixer::new(control.clone(), RATE);
    assert!(!control.push_effect(EXPLOSION, 0));
    assert_eq!(peak(&render(&mut mixer, RATE as usize, 480)), 0.0);
    assert!(Voice::start(&effect_sweeps(PADDLE, 0).as_slice()[0], 0.0, RATE).is_none());
}

#[test]
fn each_music_step_plays_its_notes_on_time() {
    for rate in RATES {
        let period = seconds(rate, f64::from(MUSIC_STEP_MS) / 1000.0);
        for intensity in 0..4 {
            let control = music_only(intensity);
            let mut mixer = Mixer::new(control, rate);
            for step in 0..16 {
                let mut out = vec![0.0; period];
                mixer.render(&mut out, 1);
                let mut expected: Vec<Voice> = music_sweeps(step, intensity)
                    .as_slice()
                    .iter()
                    .map(|s| Voice::start(s, 1.0, rate).expect("audible"))
                    .collect();
                for (i, &sample) in out.iter().enumerate() {
                    let wanted: f64 = expected.iter_mut().map(Voice::next_sample).sum();
                    assert!(
                        (sample - wanted as f32).abs() < SAMPLE_TOLERANCE,
                        "intensity {intensity} step {step} sample {i}"
                    );
                }
                let lead = intensity >= 2 && step % 2 == 1;
                assert_eq!(expected.len(), if lead { 2 } else { 1 });
            }
        }
    }
}

#[test]
fn the_music_fades_in_the_first_time_only() {
    let control = control();
    let step = seconds(RATE, f64::from(MUSIC_STEP_MS) / 1000.0);
    let mut mixer = Mixer::new(control.clone(), RATE);
    let early = peak(&render(&mut mixer, step, 480));
    render(&mut mixer, seconds(RATE, 2.0), 480);
    let full = peak(&render(&mut mixer, step * 8, 480));
    assert!(early > 0.0 && early < full / 4.0, "{early} against {full}");
    let mut reopened = Mixer::new(control, RATE);
    assert!(peak(&render(&mut reopened, step, 480)) > full / 2.0);
}

#[test]
fn disabled_music_stands_still_and_muted_music_still_counts() {
    let step = seconds(RATE, f64::from(MUSIC_STEP_MS) / 1000.0);
    let control = music_only(1);
    let mut mixer = Mixer::new(control.clone(), RATE);
    render(&mut mixer, step * 3, 480);
    control.set_music(false, 1);
    render(&mut mixer, step * 5, 480);
    assert_eq!(control.take_music_step(), 3);
    control.set_music(true, 1);
    control.set_volumes(100, 0);
    render(&mut mixer, step * 2, 480);
    assert_eq!(control.take_music_step(), 6);
}

#[test]
fn the_block_size_changes_nothing() {
    let frames = RATE as usize;
    let outputs: Vec<Vec<f32>> = BLOCKS
        .iter()
        .map(|&block| {
            let control = control();
            control.set_music(true, 3);
            let mut mixer = Mixer::new(control.clone(), 44_100);
            control.push_effect(GAME_OVER, 0);
            control.push_effect(EXPLOSION, 0);
            render(&mut mixer, frames, block)
        })
        .collect();
    for (other, block) in outputs.iter().zip(BLOCKS).skip(1) {
        assert_eq!(other, &outputs[0], "block {block}");
    }
}

#[test]
fn many_explosions_never_clip_and_leave_the_music_audible() {
    let control = control();
    control.set_music(true, 3);
    control.set_music_fade(1.0);
    let mut mixer = Mixer::new(control.clone(), RATE);
    for _ in 0..3 {
        for _ in 0..MAX_SAME_KIND_PER_BLOCK {
            assert!(control.push_effect(EXPLOSION, 0));
        }
        render(&mut mixer, 1, 1);
    }
    let loud = render(&mut mixer, seconds(RATE, 0.3), 480);
    assert!(peak(&loud) <= 1.0);
    assert!(peak(&loud) > KNEE, "the knee was exercised");
    // The explosions are over, the music goes on.
    render(&mut mixer, seconds(RATE, 0.2), 480);
    assert!(peak(&render(&mut mixer, seconds(RATE, 0.36), 480)) > 0.02);
}

#[test]
fn soft_clipping_is_transparent_below_the_knee_and_bounded_above() {
    for x in [-KNEE, -0.3, 0.0, 0.5, KNEE] {
        assert_eq!(soft_clip(x), x);
    }
    let mut previous = KNEE;
    for tenth in 9..200_u8 {
        let y = soft_clip(f32::from(tenth) / 10.0);
        assert!(y >= previous && y <= 1.0);
        assert_eq!(soft_clip(-f32::from(tenth) / 10.0), -y);
        previous = y;
    }
    for x in [f32::INFINITY, f32::NEG_INFINITY, f32::NAN] {
        assert!(soft_clip(x).abs() <= 1.0);
    }
}

#[test]
fn only_four_identical_effects_start_in_a_block() {
    let out_for = |count: usize| {
        let control = effects_only();
        let mut mixer = Mixer::new(control.clone(), RATE);
        for _ in 0..count {
            control.push_effect(PADDLE, 0);
        }
        render(&mut mixer, 960, 960)
    };
    assert_eq!(out_for(12), out_for(4));
    assert_ne!(out_for(4), out_for(3));
}

#[test]
fn a_full_set_of_voices_drops_new_effects_but_never_the_music() {
    let control = control();
    control.set_music_fade(1.0);
    let mut mixer = Mixer::new(control.clone(), RATE);
    // Thirteen jingles of four notes leave four free voices.
    for _ in 0..13 {
        control.push_effect(GAME_OVER, 0);
        render(&mut mixer, 1, 1);
    }
    for _ in 0..3 {
        control.push_effect(PADDLE, 0);
    }
    render(&mut mixer, 1, 1);
    assert_eq!(mixer.effects.iter().filter(|v| v.is_free()).count(), 1);
    control.push_effect(GAME_OVER, 0);
    render(&mut mixer, 1, 1);
    assert_eq!(
        mixer.effects.iter().filter(|v| v.is_free()).count(),
        1,
        "a jingle that does not fit is dropped whole"
    );
    for _ in 0..4 {
        control.push_effect(PADDLE, 0);
    }
    render(&mut mixer, 1, 1);
    assert_eq!(mixer.effects.iter().filter(|v| v.is_free()).count(), 0);
    let step = seconds(RATE, f64::from(MUSIC_STEP_MS) / 1000.0);
    render(&mut mixer, step, 480);
    assert!(mixer.music.iter().any(|v| !v.is_free()));
}

#[test]
fn a_new_mixer_discards_the_queued_effects() {
    let control = effects_only();
    for _ in 0..QUEUE_SLOTS {
        assert!(control.push_effect(PADDLE, 0));
    }
    assert!(!control.push_effect(PADDLE, 0), "full");
    let mut mixer = Mixer::new(control.clone(), RATE);
    assert_eq!(peak(&render(&mut mixer, 4800, 480)), 0.0);
    assert!(control.push_effect(PADDLE, 0));
}

#[test]
fn only_the_front_pair_carries_the_signal() {
    let mono = {
        let control = effects_only();
        let mut mixer = Mixer::new(control.clone(), RATE);
        control.push_effect(BRICK, 3);
        render(&mut mixer, 480, 480)
    };
    for channels in [2_usize, 8] {
        let control = effects_only();
        let mut mixer = Mixer::new(control.clone(), RATE);
        control.push_effect(BRICK, 3);
        // One sample more than a whole number of frames: it must stay silent.
        let mut out = vec![f32::NAN; 480 * channels + 1];
        mixer.render(&mut out, channels);
        assert_eq!(out.pop(), Some(0.0));
        for (frame, &wanted) in out.chunks(channels).zip(&mono) {
            let (front, others) = frame.split_at(2);
            assert!(front.iter().all(|&s| s == wanted));
            assert!(others.iter().all(|&s| s == 0.0));
        }
    }
}

#[test]
fn an_inactive_window_fades_to_silence_then_comes_back() {
    let ramp = seconds(RATE, f64::from(RAMP_SECONDS));
    let control = control();
    control.set_music_fade(1.0);
    let mut mixer = Mixer::new(control.clone(), RATE);
    control.push_effect(PORTAL, 0);
    render(&mut mixer, 480, 480);
    control.push_effect(EXPLOSION, 0);
    control.set_active(false);
    let tail = render(&mut mixer, ramp * 3, 480);
    assert!(peak(&tail[..ramp]) > 0.0, "a ramp, not a cut");
    assert_eq!(peak(&tail[ramp + 1..]), 0.0);
    assert!(!control.is_faded_out());
    render(&mut mixer, RATE as usize, 480);
    control.set_active(true);
    let step = seconds(RATE, f64::from(MUSIC_STEP_MS) / 1000.0);
    assert_eq!(control.take_music_step(), 1, "the sequencer stood still");
    assert!(mixer.effects.iter().all(Voice::is_free), "effects are gone");
    let full = {
        let control = effects_only();
        let mut mixer = Mixer::new(control.clone(), RATE);
        control.push_effect(PORTAL, 0);
        render(&mut mixer, ramp * 3, 480)
    };
    control.push_effect(PORTAL, 0);
    let back = render(&mut mixer, step * 2, 480);
    let start = peak(&back[..ramp / 4]);
    assert!(
        start > 0.0 && start < peak(&full[..ramp / 4]) / 2.0,
        "{start}"
    );
    // No music step is due yet: past the ramp only the new effect sounds, at its full level.
    for (&got, &wanted) in back[ramp + 1..ramp * 3].iter().zip(&full[ramp + 1..]) {
        assert!((got - wanted).abs() <= SAMPLE_TOLERANCE, "{got} {wanted}");
    }
    assert!(peak(&back[step..]) > 0.0, "the music is back");
}

#[test]
fn a_fade_out_ends_the_sound_for_good() {
    let ramp = seconds(RATE, f64::from(RAMP_SECONDS));
    let control = control();
    let mut mixer = Mixer::new(control.clone(), RATE);
    control.push_effect(GAME_OVER, 0);
    render(&mut mixer, 480, 480);
    control.fade_out();
    render(&mut mixer, ramp / 2, 480);
    assert!(!control.is_faded_out() && control.wants_output());
    render(&mut mixer, ramp, 480);
    assert!(control.is_faded_out() && !control.wants_output());
    control.set_active(true);
    assert_eq!(peak(&render(&mut mixer, RATE as usize, 480)), 0.0);
    let mut reopened = Mixer::new(control, RATE);
    assert_eq!(peak(&render(&mut reopened, RATE as usize, 480)), 0.0);
}

#[test]
fn nothing_sounds_before_start() {
    let control = Arc::new(SoundControl::new());
    let mut mixer = Mixer::new(control.clone(), RATE);
    control.push_effect(PADDLE, 0);
    assert_eq!(peak(&render(&mut mixer, RATE as usize, 480)), 0.0);
}

#[test]
fn odd_formats_never_panic_and_samples_stay_finite() {
    for rate in [0, 1, 7, 192_000, u32::MAX] {
        let control = control();
        control.set_volumes(1, u8::MAX);
        control.set_music(true, u32::MAX);
        let mut mixer = Mixer::new(control.clone(), rate);
        for kind in 0..=EFFECT_KINDS + 1 {
            control.push_effect(kind, u32::MAX);
        }
        for (len, channels) in [
            (0, 2),
            (5, 0),
            (1, 2),
            (7, 2),
            (4096, 1),
            (4096, usize::MAX),
        ] {
            let mut out = vec![f32::NAN; len];
            mixer.render(&mut out, channels);
            assert!(out.iter().all(|s| s.is_finite() && s.abs() <= 1.0));
        }
    }
}
