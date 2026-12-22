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

use super::*;

/// What a simulated stream does while it is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Behaviour {
    Healthy,
    Refuses,
    FailsAtOnce,
    FailsAfterOneCallback,
    Stalls,
}

/// Time between two data callbacks of a healthy stream.
const BUFFER: Duration = Duration::from_millis(10);

/// Drives a policy the way the thread does, on a simulated clock.
struct Bench {
    policy: Policy,
    now: Duration,
    wanted: bool,
    failed: bool,
    callbacks: u64,
    behaviour: Behaviour,
    playing: bool,
    log: Vec<(Duration, Action)>,
}

impl Bench {
    fn new(behaviour: Behaviour) -> Self {
        Self {
            policy: Policy::new(),
            now: Duration::ZERO,
            wanted: true,
            failed: false,
            callbacks: 0,
            behaviour,
            playing: false,
            log: Vec::new(),
        }
    }

    /// One step of the thread, then the sleep it asks for.
    fn turn(&mut self) -> Step {
        let step = self.policy.step(Inputs {
            now: self.now,
            wanted: self.wanted,
            failed: self.failed,
            callbacks: self.callbacks,
        });
        let mut delay = step.delay;
        if step.action != Action::Nothing {
            self.log.push((self.now, step.action));
        }
        match step.action {
            Action::Open => {
                let success = self.behaviour != Behaviour::Refuses;
                self.failed = false;
                self.callbacks = 0;
                delay = self.policy.opened(self.now, success);
            }
            Action::Drop => {
                self.playing = false;
                self.failed = false;
                self.callbacks = 0;
            }
            Action::Play => self.playing = true,
            Action::Pause => self.playing = false,
            Action::Nothing => {}
        }
        self.now += delay;
        if self.playing {
            match self.behaviour {
                Behaviour::Healthy => {
                    self.callbacks += (delay.as_millis() / BUFFER.as_millis()) as u64;
                }
                Behaviour::FailsAtOnce => self.failed = true,
                Behaviour::FailsAfterOneCallback => {
                    self.callbacks = 1;
                    self.failed = true;
                }
                Behaviour::Refuses | Behaviour::Stalls => {}
            }
        }
        step
    }

    fn run_for(&mut self, duration: Duration) {
        let end = self.now + duration;
        while self.now < end {
            self.turn();
        }
    }

    fn actions(&self) -> Vec<Action> {
        self.log.iter().map(|&(_, action)| action).collect()
    }

    fn times_of(&self, wanted: Action) -> Vec<Duration> {
        self.log
            .iter()
            .filter(|&&(_, action)| action == wanted)
            .map(|&(time, _)| time)
            .collect()
    }
}

fn seconds(count: u64) -> Duration {
    Duration::from_secs(count)
}

#[test]
fn a_wanted_stream_is_opened_and_played_at_once() {
    let mut bench = Bench::new(Behaviour::Healthy);
    bench.run_for(seconds(10));
    assert_eq!(bench.actions(), [Action::Open, Action::Play]);
    assert_eq!(bench.times_of(Action::Play), [Duration::ZERO]);
}

#[test]
fn nothing_is_opened_while_unwanted() {
    let mut bench = Bench::new(Behaviour::Healthy);
    bench.wanted = false;
    bench.run_for(seconds(60));
    assert!(bench.log.is_empty());

    bench.wanted = true;
    let asked = bench.now;
    bench.run_for(seconds(1));
    assert_eq!(bench.times_of(Action::Play), [asked]);
}

#[test]
fn a_wish_withdrawn_during_the_opening_leaves_the_stream_paused() {
    let mut policy = Policy::new();
    let mut inputs = Inputs {
        now: Duration::ZERO,
        wanted: true,
        failed: false,
        callbacks: 0,
    };
    assert_eq!(policy.step(inputs).action, Action::Open);
    assert_eq!(policy.opened(inputs.now, true), Duration::ZERO);
    inputs.wanted = false;
    assert_eq!(policy.step(inputs).action, Action::Nothing);
}

#[test]
fn a_refused_opening_is_retried_at_the_slow_pace() {
    let mut bench = Bench::new(Behaviour::Refuses);
    bench.run_for(seconds(10));
    let opens = bench.times_of(Action::Open);
    assert_eq!(opens.len(), 4);
    for pair in opens.windows(2) {
        assert_eq!(pair[1] - pair[0], RETRY_DELAY);
    }
}

#[test]
fn a_device_that_appears_later_is_picked_up() {
    let mut bench = Bench::new(Behaviour::Refuses);
    bench.run_for(seconds(4));
    bench.behaviour = Behaviour::Healthy;
    bench.run_for(seconds(3));
    assert!(bench.playing);
}

#[test]
fn a_changed_headset_is_dropped_then_reopened_after_the_pause() {
    let mut bench = Bench::new(Behaviour::Healthy);
    bench.run_for(seconds(1));
    bench.failed = true;
    let failed_at = bench.now;
    bench.run_for(seconds(1));
    assert_eq!(
        bench.actions(),
        [
            Action::Open,
            Action::Play,
            Action::Drop,
            Action::Open,
            Action::Play
        ]
    );
    assert_eq!(bench.times_of(Action::Drop), [failed_at]);
    assert_eq!(bench.times_of(Action::Open)[1], failed_at + REOPEN_DELAY);
}

#[test]
fn an_early_wake_does_not_shorten_the_pause_before_reopening() {
    let mut policy = Policy::new();
    let mut inputs = Inputs {
        now: Duration::ZERO,
        wanted: true,
        failed: false,
        callbacks: 0,
    };
    policy.step(inputs);
    policy.opened(inputs.now, true);
    assert_eq!(policy.step(inputs).action, Action::Play);
    inputs.callbacks = MIN_PLAYED_CALLBACKS;
    inputs.failed = true;
    assert_eq!(policy.step(inputs).action, Action::Drop);
    inputs.failed = false;
    inputs.callbacks = 0;
    inputs.now = REOPEN_DELAY - Duration::from_millis(1);
    assert_eq!(
        policy.step(inputs),
        step(Action::Nothing, Duration::from_millis(1))
    );
    inputs.now = REOPEN_DELAY;
    assert_eq!(policy.step(inputs).action, Action::Open);
}

#[test]
fn a_stream_that_stops_asking_for_data_is_replaced() {
    let mut bench = Bench::new(Behaviour::Healthy);
    bench.run_for(seconds(5));
    bench.behaviour = Behaviour::Stalls;
    let stalled_at = bench.now;
    bench.run_for(seconds(3));
    let drops = bench.times_of(Action::Drop);
    assert_eq!(drops.len(), 1);
    let waited = drops[0] - stalled_at;
    assert!(waited >= STALL_LIMIT - TICK && waited <= STALL_LIMIT + TICK);
    assert_eq!(bench.times_of(Action::Open).len(), 2);
}

#[test]
fn an_unwanted_stream_is_paused_only_after_the_grace() {
    let mut bench = Bench::new(Behaviour::Healthy);
    bench.run_for(seconds(1));
    bench.wanted = false;
    let unwanted_at = bench.now;
    bench.run_for(seconds(10));
    assert_eq!(bench.times_of(Action::Pause), [unwanted_at + PAUSE_GRACE]);
    assert!(bench.times_of(Action::Drop).is_empty());
}

#[test]
fn a_short_silence_does_not_pause_and_restarts_the_grace() {
    let mut bench = Bench::new(Behaviour::Healthy);
    for _ in 0..5 {
        bench.wanted = false;
        bench.run_for(seconds(2));
        bench.wanted = true;
        bench.run_for(seconds(1));
    }
    assert_eq!(bench.actions(), [Action::Open, Action::Play]);
}

#[test]
fn a_paused_stream_is_not_watched_and_resumes_at_once() {
    let mut bench = Bench::new(Behaviour::Healthy);
    bench.run_for(seconds(1));
    bench.wanted = false;
    bench.run_for(seconds(60));
    bench.wanted = true;
    let asked = bench.now;
    bench.run_for(seconds(5));
    assert_eq!(
        bench.actions(),
        [Action::Open, Action::Play, Action::Pause, Action::Play]
    );
    assert_eq!(bench.times_of(Action::Play)[1], asked);
}

#[test]
fn an_error_while_paused_drops_the_stream_and_waits_to_be_wanted() {
    let mut bench = Bench::new(Behaviour::Healthy);
    bench.run_for(seconds(1));
    bench.wanted = false;
    bench.run_for(seconds(5));
    bench.failed = true;
    bench.run_for(seconds(30));
    assert_eq!(
        bench.actions(),
        [Action::Open, Action::Play, Action::Pause, Action::Drop]
    );
    bench.wanted = true;
    bench.run_for(seconds(1));
    assert!(bench.playing);
}

#[test]
fn a_clock_that_does_not_move_neither_reopens_nor_spins() {
    let mut policy = Policy::new();
    let inputs = Inputs {
        now: seconds(7),
        wanted: true,
        failed: false,
        callbacks: 0,
    };
    assert_eq!(policy.step(inputs).action, Action::Open);
    policy.opened(inputs.now, false);
    for _ in 0..100 {
        assert_eq!(policy.step(inputs), step(Action::Nothing, TICK));
    }
}

#[test]
fn a_stream_that_always_fails_respects_the_delay_between_attempts() {
    for behaviour in [
        Behaviour::Refuses,
        Behaviour::FailsAtOnce,
        Behaviour::Stalls,
    ] {
        let mut bench = Bench::new(behaviour);
        bench.run_for(seconds(60));
        let opens = bench.times_of(Action::Open);
        assert!(opens.len() > 1, "{behaviour:?}");
        for pair in opens.windows(2) {
            assert!(pair[1] - pair[0] >= REOPEN_DELAY, "{behaviour:?}");
        }
    }
}

#[test]
fn a_stream_that_never_asks_for_data_is_retried_at_the_slow_pace() {
    for behaviour in [Behaviour::FailsAtOnce, Behaviour::Stalls] {
        let mut bench = Bench::new(behaviour);
        bench.run_for(seconds(60));
        let drops = bench.times_of(Action::Drop);
        let opens = bench.times_of(Action::Open);
        assert!(opens.len() > 1, "{behaviour:?}");
        for (dropped, reopened) in drops.iter().zip(opens.iter().skip(1)) {
            assert_eq!(*reopened - *dropped, RETRY_DELAY, "{behaviour:?}");
        }
    }
}

#[test]
fn a_stream_that_has_played_is_reopened_quickly_after_a_silent_one() {
    let mut bench = Bench::new(Behaviour::FailsAtOnce);
    bench.run_for(seconds(1));
    bench.behaviour = Behaviour::Healthy;
    bench.run_for(seconds(4));
    assert!(bench.playing);
    bench.failed = true;
    let failed_at = bench.now;
    bench.run_for(seconds(1));
    assert_eq!(
        bench.times_of(Action::Open).last(),
        Some(&(failed_at + REOPEN_DELAY))
    );
}

#[test]
fn a_stream_that_always_dies_after_one_callback_is_retried_at_the_slow_pace() {
    let mut bench = Bench::new(Behaviour::FailsAfterOneCallback);
    bench.run_for(seconds(60));
    let drops = bench.times_of(Action::Drop);
    let opens = bench.times_of(Action::Open);
    assert!(opens.len() > 1);
    for (dropped, reopened) in drops.iter().zip(opens.iter().skip(1)) {
        assert_eq!(*reopened - *dropped, RETRY_DELAY);
    }
}

#[test]
fn a_stream_that_fails_while_paused_follows_the_same_rule() {
    for (callbacks, wait) in [
        (MIN_PLAYED_CALLBACKS - 1, RETRY_DELAY),
        (MIN_PLAYED_CALLBACKS, REOPEN_DELAY),
    ] {
        let mut policy = Policy::new();
        let mut inputs = Inputs {
            now: Duration::ZERO,
            wanted: true,
            failed: false,
            callbacks: 0,
        };
        policy.step(inputs);
        policy.opened(inputs.now, true);
        inputs.callbacks = callbacks;
        inputs.failed = true;
        assert_eq!(policy.step(inputs).action, Action::Drop);
        inputs.failed = false;
        inputs.now = wait - Duration::from_millis(1);
        assert_eq!(policy.step(inputs).action, Action::Nothing, "{callbacks}");
        inputs.now = wait;
        assert_eq!(policy.step(inputs).action, Action::Open, "{callbacks}");
    }
}
