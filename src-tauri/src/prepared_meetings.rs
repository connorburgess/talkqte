//! Notes, focus, and session type prepared for one calendar meeting before
//! it starts, kept on this Mac in one owner-only file.
//!
//! - Keys are a SHA-256 of the agenda occurrence key and the start time, so
//!   the file holds no calendar, account or event ids, and a recurring
//!   meeting keeps preparation per occurrence.
//! - Only notes, focus lines, and non-default session type (`interview`) are
//!   kept: never titles, times, links, descriptions or attendees.
//!   `description` is reserved for event notes the owner may later choose to
//!   read; nothing writes it today.
//! - An entry's notes and focus go when its session is saved to Meetings,
//!   each only once the saved meeting holds it; its prepared session type
//!   also clears once that session is saved to Meetings. Entries also go
//!   30 days after the meeting ends, on "Delete all saved meetings" and on
//!   Reset settings.
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub const VERSION: u32 = 1;
/// Entries kept at most; the oldest meetings go first beyond this.
pub const MAX_ENTRIES: usize = 200;
/// How long after a meeting its preparation is kept.
pub const KEEP_AFTER_END_S: i64 = 30 * 24 * 60 * 60;
const MAX_FILE_BYTES: u64 = 8 * 1024 * 1024;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub focus: Vec<String>,
    /// Chosen session type when other than `Meeting` (`None` means default `Meeting`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_mode: Option<crate::cue_evaluator::SessionMode>,
    /// When the meeting ends, seconds since 1970; the entry expires 30 days
    /// later.
    pub end_epoch_s: i64,
    /// Reserved for calendar event notes, if the owner decides to read
    /// them. Never written by this build.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

impl Entry {
    pub fn effective_session_mode(&self) -> crate::cue_evaluator::SessionMode {
        self.session_mode.unwrap_or_default()
    }

    pub fn is_empty(&self) -> bool {
        self.notes.trim().is_empty()
            && self.focus.is_empty()
            && self.effective_session_mode() == crate::cue_evaluator::SessionMode::Meeting
    }
}

#[derive(Default, Serialize, Deserialize)]
struct File {
    version: u32,
    #[serde(default)]
    entries: BTreeMap<String, Entry>,
}

/// The selected meeting's key and end, for the notebook's working copy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selected {
    pub key: String,
    /// The meeting's scheduled start, for the agenda time check.
    pub start_epoch_s: i64,
    pub end_epoch_s: i64,
    /// Which repeating calendar event this meeting is an occurrence of, if
    /// any. Memory only, from selecting the meeting to its save: this file
    /// never holds it, so a crash or quit before the save leaves nothing.
    pub series: Option<crate::direct_calendar::SeriesFingerprint>,
}

/// Which of a set of meetings have notes, focus, or a non-default session type.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Marker {
    pub notes: bool,
    pub focus: bool,
    pub session_mode: bool,
}

pub struct Store {
    path: Option<PathBuf>,
    inner: Mutex<Inner>,
}

#[derive(Default)]
struct Inner {
    loaded: bool,
    file: File,
    /// History session of a live session started from a prepared meeting,
    /// with that meeting's key.
    started: Option<(u64, String)>,
    /// That session's repeating-event fingerprint. Never written.
    started_series: Option<(u64, crate::direct_calendar::SeriesFingerprint)>,
}

/// The stored key for one occurrence of a meeting.
pub fn key(occurrence_key: &str, start_epoch_s: i64) -> String {
    let mut hash = Sha256::new();
    for part in [occurrence_key, &start_epoch_s.to_string()] {
        hash.update(part.len().to_be_bytes());
        hash.update(part.as_bytes());
    }
    format!("{:x}", hash.finalize())
}

pub fn now_s() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

impl Store {
    /// `None` keeps everything in memory only (lab runs, no data folder).
    pub fn open(path: Option<PathBuf>) -> Self {
        Self {
            path,
            inner: Mutex::new(Inner::default()),
        }
    }

    fn with<T>(&self, now: i64, f: impl FnOnce(&mut File) -> (T, bool)) -> Result<T, String> {
        let mut inner = self
            .inner
            .lock()
            .map_err(|_| "Meeting preparation is unavailable.".to_string())?;
        if !inner.loaded {
            inner.file = self.path.as_deref().map(read).unwrap_or_default();
            inner.loaded = true;
        }
        let pruned = prune(&mut inner.file, now);
        let (value, changed) = f(&mut inner.file);
        if changed || pruned {
            if let Some(path) = &self.path {
                write(path, &inner.file)?;
            }
        }
        Ok(value)
    }

    pub fn get(&self, key: &str, now: i64) -> Result<Option<Entry>, String> {
        self.with(now, |file| (file.entries.get(key).cloned(), false))
    }

    /// Saves the meeting's notes, focus, and non-default session type; an
    /// empty preparation is removed.
    pub fn put(&self, key: &str, mut entry: Entry, now: i64) -> Result<(), String> {
        if entry.effective_session_mode() == crate::cue_evaluator::SessionMode::Meeting {
            entry.session_mode = None;
        }
        self.with(now, |file| {
            let before = file.entries.get(key).cloned();
            if entry.is_empty() || entry.end_epoch_s.saturating_add(KEEP_AFTER_END_S) <= now {
                file.entries.remove(key);
            } else {
                file.entries.insert(key.to_owned(), entry);
                cap(file);
            }
            ((), before.as_ref() != file.entries.get(key))
        })
    }

    pub fn markers(&self, keys: &[String], now: i64) -> Result<Vec<Marker>, String> {
        self.with(now, |file| {
            let markers = keys
                .iter()
                .map(|key| {
                    file.entries
                        .get(key)
                        .map_or_else(Marker::default, |e| Marker {
                            notes: !e.notes.trim().is_empty(),
                            focus: !e.focus.is_empty(),
                            session_mode: e.effective_session_mode()
                                != crate::cue_evaluator::SessionMode::Meeting,
                        })
                })
                .collect();
            (markers, false)
        })
    }

    /// A live session started from this meeting's preparation.
    pub fn started(&self, session: u64, key: String) {
        self.started_from(session, key, None);
    }

    /// `started`, with the fingerprint of the repeating calendar event the
    /// meeting is an occurrence of, when it is one.
    pub fn started_from(
        &self,
        session: u64,
        key: String,
        series: Option<crate::direct_calendar::SeriesFingerprint>,
    ) {
        if let Ok(mut inner) = self.inner.lock() {
            inner.started = Some((session, key));
            inner.started_series = series.map(|series| (session, series));
        }
    }

    /// The repeating-event fingerprint of the prepared meeting `session`
    /// started from, handed over once, when its saved meeting is written.
    pub fn take_series(&self, session: u64) -> Option<crate::direct_calendar::SeriesFingerprint> {
        let mut inner = self.inner.lock().ok()?;
        match &inner.started_series {
            Some((started, _)) if *started == session => {
                inner.started_series.take().map(|(_, series)| series)
            }
            _ => None,
        }
    }

    /// Drops the started session's fingerprint: every one (`None`: the
    /// setting was turned off) or the one carrying this account tag (that
    /// account was disconnected).
    pub fn forget_series(&self, account_tag: Option<&str>) {
        if let Ok(mut inner) = self.inner.lock() {
            if inner
                .started_series
                .as_ref()
                .is_some_and(|(_, series)| account_tag.is_none_or(|tag| series.account() == tag))
            {
                inner.started_series = None;
            }
        }
    }

    /// Called once the session's saved meeting is written, with the notes
    /// and focus lines that saved meeting holds. Notes and focus go only if
    /// the saved meeting holds them; what was deleted during the meeting stays
    /// in the preparation until it expires. Prepared session type clears once
    /// the saved meeting is written so it does not linger.
    pub fn session_kept(
        &self,
        session: u64,
        saved_notes: &str,
        saved_focus: &[String],
        now: i64,
    ) -> Result<(), String> {
        let key = {
            let mut inner = self
                .inner
                .lock()
                .map_err(|_| "Meeting preparation is unavailable.".to_string())?;
            match &inner.started {
                Some((started, _)) if *started == session => inner.started.take().map(|(_, k)| k),
                _ => None,
            }
        };
        let Some(key) = key else {
            return Ok(());
        };
        self.with(now, |file| {
            let Some(entry) = file.entries.get_mut(&key) else {
                return ((), false);
            };
            let mut changed = false;
            let prepared = entry.notes.trim();
            if !prepared.is_empty() && saved_notes.contains(prepared) {
                entry.notes.clear();
                changed = true;
            }
            if !entry.focus.is_empty() && entry.focus.iter().all(|line| saved_focus.contains(line))
            {
                entry.focus.clear();
                changed = true;
            }
            if entry.session_mode.take().is_some() {
                changed = true;
            }
            if entry.is_empty() {
                file.entries.remove(&key);
            }
            ((), changed)
        })
    }

    /// "Delete all saved meetings" and Reset settings.
    pub fn clear(&self) -> Result<(), String> {
        let mut inner = self
            .inner
            .lock()
            .map_err(|_| "Meeting preparation is unavailable.".to_string())?;
        inner.file = File::default();
        inner.loaded = true;
        inner.started = None;
        inner.started_series = None;
        if let Some(path) = &self.path {
            match fs::remove_file(path) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(_) => return Err("Meeting preparation could not be cleared.".into()),
            }
        }
        Ok(())
    }
}

fn prune(file: &mut File, now: i64) -> bool {
    let before = file.entries.len();
    file.entries
        .retain(|_, e| e.end_epoch_s.saturating_add(KEEP_AFTER_END_S) > now && !e.is_empty());
    before != file.entries.len()
}

fn cap(file: &mut File) {
    while file.entries.len() > MAX_ENTRIES {
        let oldest = file
            .entries
            .iter()
            .min_by_key(|(_, e)| e.end_epoch_s)
            .map(|(k, _)| k.clone());
        match oldest {
            Some(key) => {
                file.entries.remove(&key);
            }
            None => break,
        }
    }
}

/// A damaged, oversized or newer file reads as empty and is left alone
/// until the next save replaces it. Within a readable file, each entry is
/// read on its own: one this build cannot read (say, a session type from a
/// newer build after going back a version) is skipped, and every other
/// meeting's preparation is kept.
fn read(path: &Path) -> File {
    #[derive(Deserialize)]
    struct Wire {
        version: u32,
        #[serde(default)]
        entries: BTreeMap<String, serde_json::Value>,
    }
    let Ok(meta) = fs::metadata(path) else {
        return File::default();
    };
    if meta.len() > MAX_FILE_BYTES {
        return File::default();
    }
    let Ok(bytes) = fs::read(path) else {
        return File::default();
    };
    match serde_json::from_slice::<Wire>(&bytes) {
        Ok(wire) if wire.version == VERSION => File {
            version: VERSION,
            entries: wire
                .entries
                .into_iter()
                .filter_map(|(key, value)| Some((key, serde_json::from_value(value).ok()?)))
                .collect(),
        },
        _ => File::default(),
    }
}

fn write(path: &Path, file: &File) -> Result<(), String> {
    let failed = || "Meeting preparation could not be saved.".to_string();
    let mut out = File {
        version: VERSION,
        entries: file.entries.clone(),
    };
    out.entries.retain(|_, e| !e.is_empty());
    let bytes = serde_json::to_vec(&out).map_err(|_| failed())?;
    let dir = path.parent().ok_or_else(failed)?;
    fs::create_dir_all(dir).map_err(|_| failed())?;
    let tmp = path.with_extension("json.tmp");
    {
        let mut options = fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut handle = options.open(&tmp).map_err(|_| failed())?;
        handle.write_all(&bytes).map_err(|_| failed())?;
        handle.sync_all().map_err(|_| failed())?;
    }
    fs::rename(&tmp, path).map_err(|_| failed())
}

#[cfg(test)]
mod tests;
