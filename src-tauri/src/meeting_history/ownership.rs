//! Who a recovery copy, with the recording it names, belongs to.
//!
//! This is the one rule for offering, deciding, replacing, queueing and
//! sweeping copies. Recording IDs are random per session, and a resumed
//! meeting's list starts with those of its earlier parts, so a copy whose
//! list begins another's is an earlier state of that same meeting.
//!
//! The recording waiting in memory for the session open now has its own
//! owner, that session (`recording_lifecycle::State`).
use super::*;

pub(super) enum Owner {
    /// The session open now, running or ended, or a meeting it continues:
    /// that session saves or discards it.
    Session,
    /// A saved meeting that already holds all its text. Only its audio still
    /// has to follow, at the next launch.
    Meeting,
    /// Nobody yet: the person decides.
    Undecided,
}

/// The session open now.
pub(super) struct Capture {
    ids: Vec<String>,
    /// The kept meeting it updates.
    kept_id: Option<String>,
}

/// Whether the meeting recorded as `ids` holds `copy`, or has continued it.
fn continues(ids: &[String], copy: &Recovery) -> bool {
    let earlier = &copy.content.recording_ids;
    !earlier.is_empty() && ids.starts_with(earlier)
}

impl Store {
    // A damaged journal cannot establish trust in a previous run. Only
    // the exact chain admitted for this capture may continue writing.
    // Deletion of any constituent recording revokes that exception.
    pub(crate) fn begin_capture(&self, engine: &crate::engine::Engine) {
        if let Ok(mut capture) = self.capture.lock() {
            let kept_id = engine.resumed_kept().map(|(id, _)| id.to_owned());
            *capture = engine.capture_ids().map(|ids| Capture { ids, kept_id });
        }
    }

    pub(super) fn retire_capture(&self, deleted: &Deleted) {
        if let Ok(mut capture) = self.capture.lock() {
            capture.take_if(|capture| capture.ids.iter().any(|id| deleted.contains(id)));
        }
    }

    /// Whether `content`, about to be written, is all of the session open now.
    pub(super) fn current_capture(&self, content: &Content) -> bool {
        self.capture.lock().is_ok_and(|capture| {
            capture
                .as_ref()
                .is_some_and(|capture| capture.ids == content.recording_ids)
        })
    }

    pub(super) fn in_session(&self, copy: &Recovery) -> bool {
        self.capture.lock().is_ok_and(|capture| {
            capture
                .as_ref()
                .is_some_and(|capture| continues(&capture.ids, copy))
        })
    }

    /// Reads only: callers may hold the store's lock.
    pub(super) fn owner(&self, copy: &Recovery) -> Owner {
        if self.in_session(copy) {
            return Owner::Session;
        }
        match self.saved_as(copy) {
            Some(_) => Owner::Meeting,
            None => Owner::Undecided,
        }
    }

    /// The kept meeting that already holds all of `copy`, unless the copy
    /// belongs to a deleted one.
    pub(super) fn saved_as(&self, copy: &Recovery) -> Option<Meeting> {
        let root = self.root.as_deref()?;
        let listed = self.read_index_data(root).ok()?.meetings;
        let entry = listed.iter().find(|entry| {
            copy.kept_id.as_ref().map_or_else(
                || continues(&entry.recording_ids, copy),
                |id| *id == entry.id,
            )
        })?;
        let Found::Meeting(mut meeting) =
            read_meeting(&Self::meeting_path(root, &entry.id), &entry.id)
        else {
            return None;
        };
        meeting.folder = entry.folder.clone();
        (continues(&meeting.content.recording_ids, copy)
            && meeting.content.started_at_ms == copy.content.started_at_ms
            && meeting.content.duration_ms >= copy.content.duration_ms
            && self.recovery_allowed(copy))
        .then_some(*meeting)
    }

    /// Whether the person can be asked about `copy`.
    pub(crate) fn can_offer(&self, copy: &Recovery) -> bool {
        self.recovery_allowed(copy) && matches!(self.owner(copy), Owner::Undecided)
    }

    /// Refuses an answer about a copy that is not the person's to decide.
    pub(crate) fn check_decision(&self, copy: &Recovery) -> Result<(), Error> {
        match self.owner(copy) {
            Owner::Session => Err(Error::CurrentMeeting),
            Owner::Meeting => Err(Error::AlreadySaved),
            Owner::Undecided => Ok(()),
        }
    }

    /// Whether the checkpoint in `recovery.json` has to survive the session
    /// open now, so it is queued rather than replaced or removed.
    pub(super) fn protected_checkpoint(&self, root: &Path, copy: &Recovery) -> bool {
        self.uncertain_recovery(copy)
            || match self.owner(copy) {
                // Its own writer may replace it. Without the link to the kept
                // meeting it names, the update it holds could not reach it.
                Owner::Session => copy.kept_id.is_some() && copy.kept_id != self.session_updates(),
                // Only the audio it names still matters.
                Owner::Meeting => copy.recording.as_ref().is_some_and(|audio| {
                    self.recording_dir(&audio.folder)
                        .is_some_and(|dir| self.recording_present(&dir).unwrap_or(true))
                }),
                Owner::Undecided => {
                    root.join(recovery_guard::PENDING).is_dir()
                        || (copy.kept_id.is_some()
                            && self
                                .capture
                                .lock()
                                .map_or(true, |capture| capture.is_some()))
                }
            }
    }

    fn session_updates(&self) -> Option<String> {
        self.capture.lock().ok()?.as_ref()?.kept_id.clone()
    }
}
