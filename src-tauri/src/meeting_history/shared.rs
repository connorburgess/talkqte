//! Which kept meetings the person lets AI apps on this computer read
//! (`meetings_for_ai_apps`), and the reader that mode uses.
//!
//! The flag is in the meeting's own file, beside its title. Only that copy
//! decides: the list's copy is for the notebook to show.
//!
//! `SharedReader` reads and never writes. It opens the same folder the app
//! does, from another process, without the launch work of `Store::open`
//! (finishing an interrupted save or deletion, repairing series), which
//! belongs to the app. Each meeting is read as export and the saved
//! meeting's Ask read it (`open_meeting`), so a deleted meeting, a damaged
//! file and a history from a newer TalkQTE are refused the same way.

use super::*;

/// The kept meetings as another process may read them: shared ones only.
pub(crate) struct SharedReader(Store);

impl SharedReader {
    /// A reader of the `meetings` folder at `root`. Opens and changes nothing.
    pub(crate) fn open(root: PathBuf) -> Self {
        let deletion_epoch = match Deleted::read(&root) {
            Ok(record) => record.deletion_epoch(),
            Err(_) => DeletionEpoch::Damaged,
        };
        Self(Store {
            root: Some(root),
            deletion_epoch,
            deletion_counter: AtomicU64::new(0),
            series_repair_failed: AtomicBool::new(false),
            availability: Mutex::new(Availability::On),
            captures: Mutex::default(),
            recording_locks: recording_lock::Held::default(),
            pictures: screen_pictures::Waiting::default(),
            refused_saves: Mutex::default(),
            removed_commitment: Mutex::default(),
            lock: Mutex::new(()),
            question_withdrawal: Mutex::new(None),
            draft_withdrawal: Mutex::new(None),
            notes_withdrawal: Mutex::new(None),
            cue_history_issue: Mutex::new(None),
            audio_metadata: Arc::new(playback::MetadataState::new()),
        })
    }

    /// The folder, unless what it says was deleted cannot be read: then
    /// nothing is offered, because a deleted meeting could not be told.
    fn root(&self) -> Option<&Path> {
        let root = self.0.root.as_deref()?;
        Deleted::read(root).ok().map(|_| root)
    }

    /// One shared meeting. A meeting that is not shared, was deleted, cannot
    /// be read or does not exist gives the same nothing.
    pub(crate) fn meeting(&self, id: &str) -> Option<Meeting> {
        self.root()?;
        self.0
            .open_meeting(id)
            .ok()
            .filter(|meeting| meeting.shared_with_ai_apps)
    }

    /// Every shared meeting in the list's order, one at a time, until
    /// `visit` breaks. Meetings that cannot be read are passed over.
    pub(crate) fn each(&self, mut visit: impl FnMut(&Meeting) -> std::ops::ControlFlow<()>) {
        let Some(root) = self.root() else {
            return;
        };
        let _guard = self.0.lock.lock();
        let Ok(index) = self.0.read_index_data(root) else {
            return;
        };
        for entry in index.meetings {
            let Found::Meeting(mut meeting) =
                read_meeting(&Store::meeting_path(root, &entry.id), &entry.id)
            else {
                continue;
            };
            if !meeting.shared_with_ai_apps {
                continue;
            }
            meeting.folder = entry.folder;
            if visit(&meeting).is_break() {
                return;
            }
        }
    }
}

impl Store {
    /// Lets AI apps on this computer read a kept meeting, or stops that.
    /// It takes effect at their next request.
    pub fn set_shared_with_ai_apps(&self, id: &str, shared: bool) -> Result<Summary, Error> {
        self.change(id, |meeting, _| {
            meeting.shared_with_ai_apps = shared;
            Ok(())
        })
    }
}
