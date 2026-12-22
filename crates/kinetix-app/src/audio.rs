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

use kinetix_app::menu::VOLUME_MAX;
#[cfg(target_arch = "wasm32")]
use kinetix_app::shared_level::{MAX_FRAGMENT_LEN, MAX_IMPORT_LEN};
use kinetix_core::level_code::LevelCodeError;
#[cfg(not(target_arch = "wasm32"))]
use std::sync::atomic::{AtomicBool, Ordering};

#[cfg(target_arch = "wasm32")]
#[link(wasm_import_module = "env")]
extern "C" {
    fn kinetix_synth_sfx(kind: u32, param: u32);
    fn kinetix_set_music(enabled: u32, intensity: u32);
    fn kinetix_set_volumes(sfx_percent: u32, music_percent: u32);
    fn kinetix_share_level(
        code_ptr: *const u8,
        code_len: u32,
        msg_ptr: *const u8,
        msg_len: u32,
        copy_ptr: *const u8,
        copy_len: u32,
        close_ptr: *const u8,
        close_len: u32,
    );
    fn kinetix_share_text(
        text_ptr: *const u8,
        text_len: u32,
        msg_ptr: *const u8,
        msg_len: u32,
        copy_ptr: *const u8,
        copy_len: u32,
        close_ptr: *const u8,
        close_len: u32,
    ) -> u32;
    fn kinetix_fragment_len() -> u32;
    fn kinetix_fragment_read(buf_ptr: *mut u8, buf_cap: u32) -> i32;
    fn kinetix_address_len() -> u32;
    fn kinetix_address_read(buf_ptr: *mut u8, buf_cap: u32) -> i32;
    fn kinetix_request_import_level(
        msg_ptr: *const u8,
        msg_len: u32,
        ph_ptr: *const u8,
        ph_len: u32,
        import_ptr: *const u8,
        import_len: u32,
        close_ptr: *const u8,
        close_len: u32,
    );
    fn kinetix_poll_imported_level(buf_ptr: *mut u8, max_len: u32) -> i32;
    fn kinetix_set_lang(lang_fr: u32);
    fn kinetix_set_pointer_lock(enabled: u32);
    fn kinetix_set_pointer_bounds(left_css_px: f32, right_css_px: f32);
    fn kinetix_sync_pointer_x(css_x: f32);
    fn kinetix_pointer_lock_active() -> u32;
    fn kinetix_set_resume_mask(mask: u32);
    fn kinetix_is_touch_device() -> u32;
}

/// The native synthesiser and the output that plays it.
#[cfg(windows)]
mod platform {
    use crate::audio_out::{self, OutputSource};
    use kinetix_app::synth::{Mixer, SoundControl};
    use std::cell::Cell;
    use std::sync::Arc;
    use std::thread;
    use std::time::{Duration, Instant};

    /// Longest wait, on closing, for the mixer to have rendered its ramp down.
    const CLOSE_WAIT: Duration = Duration::from_millis(60);
    /// Sleep between two looks at the ramp.
    const CLOSE_POLL: Duration = Duration::from_millis(5);
    /// Time left to the device to play what was rendered: leaving at once would cut the ramp
    /// still in its buffer.
    const CLOSE_DRAIN: Duration = Duration::from_millis(40);

    pub struct Sound {
        control: Arc<SoundControl>,
        /// The control takes it together with the music switch, which can change on its own.
        intensity: Cell<u32>,
    }

    impl Sound {
        pub fn new() -> Self {
            Self {
                control: Arc::new(SoundControl::new()),
                intensity: Cell::new(0),
            }
        }

        pub fn set_switches(&self, muted: bool, music_enabled: bool) {
            self.control.set_sfx_enabled(!muted);
            self.control.set_music(music_enabled, self.intensity.get());
        }

        /// Takes effect with the next [`Sound::set_switches`].
        pub fn set_intensity(&self, intensity: u32) {
            self.intensity.set(intensity);
        }

        pub fn set_volumes(&self, sfx_percent: u8, music_percent: u8) {
            self.control.set_volumes(sfx_percent, music_percent);
        }

        pub fn push_effect(&self, kind: u32, param: u32) {
            // A dropped effect is simply not heard.
            let _ = self.control.push_effect(kind, param);
        }

        pub fn start(&self) {
            self.control.start();
            let played = Arc::clone(&self.control);
            let wanted = Arc::clone(&self.control);
            audio_out::spawn(OutputSource {
                render: Box::new(move |sample_rate| {
                    let mut mixer = Mixer::new(Arc::clone(&played), sample_rate);
                    Box::new(move |out, channels| mixer.render(out, channels))
                }),
                wanted: Box::new(move || wanted.wants_output()),
            });
        }

        pub fn set_active(&self, active: bool) {
            self.control.set_active(active);
        }

        pub fn close(&self) {
            if !self.control.wants_output() {
                return;
            }
            self.control.fade_out();
            let asked = Instant::now();
            if wait_for_fade(
                || self.control.is_faded_out(),
                || asked.elapsed(),
                thread::sleep,
            ) {
                thread::sleep(CLOSE_DRAIN);
            }
        }
    }

    /// Sleeps until the fade is over or the wait is spent. False when nothing rendered the ramp,
    /// for instance without a device.
    fn wait_for_fade(
        faded: impl Fn() -> bool,
        elapsed: impl Fn() -> Duration,
        mut sleep: impl FnMut(Duration),
    ) -> bool {
        while !faded() {
            if elapsed() >= CLOSE_WAIT {
                return false;
            }
            sleep(CLOSE_POLL);
        }
        true
    }

    // `start` is never called here: it would open the device of the machine.
    #[cfg(test)]
    mod tests {
        use super::*;

        const PADDLE: u32 = 1;

        /// A control as after `start`, without its output.
        fn started() -> Sound {
            let sound = Sound::new();
            sound.control.start();
            sound
        }

        #[test]
        fn no_output_is_wanted_before_start() {
            let sound = Sound::new();
            sound.set_volumes(100, 100);
            sound.set_intensity(1);
            sound.set_switches(false, true);
            sound.set_active(true);
            assert!(!sound.control.wants_output());
            assert!(!sound.control.push_effect(PADDLE, 0));
        }

        #[test]
        fn the_switches_of_the_game_reach_the_control() {
            let sound = started();
            sound.set_switches(true, true);
            assert!(!sound.control.push_effect(PADDLE, 0), "muted");
            assert!(sound.control.wants_output(), "music alone");
            sound.set_switches(true, false);
            assert!(!sound.control.wants_output());
            sound.set_switches(false, false);
            assert!(sound.control.wants_output(), "effects alone");
            assert!(sound.control.push_effect(PADDLE, 0));
        }

        #[test]
        fn closing_does_not_wait_when_nothing_can_be_heard() {
            let sound = started();
            sound.set_active(false);
            sound.close();
            sound.set_active(true);
            // Closing did not ask for the fade: new sounds are still taken.
            assert!(sound.control.push_effect(PADDLE, 0));
        }

        #[test]
        fn the_wait_for_the_fade_is_bounded() {
            let slept = Cell::new(Duration::ZERO);
            let sleep = |step| slept.set(slept.get() + step);
            assert!(!wait_for_fade(|| false, || slept.get(), sleep));
            assert_eq!(slept.get(), CLOSE_WAIT);
            assert!(CLOSE_WAIT + CLOSE_DRAIN <= Duration::from_millis(100));
        }

        #[test]
        fn the_wait_ends_with_the_fade() {
            let slept = Cell::new(Duration::ZERO);
            let sleep = |step| slept.set(slept.get() + step);
            assert!(wait_for_fade(
                || slept.get() >= CLOSE_POLL,
                || slept.get(),
                sleep
            ));
            assert_eq!(slept.get(), CLOSE_POLL);
        }
    }
}

/// No native sound: the web page plays its own, and the other systems are silent.
#[cfg(not(windows))]
mod platform {
    pub struct Sound;

    impl Sound {
        pub fn new() -> Self {
            Self
        }
        pub fn set_switches(&self, _muted: bool, _music_enabled: bool) {}
        pub fn set_intensity(&self, _intensity: u32) {}
        pub fn set_volumes(&self, _sfx_percent: u8, _music_percent: u8) {}
        pub fn push_effect(&self, _kind: u32, _param: u32) {}
        pub fn start(&self) {}
        pub fn set_active(&self, _active: bool) {}
        #[cfg(not(target_arch = "wasm32"))]
        pub fn close(&self) {}
    }
}

pub struct SoundBank {
    sound: platform::Sound,
    /// Sound effects off; the volume is kept for when they come back.
    pub muted: bool,
    pub music_enabled: bool,
    /// Last audible level of the sound effects, in percent.
    pub sfx_volume: u8,
    /// Last audible level of the music, in percent.
    pub music_volume: u8,
}

impl SoundBank {
    pub async fn init() -> Self {
        Self {
            sound: platform::Sound::new(),
            muted: false,
            music_enabled: true,
            sfx_volume: VOLUME_MAX,
            music_volume: VOLUME_MAX,
        }
    }

    /// Hands the volume levels and the switches to the synthesiser.
    pub fn apply_volumes(&self) {
        #[cfg(target_arch = "wasm32")]
        unsafe {
            kinetix_set_volumes(u32::from(self.sfx_volume), u32::from(self.music_volume));
        }
        self.hand_over();
    }

    fn hand_over(&self) {
        self.sound.set_switches(self.muted, self.music_enabled);
        self.sound.set_volumes(self.sfx_volume, self.music_volume);
    }

    /// Lets the sound be heard; to be called once the saved settings are applied (the web page
    /// does this by itself).
    pub fn start(&self) {
        self.hand_over();
        self.sound.start();
    }

    /// Silences the game while its window is not in front (the web page does this by itself).
    pub fn set_active(&self, active: bool) {
        self.sound.set_active(active);
    }

    /// Ramps the sound down before the program ends.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn close(&self) {
        self.sound.close();
    }

    fn emit(&self, kind: u32, param: u32) {
        if self.muted {
            return;
        }
        #[cfg(target_arch = "wasm32")]
        unsafe {
            kinetix_synth_sfx(kind, param);
        }
        self.sound.push_effect(kind, param);
    }

    pub fn update_music(&self, boss_active: bool, combo: u32, in_menu: bool) {
        let intensity = if in_menu {
            0
        } else if boss_active {
            3
        } else if combo >= 6 {
            2
        } else {
            1
        };
        #[cfg(target_arch = "wasm32")]
        unsafe {
            kinetix_set_music(u32::from(self.music_enabled), intensity);
        }
        // The switches are public fields that other modules set: this runs every frame.
        self.sound.set_intensity(intensity);
        self.sound.set_switches(self.muted, self.music_enabled);
    }

    pub fn play_paddle(&self) {
        self.emit(1, 0);
    }
    pub fn play_wall(&self) {
        self.emit(2, 0);
    }
    pub fn play_brick(&self, combo: u32) {
        self.emit(3, combo);
    }
    pub fn play_explosion(&self) {
        self.emit(4, 0);
    }
    pub fn play_powerup(&self) {
        self.emit(5, 0);
    }
    pub fn play_laser(&self) {
        self.emit(6, 0);
    }
    pub fn play_lightning(&self) {
        self.emit(7, 0);
    }
    pub fn play_portal(&self) {
        self.emit(8, 0);
    }
    pub fn play_life_lost(&self) {
        self.emit(9, 0);
    }
    pub fn play_sector_cleared(&self) {
        self.emit(10, 0);
    }
    pub fn play_game_over(&self) {
        self.emit(11, 0);
    }
}

/// Hands the level code to the player (web: clipboard + non-blocking DOM modal; native:
/// clipboard). False when the code could not be handed over.
#[cfg(target_arch = "wasm32")]
pub fn share_level_code(code: &str, message: &str, copy_label: &str, close_label: &str) -> bool {
    unsafe {
        kinetix_share_level(
            code.as_ptr(),
            code.len() as u32,
            message.as_ptr(),
            message.len() as u32,
            copy_label.as_ptr(),
            copy_label.len() as u32,
            close_label.as_ptr(),
            close_label.len() as u32,
        );
    }
    true
}

#[cfg(not(target_arch = "wasm32"))]
pub fn share_level_code(code: &str, _message: &str, _copy_label: &str, _close_label: &str) -> bool {
    macroquad::miniquad::window::clipboard_set(code);
    // Setting reports nothing: read back to know whether it worked.
    macroquad::miniquad::window::clipboard_get().as_deref() == Some(code)
}

/// How a shared text left the game.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shared {
    /// The share sheet of the system took it.
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    Sheet,
    /// It was copied to the clipboard.
    Copied,
    Failed,
}

/// Result code of the page: the share sheet was opened.
#[cfg(target_arch = "wasm32")]
const WEB_SHARED_SHEET: u32 = 1;
/// Result code of the page: the text was copied and shown in the dialog.
#[cfg(target_arch = "wasm32")]
const WEB_SHARED_COPIED: u32 = 2;

/// Shares a text (web: the share sheet when the browser has one, else clipboard and the DOM
/// dialog; native: clipboard).
#[cfg(target_arch = "wasm32")]
pub fn share_text(text: &str, message: &str, copy_label: &str, close_label: &str) -> Shared {
    let code = unsafe {
        kinetix_share_text(
            text.as_ptr(),
            text.len() as u32,
            message.as_ptr(),
            message.len() as u32,
            copy_label.as_ptr(),
            copy_label.len() as u32,
            close_label.as_ptr(),
            close_label.len() as u32,
        )
    };
    match code {
        WEB_SHARED_SHEET => Shared::Sheet,
        WEB_SHARED_COPIED => Shared::Copied,
        _ => Shared::Failed,
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn share_text(text: &str, message: &str, copy_label: &str, close_label: &str) -> Shared {
    if share_level_code(text, message, copy_label, close_label) {
        Shared::Copied
    } else {
        Shared::Failed
    }
}

/// Set by a native import request, consumed by the next poll.
#[cfg(not(target_arch = "wasm32"))]
static NATIVE_IMPORT_REQUESTED: AtomicBool = AtomicBool::new(false);

/// Asks for a level code to import: the non-blocking DOM modal on the web, the clipboard natively.
#[allow(unused_variables)]
pub fn request_import_level_code(
    message: &str,
    placeholder: &str,
    import_label: &str,
    close_label: &str,
) {
    #[cfg(not(target_arch = "wasm32"))]
    NATIVE_IMPORT_REQUESTED.store(true, Ordering::Relaxed);
    #[cfg(target_arch = "wasm32")]
    unsafe {
        kinetix_request_import_level(
            message.as_ptr(),
            message.len() as u32,
            placeholder.as_ptr(),
            placeholder.len() as u32,
            import_label.as_ptr(),
            import_label.len() as u32,
            close_label.as_ptr(),
            close_label.len() as u32,
        );
    }
}

/// Takes the fragment of the page address, once per arrival; the page removes it from the
/// address bar. An oversized one comes back as a string one byte over the limit, unread.
#[cfg(target_arch = "wasm32")]
pub fn take_fragment() -> Option<String> {
    let len = unsafe { kinetix_fragment_len() } as usize;
    if len == 0 {
        return None;
    }
    let mut buf = vec![0u8; if len > MAX_FRAGMENT_LEN { 0 } else { len }];
    let read = unsafe { kinetix_fragment_read(buf.as_mut_ptr(), buf.len() as u32) };
    if len > MAX_FRAGMENT_LEN {
        return Some("#".repeat(MAX_FRAGMENT_LEN + 1));
    }
    (read == len as i32).then(|| String::from_utf8_lossy(&buf).into_owned())
}

/// Native builds have no page address.
#[cfg(not(target_arch = "wasm32"))]
pub fn take_fragment() -> Option<String> {
    None
}

/// The address of the page without query and fragment, to build share links.
#[cfg(target_arch = "wasm32")]
pub fn page_address() -> Option<String> {
    let len = unsafe { kinetix_address_len() } as usize;
    if len == 0 || len > MAX_IMPORT_LEN {
        return None;
    }
    let mut buf = vec![0u8; len];
    let read = unsafe { kinetix_address_read(buf.as_mut_ptr(), buf.len() as u32) };
    if read != len as i32 {
        return None;
    }
    String::from_utf8(buf).ok()
}

/// Native builds share the level code itself.
#[cfg(not(target_arch = "wasm32"))]
pub fn page_address() -> Option<String> {
    None
}

/// Polls for the level code asked for: what the DOM modal submitted, or the clipboard.
#[cfg(target_arch = "wasm32")]
pub fn poll_imported_level_code() -> Option<Result<String, LevelCodeError>> {
    let mut buf = vec![0u8; MAX_IMPORT_LEN];
    let len = unsafe { kinetix_poll_imported_level(buf.as_mut_ptr(), buf.len() as u32) };
    if len <= 0 {
        return None;
    }
    let len = len as usize;
    if len > buf.len() {
        return Some(Err(LevelCodeError::TooLong {
            len: buf.len() + 1,
            max: MAX_IMPORT_LEN,
        }));
    }
    buf.truncate(len);
    Some(String::from_utf8(buf).map_err(|_| LevelCodeError::Empty))
}

#[cfg(not(target_arch = "wasm32"))]
pub fn poll_imported_level_code() -> Option<Result<String, LevelCodeError>> {
    NATIVE_IMPORT_REQUESTED
        .swap(false, Ordering::Relaxed)
        .then(|| imported_from_clipboard(macroquad::miniquad::window::clipboard_get()))
}

/// What the clipboard holds as a level code; an empty clipboard is an error.
#[cfg(not(target_arch = "wasm32"))]
fn imported_from_clipboard(text: Option<String>) -> Result<String, LevelCodeError> {
    text.filter(|t| !t.trim().is_empty())
        .ok_or(LevelCodeError::Empty)
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    #[test]
    fn a_pasted_code_with_steel_is_imported() {
        let pasted = imported_from_clipboard(Some("KTX1:1#1".to_owned())).expect("text");
        assert_eq!(
            kinetix_app::shared_level::code_from_input(&pasted).as_deref(),
            Ok("KTX1:1#1")
        );
    }

    #[test]
    fn an_empty_clipboard_is_an_error_and_a_code_passes_through() {
        for empty in [None, Some(String::new()), Some("  \n".to_owned())] {
            assert_eq!(imported_from_clipboard(empty), Err(LevelCodeError::Empty));
        }
        assert_eq!(
            imported_from_clipboard(Some("KTX1:1".to_owned())),
            Ok("KTX1:1".to_owned())
        );
    }
}

/// Keeps the document `lang` attribute in sync with the UI language (web only).
#[allow(unused_variables)]
pub fn set_document_lang(lang_fr: bool) {
    #[cfg(target_arch = "wasm32")]
    unsafe {
        kinetix_set_lang(u32::from(lang_fr));
    }
}

/// Requests or releases the browser pointer lock (web only).
#[allow(unused_variables)]
pub fn set_pointer_lock(enabled: bool) {
    #[cfg(target_arch = "wasm32")]
    unsafe {
        kinetix_set_pointer_lock(u32::from(enabled));
    }
}

/// Sets the horizontal extent of the arena on screen, in CSS pixels relative to the canvas (web only).
#[allow(unused_variables)]
pub fn set_pointer_bounds(left: f32, right: f32) {
    #[cfg(target_arch = "wasm32")]
    unsafe {
        kinetix_set_pointer_bounds(left, right);
    }
}

/// Synchronises the browser-side virtual cursor X after keyboard or touch movement (web only).
#[allow(unused_variables)]
pub fn sync_pointer_x(css_x: f32) {
    #[cfg(target_arch = "wasm32")]
    unsafe {
        kinetix_sync_pointer_x(css_x);
    }
}

/// True while the canvas holds the pointer lock (always true on native).
#[cfg(target_arch = "wasm32")]
pub fn pointer_lock_active() -> bool {
    unsafe { kinetix_pointer_lock_active() != 0 }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn pointer_lock_active() -> bool {
    true
}

/// Tells the page which input gestures will make the pointer lock wanted next, so it can request
/// the lock synchronously inside the gesture (web only; no-op natively).
#[allow(unused_variables)]
pub fn set_resume_mask(mask: u32) {
    #[cfg(target_arch = "wasm32")]
    unsafe {
        kinetix_set_resume_mask(mask);
    }
}

/// True when the browser reports a coarse pointer or touch usage (false natively).
#[cfg(target_arch = "wasm32")]
pub fn is_touch_device() -> bool {
    unsafe { kinetix_is_touch_device() != 0 }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn is_touch_device() -> bool {
    false
}
