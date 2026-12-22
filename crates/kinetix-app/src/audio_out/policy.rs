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

//! When to open, play, pause and drop the output stream.
//!
//! Pure: time, the game's wish and the stream's reports come in, one action and the delay before the
//! next step come out. The thread in the parent module only carries the actions out.

use std::time::Duration;

/// Longest sleep between two steps: nothing signals a change of the game's wish or a silent stall.
pub(super) const TICK: Duration = Duration::from_millis(100);

/// Time left to the system between dropping a failed stream and opening the next one.
pub(super) const REOPEN_DELAY: Duration = Duration::from_millis(250);

/// Time between two attempts when there is no device, it refuses to open, or its stream dies
/// before it has really played.
pub(super) const RETRY_DELAY: Duration = Duration::from_millis(2500);

/// Data callbacks from which a stream has really played: about half a second of 10 ms buffers.
pub(super) const MIN_PLAYED_CALLBACKS: u64 = 50;

/// How long a playing stream may go without asking for data before it is replaced. A lost device
/// can leave a stream waiting for ever without reporting anything.
pub(super) const STALL_LIMIT: Duration = Duration::from_secs(2);

/// How long a stream keeps playing once unwanted, so that a short silence does not stop it.
pub(super) const PAUSE_GRACE: Duration = Duration::from_secs(3);

/// What the thread knows at one step.
#[derive(Clone, Copy, Debug)]
pub(super) struct Inputs {
    /// Time since the thread started.
    pub now: Duration,
    /// Whether anything can be heard.
    pub wanted: bool,
    /// Whether the current stream has reported an error that ends it.
    pub failed: bool,
    /// Data callbacks of the current stream so far.
    pub callbacks: u64,
}

/// What the thread has to do with the stream.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Action {
    Nothing,
    /// Open a stream, then report the result with [`Policy::opened`].
    Open,
    Drop,
    Play,
    Pause,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Step {
    pub action: Action,
    /// How long to sleep before the next step.
    pub delay: Duration,
}

#[derive(Clone, Copy, Debug)]
enum State {
    /// No stream; none is to be opened before `retry_at`.
    Closed { retry_at: Duration },
    /// A stream that is open and not playing.
    Paused,
    Playing {
        /// Since when the stream has been unwanted.
        unwanted_since: Option<Duration>,
        /// Callback count last seen to change, and when.
        callbacks: u64,
        moved_at: Duration,
    },
}

#[derive(Debug)]
pub(super) struct Policy {
    state: State,
}

impl Policy {
    pub(super) fn new() -> Self {
        Self {
            state: State::Closed {
                retry_at: Duration::ZERO,
            },
        }
    }

    pub(super) fn step(&mut self, inputs: Inputs) -> Step {
        let Inputs {
            now,
            wanted,
            failed,
            callbacks,
        } = inputs;
        match self.state {
            State::Closed { retry_at } => {
                if wanted && now >= retry_at {
                    step(Action::Open, TICK)
                } else {
                    let left = retry_at.saturating_sub(now);
                    let delay = if left.is_zero() { TICK } else { left.min(TICK) };
                    step(Action::Nothing, delay)
                }
            }
            State::Paused | State::Playing { .. } if failed => {
                self.close(now, reopen_wait(callbacks))
            }
            State::Paused => {
                if wanted {
                    self.state = State::Playing {
                        unwanted_since: None,
                        callbacks,
                        moved_at: now,
                    };
                    step(Action::Play, TICK)
                } else {
                    step(Action::Nothing, TICK)
                }
            }
            State::Playing {
                unwanted_since,
                callbacks: seen,
                moved_at,
            } => {
                let unwanted_since = (!wanted).then(|| unwanted_since.unwrap_or(now));
                if unwanted_since.is_some_and(|since| now.saturating_sub(since) >= PAUSE_GRACE) {
                    self.state = State::Paused;
                    return step(Action::Pause, TICK);
                }
                let moved_at = if callbacks == seen { moved_at } else { now };
                if now.saturating_sub(moved_at) >= STALL_LIMIT {
                    return self.close(now, reopen_wait(callbacks));
                }
                self.state = State::Playing {
                    unwanted_since,
                    callbacks,
                    moved_at,
                };
                step(Action::Nothing, TICK)
            }
        }
    }

    /// Takes the result of the [`Action::Open`] just asked for and returns the delay before the
    /// next step.
    pub(super) fn opened(&mut self, now: Duration, success: bool) -> Duration {
        if success {
            // Streams do not start by themselves: the next step, taken at once, plays it if it is
            // still wanted by then.
            self.state = State::Paused;
            Duration::ZERO
        } else {
            self.state = State::Closed {
                retry_at: now.saturating_add(RETRY_DELAY),
            };
            TICK
        }
    }

    fn close(&mut self, now: Duration, wait: Duration) -> Step {
        self.state = State::Closed {
            retry_at: now.saturating_add(wait),
        };
        step(Action::Drop, REOPEN_DELAY)
    }
}

/// Wait before replacing a stream. One that dies before it has really played would most likely
/// die the same way again: it is retried at the pace of a refused opening.
fn reopen_wait(callbacks: u64) -> Duration {
    if callbacks < MIN_PLAYED_CALLBACKS {
        RETRY_DELAY
    } else {
        REOPEN_DELAY
    }
}

fn step(action: Action, delay: Duration) -> Step {
    Step { action, delay }
}

#[cfg(test)]
mod tests;
