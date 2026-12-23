//! The recording of a meeting that was resumed before it was saved.
//!
//! Its first part owns one folder under `.recording`. Each later part records
//! into `part-<where it starts, in ms>/` inside that folder, so one name in
//! the recovery file covers every part, and one rename or removal takes them
//! all. Joining a kept meeting moves the folder as a whole; the later parts
//! are then numbered after it (`audio/1`, `audio/2`, …). A crash or a full
//! disk in between leaves them inside the meeting's own folder, where the
//! next look at its audio finishes the job.
//!
//! A first part that cannot join as it is (a damaged timing file, a disk that
//! refuses the new one) is set aside as a part of its own before anything
//! moves, so it is numbered or named exactly as a later part is.
use super::*;
use crate::audio_recording::{Manifest, MANIFEST};

const PART: &str = "part-";
/// A recording being deleted. Renaming to this is the decision; removal is
/// retried for as long as the folder exists, and nothing can keep it.
const DELETED: &str = "deleted-";

/// Whether `path` is itself a folder. Never true for a link to one, so
/// nothing outside the history folder is read, moved or removed through it.
pub(crate) fn real_dir(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|meta| meta.is_dir())
}

/// Creates `path` owner-only, or accepts the folder already there.
pub(super) fn own_dir(path: &Path) -> Result<(), Error> {
    if fs::symlink_metadata(path).is_ok_and(|meta| !meta.is_dir()) {
        return Err(Error::Write);
    }
    owner_only_dir(path).map_err(|_| Error::Write)
}

/// A recording's timing. `None` when the file is missing or damaged; an error
/// when it could not be read and another try may succeed.
fn timing(dir: &Path) -> Result<Option<Manifest>, Error> {
    match fs::read(dir.join(MANIFEST)) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(Error::Unreadable),
        _ => Ok(Manifest::read(dir)),
    }
}

/// Whether `dir` is a recording whose first part was set aside.
pub(super) fn holds_only_parts(dir: &Path) -> bool {
    fs::symlink_metadata(dir.join(MANIFEST)).is_err() && !later_parts(dir).is_empty()
}

/// Moves a recording's own audio into `part-<offset_ms>/` inside it. The
/// timing file goes first: from then on every reader skips the folder itself,
/// and doing this again after a crash moves what is left.
fn set_first_aside(dir: &Path, offset_ms: u64) -> Result<(), Error> {
    let aside = dir.join(format!("{PART}{offset_ms}"));
    own_dir(&aside)?;
    let parts = later_parts(dir);
    match fs::rename(dir.join(MANIFEST), aside.join(MANIFEST)) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(Error::Write),
        _ => {}
    }
    #[cfg(test)]
    recovery_guard::interrupt("first part set aside");
    for entry in fs::read_dir(dir).map_err(|_| Error::Write)? {
        let entry = entry.map_err(|_| Error::Write)?;
        if !parts.iter().any(|(_, part)| *part == entry.path()) {
            fs::rename(entry.path(), aside.join(entry.file_name())).map_err(|_| Error::Write)?;
        }
    }
    Ok(())
}

/// Readies a recording to join a meeting: notes where it starts, or sets its
/// first part aside if that can never play.
pub(super) fn prepare_recording(dir: &Path, offset_ms: u64) -> Result<(), Error> {
    match timing(dir)? {
        Some(mut manifest) => {
            manifest.offset_ms = offset_ms;
            manifest.write(dir).map_err(|_| Error::Write)
        }
        None => set_first_aside(dir, offset_ms),
    }
}

/// The later parts inside recording folder `dir`: where each starts, in order.
fn later_parts(dir: &Path) -> Vec<(u64, PathBuf)> {
    if !real_dir(dir) {
        return Vec::new();
    }
    let mut parts: Vec<_> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .filter_map(|entry| {
            let offset = entry
                .file_name()
                .to_str()?
                .strip_prefix(PART)?
                .parse()
                .ok()?;
            Some((offset, entry.path()))
        })
        .collect();
    parts.sort_unstable();
    parts
}

fn remove(path: &Path) {
    let _ = if real_dir(path) {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    };
}

/// A kept meeting's numbered parts, in order.
pub(super) fn numbered(audio: &Path) -> impl Iterator<Item = PathBuf> + '_ {
    let count = if real_dir(audio) { MAX_AUDIO_PARTS } else { 0 };
    (0..count)
        .map(|n| audio.join(n.to_string()))
        .take_while(|path| fs::symlink_metadata(path).is_ok())
        .filter(|path| real_dir(path))
}

impl Store {
    /// A new folder for the part starting at `offset_ms` of the unsaved
    /// meeting whose recording is `recording`.
    pub(crate) fn new_recording_part(
        &self,
        recording: &Path,
        offset_ms: u64,
    ) -> Result<PathBuf, Error> {
        if self.availability() != Availability::On {
            return Err(Error::Off);
        }
        let dir = recording.join(format!("{PART}{offset_ms}"));
        if !self.is_recording_dir(recording) || fs::symlink_metadata(&dir).is_ok() {
            return Err(Error::Write);
        }
        owner_only_dir(&dir).map_err(|_| Error::Write)?;
        Ok(dir)
    }

    /// Moves a finished recording and its later parts into kept meeting `id`.
    /// `offsets` is where the parts known to have been recorded start, the
    /// first part first. Returns whether every part was saved; the meeting
    /// notes any that was not. If nothing can join it, the recording is
    /// deleted first, which frees the space the note may need.
    pub(crate) fn attach_recording(&self, id: &str, recording: &Path, offsets: &[u64]) -> bool {
        let mut expected = offsets.to_vec();
        expected.extend(later_parts(recording).iter().map(|(offset, _)| offset));
        let joined = self.join_recording(id, recording, &expected).is_ok();
        if !joined {
            self.discard_recording(recording);
        }
        let saved = self.audio_parts(id);
        expected.retain(|at| !saved.iter().any(|(_, part)| part.offset_ms == *at));
        for offset in &expected {
            let _ = self.note_missing_audio(id, *offset);
        }
        expected.is_empty()
    }

    fn join_recording(&self, id: &str, recording: &Path, offsets: &[u64]) -> Result<(), Error> {
        if !valid_id(id) || !self.is_recording_dir(recording) {
            return Err(Error::Missing);
        }
        let first = offsets.first().copied().ok_or(Error::Invalid)?;
        let _guard = self.lock.lock().map_err(|_| Error::Unreadable)?;
        if let Err(error) = self.attach_audio_locked(id, recording, first) {
            if later_parts(recording).is_empty() {
                return Err(error);
            }
            // Its later parts can still join, and it waits with them.
            set_first_aside(recording, first)?;
            self.attach_audio_locked(id, recording, first)?;
        }
        self.settle_audio_locked(id);
        Ok(())
    }

    /// Numbers the later parts still inside a kept meeting's recording.
    /// Returns where the ones start that could not be moved: they stay with
    /// the meeting for the next attempt. A part that can never play is noted
    /// as missing and deleted.
    pub(super) fn settle_audio_locked(&self, id: &str) -> Vec<u64> {
        let mut waiting = Vec::new();
        let Some(root) = self.root.clone() else {
            return waiting;
        };
        let audio = root.join(id).join(AUDIO);
        let current = self.ensure_current_deletion_epoch(&root).is_ok();
        // Once one has to wait, so do those after it, to stay in order.
        let mut blocked = !current;
        for (offset, path) in numbered(&audio).flat_map(|part| later_parts(&part)) {
            if blocked {
                waiting.push(offset);
                continue;
            }
            let Ok(manifest) = timing(&path) else {
                blocked = true;
                waiting.push(offset);
                continue;
            };
            let Some(mut manifest) = manifest else {
                if self.note_missing_audio_locked(id, offset).is_ok() {
                    remove(&path);
                } else {
                    waiting.push(offset);
                }
                continue;
            };
            manifest.offset_ms = offset;
            let moved = manifest.write(&path).is_ok()
                && Self::available_part(&audio).is_ok_and(|part| {
                    self.audio_metadata.revoke(Some(id));
                    fs::rename(&path, part).is_ok()
                });
            if !moved {
                blocked = true;
                waiting.push(offset);
            }
        }
        waiting
    }

    /// Finishes numbering a kept meeting's parts, if any still wait. Returns
    /// where the ones start that cannot play yet.
    pub(super) fn settle_audio(&self, id: &str) -> Vec<u64> {
        let Some(root) = self.root.as_ref().filter(|_| valid_id(id)) else {
            return Vec::new();
        };
        let waiting: Vec<u64> = numbered(&root.join(id).join(AUDIO))
            .flat_map(|part| later_parts(&part))
            .map(|(offset, _)| offset)
            .collect();
        if waiting.is_empty() {
            return waiting;
        }
        match self.lock.lock() {
            Ok(_guard) => self.settle_audio_locked(id),
            Err(_) => waiting,
        }
    }

    /// Whether recording folder `dir` is there. Anything else in its place,
    /// such as a link, is not a recording.
    pub(super) fn recording_present(&self, dir: &Path) -> Result<bool, Error> {
        match fs::symlink_metadata(dir) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(_) => Err(Error::Write),
            Ok(_) => Ok(self.is_recording_dir(dir)),
        }
    }

    /// At launch: a crash after a meeting's text was saved, but before its
    /// audio moved, leaves a recovery copy that still names the recording.
    /// The audio joins the meeting and the copy goes, so there is nothing to
    /// discard, or to keep a second time.
    pub(crate) fn finish_saved_recoveries(&self) {
        let Some(root) = self.root.clone() else {
            return;
        };
        if self.ensure_current_deletion_epoch(&root).is_err() {
            return;
        }
        let mut copies = match self.lock.lock() {
            Ok(_guard) => self.pending_copies(),
            Err(_) => return,
        };
        copies.extend(Self::read_recovery_at(&root).map(|copy| (root.join(RECOVERY), copy)));
        for (path, copy) in copies {
            let Some(meeting) = self.saved_as(&copy) else {
                continue;
            };
            let audio = copy.recording.as_ref();
            if self.list_saved(&root, &meeting)
                && audio.is_none_or(|audio| self.finish_move(&meeting.id, audio))
            {
                let _ = fs::remove_file(path);
            }
        }
        let _ = fs::remove_dir(root.join(recovery_guard::PENDING));
    }

    /// An update's crash can also come before the list was written. False
    /// when it could not be written now either.
    fn list_saved(&self, root: &Path, meeting: &Meeting) -> bool {
        let Ok(_guard) = self.lock.lock() else {
            return false;
        };
        let Ok(mut index_data) = self.read_index_data(root) else {
            return false;
        };
        let entry = index_data.meetings.iter_mut().find(|e| e.id == meeting.id);
        if let Some(entry) = entry.filter(|entry| entry.revision < meeting.revision) {
            *entry = meeting.summary();
            return Self::write_index_data(root, &index_data).is_ok();
        }
        true
    }

    /// Moves `audio` into kept meeting `id`. False when the disk refused, so
    /// that the next launch tries again: only audio that is gone or can never
    /// play is given up, and only once the meeting names it.
    fn finish_move(&self, id: &str, audio: &RecoveredAudio) -> bool {
        let Some(dir) = self.recording_dir(&audio.folder) else {
            return true;
        };
        if self.recorded_elsewhere(&audio.folder) {
            return false;
        }
        let offset = audio.offset_ms;
        match self.recording_present(&dir) {
            Ok(true) if self.join_recording(id, &dir, &[offset]).is_ok() => {}
            Ok(false) => {}
            _ => return false,
        }
        self.audio_parts(id)
            .iter()
            .any(|(_, part)| part.offset_ms == offset)
            || self.missing_audio(id).contains(&offset)
            || self.note_missing_audio(id, offset).is_ok()
    }

    /// Deletes a recording folder with every part in it, or one later part.
    /// If removal fails, the folder is already marked as deleted: no Keep or
    /// recovery can reach it, and removal is tried again.
    pub fn discard_recording(&self, recording: &Path) {
        let own = self.is_recording_dir(recording);
        let part = recording.parent().is_some_and(|dir| {
            self.is_recording_dir(dir) && later_parts(dir).iter().any(|(_, p)| p == recording)
        });
        if own || part {
            self.delete_recording(recording);
        }
        self.finish_deleted_recordings();
    }

    fn delete_recording(&self, path: &Path) {
        if !path.exists() {
            return;
        }
        let marked = self
            .root
            .as_ref()
            .zip(new_id().ok())
            .map(|(root, id)| root.join(RECORDINGS).join(format!("{DELETED}{id}")));
        match marked.filter(|marked| fs::rename(path, marked).is_ok()) {
            Some(marked) => remove(&marked),
            None => remove(path),
        }
        self.release_recording(path);
    }

    /// Removes recordings whose deletion was decided but did not finish.
    pub(super) fn finish_deleted_recordings(&self) {
        let Some(root) = &self.root else {
            return;
        };
        let recordings = root.join(RECORDINGS);
        if !real_dir(&recordings) {
            return;
        }
        for entry in fs::read_dir(recordings).into_iter().flatten().flatten() {
            if entry
                .file_name()
                .to_str()
                .is_some_and(|name| name.starts_with(DELETED))
            {
                remove(&entry.path());
            }
        }
    }

    /// At launch, the recovery file can hold a meeting without the last part
    /// recorded, which a crash ended. Under Don't save (`drop`) that part's
    /// audio goes, as its transcript did. Otherwise it is offered with the
    /// meeting, which is queued so that no later launch reads this file again
    /// and drops the part from an offer still waiting.
    pub(crate) fn settle_parts_after_recovery(&self, drop: bool) {
        let Some(root) = &self.root else {
            return;
        };
        // A saved meeting's parts are all its own.
        let Some(copy) = Self::read_recovery_at(root).filter(|copy| self.can_offer(copy)) else {
            return;
        };
        let Some(dir) = copy
            .recording
            .and_then(|audio| self.recording_dir(&audio.folder))
            .filter(|dir| self.is_recording_dir(dir))
        else {
            return;
        };
        let mut parts = later_parts(&dir);
        parts.retain(|(offset, _)| *offset >= copy.content.duration_ms);
        if drop {
            for (_, path) in parts {
                self.delete_recording(&path);
            }
        } else if !parts.is_empty() {
            if let Ok(_guard) = self.lock.lock() {
                let _ = Self::queue_checkpoint(root);
            }
        }
    }
}
