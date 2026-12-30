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
    /// has to follow, at the next try.
    Meeting,
    /// Nobody: a meeting of this run that the person was asked about, and
    /// left by starting another. It is not offered, and the next checkpoint
    /// replaces it, whether or not older offers wait.
    Left,
    /// Not known now: see `Saving::Unknown`. It is neither offered nor
    /// deleted, and a later launch looks again.
    Unknown,
    /// Nobody yet: the person decides, however long that takes. An earlier
    /// run left it, or its save was wanted and failed.
    Undecided,
}

/// Whether a saved meeting holds a copy's text.
enum Saving {
    Saved(Box<Meeting>),
    /// The list cannot be read, or it names a meeting that would hold the text
    /// but cannot be read. The copy's audio may be that meeting's.
    Unknown,
    /// The list names such a meeting, but its file was read in full and holds
    /// none, or the copy is an update of it and the file is gone. The copy may
    /// be the only text left, so the person decides.
    Damaged,
    Unsaved,
}

/// How the ended meeting on screen is let go. The one place that says which
/// ways of ending or leaving a meeting are an answer about it:
///
/// - **Answers** (`Discarded`): a confirmed Discard, on the way home or to a
///   new session, and a Stop under Don't save, where the setting answers,
///   unless an earlier part's save was wanted (`save_outstanding`). Its text
///   and audio go at once. Delete, Delete all and Keep answer too, for the
///   saved meetings they name, through the deletion record and the save.
/// - **Leaving** (`Left`): starting another meeting, or going home when there
///   was nothing to ask. A question not answered goes with it. A save that
///   was wanted and failed is no question, so that meeting waits.
/// - **Neither**: Resume continues the same meeting. Reset settings, Not this
///   one, Dismiss, deleting another meeting, a quit and a crash decide
///   nothing: what is on disk is offered at the next launch.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum LetGo {
    Discarded,
    Left,
}

#[derive(Default)]
pub(super) struct Captures {
    open: Option<Capture>,
    /// The recording ID of the session open now. It stays when deleting an
    /// earlier part takes `open`.
    own: Option<String>,
    /// The recording ID of every session since launch. A copy that ends with
    /// none of these was found at launch.
    since_launch: std::collections::HashSet<String>,
    /// The recording ID of each of those sessions whose save was asked for,
    /// by its setting, a Stop or a Keep, and failed.
    unsaved: std::collections::HashSet<String>,
    recording: Option<SessionRecording>,
}

/// The recording folder of the session open now, running, or ended and not yet
/// answered. While it is here, that folder is the session's alone: **only the
/// session's own Stop, save or discard, or the deletion of its meeting, moves,
/// numbers or deletes it.** A save lets go of it first (`let_go_of_recording`);
/// `take_recording`, the one way into a meeting, refuses it to all others.
struct SessionRecording {
    folder: String,
    /// The session's save was wanted and failed.
    unsaved: bool,
}

/// The session open now.
struct Capture {
    ids: Vec<String>,
    /// The kept meeting it updates.
    kept_id: Option<String>,
}

/// Whether `copy` is of the meeting recorded as `ids`: an earlier state of it,
/// or the lines kept without its past.
fn of_meeting(ids: &[String], copy: &Recovery) -> bool {
    continues(ids, copy) || (!ids.is_empty() && copy.content.recording_ids.last() == ids.last())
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
        if let Ok(mut captures) = self.captures.lock() {
            let kept_id = engine.resumed_kept().map(|(id, _)| id.to_owned());
            let ids = engine.capture_ids();
            let own = ids.as_ref().and_then(|ids| ids.last().cloned());
            captures.since_launch.extend(own.clone());
            captures.own = own;
            captures.open = ids.map(|ids| Capture { ids, kept_id });
        }
    }

    /// As if the session open now had written `copy`.
    #[cfg(test)]
    pub(super) fn own_for_test(&self, copy: &Recovery) {
        let ids = copy.content.recording_ids.clone();
        let mut captures = self.captures.lock().unwrap();
        captures.since_launch.extend(ids.last().cloned());
        captures.own = ids.last().cloned();
        captures.open = Some(Capture {
            ids,
            kept_id: copy.kept_id.clone(),
        });
    }

    pub(super) fn retire_capture(&self, deleted: &Deleted) {
        if let Ok(mut captures) = self.captures.lock() {
            captures
                .open
                .take_if(|capture| capture.ids.iter().any(|id| deleted.contains(id)));
        }
    }

    /// Whether `content`, about to be written, is all of the session open now.
    pub(super) fn current_capture(&self, content: &Content) -> bool {
        self.captures.lock().is_ok_and(|captures| {
            captures
                .open
                .as_ref()
                .is_some_and(|capture| capture.ids == content.recording_ids)
        })
    }

    pub(super) fn in_session(&self, copy: &Recovery) -> bool {
        self.captures.lock().is_ok_and(|captures| {
            captures
                .open
                .as_ref()
                .is_some_and(|capture| continues(&capture.ids, copy))
                || captures
                    .own
                    .as_ref()
                    .is_some_and(|own| copy.content.recording_ids.last() == Some(own))
        })
    }

    /// The session open now records into `dir` from here on.
    pub(crate) fn hold_recording(&self, dir: &Path) {
        if let Ok(mut captures) = self.captures.lock() {
            let folder = dir.file_name().and_then(|name| name.to_str());
            captures.recording = folder.map(|folder| SessionRecording {
                folder: folder.to_owned(),
                unsaved: false,
            });
        }
    }

    /// The session saved its meeting, or leaves `dir` to its recovery copy.
    pub(crate) fn let_go_of_recording(&self, dir: &Path) {
        if let Ok(mut captures) = self.captures.lock() {
            captures
                .recording
                .take_if(|held| dir.ends_with(&held.folder));
        }
    }

    /// Whether recording folder `dir` is the session's own.
    pub(super) fn session_holds(&self, dir: &Path) -> bool {
        // After another thread's panic, nothing is known to be free.
        self.captures.lock().map_or(true, |captures| {
            let held = captures.recording.as_ref();
            held.is_some_and(|held| dir.ends_with(&held.folder))
        })
    }

    /// The save of the session open now was wanted and failed.
    pub(crate) fn recording_unsaved(&self) {
        if let Ok(mut captures) = self.captures.lock() {
            if let Some(held) = &mut captures.recording {
                held.unsaved = true;
            }
        }
    }

    /// The save asked for when the session recorded as `ids` ended failed.
    pub(crate) fn save_failed(&self, ids: &[String]) {
        if let Ok(mut captures) = self.captures.lock() {
            captures.unsaved.extend(ids.last().cloned());
        }
    }

    /// Whether a save of the meeting recorded as `ids`, or of an earlier part
    /// of it, was wanted and failed. That wish stands when it is resumed.
    pub(crate) fn save_outstanding(&self, ids: &[String]) -> bool {
        self.captures
            .lock()
            .is_ok_and(|captures| ids.iter().any(|id| captures.unsaved.contains(id)))
    }

    /// Whether any save was asked for in this run, and failed.
    pub(super) fn any_save_failed(&self) -> bool {
        self.captures
            .lock()
            .map_or(true, |captures| !captures.unsaved.is_empty())
    }

    /// Only a failed update leaves a copy that names a kept meeting.
    pub(super) fn save_wanted(&self, copy: &Recovery) -> bool {
        copy.kept_id.is_some() || self.save_outstanding(&copy.content.recording_ids)
    }

    /// Whether a saved meeting holds all of `copy`'s text.
    fn only_audio_waits(&self, copy: &Recovery) -> bool {
        copy.is_audio_only() || self.saved_as(copy).is_some()
    }

    /// Whether a copy of the ended meeting recorded as `ids` waits on disk
    /// because its save failed, to be offered until the person answers.
    pub(crate) fn ended_waits(&self, ids: &[String]) -> bool {
        let copies = self.root.as_deref().and_then(Self::copies);
        copies.into_iter().flatten().any(|path| {
            Self::read_copy(&path).is_some_and(|copy| {
                of_meeting(ids, &copy)
                    && self.save_wanted(&copy)
                    && self.recovery_allowed(&copy)
                    && !self.only_audio_waits(&copy)
            })
        })
    }

    /// Discards the meeting recorded as `ids`: every copy of it on disk, with
    /// the audio those copies name. A saved meeting's copy is left, as only
    /// its audio still has to follow. An error means some of it may remain.
    /// False if the queue cannot be read, whatever is tried, or an earlier part
    /// may be a saved meeting that cannot be read: the rest is gone.
    pub(crate) fn discard_copies(&self, ids: &[String]) -> Result<bool, Error> {
        let Some(root) = self.root.as_deref() else {
            return Ok(true);
        };
        #[cfg(test)]
        recovery_guard::refuse_discard()?;
        let _guard = self.lock.lock().map_err(|_| Error::Unreadable)?;
        match self.clear_refused_saves(root, ids) {
            // Then it is in Meetings, and only its copies are left to discard.
            Ok(()) | Err(Error::AlreadySaved) => {}
            Err(error) => return Err(error),
        }
        let paths = Self::copies(root).or_else(|| {
            owner_only_dir(&root.join(recovery_guard::PENDING)).ok()?;
            Self::copies(root)
        });
        // Without the checkpoint, nothing is known to be gone.
        if paths.is_none() && root.join(RECOVERY).try_exists().is_err() {
            return Err(Error::Unreadable);
        }
        let mut checked = paths.is_some();
        let mut discarded = Vec::new();
        let listed = self.read_index_data(root).is_ok();
        for path in paths.unwrap_or_else(|| vec![root.join(RECOVERY)]) {
            let Some(copy) = Self::read_copy(&path) else {
                continue;
            };
            if !of_meeting(ids, &copy) || self.only_audio_waits(&copy) {
                continue;
            }
            let own = copy.content.recording_ids.last() == ids.last();
            match self.saving(&copy) {
                // Another meeting's last text: the next launch asks about it.
                Saving::Damaged if !own => {}
                // It may be saved, with audio that waits.
                Saving::Unknown if !own => checked = false,
                // The session knows that its own part was not saved, unless
                // the list names it by now. Then nothing is deleted.
                Saving::Unknown if listed && copy.kept_id.is_none() => {
                    return Err(Error::Unreadable);
                }
                _ => discarded.push(path),
            }
        }
        let mut result = Ok(checked);
        for path in discarded {
            if !self.discard_copy(root, &path) {
                result = Err(Error::Write);
            }
        }
        let _ = fs::remove_dir(root.join(recovery_guard::PENDING));
        result
    }

    fn left_by_this_run(&self, copy: &Recovery) -> bool {
        !self.save_wanted(copy)
            && copy.content.recording_ids.last().is_some_and(|id| {
                self.captures
                    .lock()
                    .is_ok_and(|captures| captures.since_launch.contains(id))
            })
    }

    /// Whether the ended session's recording `dir` outlasts that session: a
    /// copy whose save was wanted and failed names it, and waits with it.
    pub(crate) fn recording_waits(&self, dir: &Path) -> bool {
        let Some((root, name)) = self.root.as_deref().zip(dir.file_name()) else {
            return false;
        };
        let Ok(_guard) = self.lock.lock() else {
            return true;
        };
        // A queue that cannot be read may hold it.
        let Some(copies) = Self::copies(root) else {
            return true;
        };
        // One that cannot be read may be the copy this session's failed save
        // left. If no save was wanted, there is none.
        let unsaved = self.captures.lock().map_or(true, |captures| {
            captures.recording.as_ref().is_some_and(|held| held.unsaved)
        });
        copies.iter().any(|path| {
            Self::read_copy(path).map_or(unsaved, |copy| {
                self.save_wanted(&copy)
                    && self.not_deleted(&copy)
                    && copy.recording.is_some_and(|audio| name == &*audio.folder)
            })
        })
    }

    /// Reads only: callers may hold the store's lock.
    pub(super) fn owner(&self, copy: &Recovery) -> Owner {
        if self.in_session(copy) {
            return Owner::Session;
        }
        if self.only_audio_waits(copy) {
            Owner::Meeting
        } else if self.left_by_this_run(copy) {
            Owner::Left
        } else if matches!(self.saving(copy), Saving::Unknown) {
            Owner::Unknown
        } else {
            Owner::Undecided
        }
    }

    /// The kept meeting that already holds all of `copy`, unless the copy
    /// belongs to a deleted one.
    pub(super) fn saved_as(&self, copy: &Recovery) -> Option<Meeting> {
        match self.saving(copy) {
            Saving::Saved(meeting) => Some(*meeting),
            Saving::Unknown | Saving::Damaged | Saving::Unsaved => None,
        }
    }

    fn saving(&self, copy: &Recovery) -> Saving {
        let Some(root) = self.root.as_deref() else {
            return Saving::Unsaved;
        };
        let Ok(IndexData { meetings, .. }) = self.read_index_data(root) else {
            return Saving::Unknown;
        };
        let holds = |entry: &Summary| {
            copy.kept_id.as_ref().map_or_else(
                || continues(&entry.recording_ids, copy),
                |id| *id == entry.id,
            )
        };
        // A recovery kept beside its damaged meeting has the same IDs.
        let mut found = Saving::Unsaved;
        for entry in meetings.into_iter().filter(holds) {
            match self.saved_in(root, entry, copy) {
                Saving::Saved(meeting) => return Saving::Saved(meeting),
                Saving::Damaged if matches!(found, Saving::Unknown) => {}
                Saving::Unsaved => {}
                other => found = other,
            }
        }
        found
    }

    fn saved_in(&self, root: &Path, entry: Summary, copy: &Recovery) -> Saving {
        let path = Self::meeting_path(root, &entry.id);
        let bytes = match try_read_bounded(&path, MAX_MEETING_BYTES) {
            Ok(Some(bytes)) => bytes,
            // Once its file is gone, the copy is all there is. An update holds
            // the transcript of the parts before it too.
            Err(_) if self.meeting_gone(&entry.id) => {
                return if copy.kept_id.is_none() {
                    Saving::Unsaved
                } else {
                    Saving::Damaged
                };
            }
            Ok(None) | Err(_) => return Saving::Unknown,
        };
        let mut meeting = match parse_meeting(&bytes, &entry.id) {
            Found::Meeting(meeting) => meeting,
            Found::Unreadable => return Saving::Damaged,
            Found::Newer => return Saving::Unknown,
        };
        meeting.folder = entry.folder;
        if continues(&meeting.content.recording_ids, copy)
            && meeting.content.started_at_ms == copy.content.started_at_ms
            && meeting.content.duration_ms >= copy.content.duration_ms
            && self.recovery_allowed(copy)
        {
            Saving::Saved(meeting)
        } else {
            Saving::Unsaved
        }
    }

    /// Whether `copy` updates a listed meeting whose file is known to be gone
    /// or damaged. It holds the whole transcript up to its own end, but no
    /// edits of the saved meeting notes. A Keep makes a separate meeting.
    /// Reads only.
    pub(crate) fn outlasts_its_meeting(&self, copy: &Recovery) -> bool {
        let Some((root, id)) = self.root.as_deref().zip(copy.kept_id.as_deref()) else {
            return false;
        };
        let listed = |data: IndexData| data.meetings.iter().any(|entry| entry.id == id);
        self.read_index_data(root).is_ok_and(listed) && first_save::lost(root, id)
    }

    /// Whether the person can be asked about `copy`. Not while another running
    /// copy of the app holds its recording: that session is not over.
    pub(crate) fn can_offer(&self, copy: &Recovery) -> bool {
        let mut recording = copy.recording.iter();
        self.recovery_allowed(copy)
            && matches!(self.owner(copy), Owner::Undecided)
            && !self.first_save_waits(copy)
            && !recording.any(|audio| self.recorded_elsewhere(&audio.folder))
    }

    /// Refuses an answer about a copy that is not the person's to decide.
    pub(crate) fn check_decision(&self, copy: &Recovery) -> Result<(), Error> {
        match self.owner(copy) {
            Owner::Session => Err(Error::CurrentMeeting),
            Owner::Meeting => Err(Error::AlreadySaved),
            Owner::Unknown => Err(Error::Unreadable),
            Owner::Left | Owner::Undecided if self.first_save_waits(copy) => Err(Error::SaveWaits),
            Owner::Left | Owner::Undecided => Ok(()),
        }
    }

    /// Whether the checkpoint in `recovery.json` has to survive the session
    /// open now, so it is queued rather than replaced or removed.
    pub(super) fn protected_checkpoint(&self, copy: &Recovery) -> bool {
        self.uncertain_recovery(copy)
            || match self.owner(copy) {
                // Its own writer may replace it. Without the link to the kept
                // meeting it names, the update it holds could not reach it.
                Owner::Session => {
                    (copy.kept_id.is_some() && copy.kept_id != self.session_updates())
                        || (self.only_audio_waits(copy) && self.checkpoint_keeps_audio(copy))
                }
                Owner::Meeting => self.checkpoint_keeps_audio(copy),
                Owner::Left => false,
                // Unless it was deleted with its meeting.
                Owner::Undecided | Owner::Unknown => self.recovery_allowed(copy),
            }
    }

    /// Whether the audio of `copy`, the checkpoint of a saved meeting, is still
    /// outside that meeting and no queued copy names it. Without the
    /// checkpoint, the next launch would delete that audio.
    pub(super) fn checkpoint_keeps_audio(&self, copy: &Recovery) -> bool {
        let Some((root, audio)) = self.root.as_deref().zip(copy.recording.as_ref()) else {
            return false;
        };
        self.recording_dir(&audio.folder)
            .is_some_and(|dir| self.recording_present(&dir).unwrap_or(true))
            && !self.named_by_another(&root.join(RECOVERY), audio)
    }

    /// The recording folders that copies on disk still name, whoever owns
    /// them. `None` when a copy cannot be read, so what it names is unknown.
    pub(super) fn named_recordings(
        &self,
        root: &Path,
    ) -> Option<std::collections::HashSet<String>> {
        let mut named = std::collections::HashSet::new();
        for path in Self::copies(root)? {
            let copy = Self::read_copy(&path)?;
            if self.recovery_allowed(&copy) {
                named.extend(copy.recording.map(|audio| audio.folder));
            }
        }
        Some(named)
    }

    /// Every copy on disk. `None` when the queue cannot be read.
    pub(super) fn copies(root: &Path) -> Option<Vec<PathBuf>> {
        let mut paths = Vec::new();
        let checkpoint = root.join(RECOVERY);
        if checkpoint.try_exists().ok()? {
            paths.push(checkpoint);
        }
        match fs::read_dir(root.join(recovery_guard::PENDING)) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return None,
            Ok(entries) => {
                for entry in entries {
                    let entry = entry.ok()?;
                    if entry.file_name().to_str().is_some_and(valid_id) {
                        paths.push(entry.path());
                    }
                }
            }
        }
        Some(paths)
    }

    /// Whether `newer` holds the same recording as `older`, at least as much
    /// of it and the same audio, so that `older` has nothing left to decide.
    pub(super) fn supersedes(newer: &Recovery, older: &Recovery) -> bool {
        newer.kept_id == older.kept_id
            && continues(&newer.content.recording_ids, older)
            && newer.content.started_at_ms == older.content.started_at_ms
            && newer.content.duration_ms >= older.content.duration_ms
            && older.recording.as_ref().is_none_or(|audio| {
                newer
                    .recording
                    .as_ref()
                    .is_some_and(|newer| newer.folder == audio.folder)
            })
    }

    fn session_updates(&self) -> Option<String> {
        self.captures.lock().ok()?.open.as_ref()?.kept_id.clone()
    }
}
