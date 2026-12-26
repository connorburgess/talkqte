//! All content is fictional; every store is a temporary folder.

use super::super::tests::{content, Folder};
use super::super::{
    CommitmentCorrection, CommitmentFilter, CommitmentSourceRef, CommitmentStatus,
    ConfirmCommitmentInput, Content, KeepLineCommitmentInput, Label, Line, MeetingRef,
    NextCallChoice, Sources, UpdateCommitmentInput, INDEX, MEETING,
};
use super::*;
use serde_json::Value;
use std::{fs, path::PathBuf};

const DEPOSIT: &str = "I will send the Larch Lane deposit back by the 14th.";
const TWINE: &str = "Order twine for the orchard by Friday.";
const NOTES: &str =
    "## Action items\n- Mira books the tents.\n- Odo orders the lamps.\n- Ines paints the pier.\n";

fn line(at_ms: u64, text: &str) -> Line {
    Line {
        at_ms,
        end_ms: None,
        label: Some(Label::Them),
        echo: false,
        marked: true,
        speaker_id: None,
        text: text.into(),
    }
}

fn harbour_fair() -> Content {
    let mut kept = content(1_796_000_000_000, "unused");
    kept.sources = Sources::Both;
    kept.transcript = vec![line(4_000, DEPOSIT), line(9_000, TWINE)];
    kept.meeting_notes = Some(NOTES.into());
    kept
}

/// One meeting with three action items and two marked lines.
struct Fair {
    folder: Folder,
    store: Store,
    id: String,
}

impl Fair {
    fn new(name: &str) -> Self {
        let folder = Folder::new(name);
        let store = folder.store();
        let id = store.keep("Harbour Fair", harbour_fair()).unwrap().id;
        Self { folder, store, id }
    }

    fn revision(&self) -> u64 {
        self.store.open_meeting(&self.id).unwrap().revision
    }

    /// Confirms the action item at this line of the notes.
    fn confirm(&self, line_number: usize) -> CommitmentRecord {
        let meeting = self.store.open_meeting(&self.id).unwrap();
        let notes = meeting.content.effective_meeting_notes().unwrap();
        let line_text = notes.lines().nth(line_number - 1).unwrap().to_owned();
        let input = ConfirmCommitmentInput {
            meeting_id: self.id.clone(),
            meeting_revision: meeting.revision,
            notes_revision: meeting.content.effective_notes_revision(),
            quoted_text: line_text.trim_start_matches("- ").into(),
            sources: vec![CommitmentSourceRef::Note {
                line_number,
                section_heading: "Action items".into(),
                line_text,
            }],
            correction: CommitmentCorrection::default(),
        };
        self.store.confirm_commitment(input).unwrap()
    }

    fn keep_line(&self, index: usize, who: &str) -> CommitmentRecord {
        let meeting = self.store.open_meeting(&self.id).unwrap();
        let shown = &meeting.content.transcript[index];
        let input = KeepLineCommitmentInput {
            meeting_id: self.id.clone(),
            line_index: index,
            at_ms: shown.at_ms,
            text: shown.text.clone(),
            correction: CommitmentCorrection {
                owner: Some(who.into()),
                ..Default::default()
            },
        };
        self.store.keep_line_commitment(input).unwrap()
    }

    /// Corrected at one time and closed at a later one, both long after it
    /// was made: a record made again would hold none of these times.
    fn correct_and_close(&self, record: &CommitmentRecord) {
        let made = record.confirmed_at_ms;
        for (at, correction, status) in [
            (
                made + 60_000,
                Some(CommitmentCorrection {
                    owner: Some("Rowan".into()),
                    due: Some("Thursday".into()),
                    text: Some("Book the large tents.".into()),
                }),
                None,
            ),
            (made + 90_000, None, Some(CommitmentStatus::Closed)),
        ] {
            let input = UpdateCommitmentInput {
                id: record.id.clone(),
                meeting_revision: self.revision(),
                correction,
                status,
            };
            self.store.update_commitment_at(input, at).unwrap();
        }
    }

    fn remove(&self, record: &CommitmentRecord) {
        self.store
            .remove_commitment(&record.id, self.revision())
            .unwrap();
    }

    fn undo(&self, record: &CommitmentRecord) -> Result<CommitmentUndo, Error> {
        self.store.undo_remove_commitment(&record.id)
    }

    fn restored(&self, record: &CommitmentRecord) -> CommitmentRecord {
        match self.undo(record).unwrap() {
            CommitmentUndo::Restored { record } => *record,
            CommitmentUndo::Ended { message } => panic!("{message}"),
        }
    }

    fn every(&self) -> Vec<CommitmentRecord> {
        let filter = CommitmentFilter {
            include_stale: true,
            ..Default::default()
        };
        let listing = self.folder.store().list_commitments(Some(filter));
        listing.unwrap().commitments
    }

    fn body(&self) -> PathBuf {
        self.folder.root().join(&self.id).join(MEETING)
    }

    /// The meeting's file, apart from its revision.
    fn file(&self) -> Value {
        let mut file: Value = serde_json::from_slice(&fs::read(self.body()).unwrap()).unwrap();
        file.as_object_mut().unwrap().remove("revision").unwrap();
        file
    }

    fn files(&self) -> [Vec<u8>; 2] {
        [self.body(), self.folder.root().join(INDEX)].map(|path| fs::read(path).unwrap())
    }

    fn update(&self, change: impl FnOnce(&mut Content)) {
        let mut content = self.store.open_meeting(&self.id).unwrap().content;
        change(&mut content);
        self.store.update(&self.id, content).unwrap();
    }

    fn edit_notes(&self, notes: &str) {
        self.store
            .edit_meeting_notes(&self.id, self.revision(), Some(notes.into()))
            .unwrap();
    }
}

fn ended(error: Error) -> Result<CommitmentUndo, Error> {
    Ok(CommitmentUndo::Ended {
        message: error.message(),
    })
}

/// Each kind, open and corrected and closed, from the middle or the front of
/// its list: the meeting's file is as it was before the removal, and so are
/// the list across meetings and the count of open ones.
#[test]
fn undo_puts_the_same_record_back_in_its_place() {
    let fair = Fair::new("undo-round-trip");
    let notes: Vec<_> = [2, 3, 4].map(|line| fair.confirm(line)).into();
    let lines: Vec<_> = [(0, "Priya"), (1, "Marek")]
        .map(|(index, who)| fair.keep_line(index, who))
        .into();
    fair.correct_and_close(&notes[1]);
    fair.correct_and_close(&lines[1]);

    for record in [&notes[0], &notes[1], &lines[0], &lines[1]] {
        let before = (
            fair.file(),
            fair.every(),
            fair.store.list(None).open_commitments,
        );
        assert_eq!(before.2, 3);
        fair.remove(record);
        assert_eq!(fair.every().len(), 4);
        let open = record.id == notes[0].id || record.id == lines[0].id;
        assert_eq!(
            fair.store.list(None).open_commitments,
            if open { 2 } else { 3 }
        );

        let back = fair.restored(record);
        assert_eq!(back.id, record.id);
        assert_eq!(back.meeting_revision, fair.revision());
        assert_eq!(fair.file(), before.0);
        let mut after = fair.every();
        let shown = before.1.iter().find(|item| item.id == record.id).unwrap();
        for item in &mut after {
            item.meeting_revision = shown.meeting_revision;
        }
        assert_eq!(after, before.1);
        assert_eq!(fair.store.list(None).open_commitments, before.2);
        // Once: the record is let go of.
        assert!(!fair.store.holds_removed());
        assert_eq!(fair.undo(record), ended(Error::UndoGone));
    }
}

/// A page that read the meeting before Undo cannot write over it.
#[test]
fn undo_of_one_from_notes_raises_the_revision() {
    let fair = Fair::new("undo-revision");
    let tents = fair.confirm(2);
    fair.remove(&tents);
    let read = fair.revision();
    assert_eq!(fair.restored(&tents).meeting_revision, read + 1);
    assert_eq!(
        fair.store.remove_commitment(&tents.id, read),
        Err(Error::Revision)
    );
}

#[test]
fn only_the_last_removal_can_be_undone_and_only_in_the_same_launch() {
    let fair = Fair::new("undo-last");
    let [tents, lamps] = [2, 3].map(|line| fair.confirm(line));
    let deposit = fair.keep_line(0, "Priya");
    fair.remove(&tents);
    fair.remove(&deposit);
    let before = fair.files();
    assert_eq!(fair.undo(&tents), ended(Error::UndoGone));
    // Neither is one the page made up or never removed.
    let mut other = deposit.clone();
    other.id.meeting_id = "0123456789abcdef0123456789abcdef".into();
    for record in [&lamps, &other] {
        assert_eq!(fair.undo(record), ended(Error::UndoGone));
    }
    assert_eq!(fair.files(), before);
    // A removal that is refused replaces nothing.
    assert_eq!(
        fair.store.remove_commitment(&tents.id, fair.revision()),
        Err(Error::CommitmentMissing)
    );
    assert_eq!(fair.restored(&deposit).id, deposit.id);

    fair.remove(&lamps);
    let next_launch = fair.folder.store();
    assert_eq!(
        next_launch.undo_remove_commitment(&lamps.id),
        ended(Error::UndoGone)
    );
}

/// The words of a removed commitment are in no file.
#[test]
fn what_is_held_is_never_on_disk() {
    let fair = Fair::new("undo-disk");
    let tents = fair.confirm(2);
    fair.correct_and_close(&tents);
    fair.remove(&tents);
    assert!(fair.store.holds_removed());
    fn walk(folder: PathBuf, out: &mut Vec<String>) {
        for entry in fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(path, out);
            } else {
                out.push(String::from_utf8_lossy(&fs::read(path).unwrap()).into_owned());
            }
        }
    }
    let mut files = Vec::new();
    walk(
        fair.folder.root().parent().unwrap().to_path_buf(),
        &mut files,
    );
    assert!(files.len() >= 2);
    for text in files {
        for word in ["Rowan", "Book the large tents.", &tents.id.action_id] {
            assert!(!text.contains(word), "{word}");
        }
    }
}

#[test]
fn deleting_the_meeting_or_every_meeting_drops_the_held_record() {
    let fair = Fair::new("undo-deleted");
    let other = fair.store.keep("Cellar plan", harbour_fair()).unwrap().id;
    let tents = fair.confirm(2);
    let deposit = fair.keep_line(0, "Priya");
    fair.remove(&tents);
    // Another meeting's deletion leaves it.
    fair.store.delete(&other).unwrap();
    assert!(fair.store.holds_removed());
    assert_eq!(fair.restored(&tents).id, tents.id);

    fair.remove(&deposit);
    fair.store.delete(&fair.id).unwrap();
    assert!(!fair.store.holds_removed());
    assert_eq!(fair.undo(&deposit), ended(Error::UndoGone));

    for from_line in [false, true] {
        let fair = Fair::new("undo-deleted-all");
        let record = if from_line {
            fair.keep_line(0, "Priya")
        } else {
            fair.confirm(2)
        };
        fair.remove(&record);
        fair.store.delete_all().unwrap();
        assert!(!fair.store.holds_removed());
        assert_eq!(fair.undo(&record), ended(Error::UndoGone));
    }
}

/// The meeting went without this store's doing: a second copy of the app.
#[test]
fn undo_is_refused_when_the_meeting_is_gone() {
    let fair = Fair::new("undo-meeting-gone");
    let tents = fair.confirm(2);
    fair.remove(&tents);
    fair.folder.store().delete(&fair.id).unwrap();
    assert_eq!(fair.undo(&tents), ended(Error::Missing));
    assert!(!fair.store.holds_removed());
    assert!(!fair.body().exists());
}

#[test]
fn undo_is_refused_when_the_commitment_or_another_for_its_line_is_there() {
    let fair = Fair::new("undo-there");
    let tents = fair.confirm(2);
    let deposit = fair.keep_line(0, "Priya");
    for record in [&tents, &deposit] {
        // Put back by hand, with the same ID.
        let with_it = fs::read(fair.body()).unwrap();
        fair.remove(record);
        fs::write(fair.body(), with_it).unwrap();
        let before = fair.files();
        assert_eq!(fair.undo(record), ended(Error::UndoThere));
        assert_eq!(fair.files(), before);
        assert!(!fair.store.holds_removed());
    }

    fair.remove(&tents);
    let again = fair.confirm(2);
    let before = fair.files();
    assert_eq!(fair.undo(&tents), ended(Error::UndoTaken));
    assert_eq!(fair.files(), before);
    assert_ne!(again.id, tents.id);

    fair.remove(&deposit);
    fair.keep_line(0, "Marek");
    let before = fair.files();
    assert_eq!(fair.undo(&deposit), ended(Error::UndoTaken));
    assert_eq!(fair.files(), before);
}

#[test]
fn undo_is_refused_at_the_limit_whichever_kind_fills_it() {
    let fair = Fair::new("undo-full");
    fair.update(|content| {
        content.transcript = (0..201)
            .map(|index| line(4_000 + index * 1_000, "Fictional remark."))
            .collect();
    });
    let tents = fair.confirm(2);
    fair.keep_line(0, "Priya");
    for index in 1..199 {
        fair.keep_line(index, "Priya");
    }
    assert_eq!(fair.every().len(), 200);
    let deposit = fair.every().into_iter().find(|r| r.id != tents.id).unwrap();
    for (record, index) in [(&tents, 199), (&deposit, 200)] {
        fair.remove(record);
        fair.keep_line(index, "Marek");
        let before = fair.files();
        assert_eq!(fair.undo(record), ended(Error::UndoFull));
        assert_eq!(fair.files(), before);
    }
}

/// The rule that is there already: it stays, and asks to be confirmed again.
#[test]
fn undo_after_the_notes_changed_needs_reconfirmation() {
    let fair = Fair::new("undo-notes-changed");
    let tents = fair.confirm(2);
    fair.remove(&tents);
    fair.edit_notes("## Action items\n- Mira books the small tents.\n");
    let back = fair.restored(&tents);
    assert!(back.needs_reconfirmation);
    assert_eq!(back.id, tents.id);
    assert_eq!(back.quoted_text, "Mira books the tents.");
    // Not among those the Commitments view lists, and not counted.
    let listed = fair.store.list_commitments(None).unwrap().commitments;
    assert!(listed.is_empty());
    assert_eq!(fair.store.list(None).open_commitments, 0);
    let input = UpdateCommitmentInput {
        id: tents.id.clone(),
        meeting_revision: fair.revision(),
        correction: None,
        status: Some(CommitmentStatus::Closed),
    };
    assert_eq!(
        fair.store.update_commitment(input),
        Err(Error::CommitmentStale)
    );
}

#[test]
fn undo_for_a_marked_line_follows_the_line_and_not_its_mark() {
    let fair = Fair::new("undo-line-changed");
    let deposit = fair.keep_line(0, "Priya");
    // The mark went: the commitment stays, as it does without a removal.
    fair.remove(&deposit);
    fair.store
        .set_line_mark(&fair.id, fair.revision(), 0, false)
        .unwrap();
    let back = fair.restored(&deposit);
    assert_eq!(back.quoted_text, DEPOSIT);
    assert!(!back.needs_reconfirmation);

    // A line above moved it: it is found again.
    fair.remove(&back);
    fair.update(|content| content.transcript.insert(0, line(1_000, "Hello.")));
    let back = fair.restored(&deposit);
    assert_eq!(
        back.sources,
        [CommitmentSourceRef::Transcript {
            line_index: 1,
            at_ms: 4_000,
            text: DEPOSIT.into()
        }]
    );

    // The line's words changed: neither the old nor the new ones are shown.
    fair.remove(&back);
    fair.update(|content| content.transcript[1].text = "Other words.".into());
    let back = fair.restored(&deposit);
    assert!(back.needs_reconfirmation);
    assert!(back.sources.is_empty());
    assert_eq!(back.quoted_text, "");
    assert_eq!(back.correction.owner.as_deref(), Some("Priya"));
    let listed = fair.store.list_commitments(None).unwrap().commitments;
    assert!(listed.is_empty());
}

/// Neither file changes, whichever of the two could not be written, and the
/// same Undo works when tried again.
#[test]
fn a_failed_write_changes_nothing_and_undo_can_be_tried_again() {
    let fair = Fair::new("undo-write");
    let tents = fair.confirm(2);
    let deposit = fair.keep_line(0, "Priya");
    for (record, list_too) in [(&tents, true), (&deposit, false)] {
        fair.remove(record);
        let before = fair.files();
        fair.store.fail_next_summary_commit_for_test(&fair.id);
        assert_eq!(fair.undo(record), Err(Error::Write));
        assert_eq!(fair.files(), before);
        if list_too {
            fair.store.fail_next_index_commit_for_test();
            assert_eq!(fair.undo(record), Err(Error::Write));
            assert_eq!(fair.files(), before);
        }
        assert!(fair.store.holds_removed());
        assert_eq!(fair.restored(record).id, record.id);
    }
    // The list is refused and the file cannot be taken back: it is saved,
    // and that is what is said.
    fair.remove(&tents);
    fair.store.fail_next_index_commit_for_test();
    fair.store.refuse_undo_for_test();
    assert_eq!(fair.restored(&tents).id, tents.id);
    assert_eq!(fair.every().len(), 2);
}

/// The tick for the next call was never taken out of the list, so it leads
/// to the commitment again, in its place and under its series.
#[test]
fn a_tick_for_the_next_call_comes_back_with_the_commitment() {
    let fair = Fair::new("undo-tick");
    let other = fair.store.keep("Cellar plan", harbour_fair()).unwrap();
    let members = [
        MeetingRef {
            id: fair.id.clone(),
            revision: fair.revision(),
        },
        MeetingRef {
            id: other.id,
            revision: other.revision,
        },
    ];
    let series_id = fair.store.create_series("Fairs", &members).unwrap().id;
    let records = [fair.confirm(2), fair.keep_line(0, "Priya"), fair.confirm(3)];
    let choice = |record: &CommitmentRecord| NextCallChoice::Commitment {
        id: record.id.clone(),
        series_id: Some(series_id.clone()),
    };
    for record in &records {
        fair.store
            .set_next_call_choice(&choice(record), true)
            .unwrap();
    }
    let ticked = || fair.store.list_next_call().unwrap();
    let before = serde_json::to_value(ticked().rows).unwrap();
    assert_eq!(before.as_array().unwrap().len(), 3);
    for record in &records[..2] {
        fair.remove(record);
        assert_eq!((ticked().rows.len(), ticked().gone.removed), (2, 1));
        fair.restored(record);
        assert_eq!((ticked().rows.len(), ticked().gone.removed), (3, 0));
    }
    let mut after = serde_json::to_value(ticked().rows).unwrap();
    let mut before = before;
    for rows in [&mut before, &mut after] {
        for row in rows.as_array_mut().unwrap() {
            row["record"]["meetingRevision"] = 0.into();
        }
    }
    assert_eq!(after, before);

    // Emptied meanwhile, as when a call stops: Undo ticks nothing.
    fair.remove(&records[0]);
    fair.store.clear_next_call(false).unwrap();
    fair.restored(&records[0]);
    assert!(ticked().rows.is_empty());
}

#[test]
fn a_launch_without_a_history_holds_nothing() {
    let fair = Fair::new("undo-off");
    let tents = fair.confirm(2);
    let lab = Store::open(Some(fair.folder.root()), true);
    assert_eq!(
        lab.undo_remove_commitment(&tents.id),
        ended(Error::UndoGone)
    );
}
