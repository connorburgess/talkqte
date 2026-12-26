//! Changes in Meetings that the disk refuses part-way. What is said to have
//! failed must not have happened, and what happened must not be said to have
//! failed. All content is fictional; every store is a temporary folder.

use super::tests::{content, cue_history, Folder};
use super::*;
use crate::cue_outcome_history::{History, Issue};

/// A change of one meeting that its own file holds.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Change {
    Rename,
    Archive,
    NameSpeaker,
    JoinSpeakers,
    SplitSpeakers,
}

const CHANGES: [Change; 5] = [
    Change::Rename,
    Change::Archive,
    Change::NameSpeaker,
    Change::JoinSpeakers,
    Change::SplitSpeakers,
];

/// Three saved meetings in the folder "Harbor", beside an empty folder "Quay". Each holds
/// a cue count, and the last thing written before a change reported an issue.
struct Harbor {
    folder: Folder,
    store: Store,
    ids: Vec<String>,
}

impl Harbor {
    fn new(name: &str) -> Self {
        let folder = Folder::new(name);
        let store = folder.store();
        store.create_folder("Harbor").unwrap();
        store.create_folder("Quay").unwrap();
        let mut ids = Vec::new();
        for (n, title) in ["Ferry rota", "Pier lamps", "Rope order"]
            .iter()
            .enumerate()
        {
            let mut content = content(1_000 + n as u64, "The ferry leaves at nine.");
            content.sources = Sources::Both;
            let line = |at_ms, speaker, text: &str| Line {
                at_ms,
                end_ms: None,
                label: Some(Label::Them),
                echo: false,
                marked: false,
                speaker_id: Some(speaker),
                text: text.into(),
            };
            content.transcript = vec![
                line(4_000, 0, "The ferry leaves at nine."),
                line(9_000, 1, "Then the lamps go out at ten."),
                line(12_000, 2, "And the rope comes on Friday."),
            ];
            content.speaker_merges = BTreeMap::from([(2, 1)]);
            content.cue_outcome_history = Some(cue_history(n as u8 + 1, 0));
            let id = store.keep(title, content).unwrap().id;
            store.set_folder(&id, Some("Harbor")).unwrap();
            ids.push(id);
        }
        let mut last = content(9_000, "A fictional separate page.");
        last.cue_outcome_history = Some(History::unavailable(Issue::Limit));
        store.keep("Separate page", last).unwrap();
        assert_eq!(store.cue_outcome_history_issue(), Some(Issue::Limit));
        Self { folder, store, ids }
    }

    fn make(&self, change: Change) -> Result<u64, Error> {
        let (store, id) = (&self.store, &self.ids[0]);
        match change {
            Change::Rename => store.rename(id, "Ferry crossings").map(|m| m.revision),
            Change::Archive => store.set_archived(id, true).map(|m| m.revision),
            Change::NameSpeaker => store.rename_speaker(id, 0, "Rowan").map(|m| m.revision),
            Change::JoinSpeakers => store.merge_speaker(id, 1, 0).map(|m| m.revision),
            Change::SplitSpeakers => store.unmerge_speaker(id, 2).map(|m| m.revision),
        }
    }

    /// Whether a new launch shows the change.
    fn made(&self, change: Change) -> bool {
        let store = self.folder.store();
        let meeting = store.open_meeting(&self.ids[0]).unwrap();
        let listed = store.list(None).meetings;
        let listed = listed.iter().find(|entry| entry.id == meeting.id).unwrap();
        assert_eq!(*listed, meeting.summary());
        match change {
            Change::Rename => meeting.title == "Ferry crossings",
            Change::Archive => meeting.archived,
            Change::NameSpeaker => meeting.content.speaker_names.contains_key(&0),
            Change::JoinSpeakers => meeting.content.speaker_merges.contains_key(&1),
            Change::SplitSpeakers => meeting.content.speaker_merges.is_empty(),
        }
    }

    fn body(&self, id: &str) -> PathBuf {
        self.folder.root().join(id).join(MEETING)
    }

    /// Every file of the history, by path, temporary ones included.
    fn files(&self) -> BTreeMap<PathBuf, Vec<u8>> {
        let mut files = BTreeMap::new();
        let mut folders = vec![self.folder.root()];
        while let Some(folder) = folders.pop() {
            for entry in fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    folders.push(path);
                } else {
                    let bytes = fs::read(&path).unwrap();
                    files.insert(path, bytes);
                }
            }
        }
        files
    }

    /// The meeting's revision in its own file and in the stored list.
    fn revisions(&self) -> (u64, u64) {
        let index = self.store.read_index_data(&self.folder.root()).unwrap();
        let entry = index.meetings.iter().find(|entry| entry.id == self.ids[0]);
        (self.revision(), entry.unwrap().revision)
    }

    fn revision(&self) -> u64 {
        self.store.open_meeting(&self.ids[0]).unwrap().revision
    }

    /// A question about the first meeting, on its way.
    fn ask(&self) -> Arc<AtomicBool> {
        let flag = Arc::new(AtomicBool::new(false));
        self.store
            .track_question(&self.ids[0], flag.clone())
            .unwrap();
        flag
    }

    /// The folders a new launch lists, and the folder of each meeting in them.
    /// No meeting may be in a folder that is not listed.
    fn places(&self) -> (Vec<String>, Vec<Option<String>>) {
        let store = self.folder.store();
        let listing = store.list(None);
        let place = |id: &String| {
            let listed = listing.meetings.iter().find(|m| &m.id == id).unwrap();
            let folder = store.open_meeting(id).unwrap().folder;
            assert_eq!(listed.folder, folder);
            assert!(folder.iter().all(|name| listing.folders.contains(name)));
            folder
        };
        let places = self.ids.iter().map(place).collect();
        (listing.folders, places)
    }

    fn order(&self) -> Vec<String> {
        let listing = self.folder.store().list(None);
        listing.meetings.into_iter().map(|m| m.id).collect()
    }
}

#[test]
fn a_change_said_to_have_failed_is_in_neither_file() {
    for change in CHANGES {
        for list_refused in [true, false] {
            let harbor = Harbor::new("refused-change");
            let before = harbor.files();
            let question = harbor.ask();
            if list_refused {
                harbor.store.fail_next_index_commit_for_test();
            } else {
                harbor
                    .store
                    .fail_next_summary_commit_for_test(&harbor.ids[0]);
            }
            assert_eq!(harbor.make(change), Err(Error::Write), "{change:?}");
            assert!(harbor.files() == before, "{change:?} failed but was saved");
            assert!(!harbor.made(change), "{change:?}");
            assert_eq!(
                harbor.store.cue_outcome_history_issue(),
                Some(Issue::Limit),
                "{change:?} counted the cues of a write that failed"
            );
            // As before: a question does not go out around a write.
            assert!(question.load(Ordering::Acquire), "{change:?}");

            harbor.make(change).unwrap();
            assert!(harbor.made(change), "{change:?}");
            assert_eq!(harbor.store.cue_outcome_history_issue(), None);
        }
    }
}

#[test]
fn a_change_that_cannot_be_taken_back_is_said_to_be_saved() {
    for change in CHANGES {
        let harbor = Harbor::new("change-stays");
        let revision = harbor.revision();
        let question = harbor.ask();
        harbor.store.fail_next_index_commit_for_test();
        harbor.store.refuse_undo_for_test();
        assert_eq!(harbor.make(change), Ok(revision + 1), "{change:?}");
        assert!(harbor.made(change), "{change:?}");
        assert!(question.load(Ordering::Acquire), "{change:?}");
        assert_eq!(harbor.store.cue_outcome_history_issue(), None);
        assert_eq!(harbor.revisions(), (revision + 1, revision), "{change:?}");

        // The list catches up when this meeting next changes.
        harbor
            .store
            .rename_speaker(&harbor.ids[0], 1, "Imani")
            .unwrap();
        assert_eq!(harbor.revisions(), (revision + 2, revision + 2));
        assert!(harbor.made(change), "{change:?}");
    }
}

/// The last edits of a session that another one replaced are nowhere else.
#[test]
fn last_edits_stay_in_the_meeting_when_the_list_cannot_even_be_prepared() {
    let harbor = Harbor::new("last-edits");
    let id = &harbor.ids[0];
    let saved = harbor.store.open_meeting(id).unwrap().content;
    let stored = (saved.notes, saved.focus);
    let text = ("Bring the fictional lantern.".to_string(), Vec::new());
    let blocked = format!(".{INDEX}.{}.tmp", std::process::id());
    fs::create_dir(harbor.folder.root().join(blocked)).unwrap();
    harbor.store.replace_own_text(id, &stored, &text).unwrap();
    assert!(harbor.store.holds_own_text(id, &text));
}

#[test]
fn a_move_said_to_have_failed_changes_no_file_and_one_that_happened_succeeds() {
    let harbor = Harbor::new("refused-move");
    let id = &harbor.ids[0];
    let (before, order) = (harbor.files(), harbor.order());
    let question = harbor.ask();
    for undo_refused in [false, true] {
        harbor.store.fail_next_index_commit_for_test();
        if undo_refused {
            harbor.store.refuse_undo_for_test();
        }
        let moved = harbor.store.set_folder(id, Some("Quay"));
        assert_eq!(moved, Err(Error::Write));
        assert!(harbor.files() == before, "the move failed but was saved");
        assert_eq!(harbor.order(), order);
    }
    assert!(question.load(Ordering::Acquire));
    assert_eq!(harbor.store.cue_outcome_history_issue(), Some(Issue::Limit));

    // The list has the move, and only the copy in the meeting's file is old.
    let revision = harbor.revision();
    harbor.store.fail_next_summary_commit_for_test(id);
    let moved = harbor.store.set_folder(id, Some("Quay")).unwrap();
    assert_eq!(moved.folder.as_deref(), Some("Quay"));
    assert_eq!(moved.revision, harbor.revision());
    assert_eq!(moved.revision, revision);
    assert_eq!(harbor.places().1[0].as_deref(), Some("Quay"));
    assert_eq!(harbor.store.cue_outcome_history_issue(), Some(Issue::Limit));
    // The meeting's next change brings both files together.
    harbor.store.rename(id, "Ferry crossings").unwrap();
    assert_eq!(harbor.revisions(), (revision + 1, revision + 1));
    assert_eq!(harbor.places().1[0].as_deref(), Some("Quay"));
}

fn change_folder(harbor: &Harbor, rename: bool) -> Result<Vec<String>, Error> {
    if rename {
        harbor.store.rename_folder("Harbor", "Marina")
    } else {
        harbor.store.delete_folder("Harbor")
    }
}

/// The folders and places after `change_folder`.
fn changed_places(rename: bool) -> (Vec<String>, Vec<Option<String>>) {
    if rename {
        let folders = vec!["Marina".to_string(), "Quay".to_string()];
        (folders, vec![Some("Marina".to_string()); 3])
    } else {
        (vec!["Quay".to_string()], vec![None; 3])
    }
}

#[test]
fn a_folder_change_said_to_have_failed_changes_no_file() {
    for rename in [true, false] {
        for refused in ["the list", "a meeting's new file"] {
            let tag = format!("rename: {rename}, refused: {refused}");
            let harbor = Harbor::new("refused-folder");
            let (before, places) = (harbor.files(), harbor.places());
            let question = harbor.ask();
            let temporary = format!(".{MEETING}.{}.tmp", std::process::id());
            let blocked = harbor.folder.root().join(&harbor.ids[1]).join(temporary);
            if refused == "the list" {
                harbor.store.fail_next_index_commit_for_test();
            } else {
                fs::create_dir(&blocked).unwrap();
            }
            assert_eq!(change_folder(&harbor, rename), Err(Error::Write), "{tag}");
            let _ = fs::remove_dir(&blocked);
            assert!(harbor.files() == before, "{tag}: failed but was saved");
            assert_eq!(harbor.places(), places, "{tag}");
            assert!(question.load(Ordering::Acquire), "{tag}");
            let issue = harbor.store.cue_outcome_history_issue();
            assert_eq!(issue, Some(Issue::Limit), "{tag}");

            change_folder(&harbor, rename).unwrap();
            assert_eq!(harbor.places(), changed_places(rename), "{tag}");
        }
    }
}

#[test]
fn a_folder_change_the_list_has_is_finished_past_a_file_the_disk_refuses() {
    for rename in [true, false] {
        for refused in 0..3 {
            let tag = format!("rename: {rename}, refused: {refused}");
            let harbor = Harbor::new("finished-folder");
            let old = fs::read(harbor.body(&harbor.ids[refused])).unwrap();
            harbor
                .store
                .fail_next_summary_commit_for_test(&harbor.ids[refused]);
            let folders = change_folder(&harbor, rename);
            let expected = changed_places(rename);
            assert_eq!(folders.as_ref(), Ok(&expected.0), "{tag}");
            assert_eq!(harbor.places(), expected, "{tag}");
            assert_eq!(harbor.store.cue_outcome_history_issue(), None, "{tag}");
            for (n, id) in harbor.ids.iter().enumerate() {
                let kept_old = fs::read(harbor.body(id)).unwrap() == old;
                assert_eq!(kept_old, n == refused, "{tag}");
            }
            // The meeting it refused can still be changed, and stays there.
            harbor
                .store
                .set_archived(&harbor.ids[refused], true)
                .unwrap();
            assert_eq!(harbor.places(), expected, "{tag}");
        }
    }
}
