//! The first save of a meeting writes the meeting's file, then the list. A
//! crash in between would leave text that no list names, beside a recovery
//! copy that offers to discard it.
//!
//! So a mark goes into the meeting's folder first and goes away once the list
//! names the meeting. It holds a digest of exactly the file being saved. The
//! save was asked for, so the next launch finishes it; a meeting's own file is
//! never deleted at launch. Not being in the list proves nothing by itself:
//! the list can be lost or restored from a backup. A folder without a mark, or
//! whose file is not the one marked, is left as it is.
use super::*;

const MARK: &str = ".first-save";

/// A first save whose file is on disk, while the list could not name it.
pub(super) struct Unlisted {
    id: String,
    recording_ids: Vec<String>,
    /// This run saw the list refused, so the meeting was never saved.
    refused: bool,
}

impl Unlisted {
    fn shares(&self, ids: &[String]) -> bool {
        self.recording_ids.iter().any(|id| ids.contains(id))
    }
}

fn digest(id: &str, body: &[u8]) -> [u8; 32] {
    use sha2::{Digest, Sha256};
    let mut hash = Sha256::new();
    hash.update(Sha256::digest(id.as_bytes()));
    hash.update(Sha256::digest(body));
    hash.finalize().into()
}

/// The replacements for `name` in `dir` that `PreparedWrite` never put in
/// place. Nothing reads them.
fn temporaries(dir: &Path, name: &str) -> Vec<PathBuf> {
    let prefix = format!(".{name}.");
    let ours = |path: &PathBuf| {
        path.file_name()
            .and_then(|file| file.to_str()?.strip_prefix(&prefix)?.strip_suffix(".tmp"))
            .is_some_and(|process| process.parse::<u32>().is_ok())
    };
    let entries = fs::read_dir(dir).into_iter().flatten().flatten();
    entries.map(|entry| entry.path()).filter(ours).collect()
}

/// The list that the crashed save prepared previews the meeting's text.
pub(super) fn drop_prepared_lists(root: &Path) {
    for path in temporaries(root, INDEX) {
        let _ = fs::remove_file(path);
    }
}

/// Puts the meeting's file in place if the crash came just before that. Only
/// a complete one is `proven`.
pub(super) fn adopt_body(dir: &Path, proven: impl Fn(&[u8]) -> bool) {
    let path = dir.join(MEETING);
    if !matches!(path.try_exists(), Ok(false)) {
        return;
    }
    for temporary in temporaries(dir, MEETING) {
        if read_bounded(&temporary, MAX_MEETING_BYTES).is_some_and(|body| proven(&body)) {
            let _ = fs::rename(temporary, path);
            return;
        }
    }
}

/// Removes what a save left in meeting folder `id` that never got its file.
/// Anything else in the folder keeps it.
pub(super) fn drop_unpublished(root: &Path, id: &str) {
    let dir = root.join(id);
    if !real_dir(&dir) || !matches!(dir.join(MEETING).try_exists(), Ok(false)) {
        return;
    }
    let left = temporaries(&dir, MEETING);
    if !left.is_empty() {
        drop_prepared_lists(root);
    }
    for path in left {
        let _ = fs::remove_file(path);
    }
    #[cfg(test)]
    recovery_guard::interrupt("while clearing a first save");
    let _ = fs::remove_file(dir.join(MARK));
    let _ = fs::remove_dir(dir);
}

impl Store {
    /// Before anything of the meeting is written.
    pub(super) fn mark_first_save(root: &Path, id: &str, body: &[u8]) -> Result<(), Error> {
        write_atomic(&root.join(id).join(MARK), &digest(id, body)).map_err(|_| Error::Write)
    }

    /// The list names the meeting.
    pub(super) fn first_save_listed(root: &Path, id: &str) {
        let _ = fs::remove_file(root.join(id).join(MARK));
    }

    /// The list was refused, so the meeting is not saved: takes its file back.
    /// If the disk refuses that too, it is tried again before the recording is
    /// saved again or discarded.
    pub(super) fn take_back_first_save(&self, root: &Path, id: &str, recording_ids: &[String]) {
        if Self::remove_first_save(root, id) {
            return;
        }
        if let Ok(mut unlisted) = self.unlisted.lock() {
            unlisted.push(Unlisted {
                id: id.to_owned(),
                recording_ids: recording_ids.to_vec(),
                refused: true,
            });
        }
    }

    fn remove_first_save(root: &Path, id: &str) -> bool {
        #[cfg(test)]
        recovery_guard::interrupt("before taking back a first save");
        #[cfg(test)]
        if recovery_guard::refuse_undo() {
            return false;
        }
        match fs::remove_file(Self::meeting_path(root, id)) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => return false,
            _ => {}
        }
        drop_unpublished(root, id);
        true
    }

    /// The recording `ids` is about to be saved again or discarded: nothing
    /// may be left of a save that this run could not take back.
    pub(super) fn clear_refused_saves(&self, root: &Path, ids: &[String]) -> Result<(), Error> {
        let mut unlisted = self.unlisted.lock().map_err(|_| Error::Unreadable)?;
        unlisted.retain(|save| {
            !(save.refused && save.shares(ids) && Self::remove_first_save(root, &save.id))
        });
        if unlisted.iter().any(|save| save.refused && save.shares(ids)) {
            return Err(Error::Write);
        }
        Ok(())
    }

    /// Whether `copy` is of a meeting whose first save has yet to be finished.
    /// It is not offered: Discard could not take that text, and Keep would
    /// save it twice.
    pub(super) fn first_save_waits(&self, copy: &Recovery) -> bool {
        self.unlisted
            .lock()
            .is_ok_and(|saves| saves.iter().any(|s| s.shares(&copy.content.recording_ids)))
    }

    pub(super) fn unlisted_count(&self) -> usize {
        self.unlisted.lock().map_or(0, |saves| saves.len())
    }

    pub(super) fn forget_unlisted(&self) {
        if let Ok(mut unlisted) = self.unlisted.lock() {
            unlisted.clear();
        }
    }

    /// At launch, under the store's lock: lists the meetings whose first save
    /// a crash interrupted.
    pub(super) fn finish_first_saves(&self, root: &Path) {
        for entry in fs::read_dir(root).into_iter().flatten().flatten() {
            let Some(id) = entry
                .file_name()
                .into_string()
                .ok()
                .filter(|id| valid_id(id))
            else {
                continue;
            };
            let dir = entry.path();
            if !real_dir(&dir) {
                continue;
            }
            if let Some(mark) = read_bounded(&dir.join(MARK), 32) {
                self.finish_first_save(root, &id, &mark);
            }
        }
    }

    fn finish_first_save(&self, root: &Path, id: &str, mark: &[u8]) {
        let index = self.read_index_data(root);
        let listed = |data: &IndexData| data.meetings.iter().any(|entry| entry.id == id);
        if index.as_ref().is_ok_and(listed) {
            Self::first_save_listed(root, id);
            return;
        }
        let dir = root.join(id);
        let path = Self::meeting_path(root, id);
        let proven = |body: &[u8]| digest(id, body) == mark;
        adopt_body(&dir, proven);
        let Some(body) = read_bounded(&path, MAX_MEETING_BYTES) else {
            // The file was still being written, so no list ever named it. A
            // meeting that lost its file may still have its recording.
            if index.is_ok() && matches!(dir.join(AUDIO).try_exists(), Ok(false)) {
                drop_unpublished(root, id);
            }
            return;
        };
        let Found::Meeting(meeting) = read_meeting(&path, id) else {
            return;
        };
        // Changed since: this meeting was listed once.
        if !proven(&body) {
            return;
        }
        if Deleted::read(root)
            .is_ok_and(|record| record.contains(id) || record.check(&meeting.content).is_err())
        {
            return;
        }
        #[cfg(test)]
        recovery_guard::interrupt("before a first save is listed");
        let written = index.is_ok_and(|mut data| {
            drop_prepared_lists(root);
            data.meetings.insert(0, meeting.summary());
            data.meetings.len() <= MAX_MEETINGS && Self::write_index_data(root, &data).is_ok()
        });
        if written {
            #[cfg(test)]
            recovery_guard::interrupt("after a first save is listed");
            Self::first_save_listed(root, id);
        } else if let Ok(mut unlisted) = self.unlisted.lock() {
            unlisted.retain(|save| save.id != id);
            unlisted.push(Unlisted {
                id: id.to_owned(),
                recording_ids: meeting.content.recording_ids,
                refused: false,
            });
        }
    }
}
