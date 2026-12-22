//! Undecided recovery copies must survive new capture and launch cleanup.
//! A pending file's random name is also its one explicit save destination,
//! so retry after an interrupted audio move cannot create a second meeting.
use super::*;

pub(super) const PENDING: &str = "undecided";

#[cfg(test)]
thread_local! {
    static INTERRUPT: std::cell::Cell<Option<&'static str>> = const { std::cell::Cell::new(None) };
    static FAIL_UNLINK: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

#[cfg(test)]
pub(super) fn interrupt(point: &str) {
    if INTERRUPT.get() == Some(point) {
        INTERRUPT.set(None);
        panic!("interrupted at {point}");
    }
}

impl Store {
    #[cfg(test)]
    pub(crate) fn interrupt_linked_for_test(&self, point: &'static str) {
        INTERRUPT.set(Some(point));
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
    fn partial_standalone(root: &Path, id: &str) -> bool {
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
        let bytes = read_bounded(&path, MAX_MEETING_BYTES).ok_or(Error::Unreadable)?;
        let digest = Self::intent_digest(root, id, &bytes).ok_or(Error::Unreadable)?;
        if read_bounded(&root.join(id).join(".keep-intent"), 32).as_deref()
            != Some(digest.as_slice())
        {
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
                resumed_audio::prepare_recording(&source, audio.offset_ms)?;
                resumed_audio::own_dir(&dir)?;
                Self::available_part(&dir)?;
                fs::rename(&source, &part).map_err(|_| Error::Write)?;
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
        #[cfg(test)]
        interrupt("after publication");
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

    fn reconcile_part(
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
            self.settle_audio_locked(parent);
            Self::available_part(&dir)?
        } else {
            source
        };
        self.audio_metadata.revoke(Some(parent));
        fs::rename(stage, target).map_err(|_| Error::Write)
    }

    /// Whether an undecided copy other than the one at `path` still needs
    /// this recording. A damaged deletion record can queue an earlier
    /// checkpoint of a meeting beside its later one.
    fn named_by_another(&self, path: &Path, audio: &RecoveredAudio) -> bool {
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
            let _ = fs::remove_file(path);
        }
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

    // A damaged journal cannot establish trust in a previous run. Only
    // the exact chain admitted for this capture may continue writing.
    // Deletion of any constituent recording revokes that exception.
    pub(crate) fn begin_capture(&self, engine: &crate::engine::Engine) {
        if let Ok(mut capture) = self.capture.lock() {
            let kept = engine.resumed_kept().map(|(id, _)| id.to_owned());
            *capture = engine.capture_ids().map(|ids| (ids, kept));
        }
    }

    pub(super) fn retire_capture(&self, deleted: &Deleted) {
        if let Ok(mut capture) = self.capture.lock() {
            capture.take_if(|(ids, _)| ids.iter().any(|id| deleted.contains(id)));
        }
    }

    pub(crate) fn current_capture(&self, content: &Content) -> bool {
        self.capture.lock().is_ok_and(|current| {
            current
                .as_ref()
                .is_some_and(|(ids, _)| *ids == content.recording_ids)
        })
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

    pub(crate) fn uncertain_recovery(&self, copy: &Recovery) -> bool {
        let Some(root) = self.root.as_deref() else {
            return true;
        };
        let record = match self.deletion_state(root) {
            DeletionState::Current(record) => record,
            DeletionState::Damaged => return !self.current_capture(&copy.content),
            DeletionState::Stale => return true,
        };
        if let Some(id) = &copy.kept_id {
            if self.open_meeting_locked(id).is_err() {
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
                let Some(parent) = &copy.kept_id else {
                    return true;
                };
                // Missing index membership is not evidence of an uncommitted
                // update. Inspect the canonical receipt independently. Never
                // insert a parent absent from the index.
                let Found::Meeting(mut meeting) =
                    read_meeting(&Self::meeting_path(root, parent), parent)
                else {
                    return false;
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
        copies.sort_by_key(|(_, r)| r.content.started_at_ms);
        copies
    }

    pub(super) fn protected_current(&self, root: &Path) -> bool {
        if !root.join(RECOVERY).try_exists().unwrap_or(true) {
            return false;
        }
        // A second crash waits behind the older offer. Shelve it before
        // replacing the checkpoint or deciding the older copy, even when
        // it needs no deletion warning. Never queue this capture's writer.
        Self::read_recovery_at(root).is_none_or(|r| self.protected_checkpoint(root, &r))
    }

    /// Whether the meeting recorded as `ids` is the one `copy` holds, or has
    /// continued it since: its own checkpoint then replaces this copy. Queued
    /// beside it, the copy would be a second owner of the same recording.
    pub(super) fn holds_all_of(ids: &[String], copy: &Recovery) -> bool {
        let earlier = &copy.content.recording_ids;
        !earlier.is_empty() && ids.starts_with(earlier)
    }

    fn protected_checkpoint(&self, root: &Path, copy: &Recovery) -> bool {
        if self.uncertain_recovery(copy) {
            return true;
        }
        // Both answers to a linked offer need the checkpoint on disk.
        // Protect it from a different capture, never from its own writer.
        let Ok(capture) = self.capture.lock() else {
            return true;
        };
        // Nor may a session that updates no kept meeting, or another one,
        // replace the copy of an update that still has to reach its own.
        let current = capture.as_ref().is_some_and(|(ids, kept)| {
            Self::holds_all_of(ids, copy) && (copy.kept_id.is_none() || copy.kept_id == *kept)
        });
        !current && (root.join(PENDING).is_dir() || (capture.is_some() && copy.kept_id.is_some()))
    }

    /// A launch offer can outlive a later meeting, including its Stop.
    /// Compare the actual checkpoint in the same form the reader offered,
    /// holding the writer lock through removal. Never consume a queued copy.
    pub(crate) fn clear_answered_recovery(&self, offer: &Recovery) {
        let Some(root) = self.root.as_deref() else {
            return;
        };
        let Ok(_guard) = self.lock.lock() else {
            return;
        };
        let Some(copy) = Self::read_recovery_at(root) else {
            return;
        };
        if !self.current_capture(&copy.content)
            && !self.protected_checkpoint(root, &copy)
            && &copy.into_offer() == offer
        {
            let _ = fs::remove_file(root.join(RECOVERY));
        }
    }

    pub(super) fn protected_recovery(&self) -> bool {
        self.root.as_deref().is_some_and(|root| {
            root.join(PENDING).try_exists().unwrap_or(true) || self.protected_current(root)
        })
    }

    /// A newer checkpoint may have displaced the deleted parent's offer.
    /// Retire its queued transcript and audio, without resolving other decisions.
    pub(super) fn remove_linked_offers(&self, root: &Path, parent: &str) {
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
                && Self::read_copy(&entry.path())
                    .is_some_and(|r| r.kept_id.as_deref() == Some(parent))
            {
                self.finish_discard(&entry.path());
            }
        }
        let _ = fs::remove_dir(dir);
    }

    pub(super) fn shelve_uncertain(&self, root: &Path) -> Result<(), Error> {
        if self.protected_current(root) {
            let dir = root.join(PENDING);
            owner_only_dir(&dir).map_err(|_| Error::Write)?;
            fs::rename(root.join(RECOVERY), dir.join(new_id()?)).map_err(|_| Error::Write)?;
        }
        Ok(())
    }

    pub(crate) fn queued(&self, copy: &Recovery) -> bool {
        let Ok(_guard) = self.lock.lock() else {
            return false;
        };
        self.pending_copies()
            .into_iter()
            .any(|(_, r)| &r.into_offer() == copy)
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
            if copy.kept_id.is_some()
                && Self::read_recovery_at(root).is_some_and(|r| &r.into_offer() == copy)
            {
                let dir = root.join(PENDING);
                owner_only_dir(&dir).map_err(|_| Error::Write)?;
                fs::rename(root.join(RECOVERY), dir.join(new_id()?)).map_err(|_| Error::Write)?;
            } else {
                self.shelve_uncertain(root)?;
            }
            self.pending_copies()
                .into_iter()
                .find(|(_, r)| &r.clone().into_offer() == copy)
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
            let mut content = original.content;
            if let Some(parent) = original.kept_id.as_deref().filter(|_| !uncertain) {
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
                let summary = self.publish_copy(
                    original.title.as_deref().unwrap_or("Recovered meeting"),
                    content,
                    Some((id, original.recording.as_ref())),
                    |_| Ok(()),
                )?;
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
