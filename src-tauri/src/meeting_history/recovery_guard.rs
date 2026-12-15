//! Undecided recovery copies must survive new capture and launch cleanup.
//! A pending file's random name is also its one explicit save destination,
//! so retry after an interrupted audio move cannot create a second meeting.
use super::*;

pub(super) const PENDING: &str = "undecided";

impl Store {
    pub(crate) fn begin_capture(&self, engine: &crate::engine::Engine) {
        if let Ok(mut fresh) = self.fresh.lock() {
            *fresh = engine.fresh_recording();
        }
    }

    fn fresh_capture(&self, content: &Content) -> bool {
        matches!(content.recording_ids.as_slice(), [id] if self.fresh.lock().is_ok_and(|current| current.as_ref()==Some(id)))
    }

    pub(super) fn check_capture(&self, root: &Path, content: &Content) -> Result<(), Error> {
        match Deleted::read(root) {
            Ok(record) => record.check(content),
            Err(_) if self.fresh_capture(content) => Ok(()),
            Err(_) => Err(Error::PendingRecovery),
        }
    }

    pub(crate) fn recovery_allowed(&self, copy: &Recovery) -> bool {
        self.root
            .as_deref()
            .is_some_and(|root| Deleted::read(root).map_or(true, |d| d.permits(copy)))
    }

    pub(crate) fn uncertain_recovery(&self, copy: &Recovery) -> bool {
        let Some(root) = self.root.as_deref() else {
            return true;
        };
        let Ok(record) = Deleted::read(root) else {
            return !self.fresh_capture(&copy.content);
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
        let mut copies: Vec<_> = fs::read_dir(root.join(PENDING))
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| {
                e.file_type().is_ok_and(|kind| kind.is_file())
                    && e.file_name().to_str().is_some_and(valid_id)
            })
            .filter_map(|e| Self::read_copy(&e.path()).map(|r| (e.path(), r)))
            .collect();
        copies.sort_by_key(|(_, r)| r.content.started_at_ms);
        copies
    }

    pub(super) fn protected_current(&self, root: &Path) -> bool {
        if !root.join(RECOVERY).try_exists().unwrap_or(true) {
            return false;
        }
        Self::read_recovery_at(root).is_none_or(|r| self.uncertain_recovery(&r))
    }

    pub(super) fn protected_recovery(&self) -> bool {
        self.root.as_deref().is_some_and(|root| {
            root.join(PENDING).try_exists().unwrap_or(true) || self.protected_current(root)
        })
    }

    pub(super) fn shelve_uncertain(&self, root: &Path) -> Result<(), Error> {
        if self.protected_current(root) {
            let dir = root.join(PENDING);
            owner_only_dir(&dir).map_err(|_| Error::Write)?;
            fs::rename(root.join(RECOVERY), dir.join(new_id()?)).map_err(|_| Error::Write)?;
        }
        Ok(())
    }

    pub(crate) fn decide_copy(
        &self,
        copy: &Recovery,
        keep: bool,
    ) -> Result<Option<Summary>, Error> {
        let root = self.root.as_deref().ok_or(Error::Off)?;
        let (path, original) = {
            let _guard = self.lock.lock().map_err(|_| Error::Unreadable)?;
            self.shelve_uncertain(root)?;
            self.pending_copies()
                .into_iter()
                .find(|(_, r)| {
                    let mut offered = r.clone();
                    if let Some(h) = &mut offered.content.cue_outcome_history {
                        h.recover();
                    }
                    &offered == copy
                })
                .ok_or(Error::Revision)?
        };
        let id = path
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or(Error::Invalid)?;
        let result = if keep {
            let mut content = original.content;
            content.recording_ids = vec![id.to_owned()];
            let summary = self.publish_copy(
                original.title.as_deref().unwrap_or("Recovered meeting"),
                content,
                Some(id),
                |_| Ok(()),
            )?;
            if let Some(audio) = &original.recording {
                let dir = self.recording_dir(&audio.folder).ok_or(Error::Invalid)?;
                if dir.try_exists().map_err(|_| Error::Write)? {
                    self.attach_audio(id, &dir, audio.offset_ms)?;
                }
            }
            Some(summary)
        } else {
            if let Some(audio) = &original.recording {
                crate::recording_lifecycle::discard_recovered(self, audio);
            }
            None
        };
        fs::remove_file(path).map_err(|_| Error::Write)?;
        let _ = fs::remove_dir(root.join(PENDING));
        Ok(result)
    }
}
