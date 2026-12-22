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

//! The permanent thread that owns the Windows sound output.
//!
//! The system object model behind `cpal` is initialised per thread and its device enumerator is
//! shared by the whole process, so this one thread opens, owns and drops every stream. The game
//! thread never calls `cpal` and never joins this thread: a driver that hangs costs the sound, not
//! the game.

mod policy;

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread::{self, Thread};
use std::time::Instant;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use policy::{Action, Inputs, Policy};

/// Environment variable that, set to a non-empty value, keeps the output closed.
const DISABLE_VARIABLE: &str = "KINETIX_NO_SOUND";

/// Name of the audio thread, as a debugger shows it.
const THREAD_NAME: &str = "kinetix-audio";

/// Overwrites an interleaved buffer; the second argument is its number of channels.
pub type Render = Box<dyn FnMut(&mut [f32], usize) + Send>;

/// What the audio thread plays, and when.
pub struct OutputSource {
    /// Builds the renderer of a newly opened output, from its sample rate.
    pub render: Box<dyn Fn(u32) -> Render + Send>,
    /// False when nothing can be heard: the output may stop.
    pub wanted: Box<dyn Fn() -> bool + Send>,
}

/// Starts the permanent audio thread and returns at once. Any failure means silence.
pub fn spawn(source: OutputSource) {
    if std::env::var_os(DISABLE_VARIABLE).is_some_and(|value| !value.is_empty()) {
        return;
    }
    // The handle is dropped on purpose: joining a thread stuck in a driver would freeze the game.
    let _ = thread::Builder::new()
        .name(THREAD_NAME.to_owned())
        .spawn(move || run(source));
}

/// One opened stream, with what its callbacks report. Each stream has its own flag and counter, so
/// that nothing left over from a dropped one is read as news of the next.
struct Output {
    stream: cpal::Stream,
    failed: Arc<AtomicBool>,
    callbacks: Arc<AtomicU64>,
}

fn run(source: OutputSource) {
    let started = Instant::now();
    let mut policy = Policy::new();
    let mut output: Option<Output> = None;
    loop {
        let (failed, callbacks) = output.as_ref().map_or((false, 0), |open| {
            (
                open.failed.load(Ordering::Acquire),
                open.callbacks.load(Ordering::Relaxed),
            )
        });
        let step = policy.step(Inputs {
            now: started.elapsed(),
            wanted: (source.wanted)(),
            failed,
            callbacks,
        });
        let mut delay = step.delay;
        match step.action {
            Action::Nothing => {}
            Action::Open => {
                output = open(&source, thread::current());
                delay = policy.opened(started.elapsed(), output.is_some());
            }
            Action::Drop => output = None,
            Action::Play => {
                if let Some(open) = &output {
                    if open.stream.play().is_err() {
                        open.failed.store(true, Ordering::Release);
                    }
                }
            }
            Action::Pause => {
                if let Some(open) = &output {
                    if open.stream.pause().is_err() {
                        open.failed.store(true, Ordering::Release);
                    }
                }
            }
        }
        // An error callback cuts this short; an early return only brings the next step forward.
        thread::park_timeout(delay);
    }
}

/// Opens a stream on the current default device, not yet playing. `audio` is the thread to wake
/// when the stream fails.
///
/// The device is never formatted or asked for its description: both can panic, and a panic closes
/// the game.
fn open(source: &OutputSource, audio: Thread) -> Option<Output> {
    let device = cpal::default_host().default_output_device()?;
    let config = device.default_output_config().ok()?.config();
    let channels = usize::from(config.channels);
    let mut render = (source.render)(config.sample_rate);

    let failed = Arc::new(AtomicBool::new(false));
    let callbacks = Arc::new(AtomicU64::new(0));
    let failed_report = Arc::clone(&failed);
    let callback_report = Arc::clone(&callbacks);

    // f32 whatever the device's own format is: the system converts.
    let stream = device
        .build_output_stream(
            config,
            move |data: &mut [f32], _: &cpal::OutputCallbackInfo| {
                render(data, channels);
                callback_report.fetch_add(1, Ordering::Relaxed);
            },
            move |error: cpal::Error| {
                if is_fatal(error.kind()) {
                    failed_report.store(true, Ordering::Release);
                    audio.unpark();
                }
            },
            None,
        )
        .ok()?;

    Some(Output {
        stream,
        failed,
        callbacks,
    })
}

/// Whether a stream that reports this error has to be replaced. The others are notices about a
/// stream that goes on playing.
fn is_fatal(kind: cpal::ErrorKind) -> bool {
    !matches!(
        kind,
        cpal::ErrorKind::Xrun | cpal::ErrorKind::RealtimeDenied | cpal::ErrorKind::DeviceChanged
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notices_about_a_live_stream_do_not_replace_it() {
        assert!(!is_fatal(cpal::ErrorKind::Xrun));
        assert!(!is_fatal(cpal::ErrorKind::RealtimeDenied));
        assert!(!is_fatal(cpal::ErrorKind::DeviceChanged));
    }

    #[test]
    fn a_lost_or_outdated_stream_is_replaced() {
        assert!(is_fatal(cpal::ErrorKind::StreamInvalidated));
        assert!(is_fatal(cpal::ErrorKind::DeviceNotAvailable));
        assert!(is_fatal(cpal::ErrorKind::BackendError));
        assert!(is_fatal(cpal::ErrorKind::Other));
    }
}
