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

//! What the web page plays, before any volume: the values of `web/index.html`.

/// Waveforms, named after the WebAudio oscillator types.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Wave {
    Sine,
    Square,
    Sawtooth,
    Triangle,
}

/// One note: an exponential glide from `from` to `to` hertz that starts `delay` seconds after
/// its sound and lasts exactly `seconds`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Sweep {
    pub wave: Wave,
    pub from: f64,
    pub to: f64,
    pub seconds: f64,
    pub gain: f64,
    pub delay: f64,
}

/// Lowest frequency a glide ends on.
const MIN_END_HZ: f64 = 20.0;

/// Placeholder of the unused slots of `Sweeps`.
const SILENT: Sweep = sweep(Wave::Sine, 0.0, 0.0, 0.0, 0.0);

/// Most notes one sound or one music step is made of.
pub(super) const MAX_SWEEPS: usize = 4;

/// The notes of one sound, held in place so that the audio thread never allocates.
#[derive(Debug, Clone, Copy)]
pub(super) struct Sweeps {
    items: [Sweep; MAX_SWEEPS],
    len: usize,
}

impl Sweeps {
    const EMPTY: Self = Self {
        items: [SILENT; MAX_SWEEPS],
        len: 0,
    };

    fn one(first: Sweep) -> Self {
        let mut sweeps = Self::EMPTY;
        sweeps.push(first);
        sweeps
    }

    fn push(&mut self, sweep: Sweep) {
        if let Some(slot) = self.items.get_mut(self.len) {
            *slot = sweep;
            self.len += 1;
        }
    }

    pub fn as_slice(&self) -> &[Sweep] {
        self.items.get(..self.len).unwrap_or(&[])
    }
}

const fn sweep(wave: Wave, from: f64, to: f64, seconds: f64, gain: f64) -> Sweep {
    Sweep {
        wave,
        from,
        to: if to > MIN_END_HZ { to } else { MIN_END_HZ },
        seconds,
        gain,
        delay: 0.0,
    }
}

// Effects, numbered as the `kinetix_synth_sfx` import.
const PADDLE: u32 = 1;
const WALL: u32 = 2;
const BRICK: u32 = 3;
const EXPLOSION: u32 = 4;
const POWERUP: u32 = 5;
const LASER: u32 = 6;
const LIGHTNING: u32 = 7;
const PORTAL: u32 = 8;
const LIFE_LOST: u32 = 9;
const SECTOR_CLEARED: u32 = 10;
const GAME_OVER: u32 = 11;

/// Number of effect kinds; they run from 1 to this value.
pub(super) const EFFECT_KINDS: u32 = GAME_OVER;

const PADDLE_SWEEP: Sweep = sweep(Wave::Triangle, 240.0, 440.0, 0.08, 0.25);
const WALL_SWEEP: Sweep = sweep(Wave::Sine, 180.0, 130.0, 0.06, 0.18);
const EXPLOSION_SWEEP: Sweep = sweep(Wave::Sawtooth, 120.0, 28.0, 0.35, 0.38);
const POWERUP_SWEEP: Sweep = sweep(Wave::Triangle, 440.0, 880.0, 0.18, 0.28);
const LASER_SWEEP: Sweep = sweep(Wave::Sawtooth, 980.0, 210.0, 0.075, 0.20);
const LIGHTNING_SWEEP: Sweep = sweep(Wave::Square, 860.0, 290.0, 0.16, 0.26);
const PORTAL_SWEEP: Sweep = sweep(Wave::Sine, 320.0, 960.0, 0.22, 0.28);
const LIFE_LOST_SWEEP: Sweep = sweep(Wave::Triangle, 520.0, 110.0, 0.4, 0.3);

/// The brick note rises one equal-tempered semitone per combo step.
const BRICK_BASE_HZ: f64 = 310.0;
const SEMITONE_RATIO: f64 = 1.059463;
const BRICK_MAX_STEP: u32 = 16;
const BRICK_GLIDE: f64 = 1.45;
const BRICK_SECONDS: f64 = 0.09;
const BRICK_GAIN: f64 = 0.20;

/// One note per entry of `notes`, each gliding to `note * glide`, `step` seconds apart.
struct Jingle {
    wave: Wave,
    notes: [f64; MAX_SWEEPS],
    glide: f64,
    step: f64,
    seconds: f64,
    gain: f64,
}

const SECTOR_CLEARED_JINGLE: Jingle = Jingle {
    wave: Wave::Triangle,
    notes: [523.25, 659.25, 783.99, 1046.5],
    glide: 1.0,
    step: 0.08,
    seconds: 0.14,
    gain: 0.26,
};

const GAME_OVER_JINGLE: Jingle = Jingle {
    wave: Wave::Sawtooth,
    notes: [392.0, 311.13, 261.63, 196.0],
    glide: 0.92,
    step: 0.22,
    seconds: 0.3,
    gain: 0.2,
};

fn brick(param: u32) -> Sweep {
    let step = param.clamp(1, BRICK_MAX_STEP);
    let from = BRICK_BASE_HZ * SEMITONE_RATIO.powf(f64::from(step));
    sweep(
        Wave::Square,
        from,
        from * BRICK_GLIDE,
        BRICK_SECONDS,
        BRICK_GAIN,
    )
}

fn jingle(jingle: &Jingle) -> Sweeps {
    let mut sweeps = Sweeps::EMPTY;
    let mut delay_steps = 0.0;
    for &note in &jingle.notes {
        let mut one = sweep(
            jingle.wave,
            note,
            note * jingle.glide,
            jingle.seconds,
            jingle.gain,
        );
        one.delay = delay_steps * jingle.step;
        delay_steps += 1.0;
        sweeps.push(one);
    }
    sweeps
}

/// Notes of the effect `kind`; empty for an unknown kind. `param` is the combo of a brick.
pub(super) fn effect_sweeps(kind: u32, param: u32) -> Sweeps {
    match kind {
        PADDLE => Sweeps::one(PADDLE_SWEEP),
        WALL => Sweeps::one(WALL_SWEEP),
        BRICK => Sweeps::one(brick(param)),
        EXPLOSION => Sweeps::one(EXPLOSION_SWEEP),
        POWERUP => Sweeps::one(POWERUP_SWEEP),
        LASER => Sweeps::one(LASER_SWEEP),
        LIGHTNING => Sweeps::one(LIGHTNING_SWEEP),
        PORTAL => Sweeps::one(PORTAL_SWEEP),
        LIFE_LOST => Sweeps::one(LIFE_LOST_SWEEP),
        SECTOR_CLEARED => jingle(&SECTOR_CLEARED_JINGLE),
        GAME_OVER => jingle(&GAME_OVER_JINGLE),
        _ => Sweeps::EMPTY,
    }
}

/// Time between two music steps.
pub(super) const MUSIC_STEP_MS: u32 = 180;

/// Length of the bass and lead patterns, in steps.
const PATTERN_LEN: usize = 8;
const BASS_NOTES: [f64; PATTERN_LEN] = [55.0, 55.0, 65.41, 55.0, 73.42, 65.41, 82.41, 73.42];
const LEAD_NOTES: [f64; PATTERN_LEN] =
    [220.0, 261.63, 329.63, 440.0, 392.0, 329.63, 293.66, 329.63];

/// Intensity of the menus: a quieter bass.
const CALM_INTENSITY: u32 = 0;
/// From this intensity the lead joins the bass.
const LEAD_INTENSITY: u32 = 2;
/// Intensity of a boss fight: higher pitches.
const BOSS_INTENSITY: u32 = 3;

const BASS_GLIDE: f64 = 0.98;
const BASS_SECONDS: f64 = 0.14;
const BASS_CALM_GAIN: f64 = 0.04;
const BASS_GAIN: f64 = 0.07;
const BOSS_BASS_RATIO: f64 = 1.25;
const LEAD_GLIDE: f64 = 1.01;
const LEAD_SECONDS: f64 = 0.11;
const LEAD_GAIN: f64 = 0.05;
const BOSS_LEAD_RATIO: f64 = 1.5;

/// Notes of the music step number `step` (counted from the first one played).
pub(super) fn music_sweeps(step: u32, intensity: u32) -> Sweeps {
    let index = step as usize % PATTERN_LEN;
    let boss = intensity == BOSS_INTENSITY;
    let bass = BASS_NOTES.get(index).copied().unwrap_or_default()
        * if boss { BOSS_BASS_RATIO } else { 1.0 };
    let bass_gain = if intensity == CALM_INTENSITY {
        BASS_CALM_GAIN
    } else {
        BASS_GAIN
    };
    let mut sweeps = Sweeps::one(sweep(
        Wave::Sawtooth,
        bass,
        bass * BASS_GLIDE,
        BASS_SECONDS,
        bass_gain,
    ));
    // The page increments its counter before testing its parity: the lead is on odd steps.
    if intensity >= LEAD_INTENSITY && index % 2 == 1 {
        let lead = LEAD_NOTES.get(index).copied().unwrap_or_default()
            * if boss { BOSS_LEAD_RATIO } else { 1.0 };
        sweeps.push(sweep(
            Wave::Triangle,
            lead,
            lead * LEAD_GLIDE,
            LEAD_SECONDS,
            LEAD_GAIN,
        ));
    }
    sweeps
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    /// Written from the JavaScript of the page, not from the constants above.
    const REFERENCE: &str = include_str!("reference_sweeps.json");
    /// Relative error allowed between the page's floating point results and ours.
    const TOLERANCE: f64 = 1e-9;
    const BRICK_PARAMS: [u64; 6] = [0, 1, 2, 8, 16, 17];
    const REFERENCE_STEPS: usize = 16;
    const INTENSITIES: u64 = 4;

    fn wave_name(wave: Wave) -> &'static str {
        match wave {
            Wave::Sine => "sine",
            Wave::Square => "square",
            Wave::Sawtooth => "sawtooth",
            Wave::Triangle => "triangle",
        }
    }

    fn assert_same(actual: &Sweeps, expected: &Value, context: &str) {
        let expected = expected.as_array().expect("sweep list");
        assert_eq!(actual.as_slice().len(), expected.len(), "{context}");
        for (sweep, reference) in actual.as_slice().iter().zip(expected) {
            assert_eq!(wave_name(sweep.wave), reference["wave"], "{context}");
            for (field, value) in [
                ("from", sweep.from),
                ("to", sweep.to),
                ("seconds", sweep.seconds),
                ("gain", sweep.gain),
                ("delay", sweep.delay),
            ] {
                let wanted = reference[field].as_f64().expect("number");
                assert!(
                    (value - wanted).abs() <= TOLERANCE * wanted.abs().max(1.0),
                    "{context} {field}: {value} instead of {wanted}"
                );
            }
        }
    }

    fn reference() -> Value {
        serde_json::from_str(REFERENCE).expect("valid fixture")
    }

    #[test]
    fn effects_are_those_of_the_page() {
        let reference = reference();
        let effects = reference["effects"].as_array().expect("effects");
        let mut seen = Vec::new();
        for effect in effects {
            let kind = effect["kind"].as_u64().expect("kind");
            let param = effect["param"].as_u64().expect("param");
            seen.push((kind, param));
            assert_same(
                &effect_sweeps(kind as u32, param as u32),
                &effect["sweeps"],
                &format!("kind {kind} param {param}"),
            );
        }
        let brick = u64::from(BRICK);
        let wanted: Vec<(u64, u64)> = (1..=u64::from(EFFECT_KINDS))
            .flat_map(|kind| {
                let params: &[u64] = if kind == brick { &BRICK_PARAMS } else { &[0] };
                params.iter().map(move |&param| (kind, param))
            })
            .collect();
        assert_eq!(seen, wanted);
    }

    #[test]
    fn music_is_that_of_the_page() {
        let reference = reference();
        assert_eq!(reference["music_step_ms"], MUSIC_STEP_MS);
        let music = reference["music"].as_array().expect("music");
        assert_eq!(music.len() as u64, INTENSITIES);
        for (wanted, entry) in (0..INTENSITIES).zip(music) {
            assert_eq!(entry["intensity"], wanted);
            let steps = entry["steps"].as_array().expect("steps");
            assert_eq!(steps.len(), REFERENCE_STEPS);
            for (step, sweeps) in (0..).zip(steps) {
                assert_same(
                    &music_sweeps(step, wanted as u32),
                    sweeps,
                    &format!("intensity {wanted} step {step}"),
                );
            }
        }
    }

    #[test]
    fn unknown_kinds_are_silent() {
        for kind in [0, EFFECT_KINDS + 1, u32::MAX] {
            assert!(effect_sweeps(kind, 0).as_slice().is_empty());
        }
    }
}
