//! The recording of a meeting that was resumed before it was saved.
//!
//! Its first part owns one folder under `.recording`. Each later part records
//! into `part-<where it starts, in ms>/` inside that folder, so one name in
//! the recovery file covers every part, and one rename or removal takes them
//! all. Joining a kept meeting moves the folder as a whole; the later parts
//! are then numbered after it (`audio/1`, `audio/2`, …). A crash or a full
//! disk in between leaves them inside the meeting's own folder, where the
//! next look at its audio finishes the job.
use super::*;
use crate::audio_recording::{Manifest, MANIFEST};

const PART: &str = "part-";
/// A recording being deleted. Renaming to this is the decision; removal is
/// retried for as long as the folder exists, and nothing can keep it.
const DELETED: &str = "deleted-";

/// The later parts inside recording folder `dir`: where each starts, in order.
fn later_parts(dir: &Path) -> Vec<(u64, PathBuf)> {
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
    let _ = if path.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    };
}

fn numbered(audio: &Path) -> impl Iterator<Item = PathBuf> + '_ {
    (0..MAX_AUDIO_PARTS)
        .map(|n| audio.join(n.to_string()))
        .take_while(|path| path.exists())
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
        if !self.is_recording_dir(recording) || !recording.is_dir() || dir.exists() {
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
        expected.retain(|at| !joined || !saved.iter().any(|(_, part)| part.offset_ms == *at));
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
            self.attach_without_first(id, recording)?;
        }
        self.settle_audio_locked(id);
        Ok(())
    }

    /// The first part cannot be saved. The later ones still can: the folder
    /// joins the meeting for them, and only its own audio is deleted.
    fn attach_without_first(&self, id: &str, recording: &Path) -> Result<(), Error> {
        let root = self.root.clone().ok_or(Error::Off)?;
        self.ensure_current_deletion_epoch(&root)?;
        if !Self::meeting_path(&root, id).exists() {
            return Err(Error::Missing);
        }
        let audio = root.join(id).join(AUDIO);
        owner_only_dir(&audio).map_err(|_| Error::Write)?;
        let holder = Self::available_part(&audio)?;
        self.audio_metadata.revoke(Some(id));
        fs::rename(recording, &holder).map_err(|_| Error::Write)?;
        // Without its timing file the holder is skipped by every reader.
        remove(&holder.join(MANIFEST));
        let later = later_parts(&holder);
        for entry in fs::read_dir(&holder).into_iter().flatten().flatten() {
            if !later.iter().any(|(_, path)| *path == entry.path()) {
                remove(&entry.path());
            }
        }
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
            let manifest = match fs::read(path.join(MANIFEST)) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                    blocked = true;
                    waiting.push(offset);
                    continue;
                }
                _ => Manifest::read(&path),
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
    }

    /// Removes recordings whose deletion was decided but did not finish.
    pub(super) fn finish_deleted_recordings(&self) {
        let Some(root) = &self.root else {
            return;
        };
        for entry in fs::read_dir(root.join(RECORDINGS))
            .into_iter()
            .flatten()
            .flatten()
        {
            if entry
                .file_name()
                .to_str()
                .is_some_and(|name| name.starts_with(DELETED))
            {
                remove(&entry.path());
            }
        }
    }

    /// At launch under Don't save: the recovery file can hold a meeting that
    /// stopped before that choice, but not the part a crash then ended. That
    /// part's audio goes, as its transcript did.
    pub(crate) fn drop_parts_after_recovery(&self) {
        let Some(root) = &self.root else {
            return;
        };
        let Some(copy) = Self::read_recovery_at(root) else {
            return;
        };
        let Some(dir) = copy
            .recording
            .and_then(|audio| self.recording_dir(&audio.folder))
        else {
            return;
        };
        for (offset, path) in later_parts(&dir) {
            if offset >= copy.content.duration_ms {
                self.delete_recording(&path);
            }
        }
    }
}
