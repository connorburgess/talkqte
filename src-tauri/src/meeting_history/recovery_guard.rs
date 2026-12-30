//! Undecided recovery copies must survive new capture and launch cleanup.
//! A pending file's random name is also its one explicit save destination,
//! so retry after an interrupted audio move cannot create a second meeting.
use super::*;
use ownership::Owner;

pub(super) const PENDING: &str = "undecided";

/// Begins an error, which lasts until its result is dropped.
#[cfg(test)]
type PassingError = Box<dyn FnOnce() -> Box<dyn std::any::Any>>;

/// What something else does, and at which point.
#[cfg(test)]
type PassingWork = (&'static str, Box<dyn FnOnce()>);

#[cfg(test)]
thread_local! {
    static INTERRUPT: std::cell::Cell<Option<&'static str>> = const { std::cell::Cell::new(None) };
    static DURING: std::cell::RefCell<Option<PassingWork>> =
        const { std::cell::RefCell::new(None) };
    static FAIL_UNLINK: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
    static REFUSE_COPY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static DURING_ATTACHMENT: std::cell::RefCell<Option<PassingError>> =
        const { std::cell::RefCell::new(None) };
    static REFUSE_UNDO: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static REFUSE_DISCARD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
pub(crate) fn interrupt(point: &str) {
    if let Some((_, work)) = DURING.with(|slot| slot.borrow_mut().take_if(|(at, _)| *at == point)) {
        work();
    }
    if INTERRUPT.get() == Some(point) {
        INTERRUPT.set(None);
        panic!("interrupted at {point}");
    }
}

#[cfg(test)]
pub(super) fn refuse_copy() -> Result<(), Error> {
    if REFUSE_COPY.replace(false) {
        return Err(Error::Write);
    }
    Ok(())
}

#[cfg(test)]
pub(super) fn refuse_undo() -> bool {
    REFUSE_UNDO.replace(false)
}

#[cfg(test)]
pub(super) fn passing_error() -> Option<Box<dyn std::any::Any>> {
    DURING_ATTACHMENT.take().map(|begin| begin())
}

#[cfg(test)]
pub(super) fn refuse_discard() -> Result<(), Error> {
    if REFUSE_DISCARD.replace(false) {
        return Err(Error::Write);
    }
    Ok(())
}

impl Store {
    #[cfg(test)]
    pub(crate) fn interrupt_linked_for_test(&self, point: &'static str) {
        INTERRUPT.set(Some(point));
    }

    /// Something else, such as another copy of the app, does `work` at `point`.
    #[cfg(test)]
    pub(crate) fn during_for_test(&self, point: &'static str, work: impl FnOnce() + 'static) {
        DURING.set(Some((point, Box::new(work))));
    }

    // The same pending file, canonical body and pre-publication index
    // must all survive unchanged before completing an interrupted Keep.
    fn intent_digest(root: &Path, id: &str, body: &[u8]) -> Option<[u8; 32]> {
        use sha2::{Digest, Sha256};
        let index = read_bounded(&root.join(INDEX), MAX_INDEX_BYTES)?;
        let pending = read_bounded(&root.join(PENDING).join(id), MAX_RECOVERY_BYTES)?;
        let mut hash = Sha256::new();
        for bytes in [id.as_bytes(), &index, &pending, body] {
            hash.update(Sha256::digest(bytes));
        }
        Some(hash.finalize().into())
    }

    pub(super) fn record_intent(root: &Path, id: &str, body: &[u8]) -> Result<(), Error> {
        // No prior index means a future missing index cannot be distinguished
        // from damage. Never use that absence to authorize a replay.
        if let Some(digest) = Self::intent_digest(root, id, body) {
            write_atomic(&root.join(id).join(".keep-intent"), &digest).map_err(|_| Error::Write)?;
        }
        Ok(())
    }

    // The body may have disappeared independently of the intent or a
    // moved recording. Use the same evidence for decisions and listing.
    pub(super) fn partial_standalone(root: &Path, id: &str) -> bool {
        let dir = root.join(id);
        if [dir.join(MEETING), dir.join(".keep-intent")]
            .iter()
            .any(|p| p.try_exists().unwrap_or(true))
        {
            return true;
        }
        let audio = dir.join(AUDIO);
        match fs::symlink_metadata(&audio) {
            Ok(meta) if meta.is_file() => false, // a blocked destination, no part moved
            Ok(meta) if meta.is_dir() => {
                fs::read_dir(audio).map_or(true, |mut entries| entries.next().is_some())
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
            _ => true,
        }
    }

    pub(super) fn unresolved_count(root: &Path, entries: &[Summary]) -> usize {
        fs::read_dir(root.join(PENDING))
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|id| {
                valid_id(id)
                    && !entries.iter().any(|e| &e.id == id)
                    && Self::partial_standalone(root, id)
            })
            .count()
    }

    fn finish_standalone(
        &self,
        root: &Path,
        id: &str,
        copy: &Recovery,
        index_data: &mut IndexData,
    ) -> Result<(), Error> {
        if index_data.meetings.len() >= MAX_MEETINGS {
            return Err(Error::Full);
        }
        let record = self.read_deleted(root)?;
        if record.contains(id) || !record.permits(copy) {
            return Err(Error::Missing);
        }
        let path = Self::meeting_path(root, id);
        let dir = root.join(id);
        let intent = read_bounded(&dir.join(".keep-intent"), 32);
        first_save::settle_body(&dir, |body| {
            let digest = Self::intent_digest(root, id, body);
            digest.is_some_and(|digest| intent.as_deref() == Some(&digest))
        });
        let bytes = read_bounded(&path, MAX_MEETING_BYTES).ok_or(Error::Unreadable)?;
        let digest = Self::intent_digest(root, id, &bytes).ok_or(Error::Unreadable)?;
        if intent.as_deref() != Some(digest.as_slice()) {
            return Err(Error::Revision);
        }
        let Found::Meeting(meeting) = read_meeting(&path, id) else {
            return Err(Error::Unreadable);
        };
        record.check(&meeting.content)?;
        let mut lost = None;
        if let Some(audio) = &copy.recording {
            let source = self.recording_dir(&audio.folder).ok_or(Error::Invalid)?;
            let part = root.join(id).join(AUDIO).join("0");
            match (self.recording_present(&source), part.try_exists()) {
                // It was already gone when this Keep began.
                (Ok(false), Ok(false)) => lost = Some(audio.offset_ms),
                (Ok(true), Ok(false)) => {
                    self.attach_audio_locked(id, &source, audio.offset_ms)?;
                }
                (Ok(false), Ok(true))
                    if real_dir(&part)
                        && (resumed_audio::holds_only_parts(&part)
                            || crate::audio_recording::Manifest::read(&part)
                                .is_some_and(|m| m.offset_ms == audio.offset_ms)) => {}
                _ => return Err(Error::Unreadable),
            }
        }
        first_save::drop_prepared_lists(root);
        index_data.meetings.insert(0, meeting.summary());
        if let Err(error) = Self::write_index_data(root, index_data) {
            index_data.meetings.remove(0);
            return Err(error);
        }
        if let Some(offset) = lost {
            let _ = self.note_missing_audio_locked(id, offset);
        }
        Ok(())
    }

    // Playback enumerates only numeric parts. Stage by operation ID so
    // unpublished audio is never playable, even without a marker file.
    fn publish_linked(
        &self,
        parent: &str,
        operation: &str,
        content: Content,
        audio: Option<&RecoveredAudio>,
    ) -> Result<(Summary, bool), Error> {
        let _guard = self.lock.lock().map_err(|_| Error::Unreadable)?;
        let (root, mut index_data) = self.writable()?;
        let entry_pos = index_data
            .meetings
            .iter()
            .position(|e| e.id == parent)
            .ok_or(Error::Missing)?;
        let mut meeting = self.open_meeting_locked(parent)?;
        if meeting.recovery_receipts.iter().any(|id| id == operation) {
            return Ok((meeting.summary(), false));
        }
        self.apply_update(&mut meeting, content)?;
        if !meeting.content.valid() {
            return Err(Error::Invalid);
        }
        meeting.revision = meeting.revision.checked_add(1).ok_or(Error::Invalid)?;
        if meeting.recovery_receipts.len() >= MAX_MEETINGS {
            return Err(Error::Full);
        }
        meeting.recovery_receipts.push(operation.to_owned());
        let (bytes, outcome) = Self::render_meeting(&mut meeting)?;
        index_data.meetings[entry_pos] = meeting.summary();
        let file = PreparedWrite::new(&Self::meeting_path(&root, parent), &bytes)
            .map_err(|_| Error::Write)?;
        let index = Self::prepare_index_data(&root, &index_data)?;
        #[cfg(test)]
        interrupt("before attachment");
        let moved = if let Some(audio) = audio {
            let source = self.recording_dir(&audio.folder).ok_or(Error::Invalid)?;
            let dir = root.join(parent).join(AUDIO);
            let part = dir.join(operation);
            if part.try_exists().map_err(|_| Error::Write)? {
                return Err(Error::Write);
            }
            if self.recording_present(&source)? {
                let part =
                    self.take_recording(&source, audio.offset_ms, parent, Some(operation))?;
                Some((part, source))
            } else {
                None
            }
        } else {
            None
        };
        #[cfg(test)]
        interrupt("after attachment");
        self.withdraw_question(Some(parent));
        // The recording is gone: the text can still be kept, and says so.
        let lost = audio
            .filter(|_| moved.is_none())
            .map(|audio| audio.offset_ms);
        if file.commit().is_err() {
            if let Some((part, source)) = moved {
                let _ = fs::rename(part, source);
            }
            return Err(Error::Write);
        }
        if let Some((_, source)) = &moved {
            self.release_recording(source);
        }
        #[cfg(test)]
        interrupt("after publication");
        self.settle_pictures(&root, parent, &meeting.content.screens);
        if let Some(offset) = lost {
            let _ = self.note_missing_audio_locked(parent, offset);
        }
        // The canonical body now owns the recording and receipt. An index
        // error must not turn this into a second decision.
        let attached = self.reconcile_part(parent, operation, audio, true).is_ok();
        #[cfg(test)]
        interrupt("after promotion");
        let indexed = index.commit().is_ok() && attached;
        self.record_cue_history_outcome(outcome);
        Ok((meeting.summary(), indexed))
    }

    pub(super) fn available_part(dir: &Path) -> Result<PathBuf, Error> {
        for n in 0..MAX_AUDIO_PARTS {
            let part = dir.join(n.to_string());
            match fs::symlink_metadata(&part) {
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(part),
                Err(_) => return Err(Error::Write),
                Ok(_) => {}
            }
        }
        Err(Error::Full)
    }

    pub(super) fn reconcile_part(
        &self,
        parent: &str,
        operation: &str,
        audio: Option<&RecoveredAudio>,
        committed: bool,
    ) -> Result<(), Error> {
        let Some(audio) = audio else {
            return Ok(());
        };
        let dir = self
            .root
            .as_ref()
            .ok_or(Error::Off)?
            .join(parent)
            .join(AUDIO);
        let stage = dir.join(operation);
        let source = self.recording_dir(&audio.folder).ok_or(Error::Invalid)?;
        let has_source = self.recording_present(&source)?;
        if has_source && !committed {
            return Ok(());
        }
        if !real_dir(&dir) || !stage.try_exists().map_err(|_| Error::Write)? {
            // With no recording left either, the text still can be decided.
            return if has_source {
                Err(Error::Write)
            } else {
                Ok(())
            };
        }
        if has_source
            || !fs::symlink_metadata(&stage).is_ok_and(|m| m.is_dir())
            || (crate::audio_recording::Manifest::read(&stage).is_none()
                && !resumed_audio::holds_only_parts(&stage))
        {
            return Err(Error::Write);
        }
        let target = if committed {
            // Audio of an earlier part waits: this one goes behind it.
            if self.waits_before(parent, audio.offset_ms) {
                return Err(Error::Write);
            }
            self.settle_audio_locked(parent);
            match Self::available_part(&dir) {
                Err(Error::Full) => {
                    let later = resumed_audio::later_parts(&stage);
                    let parts = later.iter().map(|(offset, _)| *offset);
                    let parts = [audio.offset_ms].into_iter().chain(parts);
                    return self.give_up_locked(parent, &stage, parts);
                }
                part => part?,
            }
        } else {
            source
        };
        self.audio_metadata.revoke(Some(parent));
        fs::rename(stage, target).map_err(|_| Error::Write)
    }

    /// Whether an undecided copy other than the one at `path` still needs
    /// this recording. A damaged deletion record can queue an earlier
    /// checkpoint of a meeting beside its later one.
    pub(super) fn named_by_another(&self, path: &Path, audio: &RecoveredAudio) -> bool {
        let Some(root) = &self.root else {
            return false;
        };
        let queued = fs::read_dir(root.join(PENDING))
            .into_iter()
            .flatten()
            .flatten();
        queued
            .filter(|entry| entry.file_name().to_str().is_some_and(valid_id))
            .map(|entry| entry.path())
            .chain([root.join(RECOVERY)])
            .filter(|other| other != path)
            .filter_map(|other| Self::read_copy(&other))
            .any(|copy| copy.recording.is_some_and(|a| a.folder == audio.folder))
    }

    fn finish_discard(&self, path: &Path) {
        if let Some(copy) = Self::read_copy(path) {
            if let Some(audio) = copy.recording.filter(|a| !self.named_by_another(path, a)) {
                let Some(dir) = self.recording_dir(&audio.folder) else {
                    return;
                };
                self.discard_recording(&dir);
                if self.recording_present(&dir).unwrap_or(true) {
                    return;
                }
            }
            // The other copies no longer count this one.
            if let Some(root) = &self.root {
                self.drop_waiting(root, &screens::ids(&copy.content.screens));
            }
            let _ = fs::remove_file(path);
        }
    }

    /// The next copy of waiting audio finds no room on the disk.
    #[cfg(all(test, unix))]
    pub(crate) fn refuse_copy_for_test(&self) {
        REFUSE_COPY.set(true);
    }

    /// `begin` runs once a meeting is saved, before its audio is moved. What
    /// it returns is dropped after the first try.
    #[cfg(all(test, unix))]
    pub(crate) fn during_attachment_for_test(
        &self,
        begin: impl FnOnce() -> Box<dyn std::any::Any> + 'static,
    ) {
        DURING_ATTACHMENT.set(Some(Box::new(begin)));
    }

    /// A meeting's file cannot be put back after its list was refused.
    #[cfg(test)]
    pub(crate) fn refuse_undo_for_test(&self) {
        REFUSE_UNDO.set(true);
    }

    #[cfg(test)]
    pub(crate) fn refuse_discard_for_test(&self) {
        REFUSE_DISCARD.set(true);
    }

    #[cfg(test)]
    pub(crate) fn interrupt_cleanup_for_test(&self, crash: bool) {
        FAIL_UNLINK.set(Some(crash));
    }

    pub(crate) fn check_resume(&self) -> Result<(), &'static str> {
        if self
            .root
            .as_deref()
            .is_some_and(|root| self.read_deleted(root).is_err())
        {
            return Err("TalkQTE cannot verify the deletion record, so it cannot safely resume this meeting. Start a new meeting instead.");
        }
        Ok(())
    }

    pub(super) fn check_capture(&self, root: &Path, content: &Content) -> Result<(), Error> {
        match self.deletion_state(root) {
            DeletionState::Current(record) => record.check(content),
            DeletionState::Damaged if self.current_capture(content) => Ok(()),
            DeletionState::Damaged | DeletionState::Stale => Err(Error::PendingRecovery),
        }
    }

    pub(crate) fn recovery_allowed(&self, copy: &Recovery) -> bool {
        self.root
            .as_deref()
            .is_some_and(|root| match self.deletion_state(root) {
                DeletionState::Current(record) => record.permits(copy),
                DeletionState::Damaged => true,
                DeletionState::Stale => false,
            })
    }

    /// Whether no deletion covers `copy`, as far as the record can be read.
    /// Unlike `recovery_allowed`, also after another running copy of the app
    /// replaced the record: this store then changes nothing until the next
    /// launch, but audio is not given up for that.
    pub(crate) fn not_deleted(&self, copy: &Recovery) -> bool {
        let root = self.root.as_deref();
        root.is_some_and(|root| Deleted::read(root).map_or(true, |record| record.permits(copy)))
    }

    pub(crate) fn uncertain_recovery(&self, copy: &Recovery) -> bool {
        let Some(root) = self.root.as_deref() else {
            return true;
        };
        let record = match self.deletion_state(root) {
            DeletionState::Current(record) => record,
            DeletionState::Damaged => return !self.in_session(copy),
            DeletionState::Stale => return true,
        };
        if let Some(id) = &copy.kept_id {
            if self.open_meeting_locked(id).is_err() && !self.outlasts_its_meeting(copy) {
                return true;
            }
        }
        record.uncertain(copy)
    }

    pub(super) fn pending_copies(&self) -> Vec<(PathBuf, Recovery)> {
        let Some(root) = &self.root else {
            return vec![];
        };
        if matches!(self.deletion_state(root), DeletionState::Stale) {
            return vec![];
        }
        let mut copies: Vec<_> = fs::read_dir(root.join(PENDING))
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| {
                if e.file_type().is_ok_and(|t| t.is_file())
                    && e.file_name()
                        .to_str()
                        .and_then(|n| n.strip_prefix("discard-"))
                        .is_some_and(valid_id)
                {
                    self.finish_discard(&e.path());
                    return false;
                }
                e.file_type().is_ok_and(|kind| kind.is_file())
                    && e.file_name().to_str().is_some_and(valid_id)
            })
            .filter_map(|e| Self::read_copy(&e.path()).map(|r| (e.path(), r)))
            .collect();
        // A committed index entry owns the copy even after a crash or
        // failed unlink. Never offer its transcript for Discard again.
        if !copies.is_empty() {
            let Ok(mut index_data) = self.read_index_data(root) else {
                return vec![];
            };
            let deleted = Deleted::read(root).ok();
            // Staged parts are numbered in meeting order.
            copies.sort_by_key(|(_, copy)| copy.starts_at());
            copies.retain(|(path, copy)| {
                let Some(operation) = path.file_name().and_then(|name| name.to_str()) else {
                    return false;
                };
                // A warned save has its own destination even if the
                // original copy referred to a parent. Resolve it first.
                if index_data.meetings.iter().any(|e| e.id == operation)
                    || deleted
                        .as_ref()
                        .is_some_and(|d| d.contains(operation) || !d.permits(copy))
                {
                    let _ = fs::remove_file(path);
                    return false;
                }
                // Never turn a partially published Keep into a second decision.
                if Self::partial_standalone(root, operation) {
                    if self
                        .finish_standalone(root, operation, copy, &mut index_data)
                        .is_ok()
                    {
                        let _ = fs::remove_file(root.join(operation).join(".keep-intent"));
                        let _ = fs::remove_file(path);
                    }
                    return false;
                }
                // Its Keep crashed before the meeting's file was in place.
                // While that is not known, its question waits.
                if !first_save::clear_queued(root, operation) {
                    return false;
                }
                let Some(parent) = &copy.kept_id else {
                    return true;
                };
                // Missing index membership is not evidence of an uncommitted
                // update. Inspect the canonical receipt independently. Never
                // insert a parent absent from the index.
                let Found::Meeting(mut meeting) =
                    read_meeting(&Self::meeting_path(root, parent), parent)
                else {
                    // Its meeting is gone, so nothing can ever take the audio.
                    if copy.is_audio_only() && self.meeting_gone(parent) {
                        let _ = fs::remove_file(path);
                    }
                    // Known to be lost, it takes no update. Audio that a
                    // crashed Keep staged in its folder goes back to the copy.
                    return !copy.is_audio_only()
                        && self.outlasts_its_meeting(copy)
                        && self
                            .reconcile_part(parent, operation, copy.recording.as_ref(), false)
                            .is_ok();
                };
                let linked = meeting.recovery_receipts.iter().any(|id| id == operation);
                let Some(entry_pos) = index_data.meetings.iter().position(|e| &e.id == parent)
                else {
                    return false;
                };
                if linked && index_data.meetings[entry_pos].revision < meeting.revision {
                    meeting.folder = index_data.meetings[entry_pos].folder.clone();
                    index_data.meetings[entry_pos] = meeting.summary();
                    if Self::write_index_data(root, &index_data).is_err() {
                        return false;
                    }
                }
                if self
                    .reconcile_part(parent, operation, copy.recording.as_ref(), linked)
                    .is_err()
                {
                    return false;
                }
                if linked {
                    let _ = fs::remove_file(path);
                }
                !linked
            });
        }
        // Nonrecursive removal succeeds only after the last entry is gone.
        // Unreadable or pending entries continue to protect their audio.
        let _ = fs::remove_dir(root.join(PENDING));
        copies
    }

    pub(super) fn protected_current(&self, root: &Path) -> bool {
        if !root.join(RECOVERY).try_exists().unwrap_or(true) {
            return false;
        }
        // An unanswered offer waits. Shelve it before replacing the
        // checkpoint or deciding a copy. Never queue this capture's writer.
        Self::read_recovery_at(root).is_none_or(|r| self.protected_checkpoint(&r))
    }

    /// A launch offer can outlive a later meeting, including its Stop.
    /// Compare the actual checkpoint in the same form the reader offered,
    /// holding the writer lock through removal. Never consume a queued copy.
    /// `saved`: the answer was Keep, so its audio must not go with it.
    pub(crate) fn clear_answered_recovery(&self, offer: &Recovery, saved: bool) {
        let Some(root) = self.root.as_deref() else {
            return;
        };
        let Ok(_guard) = self.lock.lock() else {
            return;
        };
        let Some(copy) = Self::read_recovery_at(root) else {
            return;
        };
        // Saved just now, by the answer itself, counts as answered.
        if matches!(self.owner(&copy), Owner::Session) {
            return;
        }
        let keeps_audio = saved && self.checkpoint_keeps_audio(&copy);
        if !keeps_audio && copy.is_offered_as(offer) {
            let _ = fs::remove_file(root.join(RECOVERY));
            self.drop_waiting(root, &screens::ids(&copy.content.screens));
        }
    }

    /// A newer checkpoint may have displaced the deleted meeting's offer, or
    /// the copy whose audio still had to follow it. Retire its queued
    /// transcript and audio, without resolving other decisions.
    pub(super) fn remove_deleted_copies(&self, root: &Path, deleted: &Deleted) {
        let dir = root.join(PENDING);
        if !fs::symlink_metadata(&dir).is_ok_and(|m| m.is_dir()) {
            return;
        }
        let Ok(entries) = fs::read_dir(&dir) else {
            return;
        };
        for entry in entries.flatten() {
            if entry.file_type().is_ok_and(|t| t.is_file())
                && entry.file_name().to_str().is_some_and(valid_id)
                && Self::read_copy(&entry.path()).is_some_and(|copy| !deleted.permits(&copy))
            {
                self.finish_discard(&entry.path());
            }
        }
        let _ = fs::remove_dir(dir);
    }

    pub(super) fn shelve_uncertain(&self, root: &Path) -> Result<(), Error> {
        if self.protected_current(root) {
            self.queue_checkpoint(root)?;
        }
        Ok(())
    }

    /// One rename: after a crash or a refusal the copy is in one place or the
    /// other, never in neither. Another running copy of the app can own it.
    /// Overwriting its checkpoint would lose it if that copy crashed, so it
    /// is set aside as well, not offered while its recording is locked, and
    /// each later one takes the place of the one before.
    pub(super) fn queue_checkpoint(&self, root: &Path) -> Result<(), Error> {
        let dir = root.join(PENDING);
        owner_only_dir(&dir).map_err(|_| Error::Write)?;
        let queued = dir.join(new_id()?);
        fs::rename(root.join(RECOVERY), &queued).map_err(|_| Error::Write)?;
        #[cfg(test)]
        interrupt("after queueing");
        self.drop_superseded(root, &queued);
        Ok(())
    }

    /// Removes queued copies of the same recording that `newest` holds all of.
    /// Its audio is named by `newest` too, so none is touched.
    pub(super) fn drop_superseded(&self, root: &Path, newest: &Path) {
        if !root.join(PENDING).exists() {
            return;
        }
        let Some(newer) = Self::read_copy(newest) else {
            return;
        };
        for path in Self::copies(root).unwrap_or_default() {
            if path == newest || path == root.join(RECOVERY) {
                continue;
            }
            let superseded = Self::read_copy(&path).is_some_and(|older| {
                Self::supersedes(&newer, &older) && !Self::begun(root, &path, &older)
            });
            if superseded {
                let _ = fs::remove_file(path);
            }
        }
        let _ = fs::remove_dir(root.join(PENDING));
    }

    /// At launch: a crash can leave a queued copy beside a later one.
    pub(crate) fn drop_every_superseded(&self) {
        let Some(root) = self.root.as_deref() else {
            return;
        };
        let Ok(_guard) = self.lock.lock() else {
            return;
        };
        let mut paths = Self::copies(root).unwrap_or_default();
        // A rename keeps the time a copy was written.
        paths.sort_by_cached_key(|path| {
            std::cmp::Reverse(fs::metadata(path).and_then(|meta| meta.modified()).ok())
        });
        for path in paths {
            self.drop_superseded(root, &path);
        }
    }

    /// Whether a Keep of the queued copy at `path` began: it finishes under
    /// that name only, so nothing may take its place.
    fn begun(root: &Path, path: &Path, copy: &Recovery) -> bool {
        let Some(operation) = path.file_name().and_then(|name| name.to_str()) else {
            return true;
        };
        Self::partial_standalone(root, operation)
            || copy.kept_id.as_ref().is_some_and(|parent| {
                let stage = root.join(parent).join(AUDIO).join(operation);
                stage.try_exists().unwrap_or(true)
                    || match read_meeting(&Self::meeting_path(root, parent), parent) {
                        Found::Meeting(meeting) => {
                            meeting.recovery_receipts.iter().any(|id| id == operation)
                        }
                        _ => true,
                    }
            })
    }

    /// Deletes the copy at `path` and the audio only it names. Renaming it is
    /// the decision, as for a discarded offer. False if it is still there.
    pub(super) fn discard_copy(&self, root: &Path, path: &Path) -> bool {
        let dir = root.join(PENDING);
        let retired = new_id()
            .ok()
            .filter(|_| owner_only_dir(&dir).is_ok())
            .map(|id| dir.join(format!("discard-{id}")))
            .filter(|retired| fs::rename(path, retired).is_ok());
        let path = retired.as_deref().unwrap_or(path);
        self.finish_discard(path);
        !path.exists()
    }

    pub(crate) fn queued(&self, copy: &Recovery) -> bool {
        let Ok(_guard) = self.lock.lock() else {
            return false;
        };
        self.pending_copies()
            .into_iter()
            .any(|(_, r)| r.is_offered_as(copy))
    }

    pub(crate) fn decide_copy(
        &self,
        copy: &Recovery,
        keep: bool,
    ) -> Result<Option<Summary>, Error> {
        let root = self.root.as_deref().ok_or(Error::Off)?;
        let (path, original) = {
            let _guard = self.lock.lock().map_err(|_| Error::Unreadable)?;
            self.ensure_current_deletion_epoch(root)?;
            self.shelve_uncertain(root)?;
            self.pending_copies()
                .into_iter()
                .find(|(_, r)| r.is_offered_as(copy))
                .ok_or(Error::Revision)?
        };
        let id = path
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or(Error::Invalid)?;
        let result = if keep {
            if !self.recovery_allowed(&original) {
                return Err(Error::Missing);
            }
            let uncertain = self.uncertain_recovery(&original);
            let separate = uncertain || self.outlasts_its_meeting(&original);
            let mut content = original.content;
            let recordings = content.recording_ids.clone();
            if let Some(parent) = original.kept_id.as_deref().filter(|_| !separate) {
                let (summary, indexed) =
                    self.publish_linked(parent, id, content, original.recording.as_ref())?;
                if !indexed {
                    return Ok(Some(summary));
                }
                Some(summary)
            } else {
                if uncertain {
                    content.recording_ids = vec![id.to_owned()];
                }
                // A separate meeting repeats the saved one's lines. A mark
                // or a screen removed from it stays removed here too.
                let parent = original.kept_id.as_deref();
                if let Some(saved) = parent.and_then(|id| self.open_meeting(id).ok()) {
                    content.take_saved_marks(&saved.content);
                    content.take_saved_screens(&saved.content);
                }
                let summary = self.publish_copy(
                    original.title.as_deref().unwrap_or("Recovered meeting"),
                    content,
                    Some((id, original.recording.as_ref())),
                    |_| Ok(()),
                )?;
                self.repeat_pictures(&summary.id, parent, &recordings);
                Some(summary)
            }
        } else {
            None
        };
        let unlink = || {
            #[cfg(test)]
            match FAIL_UNLINK.take() {
                Some(true) => panic!("simulated interruption after index publication"),
                Some(false) => return Err(Error::Write),
                None => {}
            }
            if keep {
                return fs::remove_file(&path).map_err(|_| Error::Write);
            }
            // Rename commits Discard before deleting any recording.
            let retired = path.with_file_name(format!("discard-{id}"));
            fs::rename(&path, &retired).map_err(|_| Error::Write)?;
            #[cfg(test)]
            interrupt("after discard");
            self.finish_discard(&retired);
            Ok(())
        };
        if let Err(error) = unlink() {
            if !keep {
                return Err(error);
            }
        }
        let _ = fs::remove_dir(root.join(PENDING));
        Ok(result)
    }
}
