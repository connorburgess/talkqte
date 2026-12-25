//! Recording identities survive Stop, first save and recovery. The directory
//! rename is the commit point. Before it, a pending record has no effect.
//! After it, even a crash before index replacement cannot revive a copy.
use super::*;

#[derive(Default, Serialize, Deserialize)]
pub(super) struct Deleted {
    ids: BTreeMap<String, u64>,
    all_at: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    epoch: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum DeletionEpoch {
    Known(Option<String>),
    Damaged,
}

pub(super) enum DeletionState {
    Current(Deleted),
    Damaged,
    Stale,
}

/// The record has no size limit, on read or on write: size must never block a
/// deletion, and a record that was written must be readable.
fn read_record(path: &Path) -> Result<Vec<u8>, Error> {
    read_bounded(path, u64::MAX - 1).ok_or(Error::Unreadable)
}

fn directory(root: &Path) -> Result<PathBuf, Error> {
    let mut name = root.file_name().ok_or(Error::Write)?.to_os_string();
    name.push(".deletions");
    let dir = root.with_file_name(name);
    if dir.try_exists().map_err(|_| Error::Unreadable)?
        && !fs::symlink_metadata(&dir)
            .map_err(|_| Error::Unreadable)?
            .is_dir()
    {
        return Err(Error::Unreadable);
    }
    Ok(dir)
}

impl Deleted {
    pub(super) fn read(root: &Path) -> Result<Self, Error> {
        let dir = directory(root)?;
        let pending = dir.join("pending.json");
        let current = dir.join("ids.json");
        let path = if dir
            .join("removed")
            .try_exists()
            .map_err(|_| Error::Unreadable)?
        {
            pending
        } else {
            current
        };
        if !path.try_exists().map_err(|_| Error::Unreadable)? {
            if dir
                .join("recorded")
                .try_exists()
                .map_err(|_| Error::Unreadable)?
                || dir
                    .join("removed")
                    .try_exists()
                    .map_err(|_| Error::Unreadable)?
            {
                return Err(Error::Unreadable);
            }
            return Ok(Self::default());
        }
        let bytes = read_record(&path)?;
        let record: Self = serde_json::from_slice(&bytes).map_err(|_| Error::Unreadable)?;
        if !record.ids.keys().all(|id| valid_id(id))
            || !record.epoch.as_deref().is_none_or(valid_id)
        {
            return Err(Error::Unreadable);
        }
        Ok(record)
    }

    pub(super) fn deletion_epoch(&self) -> DeletionEpoch {
        DeletionEpoch::Known(self.epoch.clone())
    }

    // Only called when the app opens its one store, before it creates a
    // session or reads an offer. Never age out a live or crashed copy.
    pub(super) fn launch(root: &Path) -> Result<(), Error> {
        let pending = root.join(recovery_guard::PENDING);
        // The copy of an interrupted first save is no question. It must not
        // hold a damaged record in place, which that save waits for.
        let asks = |copy: Recovery| !first_save::known_to_wait(root, &copy.content.recording_ids);
        let has_copies = Store::read_recovery_at(root).is_some_and(asks)
            || first_save::unplaced_checkpoint(root)
            || (pending.try_exists().map_err(|_| Error::Unreadable)?
                && fs::read_dir(pending)
                    .map_err(|_| Error::Unreadable)?
                    .any(|entry| {
                        entry.is_ok_and(|e| {
                            e.file_name().to_str().is_some_and(valid_id)
                                && Store::read_copy(&e.path()).is_some_and(asks)
                        })
                    }));
        let dir = directory(root)?;
        let moved = dir.join("removed");
        let mut archived_damaged_move = false;
        if moved.try_exists().map_err(|_| Error::Unreadable)? && Self::read(root).is_err() {
            if has_copies {
                return Ok(());
            }
            // Preserve an unverified move and its damaged record together.
            // Never let finish remove an unknown directory.
            let archive = dir.join(format!("damaged-{}", new_id()?));
            owner_only_dir(&archive).map_err(|_| Error::Write)?;
            let transaction = dir.join("pending.json");
            if transaction.try_exists().map_err(|_| Error::Unreadable)? {
                fs::rename(transaction, archive.join("pending.json")).map_err(|_| Error::Write)?;
            }
            fs::rename(moved, archive.join("removed")).map_err(|_| Error::Write)?;
            archived_damaged_move = true;
        } else {
            Self::finish(root)?;
        }
        let mut record = match Self::read(root) {
            Ok(mut record) => {
                if archived_damaged_move {
                    record.epoch = Some(new_id()?);
                    let bytes = serde_json::to_vec(&record).map_err(|_| Error::Write)?;
                    PreparedWrite::new(&dir.join("ids.json"), &bytes)
                        .and_then(PreparedWrite::commit)
                        .map_err(|_| Error::Write)?;
                }
                record
            }
            Err(_) if has_copies => return Ok(()),
            Err(_) => {
                // Launch is the only boundary with no old runtime or writers.
                // Stamp a fresh epoch so any overlapping pre-replacement Store
                // cannot write to or clobber the replacement record.
                let dir = directory(root)?;
                let path = dir.join("ids.json");
                if path.try_exists().map_err(|_| Error::Unreadable)? {
                    fs::rename(&path, dir.join(format!("damaged-{}.json", new_id()?)))
                        .map_err(|_| Error::Write)?;
                }
                let replacement = Self {
                    ids: BTreeMap::new(),
                    all_at: None,
                    epoch: Some(new_id()?),
                };
                let bytes = serde_json::to_vec(&replacement).map_err(|_| Error::Write)?;
                write_atomic(&path, &bytes).map_err(|_| Error::Write)?;
                return Ok(());
            }
        };
        if !record.ids.is_empty() {
            let path = root.join(INDEX);
            if let Some(bytes) = read_bounded(&path, MAX_INDEX_BYTES) {
                let mut index: IndexFile =
                    serde_json::from_slice(&bytes).map_err(|_| Error::Unreadable)?;
                if index.version == VERSION
                    && index
                        .series_version
                        .is_none_or(|version| version <= SERIES_VERSION)
                {
                    let had_deleted_meeting = index
                        .meetings
                        .iter()
                        .any(|entry| record.contains(&entry.id));
                    let (series_changed, calendar_changed) = super::calendar_series::prune_meetings(
                        &mut index.series,
                        &mut index.calendar_series,
                        |id| record.contains(id),
                    );
                    // The index still names what was deleted, so its choices
                    // are told from the record and not from the list.
                    let choices_changed = index
                        .next_call
                        .iter()
                        .any(|choice| record.contains(choice.meeting_id()));
                    next_call::prune(&mut index.next_call, &index.series, |id| {
                        !record.contains(id)
                    });
                    if had_deleted_meeting || series_changed || calendar_changed || choices_changed
                    {
                        index.meetings.retain(|entry| !record.contains(&entry.id));
                        index.order.retain(|id| !record.contains(id));
                        if index.series.is_empty() {
                            index.series_version = None;
                        }
                        // One too large stays: readers leave out what the
                        // record names, and it keeps what is still listed.
                        if let Some(bytes) = render_index(&index) {
                            write_atomic(&path, &bytes).map_err(|_| Error::Write)?;
                        }
                    }
                }
            }
        }
        if has_copies || record.ids.is_empty() {
            return Ok(());
        }
        let before = record.ids.len();
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|_| Error::Write)?
            .as_secs();
        let index = root.join(INDEX);
        let listed = if index.try_exists().map_err(|_| Error::Unreadable)? {
            let bytes = read_bounded(&index, MAX_INDEX_BYTES).ok_or(Error::Unreadable)?;
            let index: IndexFile = serde_json::from_slice(&bytes).map_err(|_| Error::Unreadable)?;
            index
                .meetings
                .into_iter()
                .map(|entry| entry.id)
                .collect::<std::collections::HashSet<_>>()
        } else {
            Default::default()
        };
        record
            .ids
            .retain(|id, at| now.saturating_sub(*at) < 30 * 86400 || listed.contains(id));
        if record.ids.len() != before {
            let bytes = serde_json::to_vec(&record).map_err(|_| Error::Write)?;
            PreparedWrite::new(&directory(root)?.join("ids.json"), &bytes)
                .and_then(PreparedWrite::commit)
                .map_err(|_| Error::Write)?;
        }
        Ok(())
    }

    pub(super) fn contains(&self, id: &str) -> bool {
        self.ids.contains_key(id)
    }

    pub(super) fn check(&self, content: &Content) -> Result<(), Error> {
        if content.recording_ids.iter().any(|id| self.contains(id)) {
            return Err(Error::Missing);
        }
        Ok(())
    }

    pub(super) fn permits(&self, recovery: &Recovery) -> bool {
        self.check(&recovery.content).is_ok()
            && recovery
                .kept_id
                .as_deref()
                .is_none_or(|id| !self.contains(id))
            && !(recovery.content.recording_ids.is_empty()
                && recovery.content.started_at_ms > 0
                && self
                    .all_at
                    .is_some_and(|at| recovery.content.started_at_ms / 1000 < at))
    }

    pub(super) fn uncertain(&self, copy: &Recovery) -> bool {
        if !copy.content.recording_ids.is_empty() {
            return false;
        }
        if let Some(at) = self.all_at {
            if copy.content.started_at_ms == 0 || copy.content.started_at_ms / 1000 == at {
                return true;
            }
            if copy.content.started_at_ms / 1000 > at && self.ids.values().all(|time| *time <= at) {
                return false;
            }
        }
        copy.kept_id.is_none() && !self.ids.is_empty()
    }

    // Finish a committed move, or drop an intent whose move never happened.
    pub(super) fn finish(root: &Path) -> Result<(), Error> {
        let dir = directory(root)?;
        let moved = dir.join("removed");
        let pending = dir.join("pending.json");
        if moved.try_exists().map_err(|_| Error::Write)? {
            // Never remove a sibling folder without our valid transaction.
            let bytes = read_record(&pending)?;
            Self::read(root)?;
            PreparedWrite::new(&dir.join("ids.json"), &bytes)
                .and_then(PreparedWrite::commit)
                .map_err(|_| Error::Write)?;
            write_atomic(&dir.join("recorded"), b"").map_err(|_| Error::Write)?;
            fs::remove_dir_all(moved).map_err(|_| Error::Write)?;
            let _ = fs::remove_file(pending);
        } else if pending.try_exists().map_err(|_| Error::Write)? {
            fs::remove_file(pending).map_err(|_| Error::Write)?;
        }
        Ok(())
    }

    pub(super) fn remove(
        root: &Path,
        expected_epoch: &DeletionEpoch,
        single: Option<&str>,
        ids: Vec<String>,
    ) -> Result<Self, Error> {
        let mut record = Self::read(root).map_err(|_| Error::PendingRecovery)?;
        if &record.deletion_epoch() != expected_epoch {
            return Err(Error::PendingRecovery);
        }
        Self::finish(root)?;
        let dir = directory(root)?;
        let source = single.map_or_else(|| root.to_owned(), |id| root.join(id));
        let exists = source.try_exists().map_err(|_| Error::Write)?;
        if exists {
            let meta = fs::symlink_metadata(&source).map_err(|_| Error::Write)?;
            if !meta.is_dir() || meta.permissions().readonly() {
                return Err(Error::Write);
            }
        }
        let time = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|_| Error::Write)?
            .as_secs();
        if single.is_none() {
            record.all_at = Some(time);
        }
        for id in ids {
            record.ids.insert(id, time);
        }
        let bytes = serde_json::to_vec(&record).map_err(|_| Error::Write)?;
        let pending = dir.join("pending.json");
        let target = if exists {
            pending.clone()
        } else {
            dir.join("ids.json")
        };
        PreparedWrite::new(&target, &bytes)
            .and_then(PreparedWrite::commit)
            .map_err(|_| Error::Write)?;
        if exists {
            if fs::rename(source, dir.join("removed")).is_err() {
                let _ = fs::remove_file(pending);
                return Err(Error::Write);
            }
            // A cleanup failure leaves the moved directory inaccessible to
            // history. Retry on launch and before the next deletion.
            let _ = Self::finish(root);
        }
        let _ = write_atomic(&dir.join("recorded"), b"");
        Ok(record)
    }
}

impl Store {
    pub(super) fn deletion_state(&self, root: &Path) -> DeletionState {
        match Deleted::read(root) {
            Ok(record) if record.deletion_epoch() == self.deletion_epoch => {
                DeletionState::Current(record)
            }
            Ok(_) => DeletionState::Stale,
            Err(_) => DeletionState::Damaged,
        }
    }

    pub(super) fn read_deleted(&self, root: &Path) -> Result<Deleted, Error> {
        match self.deletion_state(root) {
            DeletionState::Current(record) => Ok(record),
            DeletionState::Damaged | DeletionState::Stale => Err(Error::PendingRecovery),
        }
    }

    pub(super) fn ensure_current_deletion_epoch(&self, root: &Path) -> Result<(), Error> {
        match self.deletion_state(root) {
            DeletionState::Stale => Err(Error::PendingRecovery),
            DeletionState::Current(_) | DeletionState::Damaged => Ok(()),
        }
    }

    pub(crate) fn deleted_recording(&self, id: &str) -> bool {
        self.root
            .as_deref()
            .is_some_and(|root| self.read_deleted(root).map_or(true, |d| d.contains(id)))
    }
}
