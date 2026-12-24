//! Which parts of a kept meeting were recorded but not saved, so the meeting
//! can still say so when it is reopened.
//!
//! Kept beside `meeting.json`, not in it: an older build drops fields it does
//! not know whenever it rewrites a meeting, but never touches this file.
//! Deleting the meeting removes its whole folder, this file included.
//! It holds only where each lost part starts, never content, names or paths.
use super::*;

const FILE: &str = "audio-missing.json";
const FILE_VERSION: u64 = 1;
const MAX_BYTES: u64 = 16 * 1024;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct MissingAudio {
    version: u64,
    offsets_ms: Vec<u64>,
}

/// The recorded offsets, empty without a file. `None` when the file cannot be
/// used (newer, damaged, oversized or unreadable): it claims nothing, and is
/// left as it is.
fn read(path: &Path) -> Option<Vec<u64>> {
    match fs::symlink_metadata(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Some(Vec::new()),
        Err(_) => return None,
        Ok(_) => {}
    }
    let file: MissingAudio = serde_json::from_slice(&read_bounded(path, MAX_BYTES)?).ok()?;
    let mut offsets = (file.version == FILE_VERSION).then_some(file.offsets_ms)?;
    offsets.truncate(MAX_AUDIO_PARTS);
    Some(offsets)
}

impl Store {
    /// Records that the audio starting at `offset_ms` in kept meeting `id`
    /// was recorded but could not be saved with it.
    pub(crate) fn note_missing_audio(&self, id: &str, offset_ms: u64) -> Result<(), Error> {
        if !valid_id(id) {
            return Err(Error::Missing);
        }
        let _guard = self.lock.lock().map_err(|_| Error::Unreadable)?;
        self.note_missing_audio_locked(id, offset_ms)
    }

    pub(super) fn note_missing_audio_locked(&self, id: &str, offset_ms: u64) -> Result<(), Error> {
        let root = self.root.clone().ok_or(Error::Off)?;
        self.ensure_current_deletion_epoch(&root)?;
        // Writing creates the folder, so a deleted meeting must stop here.
        if !Self::meeting_path(&root, id).exists() {
            return Err(Error::Missing);
        }
        let path = root.join(id).join(FILE);
        let mut offsets_ms = read(&path).ok_or(Error::Unreadable)?;
        if offsets_ms.contains(&offset_ms) {
            return Ok(());
        }
        if offsets_ms.len() >= MAX_AUDIO_PARTS {
            return Err(Error::Full);
        }
        offsets_ms.push(offset_ms);
        offsets_ms.sort_unstable();
        let file = MissingAudio {
            version: FILE_VERSION,
            offsets_ms,
        };
        write_atomic(&path, &render(&file)).map_err(|_| Error::Write)
    }

    /// The losses noted beside kept meeting `id`, as they were written.
    pub(super) fn noted_audio(&self, id: &str) -> Vec<u64> {
        let root = self.root.as_ref().filter(|_| valid_id(id));
        root.and_then(|root| read(&root.join(id).join(FILE)))
            .unwrap_or_default()
    }

    /// Where each part of kept meeting `id` starts whose audio was recorded
    /// but not saved. A part that was attached after all is not missing, nor
    /// is one that still waits (`waiting_audio`).
    pub fn missing_audio(&self, id: &str) -> Vec<u64> {
        self.settle_audio(id);
        let mut offsets = self.noted_audio(id);
        offsets.extend(self.unnoted_audio(id));
        offsets.sort_unstable();
        offsets.dedup();
        if !offsets.is_empty() {
            let saved = self.read_audio_parts(id);
            offsets.retain(|offset| !saved.iter().any(|(_, part)| part.offset_ms == *offset));
        }
        offsets
    }
}
