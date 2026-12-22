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

//! One named text document per feature, stored as a JSON file in the data directory on native
//! builds and as one browser storage key on the web. Stored data is never lost silently: a
//! corrupt file is backed up before it is replaced, a failed read refuses later writes, and a
//! document written by a newer version of the game is left untouched.

use serde_json::Value;

/// Field of every stored document that holds its format version.
pub const VERSION_FIELD: &str = "v";

/// The documents handled by this module.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Doc {
    /// Best results per campaign sector.
    Records,
    /// Daily board results and streak.
    Daily,
    /// Chosen ball trail.
    Trail,
    /// Renderer mode and volume levels.
    Prefs,
}

/// Number of [`Doc`] variants.
#[cfg(not(target_arch = "wasm32"))]
const DOC_COUNT: usize = 4;

impl Doc {
    /// Every document.
    pub const ALL: [Doc; 4] = [Doc::Records, Doc::Daily, Doc::Trail, Doc::Prefs];

    /// Browser storage key of the document.
    pub fn web_key(self) -> &'static str {
        match self {
            Self::Records => "kinetix_records",
            Self::Daily => "kinetix_daily",
            Self::Trail => "kinetix_trail",
            Self::Prefs => "kinetix_prefs",
        }
    }

    /// Native file name of the document.
    pub fn file_name(self) -> &'static str {
        match self {
            Self::Records => "records.json",
            Self::Daily => "daily.json",
            Self::Trail => "trail.json",
            Self::Prefs => "prefs.json",
        }
    }
}

/// Result of reading a document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Loaded {
    /// Nothing usable is stored: start from the defaults.
    Missing,
    /// The stored text.
    Text(String),
    /// The storage exists but could not be read: nothing may be written over it.
    Failed,
}

/// The stored document was written by a newer version of the game.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NewerVersion;

/// Why a typed document could not be loaded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoadError {
    /// The storage could not be read.
    Unreadable,
    /// The document comes from a newer version of the game.
    NewerVersion,
}

/// Why a document could not be written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveError {
    /// No storage location exists on this platform or environment.
    Unavailable,
    /// The corrupt file could not be moved aside: it is left untouched.
    Blocked,
    /// The storage refused the write.
    Failed,
    /// The document could not be read, so writing would erase unknown content.
    NotLoaded,
    /// The stored document comes from a newer version of the game.
    NewerVersion,
}

/// Outcome of inspecting the version envelope of a stored text.
#[derive(Debug, PartialEq)]
pub enum Envelope {
    /// A document of a supported version.
    Supported(Value),
    /// A document of a newer version.
    Newer,
    /// Not a document at all.
    Corrupt,
}

/// Reads the version envelope of `text`, `current` being the newest version understood.
pub fn open_envelope(text: &str, current: u64) -> Envelope {
    let Ok(value) = serde_json::from_str::<Value>(text) else {
        return Envelope::Corrupt;
    };
    match value.get(VERSION_FIELD).and_then(Value::as_u64) {
        Some(version) if version > current => Envelope::Newer,
        Some(_) => Envelope::Supported(value),
        None => Envelope::Corrupt,
    }
}

/// Name suffix of the copy kept of a corrupt document, on the web and on disk.
const BACKUP_SUFFIX: &str = ".bak";

/// Text that no version of the game wrote: not JSON, or JSON without a version.
fn is_corrupt(text: &str) -> bool {
    open_envelope(text, u64::MAX) == Envelope::Corrupt
}

/// Writes a browser key, keeping a copy of a corrupt value first. A refused copy leaves the
/// value as it is.
#[cfg(any(target_arch = "wasm32", test))]
fn web_save(
    key: &str,
    text: &str,
    stored: Loaded,
    mut write: impl FnMut(&str, &str) -> bool,
) -> Result<(), SaveError> {
    if let Loaded::Text(old) = &stored {
        if is_corrupt(old) && !write(&format!("{key}{BACKUP_SUFFIX}"), old) {
            return Err(SaveError::Blocked);
        }
    }
    if write(key, text) {
        Ok(())
    } else {
        Err(SaveError::Failed)
    }
}

/// A typed value stored as one document.
pub trait StoredDocument: Clone + Default {
    /// The document holding this value.
    const DOC: Doc;

    /// Parses stored text. Corrupt text yields the default value, bad parts are skipped.
    fn from_text(text: &str) -> Result<Self, NewerVersion>;

    /// Serializes the value.
    fn to_text(&self) -> String;

    /// Folds the stored value into this one before it is written.
    fn merge_stored(&mut self, stored: &Self);
}

/// Turns a raw read result into a typed value.
pub fn decode<T: StoredDocument>(loaded: Loaded) -> Result<T, LoadError> {
    match loaded {
        Loaded::Missing => Ok(T::default()),
        Loaded::Text(text) => T::from_text(&text).map_err(|_| LoadError::NewerVersion),
        Loaded::Failed => Err(LoadError::Unreadable),
    }
}

/// Loads a typed document.
pub fn load_document<T: StoredDocument>() -> Result<T, LoadError> {
    decode(load(T::DOC))
}

/// Computes the text to write from the current storage content: `merge_fn` receives the stored
/// text (if any) and the new value. A failed read and a newer stored version are refused.
pub fn merged_text<T: ?Sized>(
    loaded: Loaded,
    value: &T,
    merge_fn: impl FnOnce(Option<&str>, &T) -> Result<String, NewerVersion>,
) -> Result<String, SaveError> {
    let stored = match &loaded {
        Loaded::Missing => None,
        Loaded::Text(text) => Some(text.as_str()),
        Loaded::Failed => return Err(SaveError::NotLoaded),
    };
    merge_fn(stored, value).map_err(|_| SaveError::NewerVersion)
}

/// Re-reads the document, merges `value` into it and writes the result, so that two tabs or
/// processes do not erase each other.
pub fn merge_save<T: ?Sized>(
    doc: Doc,
    value: &T,
    merge_fn: impl FnOnce(Option<&str>, &T) -> Result<String, NewerVersion>,
) -> Result<(), SaveError> {
    let text = merged_text(load(doc), value, merge_fn)?;
    save(doc, &text)
}

/// Merges `value` with the stored document and writes it. On success `value` holds the merged
/// result; on error it is left unchanged.
pub fn save_document<T: StoredDocument>(value: &mut T) -> Result<(), SaveError> {
    let mut merged = value.clone();
    merge_save(T::DOC, &*value, |stored, _| {
        if let Some(text) = stored {
            merged.merge_stored(&T::from_text(text)?);
        }
        Ok(merged.to_text())
    })?;
    *value = merged;
    Ok(())
}

/// Reads a document.
#[cfg(not(target_arch = "wasm32"))]
pub fn load(doc: Doc) -> Loaded {
    match native::path(doc) {
        Some(path) => native::with_state(doc, |state| native::load_at(&path, state)),
        None => Loaded::Missing,
    }
}

/// Writes a document, replacing its content.
#[cfg(not(target_arch = "wasm32"))]
pub fn save(doc: Doc, text: &str) -> Result<(), SaveError> {
    let path = native::path(doc).ok_or(SaveError::Unavailable)?;
    native::with_state(doc, |state| native::save_at(&path, text, state))
}

#[cfg(target_arch = "wasm32")]
#[link(wasm_import_module = "env")]
extern "C" {
    fn kinetix_store_len(key_ptr: *const u8, key_len: u32) -> i32;
    fn kinetix_store_read(key_ptr: *const u8, key_len: u32, buf_ptr: *mut u8, buf_cap: u32) -> i32;
    fn kinetix_store_write(
        key_ptr: *const u8,
        key_len: u32,
        val_ptr: *const u8,
        val_len: u32,
    ) -> i32;
}

/// Length reported by the page for a key that does not exist.
#[cfg(any(target_arch = "wasm32", test))]
const WEB_LEN_MISSING: i32 = -1;

/// Classifies the length reported by the page: `Err` is the final result, `Ok` the size to read.
#[cfg(any(target_arch = "wasm32", test))]
fn classify_web_len(len: i32) -> Result<usize, Loaded> {
    match len {
        WEB_LEN_MISSING | 0 => Err(Loaded::Missing),
        n if n < 0 => Err(Loaded::Failed),
        n => Ok(n as usize),
    }
}

/// Reads a document.
#[cfg(target_arch = "wasm32")]
pub fn load(doc: Doc) -> Loaded {
    let key = doc.web_key().as_bytes();
    let len = unsafe { kinetix_store_len(key.as_ptr(), key.len() as u32) };
    let size = match classify_web_len(len) {
        Ok(size) => size,
        Err(result) => return result,
    };
    let mut buf = vec![0u8; size];
    let read = unsafe {
        kinetix_store_read(
            key.as_ptr(),
            key.len() as u32,
            buf.as_mut_ptr(),
            buf.len() as u32,
        )
    };
    if read != len {
        return Loaded::Failed;
    }
    String::from_utf8(buf).map_or(Loaded::Failed, Loaded::Text)
}

/// Writes a document, replacing its content.
#[cfg(target_arch = "wasm32")]
pub fn save(doc: Doc, text: &str) -> Result<(), SaveError> {
    web_save(doc.web_key(), text, load(doc), |key, value| {
        let ok = unsafe {
            kinetix_store_write(
                key.as_ptr(),
                key.len() as u32,
                value.as_ptr(),
                value.len() as u32,
            )
        };
        ok == 1
    })
}

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use super::{is_corrupt, Doc, Loaded, SaveError, BACKUP_SUFFIX, DOC_COUNT};
    use crate::persistence::native::{data_dir, rename_with_retry, write_text_atomic};
    use serde_json::Value;
    use std::io::ErrorKind;
    use std::path::{Path, PathBuf};
    use std::sync::Mutex;

    const READ_ATTEMPTS: usize = 2;

    /// Per-session write state of one document.
    #[derive(Debug, Clone, Copy)]
    pub struct State {
        pub disabled: bool,
        pub unloaded: bool,
    }

    impl State {
        pub const NEW: Self = Self {
            disabled: false,
            unloaded: false,
        };
    }

    static SESSION: Mutex<[State; DOC_COUNT]> = Mutex::new([State::NEW; DOC_COUNT]);

    pub fn with_state<R>(doc: Doc, action: impl FnOnce(&mut State) -> R) -> R {
        let mut states = SESSION
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        action(&mut states[doc as usize])
    }

    pub fn path(doc: Doc) -> Option<PathBuf> {
        data_dir().map(|dir| dir.join(doc.file_name()))
    }

    pub fn backup_path(path: &Path) -> PathBuf {
        let mut name = path.file_name().unwrap_or_default().to_os_string();
        name.push(BACKUP_SUFFIX);
        path.with_file_name(name)
    }

    enum Read {
        Missing,
        Valid(String),
        Corrupt,
        IoFailed,
    }

    fn read(path: &Path) -> Read {
        for _ in 0..READ_ATTEMPTS {
            match std::fs::read_to_string(path) {
                Ok(text) if serde_json::from_str::<Value>(&text).is_ok() => {
                    return Read::Valid(text);
                }
                Ok(_) => return Read::Corrupt,
                Err(err) if err.kind() == ErrorKind::NotFound => return Read::Missing,
                Err(err) if err.kind() == ErrorKind::InvalidData => return Read::Corrupt,
                Err(_) => {}
            }
        }
        Read::IoFailed
    }

    pub fn load_at(path: &Path, state: &mut State) -> Loaded {
        let result = match read(path) {
            Read::Valid(text) => Loaded::Text(text),
            Read::Missing | Read::Corrupt => Loaded::Missing,
            Read::IoFailed => Loaded::Failed,
        };
        state.unloaded = result == Loaded::Failed;
        result
    }

    pub fn save_at(path: &Path, text: &str, state: &mut State) -> Result<(), SaveError> {
        if state.unloaded {
            return Err(SaveError::NotLoaded);
        }
        // Checked at every write: the file may go bad at any time during the session.
        if !state.disabled {
            let corrupt = match read(path) {
                Read::IoFailed => return Err(SaveError::NotLoaded),
                Read::Corrupt => true,
                Read::Valid(stored) => is_corrupt(&stored),
                Read::Missing => false,
            };
            if corrupt {
                let backup = backup_path(path);
                let _ = std::fs::remove_file(&backup);
                state.disabled = rename_with_retry(path, &backup).is_err();
            }
        }
        if state.disabled {
            return Err(SaveError::Blocked);
        }
        write_text_atomic(path, text).map_err(|_| SaveError::Failed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, Clone, Default, PartialEq)]
    struct Count(u64);

    impl StoredDocument for Count {
        const DOC: Doc = Doc::Records;
        fn from_text(text: &str) -> Result<Self, NewerVersion> {
            match open_envelope(text, 1) {
                Envelope::Newer => Err(NewerVersion),
                Envelope::Corrupt => Ok(Self::default()),
                Envelope::Supported(value) => Ok(Self(value["n"].as_u64().unwrap_or(0))),
            }
        }
        fn to_text(&self) -> String {
            format!(r#"{{"v":1,"n":{}}}"#, self.0)
        }
        fn merge_stored(&mut self, stored: &Self) {
            self.0 = self.0.max(stored.0);
        }
    }

    fn merge_count(stored: Option<&str>, value: &Count) -> Result<String, NewerVersion> {
        let mut merged = value.clone();
        if let Some(text) = stored {
            merged.merge_stored(&Count::from_text(text)?);
        }
        Ok(merged.to_text())
    }

    #[test]
    fn documents_have_distinct_keys_and_files() {
        let keys: std::collections::BTreeSet<_> = Doc::ALL.iter().map(|d| d.web_key()).collect();
        let files: std::collections::BTreeSet<_> = Doc::ALL.iter().map(|d| d.file_name()).collect();
        assert_eq!((keys.len(), files.len()), (Doc::ALL.len(), Doc::ALL.len()));
    }

    #[test]
    fn envelope_separates_supported_newer_and_corrupt() {
        assert!(matches!(
            open_envelope(r#"{"v":1}"#, 1),
            Envelope::Supported(_)
        ));
        assert_eq!(open_envelope(r#"{"v":2}"#, 1), Envelope::Newer);
        for text in ["", "{", "[]", "{}", r#"{"v":"1"}"#] {
            assert_eq!(open_envelope(text, 1), Envelope::Corrupt, "{text}");
        }
    }

    #[test]
    fn decode_reports_failures_and_defaults_missing() {
        assert_eq!(decode::<Count>(Loaded::Missing), Ok(Count(0)));
        assert_eq!(decode::<Count>(Loaded::Failed), Err(LoadError::Unreadable));
        assert_eq!(
            decode::<Count>(Loaded::Text(r#"{"v":9}"#.into())),
            Err(LoadError::NewerVersion)
        );
    }

    #[test]
    fn merged_text_keeps_the_stored_best_and_refuses_unsafe_writes() {
        let stored = Loaded::Text(Count(7).to_text());
        assert_eq!(
            merged_text(stored, &Count(3), merge_count),
            Ok(Count(7).to_text())
        );
        assert_eq!(
            merged_text(Loaded::Missing, &Count(3), merge_count),
            Ok(Count(3).to_text())
        );
        assert_eq!(
            merged_text(Loaded::Failed, &Count(3), merge_count),
            Err(SaveError::NotLoaded)
        );
        assert_eq!(
            merged_text(Loaded::Text(r#"{"v":9}"#.into()), &Count(3), merge_count),
            Err(SaveError::NewerVersion)
        );
    }

    #[test]
    fn web_lengths_are_classified() {
        assert_eq!(classify_web_len(-1), Err(Loaded::Missing));
        assert_eq!(classify_web_len(0), Err(Loaded::Missing));
        assert_eq!(classify_web_len(-2), Err(Loaded::Failed));
        assert_eq!(classify_web_len(12), Ok(12));
    }

    #[test]
    fn a_corrupt_browser_value_is_copied_aside_before_it_is_replaced() {
        for old in ["{oops", r#"{"n":3}"#] {
            let mut written = Vec::new();
            web_save("k", "new", Loaded::Text(old.into()), |key, value| {
                written.push((key.to_owned(), value.to_owned()));
                true
            })
            .expect("saved");
            let copy = ("k.bak".to_owned(), old.to_owned());
            assert_eq!(written, [copy, ("k".to_owned(), "new".to_owned())]);
        }
        let mut keys = Vec::new();
        let refused = web_save("k", "new", Loaded::Text("{".into()), |key, _| {
            keys.push(key.to_owned());
            false
        });
        assert_eq!(refused, Err(SaveError::Blocked));
        assert_eq!(keys, ["k.bak"]);
        let mut count = 0;
        web_save("k", "new", Loaded::Text(r#"{"v":1}"#.into()), |_, _| {
            count += 1;
            true
        })
        .expect("saved");
        assert_eq!(count, 1);
    }

    #[cfg(not(target_arch = "wasm32"))]
    mod files {
        use super::*;
        use crate::storage::native::{backup_path, load_at, save_at, State};
        use std::path::PathBuf;

        struct TempDir(PathBuf);

        impl TempDir {
            fn new(tag: &str) -> Self {
                let nanos = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_nanos())
                    .unwrap_or(0);
                let dir = std::env::temp_dir().join(format!(
                    "kinetix-store-test-{tag}-{}-{nanos}",
                    std::process::id()
                ));
                std::fs::create_dir_all(&dir).unwrap();
                Self(dir)
            }
        }

        impl Drop for TempDir {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }

        #[test]
        fn a_file_without_version_or_gone_bad_mid_session_is_backed_up() {
            let tmp = TempDir::new("later");
            let path = tmp.0.join(Doc::Daily.file_name());
            let mut state = State::NEW;
            for bad in [r#"{"n":3}"#, "{oops"] {
                save_at(&path, r#"{"v":1}"#, &mut state).unwrap();
                std::fs::write(&path, bad).unwrap();
                save_at(&path, r#"{"v":1}"#, &mut state).unwrap();
                assert_eq!(std::fs::read_to_string(backup_path(&path)).unwrap(), bad);
            }
        }

        #[test]
        fn round_trip_without_backup() {
            let tmp = TempDir::new("rt");
            let path = tmp.0.join("nested").join(Doc::Daily.file_name());
            let mut state = State::NEW;
            assert_eq!(load_at(&path, &mut state), Loaded::Missing);
            save_at(&path, "{}", &mut state).unwrap();
            assert_eq!(load_at(&path, &mut state), Loaded::Text("{}".into()));
            assert!(!backup_path(&path).exists());
        }

        #[test]
        fn a_corrupt_file_is_backed_up_before_the_first_write() {
            let tmp = TempDir::new("corrupt");
            let path = tmp.0.join(Doc::Records.file_name());
            for bytes in [&b"{ nope"[..], &[0xff, 0xfe][..]] {
                std::fs::write(&path, bytes).unwrap();
                let mut state = State::NEW;
                assert_eq!(load_at(&path, &mut state), Loaded::Missing);
                save_at(&path, "{}", &mut state).unwrap();
                assert_eq!(std::fs::read(backup_path(&path)).unwrap(), bytes);
                assert_eq!(std::fs::read_to_string(&path).unwrap(), "{}");
            }
        }

        #[test]
        fn a_read_error_refuses_writes_until_a_load_succeeds() {
            let tmp = TempDir::new("io");
            let path = tmp.0.join(Doc::Records.file_name());
            std::fs::create_dir_all(path.join("keep")).unwrap();
            let mut state = State::NEW;
            assert_eq!(load_at(&path, &mut state), Loaded::Failed);
            std::fs::remove_dir_all(&path).unwrap();
            assert_eq!(save_at(&path, "{}", &mut state), Err(SaveError::NotLoaded));
            assert!(!path.exists());
            assert_eq!(load_at(&path, &mut state), Loaded::Missing);
            assert!(save_at(&path, "{}", &mut state).is_ok());
        }

        #[test]
        fn a_failed_backup_blocks_the_write() {
            let tmp = TempDir::new("blocked");
            let path = tmp.0.join(Doc::Records.file_name());
            std::fs::write(&path, "garbage").unwrap();
            std::fs::create_dir_all(backup_path(&path).join("keep")).unwrap();
            let mut state = State::NEW;
            assert_eq!(save_at(&path, "{}", &mut state), Err(SaveError::Blocked));
            assert_eq!(std::fs::read_to_string(&path).unwrap(), "garbage");
        }
    }
}
