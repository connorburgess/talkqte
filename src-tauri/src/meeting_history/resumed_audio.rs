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
//! A move can be refused for a while: on Windows, when another program holds
//! an audio file open. The recording then stays under `.recording`, named by a
//! queued recovery copy that holds no text, and is tried again when the
//! meeting is opened, before a later part joins it, and at launch.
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

/// What became of a finished recording when its meeting was saved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Attached {
    Saved,
    /// Its move was refused. It is on disk, belongs to the meeting and is
    /// moved by a later try.
    Waiting,
    /// Gone, or can never play. The meeting names it.
    Lost,
}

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
    let path = dir.join(MANIFEST);
    if fs::symlink_metadata(&path).is_ok_and(|meta| !meta.is_file()) {
        return Ok(None);
    }
    match fs::read(path) {
        Ok(bytes) => Ok(Manifest::parse(&bytes)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(Error::Unreadable),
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

    /// Moves a finished recording and its later parts into kept meeting `id`,
    /// which was just saved as `content`. `offsets` is where the parts known
    /// to have been recorded start, the first part first. If the move fails,
    /// the recording stays where it is and waits for that meeting
    /// (`leave_waiting`). It is deleted only if the meeting is full or gone,
    /// never because something could not be read or written just then.
    pub(crate) fn attach_recording(
        &self,
        id: &str,
        content: &Content,
        recording: &Path,
        offsets: &[u64],
    ) -> Attached {
        #[cfg(test)]
        let _error = recovery_guard::passing_error();
        let mut expected = offsets.to_vec();
        expected.extend(later_parts(recording).iter().map(|(offset, _)| offset));
        expected.sort_unstable();
        expected.dedup();
        // Parts are numbered in order, so this one goes behind any that wait.
        self.finish_waiting(id);
        let joined = if self.queued_audio(id).is_empty() {
            self.join_recording(id, recording, &expected)
        } else {
            Err(Error::Write)
        };
        let in_place = || !matches!(self.recording_present(recording), Ok(false));
        if joined.is_err() && in_place() {
            if joined == Err(Error::Full) || self.meeting_gone(id) {
                self.discard_recording(recording);
            } else if self.leave_waiting(id, content, recording, &expected) && in_place() {
                // A later part can be gone on its own.
                let gone = |at: &&u64| {
                    let part = recording.join(format!("{PART}{at}"));
                    Some(*at) != expected.first() && matches!(part.try_exists(), Ok(false))
                };
                for offset in expected.iter().filter(gone) {
                    let _ = self.note_missing_audio(id, *offset);
                }
                return Attached::Waiting;
            }
        }
        // Later parts can wait inside the meeting. This tries them again, so
        // what plays is read after it.
        let waiting = self.waiting_audio(id);
        let saved = self.read_audio_parts(id);
        expected.retain(|at| !saved.iter().any(|(_, part)| part.offset_ms == *at));
        for offset in expected.iter().filter(|at| !waiting.contains(at)) {
            let _ = self.note_missing_audio(id, *offset);
        }
        if expected.iter().any(|at| waiting.contains(at)) {
            Attached::Waiting
        } else if expected.is_empty() {
            Attached::Saved
        } else {
            Attached::Lost
        }
    }

    /// Whether a look at the disk shows that kept meeting `id` is not there.
    pub(super) fn meeting_gone(&self, id: &str) -> bool {
        let root = self.root.as_deref();
        root.is_some_and(|root| matches!(Self::meeting_path(root, id).try_exists(), Ok(false)))
    }

    /// Queues a recovery copy that names `recording` for kept meeting `id`,
    /// without any of its text: the same file, and the same later try, as
    /// after a crash between saving the text and moving the audio. It needs
    /// nothing else from the disk. If it cannot be written, the checkpoint
    /// already there says the same: it is queued, or stays where it is
    /// (`checkpoint_keeps_audio`). False when no file names the recording.
    fn leave_waiting(&self, id: &str, content: &Content, recording: &Path, parts: &[u64]) -> bool {
        // Another thread's panic is no reason to lose the audio.
        let _guard = self.lock.lock();
        let (Some(root), Some(folder), Some((first, later))) = (
            self.root.as_deref(),
            recording.file_name().and_then(|name| name.to_str()),
            parts.split_first(),
        ) else {
            return false;
        };
        let audio = RecoveredAudio {
            folder: folder.to_owned(),
            offset_ms: *first,
        };
        let queued = Self::queue_audio(root, &Recovery::audio_only(id, content, audio, later));
        #[cfg(test)]
        recovery_guard::interrupt("audio left waiting");
        if queued.is_ok() {
            return true;
        }
        let named = match Self::read_recovery_at(root) {
            Some(copy) => copy.recording.is_some_and(|audio| audio.folder == folder),
            // One that cannot be read just now may name it.
            None => root.join(RECOVERY).try_exists().unwrap_or(true),
        };
        if named {
            let _ = self.queue_checkpoint(root);
        }
        named
    }

    fn queue_audio(root: &Path, copy: &Recovery) -> Result<(), Error> {
        #[cfg(test)]
        recovery_guard::refuse_copy()?;
        let bytes = render(&RecoveryFileOut {
            version: VERSION,
            recovery: copy,
        });
        let path = root.join(recovery_guard::PENDING).join(new_id()?);
        write_atomic(&path, &bytes).map_err(|_| Error::Write)
    }

    /// The kept meeting that holds all of `copy`'s text, so that at most its
    /// audio still has to follow. Reads only.
    fn text_saved_in(&self, copy: &Recovery) -> Option<String> {
        if copy.is_audio_only() {
            let id = copy.kept_id.clone()?;
            return (self.not_deleted(copy) && self.open_meeting_locked(&id).is_ok()).then_some(id);
        }
        self.saved_as(copy).map(|meeting| meeting.id)
    }

    /// The copies on disk whose text is saved, with the meeting that holds it,
    /// in meeting order. One whose Keep has yet to list its new meeting is
    /// finished under its own name (`finish_standalone`).
    fn saved_copies(&self) -> Vec<(PathBuf, Recovery, String)> {
        let Some(root) = self.root.as_deref() else {
            return Vec::new();
        };
        let partial = |path: &Path| {
            let operation = path.file_name().and_then(|name| name.to_str());
            operation.is_none_or(|id| valid_id(id) && Self::partial_standalone(root, id))
        };
        let mut copies: Vec<_> = Self::copies(root)
            .unwrap_or_default()
            .into_iter()
            .filter(|path| !partial(path))
            .filter_map(|path| {
                let copy = Self::read_copy(&path)?;
                let id = self.text_saved_in(&copy)?;
                Some((path, copy, id))
            })
            .collect();
        copies.sort_by_key(|(_, copy, _)| copy.starts_at());
        copies
    }

    /// The queued copies whose audio still waits for kept meeting `id`:
    /// outside it, or staged inside it behind audio that is.
    fn queued_audio(&self, id: &str) -> Vec<(PathBuf, Recovery, String)> {
        let Some(root) = self.root.as_deref() else {
            return Vec::new();
        };
        if !root.join(recovery_guard::PENDING).exists() {
            return Vec::new();
        }
        let mut copies = self.saved_copies();
        copies.retain(|(path, copy, meeting)| {
            meeting == id && copy.recording.is_some() && *path != root.join(RECOVERY)
        });
        copies
    }

    /// The checkpoint, if audio of kept meeting `id` waits by it because
    /// nothing could be queued (`leave_waiting`).
    fn stuck_checkpoint(&self, id: &str) -> Option<(PathBuf, Recovery, String)> {
        let path = self.root.as_ref()?.join(RECOVERY);
        let copy = Self::read_copy(&path)?;
        let stuck =
            self.text_saved_in(&copy).as_deref() == Some(id) && self.checkpoint_keeps_audio(&copy);
        stuck.then(|| (path, copy, id.to_owned()))
    }

    /// Whether audio that starts before `offset_ms` still waits for kept
    /// meeting `id`, so that a part starting there goes behind it.
    pub(super) fn waits_before(&self, id: &str, offset_ms: u64) -> bool {
        let queued = self.queued_audio(id);
        let mut waiting = queued
            .iter()
            .filter_map(|(_, copy, _)| copy.recording.as_ref());
        waiting.any(|audio| audio.offset_ms < offset_ms)
    }

    /// Whether any audio of kept meeting `id` still waits. Moves nothing.
    pub(crate) fn audio_waits(&self, id: &str) -> bool {
        !self.queued_audio(id).is_empty()
            || !self.unnumbered(id).is_empty()
            || self.stuck_checkpoint(id).is_some()
    }

    /// Tries again to move the audio that waits for kept meeting `id`.
    fn finish_waiting(&self, id: &str) {
        let copies = self.queued_audio(id);
        if !copies.is_empty() {
            self.finish_copies(copies);
        }
    }

    /// Moves the audio of these copies into the meetings that hold their text
    /// and removes each copy that is done. Once one has to wait, so do the
    /// meeting's later ones, to stay in order.
    fn finish_copies(&self, copies: Vec<(PathBuf, Recovery, String)>) {
        let Some(root) = self.root.clone() else {
            return;
        };
        let mut blocked = std::collections::HashSet::new();
        for (path, copy, id) in copies {
            let listed = copy.is_audio_only() || {
                let saved = self.saved_as(&copy);
                saved.is_some_and(|meeting| self.list_saved(&root, &meeting))
            };
            if listed && !blocked.contains(&id) && self.finish_move(&id, &path, &copy) {
                let _ = fs::remove_file(path);
                continue;
            }
            // The checkpoint is written over; the queue is not.
            if path == root.join(RECOVERY)
                && copy
                    .recording
                    .is_some_and(|audio| !self.recorded_elsewhere(&audio.folder))
            {
                if let Ok(_guard) = self.lock.lock() {
                    let _ = self.queue_checkpoint(&root);
                }
            }
            blocked.insert(id);
        }
        let _ = fs::remove_dir(root.join(recovery_guard::PENDING));
    }

    fn join_recording(&self, id: &str, recording: &Path, offsets: &[u64]) -> Result<(), Error> {
        // Checked under the lock: another try can have just moved it.
        let _guard = self.lock.lock().map_err(|_| Error::Unreadable)?;
        if !valid_id(id) || !self.is_recording_dir(recording) {
            return Err(Error::Missing);
        }
        let first = offsets.first().copied().ok_or(Error::Invalid)?;
        if let Err(error) = self.attach_audio_locked(id, recording, first) {
            // Only a timing file that cannot be written calls for the next
            // step. A folder that holds only parts takes a number of its own.
            if later_parts(recording).is_empty() || prepare_recording(recording, first).is_ok() {
                return Err(error);
            }
            // Its later parts can still join, and it waits with them.
            set_first_aside(recording, first)?;
            self.attach_audio_locked(id, recording, first)?;
        }
        self.settle_audio_locked(id);
        Ok(())
    }

    /// Numbers the later parts still inside a kept meeting's recording. One
    /// that cannot be moved stays with the meeting for the next attempt. A
    /// part that can never play, or has no room, is noted as missing and
    /// deleted.
    pub(super) fn settle_audio_locked(&self, id: &str) {
        let Some(root) = self.root.clone() else {
            return;
        };
        let audio = root.join(id).join(AUDIO);
        if self.ensure_current_deletion_epoch(&root).is_err() {
            return;
        }
        for (offset, path) in numbered(&audio).flat_map(|part| later_parts(&part)) {
            // Once one has to wait, so do those after it, to stay in order.
            let Ok(manifest) = timing(&path) else {
                return;
            };
            let Some(mut manifest) = manifest else {
                if self.note_missing_audio_locked(id, offset).is_ok() {
                    remove(&path);
                }
                continue;
            };
            let part = match Self::available_part(&audio) {
                Ok(part) => part,
                // It can never fit.
                Err(Error::Full) => {
                    if self.note_missing_audio_locked(id, offset).is_ok() {
                        remove(&path);
                    }
                    continue;
                }
                Err(_) => return,
            };
            manifest.offset_ms = offset;
            if manifest.write(&path).is_err() {
                return;
            }
            self.audio_metadata.revoke(Some(id));
            if fs::rename(&path, part).is_err() {
                return;
            }
        }
    }

    /// The parts inside a kept meeting that are not numbered yet.
    fn unnumbered(&self, id: &str) -> Vec<(u64, PathBuf)> {
        let Some(root) = self.root.as_ref().filter(|_| valid_id(id)) else {
            return Vec::new();
        };
        numbered(&root.join(id).join(AUDIO))
            .flat_map(|part| later_parts(&part))
            .collect()
    }

    /// Tries again to move and number whatever of kept meeting `id`'s audio
    /// still waits.
    pub(super) fn settle_audio(&self, id: &str) {
        if let (Some(root), Ok(_guard)) = (self.root.as_deref(), self.lock.lock()) {
            if self.stuck_checkpoint(id).is_some() {
                let _ = self.queue_checkpoint(root);
            }
        }
        self.finish_waiting(id);
        if !self.unnumbered(id).is_empty() {
            if let Ok(_guard) = self.lock.lock() {
                self.settle_audio_locked(id);
            }
        }
    }

    /// Where the parts of kept meeting `id` start that are recorded and safe,
    /// but could not be moved into place yet. They do not play until then.
    pub fn waiting_audio(&self, id: &str) -> Vec<u64> {
        self.settle_audio(id);
        let mut offsets: Vec<u64> = self
            .unnumbered(id)
            .into_iter()
            .filter(|(_, path)| !matches!(timing(path), Ok(None)))
            .map(|(offset, _)| offset)
            .collect();
        let stuck = self.stuck_checkpoint(id);
        for (path, copy, _) in self.queued_audio(id).into_iter().chain(stuck) {
            let Some(audio) = copy.recording else {
                continue;
            };
            let places = [self.recording_dir(&audio.folder), self.stage(id, &path)];
            for dir in places.iter().flatten().filter(|dir| real_dir(dir)) {
                offsets.push(audio.offset_ms);
                offsets.extend(later_parts(dir).iter().map(|(offset, _)| offset));
            }
        }
        offsets.sort_unstable();
        offsets.dedup();
        offsets
    }

    /// Parts inside kept meeting `id` that can never play, but whose loss
    /// could not be noted.
    pub(super) fn unnoted_audio(&self, id: &str) -> impl Iterator<Item = u64> {
        self.unnumbered(id)
            .into_iter()
            .filter(|(_, path)| matches!(timing(path), Ok(None)))
            .map(|(offset, _)| offset)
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
    /// audio moved, or a move that was refused, leaves a recovery copy that
    /// still names the recording. The audio joins the meeting and the copy
    /// goes, so there is nothing to discard, or to keep a second time.
    pub(crate) fn finish_saved_recoveries(&self) {
        let Some(root) = self.root.clone() else {
            return;
        };
        if self.ensure_current_deletion_epoch(&root).is_err() {
            return;
        }
        match self.lock.lock() {
            // Finishes the answers a crash interrupted.
            Ok(_guard) => drop(self.pending_copies()),
            Err(_) => return,
        }
        self.finish_copies(self.saved_copies());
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

    /// Where the copy at `path` staged its audio inside kept meeting `id`.
    fn stage(&self, id: &str, path: &Path) -> Option<PathBuf> {
        let operation = path.file_name()?.to_str().filter(|name| valid_id(name))?;
        Some(self.root.as_ref()?.join(id).join(AUDIO).join(operation))
    }

    /// Moves the audio that `copy`, at `path`, names into kept meeting `id`.
    /// False when a later try has to follow: only audio that is gone, can
    /// never play or has no room in the meeting is given up, and only once
    /// every part of it is noted.
    fn finish_move(&self, id: &str, path: &Path, copy: &Recovery) -> bool {
        let Some(audio) = &copy.recording else {
            return true;
        };
        let Some(dir) = self.recording_dir(&audio.folder) else {
            return true;
        };
        if self.recorded_elsewhere(&audio.folder) {
            return false;
        }
        if let Some(stage) = self.stage(id, path).filter(|stage| real_dir(stage)) {
            let operation = stage.file_name().and_then(|name| name.to_str());
            return self.lock.lock().is_ok_and(|_guard| {
                operation.is_some_and(|operation| {
                    self.reconcile_part(id, operation, Some(audio), true)
                        .is_ok()
                })
            });
        }
        let mut parts = copy.audio_starts();
        parts.extend(later_parts(&dir).iter().map(|(offset, _)| offset));
        let mut full = false;
        match self.recording_present(&dir) {
            Ok(true) => match self.join_recording(id, &dir, &[audio.offset_ms]) {
                Ok(()) => {}
                Err(Error::Full) => full = true,
                // Unless another try moved it just now.
                Err(_) if !matches!(self.recording_present(&dir), Ok(false)) => return false,
                Err(_) => {}
            },
            Ok(false) => {}
            Err(_) => return false,
        }
        let plays = self.read_audio_parts(id);
        let inside = self.unnumbered(id);
        let noted = parts.into_iter().all(|offset| {
            plays.iter().any(|(_, part)| part.offset_ms == offset)
                || inside.iter().any(|(at, _)| *at == offset)
                || self.note_missing_audio(id, offset).is_ok()
        });
        if full && noted {
            self.discard_recording(&dir);
        }
        noted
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
                let _ = self.queue_checkpoint(root);
            }
        }
    }
}
