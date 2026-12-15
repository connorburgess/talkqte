//! Recording identities survive Stop, first save and recovery. The directory
//! rename is the commit point. Before it, a pending record has no effect.
//! After it, even a crash before index replacement cannot revive a copy.
use super::*;

#[derive(Default, Serialize, Deserialize)]
pub(super) struct Deleted {
    ids: BTreeMap<String, u64>,
    all_at: Option<u64>,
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
            && pending.try_exists().map_err(|_| Error::Unreadable)?
        {
            pending
        } else {
            current
        };
        if !path.try_exists().map_err(|_| Error::Unreadable)? {
            return Ok(Self::default());
        }
        let bytes = read_bounded(&path, MAX_INDEX_BYTES).ok_or(Error::Unreadable)?;
        let record: Self = serde_json::from_slice(&bytes).map_err(|_| Error::Unreadable)?;
        if !record.ids.keys().all(|id| valid_id(id)) {
            return Err(Error::Unreadable);
        }
        Ok(record)
    }

    // Only called when the app opens its one store, before it creates a
    // session or reads an offer. Never age out a live or crashed copy.
    pub(super) fn launch(root: &Path) -> Result<(), Error> {
        Self::finish(root)?;
        if root
            .join(RECOVERY)
            .try_exists()
            .map_err(|_| Error::Unreadable)?
        {
            return Ok(());
        }
        let mut record = Self::read(root)?;
        if record.ids.is_empty() {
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
            && !(self.all_at.is_some() && recovery.content.recording_ids.is_empty())
    }

    // Finish a committed move, or drop an intent whose move never happened.
    pub(super) fn finish(root: &Path) -> Result<(), Error> {
        let dir = directory(root)?;
        let moved = dir.join("removed");
        let pending = dir.join("pending.json");
        if moved.try_exists().map_err(|_| Error::Write)? {
            // Never remove a sibling folder without our valid transaction.
            let bytes = read_bounded(&pending, MAX_INDEX_BYTES).ok_or(Error::Unreadable)?;
            Self::read(root)?;
            PreparedWrite::new(&dir.join("ids.json"), &bytes)
                .and_then(PreparedWrite::commit)
                .map_err(|_| Error::Write)?;
            fs::remove_dir_all(moved).map_err(|_| Error::Write)?;
            let _ = fs::remove_file(pending);
        } else if pending.try_exists().map_err(|_| Error::Write)? {
            fs::remove_file(pending).map_err(|_| Error::Write)?;
        }
        Ok(())
    }

    pub(super) fn remove(
        root: &Path,
        single: Option<&str>,
        ids: Vec<String>,
    ) -> Result<Self, Error> {
        Self::finish(root)?;
        let mut record = Self::read(root)?;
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
        if bytes.len() as u64 > MAX_INDEX_BYTES {
            return Err(Error::Full);
        }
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
        Ok(record)
    }
}

impl Store {
    pub(crate) fn deleted_recording(&self, id: &str) -> bool {
        self.root
            .as_deref()
            .is_some_and(|root| Deleted::read(root).map_or(true, |d| d.contains(id)))
    }

    pub(crate) fn recovery_allowed(&self, copy: &Recovery) -> bool {
        self.root
            .as_deref()
            .is_some_and(|root| Deleted::read(root).is_ok_and(|d| d.permits(copy)))
    }

    pub(crate) fn uncertain_recovery(&self, copy: &Recovery) -> bool {
        copy.content.recording_ids.is_empty()
            && copy.kept_id.is_none()
            && self
                .root
                .as_deref()
                .is_some_and(|root| Deleted::read(root).map_or(true, |d| !d.ids.is_empty()))
    }
}
