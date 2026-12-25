//! All content is fictional; every store is a temporary folder.

use super::*;
use crate::meeting_history::{
    tests::{content, Folder},
    CommitmentCorrection, CommitmentSourceRef, ConfirmCommitmentInput, HistorySource,
    KeepLineCommitmentInput, Label, Line, MeetingRef, Recovery, SeriesLooseEnds, Sources,
    UpdateCommitmentInput, INDEX, MEETING,
};
use serde_json::json;
use std::{collections::BTreeMap, fs, path::PathBuf};

/// One word per meeting, in no title, so that words can be looked for in a
/// file or an answer.
const WORDS: [[&str; 3]; 2] = [["amber", "birch", "cedar"], ["delta", "ember", "flint"]];
const NAMES: [&str; 2] = ["Harbour Fair planning", "Harbour Fair suppliers"];

fn gate(word: &str) -> String {
    format!("Who opens the {word} gate?")
}
fn ferry(word: &str) -> String {
    format!("When does the {word} ferry land?")
}
fn tents(word: &str) -> String {
    format!("Mira books the {word} tents.")
}
fn lamps(word: &str) -> String {
    format!("Odo orders the {word} lamps.")
}
fn ropes(word: &str) -> String {
    format!("I will bring the {word} ropes on Monday.")
}

/// Line 2 and 3 are open questions, line 6 and 7 action items.
fn notes(word: &str) -> String {
    format!(
        "## Open questions\n- {}\n- {}\n\n## Action items\n- {}\n- {}\n",
        gate(word),
        ferry(word),
        tents(word),
        lamps(word)
    )
}

fn line(at_ms: u64, text: String, marked: bool) -> Line {
    Line {
        at_ms,
        end_ms: None,
        label: Some(Label::Them),
        echo: false,
        marked,
        speaker_id: None,
        text,
    }
}

/// Two series with similar names, three meetings each. Every meeting has
/// open questions, action items, a marked line that can become a commitment
/// and a bare mark.
struct Harbour {
    folder: Folder,
    store: Store,
    series: [String; 2],
    meetings: [Vec<String>; 2],
}

fn harbour(name: &str) -> Harbour {
    let folder = Folder::new(name);
    let store = folder.store();
    let mut series = Vec::new();
    let mut meetings = Vec::new();
    for (which, words) in WORDS.iter().enumerate() {
        let members: Vec<MeetingRef> = words
            .iter()
            .enumerate()
            .map(|(week, word)| {
                let started = 1_796_000_000_000 + (which * 10 + week) as u64 * 86_400_000;
                let mut kept = content(started, "unused");
                kept.sources = Sources::Both;
                kept.transcript = vec![
                    line(4_000, ropes(word), true),
                    line(9_000, format!("The {word} pier needs paint."), true),
                ];
                kept.meeting_notes = Some(notes(word));
                let title = format!("{}, week {}", NAMES[which], week + 1);
                let summary = store.keep(&title, kept).unwrap();
                MeetingRef {
                    id: summary.id,
                    revision: summary.revision,
                }
            })
            .collect();
        series.push(store.create_series(NAMES[which], &members).unwrap().id);
        meetings.push(members.into_iter().map(|member| member.id).collect());
    }
    Harbour {
        folder,
        store,
        series: series.try_into().unwrap(),
        meetings: meetings.try_into().unwrap(),
    }
}

impl Harbour {
    fn read(&self, series: usize) -> SeriesLooseEnds {
        self.store
            .read_series_loose_ends(&self.series[series])
            .unwrap()
    }

    fn item(&self, series: usize, week: usize, text: &str) -> LooseEndItem {
        let id = &self.meetings[series][week];
        let read = self.read(series);
        let meeting = read.meetings.iter().find(|m| &m.meeting_id == id).unwrap();
        let found = meeting.items.iter().find(|item| item.text == text);
        found.unwrap_or_else(|| panic!("{text}")).clone()
    }

    /// As the series page would: the row as it reads now.
    fn question(&self, series: usize, week: usize, text: &str) -> NextCallChoice {
        let cited = self.item(series, week, text).citation;
        NextCallChoice::Question {
            series_id: self.series[series].clone(),
            meeting_id: cited.meeting_id,
            meeting_revision: cited.revision,
            line_number: cited.line_number,
        }
    }

    /// Confirms an action item of the meeting's notes.
    fn confirm(&self, series: usize, week: usize, text: &str) -> CommitmentRecord {
        let cited = self.item(series, week, text).citation;
        let meeting = self.store.open_meeting(&cited.meeting_id).unwrap();
        self.store
            .confirm_commitment(ConfirmCommitmentInput {
                meeting_id: cited.meeting_id,
                meeting_revision: meeting.revision,
                notes_revision: meeting.content.effective_notes_revision(),
                sources: vec![CommitmentSourceRef::Note {
                    line_number: cited.line_number,
                    section_heading: cited.section_heading,
                    line_text: cited.line_text,
                }],
                quoted_text: text.into(),
                correction: CommitmentCorrection::default(),
            })
            .unwrap()
    }

    /// Keeps the meeting's first marked line as a commitment.
    fn keep_line(&self, series: usize, week: usize) -> CommitmentRecord {
        let id = &self.meetings[series][week];
        let shown = self.store.open_meeting(id).unwrap().content.transcript[0].clone();
        self.store
            .keep_line_commitment(KeepLineCommitmentInput {
                meeting_id: id.clone(),
                line_index: 0,
                at_ms: shown.at_ms,
                text: shown.text,
                correction: CommitmentCorrection {
                    owner: Some("Mira".into()),
                    ..Default::default()
                },
            })
            .unwrap()
    }

    fn commitment(&self, record: &CommitmentRecord, series: Option<usize>) -> NextCallChoice {
        NextCallChoice::Commitment {
            id: record.id.clone(),
            series_id: series.map(|which| self.series[which].clone()),
        }
    }

    fn tick(&self, choice: &NextCallChoice) {
        assert_eq!(self.store.set_next_call_choice(choice, true), Ok(true));
    }

    fn close(&self, record: &CommitmentRecord) {
        let meeting = self.store.open_meeting(&record.id.meeting_id).unwrap();
        self.store
            .update_commitment(UpdateCommitmentInput {
                id: record.id.clone(),
                meeting_revision: meeting.revision,
                correction: None,
                status: Some(CommitmentStatus::Closed),
            })
            .unwrap();
    }

    fn edit(&self, meeting: &str, notes: &str) {
        let revision = self.store.open_meeting(meeting).unwrap().revision;
        self.store
            .edit_meeting_notes(meeting, revision, Some(notes.into()))
            .unwrap();
    }

    fn index(&self) -> String {
        fs::read_to_string(self.folder.root().join(INDEX)).unwrap()
    }

    /// The stored list as the file holds it.
    fn stored(&self) -> Value {
        let index: Value = serde_json::from_str(&self.index()).unwrap();
        index["nextCall"].clone()
    }

    /// Rewrites the stored list, as a damaged or foreign file could hold it.
    fn store_list(&self, list: Value) {
        let mut index: Value = serde_json::from_str(&self.index()).unwrap();
        index["nextCall"] = list;
        fs::write(self.folder.root().join(INDEX), index.to_string()).unwrap();
    }

    fn listing(&self) -> NextCallListing {
        self.store.list_next_call().unwrap()
    }

    /// Every file of the history but the list of meetings, with its bytes.
    fn files_but_the_index(&self) -> BTreeMap<PathBuf, Vec<u8>> {
        fn walk(folder: &std::path::Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
            for entry in fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    walk(&path, out);
                } else if path.file_name().unwrap() != INDEX {
                    out.insert(path.clone(), fs::read(&path).unwrap());
                }
            }
        }
        let mut out = BTreeMap::new();
        walk(&self.folder.root(), &mut out);
        assert!(out.len() >= 6);
        out
    }
}

/// The words a row shows.
fn words(row: &NextCallRow) -> String {
    match row {
        NextCallRow::Question { item, .. } => item.text.clone(),
        NextCallRow::Commitment { record, .. } => record.quoted_text.clone(),
    }
}

fn shown(listing: &NextCallListing) -> Vec<String> {
    listing.rows.iter().map(words).collect()
}

fn gone(notes_changed: usize, line_changed: usize, closed: usize) -> NextCallGone {
    NextCallGone {
        notes_changed,
        line_changed,
        closed,
        ..Default::default()
    }
}

const NONE_GONE: NextCallGone = NextCallGone {
    notes_changed: 0,
    line_changed: 0,
    closed: 0,
    removed: 0,
    unavailable: 0,
};

/// Five ticked on the first series and two on the second.
struct Seven {
    harbour: Harbour,
    tents: CommitmentRecord,
    lamps: CommitmentRecord,
    rope: CommitmentRecord,
}

fn seven(name: &str) -> Seven {
    let harbour = harbour(name);
    let h = &harbour;
    let tents_1 = h.confirm(0, 1, &tents("birch"));
    let lamps_1 = h.confirm(0, 1, &lamps("birch"));
    let rope = h.keep_line(0, 2);
    // The second series holds the same kinds, so there is something to mix up.
    let other = h.confirm(1, 0, &tents("delta"));
    h.keep_line(1, 1);

    h.tick(&h.commitment(&tents_1, Some(0)));
    h.tick(&h.commitment(&lamps_1, Some(0)));
    h.tick(&h.commitment(&rope, Some(0)));
    h.tick(&h.question(0, 0, &gate("amber")));
    h.tick(&h.question(0, 2, &ferry("cedar")));
    h.tick(&h.commitment(&other, Some(1)));
    h.tick(&h.question(1, 1, &gate("ember")));
    Seven {
        harbour,
        tents: tents_1,
        lamps: lamps_1,
        rope,
    }
}

#[test]
fn choices_come_back_after_a_restart_each_in_its_own_series_and_go_with_their_source() {
    let Seven {
        harbour: h,
        tents: tents_1,
        lamps: lamps_1,
        rope,
    } = seven("round-two");
    assert_eq!(h.stored().as_array().unwrap().len(), 7);

    // A fresh store on the same folder, as after quitting.
    let reopened = h.folder.store();
    let read = reopened.read_series_loose_ends(&h.series[0]).unwrap();
    let chosen_questions: Vec<(String, usize)> = read
        .chosen
        .questions
        .iter()
        .map(|question| (question.meeting_id.clone(), question.line_number))
        .collect();
    assert_eq!(
        chosen_questions,
        [(h.meetings[0][0].clone(), 2), (h.meetings[0][2].clone(), 3)]
    );
    assert_eq!(
        read.chosen.commitments,
        [tents_1.id.clone(), lamps_1.id.clone(), rope.id.clone()]
    );
    // Each chosen row is a row this read built, with the words its source
    // holds now.
    let row_words = |id: &CommitmentId| -> String {
        let row = read.commitments.iter().find(|record| &record.id == id);
        row.unwrap().quoted_text.clone()
    };
    assert_eq!(row_words(&tents_1.id), tents("birch"));
    assert_eq!(row_words(&lamps_1.id), lamps("birch"));
    assert_eq!(row_words(&rope.id), ropes("cedar"));
    for (meeting, line) in &chosen_questions {
        let entry = read.meetings.iter().find(|m| &m.meeting_id == meeting);
        let items = &entry.unwrap().items;
        let row = items.iter().find(|item| item.citation.line_number == *line);
        assert_eq!(row.unwrap().section, LooseEndSection::OpenQuestions);
    }
    // None of the second series' rows.
    assert_eq!(read.commitments.len(), 3);
    let page = serde_json::to_string(&read).unwrap();
    for (word, meeting) in WORDS[1].iter().zip(&h.meetings[1]) {
        assert!(!page.contains(word) && !page.contains(meeting), "{word}");
    }
    assert!(!page.contains(&h.series[1]) && !page.contains(NAMES[1]));
    let second = reopened.read_series_loose_ends(&h.series[1]).unwrap();
    assert_eq!(second.chosen.questions.len(), 1);
    assert_eq!(second.chosen.commitments.len(), 1);

    let listing = reopened.list_next_call().unwrap();
    assert_eq!(
        shown(&listing),
        [
            tents("birch"),
            lamps("birch"),
            ropes("cedar"),
            gate("amber"),
            ferry("cedar"),
            tents("delta"),
            gate("ember"),
        ]
    );
    assert_eq!(listing.gone, NONE_GONE);
    for (at, row) in listing.rows.iter().enumerate() {
        let which = usize::from(at >= 5);
        let (id, name, meeting) = match row {
            NextCallRow::Question {
                series_id,
                series_name,
                item,
                ..
            } => (
                series_id.clone(),
                series_name.clone(),
                &item.citation.meeting_id,
            ),
            NextCallRow::Commitment {
                record,
                series_id,
                series_name,
            } => (
                series_id.clone().unwrap(),
                series_name.clone().unwrap(),
                &record.id.meeting_id,
            ),
        };
        assert_eq!(
            (id.as_str(), name.as_str()),
            (&*h.series[which], NAMES[which])
        );
        assert!(h.meetings[which].contains(meeting));
    }

    // The notes behind one question are edited, one commitment is closed and
    // one meeting is deleted.
    h.edit(
        &h.meetings[0][0],
        "## Open questions\n- Who locks the boathouse?\n",
    );
    h.close(&tents_1);
    h.store.delete(&h.meetings[0][2]).unwrap();
    for store in [&h.store, &h.folder.store()] {
        let read = store.read_series_loose_ends(&h.series[0]).unwrap();
        assert!(read.chosen.questions.is_empty());
        assert_eq!(read.chosen.commitments, std::slice::from_ref(&lamps_1.id));
        let listing = store.list_next_call().unwrap();
        assert_eq!(
            shown(&listing),
            [lamps("birch"), tents("delta"), gate("ember")]
        );
        assert_eq!(listing.gone, gone(1, 0, 1));
    }
    assert!(!h.index().contains(&h.meetings[0][2]));
}

#[test]
fn a_tick_is_stored_once_and_can_be_taken_back() {
    let h = harbour("tick-once");
    assert!(!h.index().contains("nextCall"));
    let question = h.question(0, 0, &gate("amber"));
    let record = h.confirm(0, 1, &tents("birch"));
    let before_ticks = h.index();
    h.tick(&question);
    h.tick(&h.commitment(&record, None));
    // Ticking what is ticked stores nothing more, from any page: it is one
    // commitment and it is going to the next call.
    assert_eq!(h.store.set_next_call_choice(&question, true), Ok(false));
    for page in [None, Some(0)] {
        let again = h.commitment(&record, page);
        assert_eq!(h.store.set_next_call_choice(&again, true), Ok(false));
    }
    assert_eq!(h.stored().as_array().unwrap().len(), 2);
    assert_eq!(
        h.read(0).chosen.commitments,
        std::slice::from_ref(&record.id)
    );

    // Unticked, and with nothing chosen the file is what it was before
    // choices existed.
    assert_eq!(h.store.set_next_call_choice(&question, false), Ok(true));
    assert_eq!(h.store.set_next_call_choice(&question, false), Ok(false));
    assert_eq!(shown(&h.listing()), [tents("birch")]);
    let untick = h.commitment(&record, Some(1));
    assert_eq!(h.store.set_next_call_choice(&untick, false), Ok(true));
    assert_eq!(h.index(), before_ticks);

    // Unticking needs no revision that still matches.
    h.tick(&question);
    h.store.rename(&h.meetings[0][0], "Renamed").unwrap();
    assert_eq!(h.store.set_next_call_choice(&question, false), Ok(true));
    assert!(!h.index().contains("nextCall"));

    // Emptying takes everything; a launch without a history has nothing.
    h.tick(&h.question(0, 1, &gate("birch")));
    h.tick(&h.commitment(&record, None));
    let cleared = h.store.clear_next_call(false).unwrap();
    assert_eq!((cleared.removed, cleared.gone), (2, NONE_GONE));
    assert!(!h.index().contains("nextCall"));
    assert_eq!(h.store.clear_next_call(false).unwrap().removed, 0);

    let lab = Store::open(None, true);
    assert_eq!(lab.set_next_call_choice(&question, true), Err(Error::Off));
    assert_eq!(lab.clear_next_call(false), Ok(NextCallCleared::default()));
    let nothing = lab.list_next_call().unwrap();
    assert_eq!(nothing.availability, Availability::LabRun);
    assert!(nothing.rows.is_empty());
}

#[test]
fn a_choice_stays_through_what_does_not_change_its_source() {
    let h = harbour("stays");
    let first = h.meetings[0][0].clone();
    let from_notes = h.confirm(0, 0, &tents("amber"));
    let from_line = h.keep_line(0, 0);
    h.tick(&h.question(0, 0, &gate("amber")));
    h.tick(&h.commitment(&from_notes, Some(0)));
    h.tick(&h.commitment(&from_line, Some(0)));
    let rows = [gate("amber"), tents("amber"), ropes("amber")];
    let list = h.stored();

    h.store
        .rename(&first, "Harbour Fair planning, opening")
        .unwrap();
    h.store.set_archived(&first, true).unwrap();
    h.store.create_folder("Fairs").unwrap();
    h.store.set_folder(&first, Some("Fairs")).unwrap();
    // Another meeting of the series is unlinked: only its own meeting matters.
    h.store
        .unlink_meeting_from_series(&h.series[0], &h.meetings[0][2])
        .unwrap();
    // The mark is removed from the line: the commitment stays, and so does
    // its choice.
    let revision = h.store.open_meeting(&first).unwrap().revision;
    h.store.set_line_mark(&first, revision, 0, false).unwrap();
    // A later part of the same meeting is saved: its notes are the same.
    let mut later = h.store.open_meeting(&first).unwrap().content;
    later
        .transcript
        .push(line(60_000, "A later fictional line.".into(), false));
    h.store.update(&first, later).unwrap();

    for store in [&h.store, &h.folder.store()] {
        let listing = store.list_next_call().unwrap();
        assert_eq!(shown(&listing), rows);
        assert_eq!(listing.gone, NONE_GONE);
        // The row carries the title as it is now.
        let NextCallRow::Question { meeting_title, .. } = &listing.rows[0] else {
            panic!("a question first");
        };
        assert_eq!(meeting_title, "Harbour Fair planning, opening");
        let read = store.read_series_loose_ends(&h.series[0]).unwrap();
        assert_eq!(read.chosen.questions.len(), 1);
        assert_eq!(read.chosen.commitments.len(), 2);
    }
    assert_eq!(h.stored(), list);
}

#[test]
fn a_choice_changed_by_hand_to_another_series_meeting_leads_to_no_row() {
    let h = harbour("other-series");
    h.tick(&h.question(0, 0, &gate("amber")));
    let theirs = h.confirm(1, 0, &tents("delta"));
    h.tick(&h.commitment(&theirs, Some(1)));
    // The question now names a meeting of the other series, which has an
    // open question on the same line, and the commitment names a series that
    // does not hold its meeting.
    let mut list = h.stored();
    list[0]["meetingId"] = json!(h.meetings[1][0]);
    list[1]["seriesId"] = json!(h.series[0]);
    h.store_list(list.clone());

    for store in [&h.store, &h.folder.store()] {
        let listing = store.list_next_call().unwrap();
        assert!(listing.rows.is_empty(), "{:?}", listing.rows);
        // Dropped at the read: not counted as something that left.
        assert_eq!(listing.gone, NONE_GONE);
        for which in [0, 1] {
            let read = store.read_series_loose_ends(&h.series[which]).unwrap();
            assert_eq!(read.chosen, SeriesChosen::default());
            // The page's commitments are its own meetings' and no others.
            for record in &read.commitments {
                assert!(h.meetings[which].contains(&record.id.meeting_id));
            }
        }
        assert_eq!(store.clear_next_call(true).unwrap().removed, 0);
    }
    assert_eq!(h.read(0).commitments.len(), 0);
    assert_eq!(h.read(1).commitments.len(), 1);
    // Nothing was repaired by reading, and the next write of the list leaves
    // them out.
    assert_eq!(h.stored(), list);
    h.store.create_folder("Fairs").unwrap();
    assert!(!h.index().contains("nextCall"));
}

#[test]
fn a_changed_source_gives_no_row_and_the_file_never_held_the_words() {
    let h = harbour("old-words");
    let from_notes = h.confirm(0, 1, &tents("birch"));
    let closed = h.confirm(0, 2, &lamps("cedar"));
    let from_line = h.keep_line(0, 2);
    h.tick(&h.question(0, 0, &gate("amber")));
    h.tick(&h.commitment(&from_notes, Some(0)));
    h.tick(&h.commitment(&closed, None));
    h.tick(&h.commitment(&from_line, Some(0)));
    assert_eq!(h.listing().rows.len(), 4);
    let index = h.index();
    for held in ["gate", "tents", "lamps", "ropes", "Mira", "Odo"] {
        assert!(!index.contains(held), "{held} is in the index");
    }

    // The question's notes are replaced, the action line behind a commitment
    // is reworded, the marked line changes, and a commitment is closed.
    h.edit(&h.meetings[0][0], "Only a recap of the amber week.");
    h.edit(
        &h.meetings[0][1],
        &notes("birch").replace("books the birch tents", "hires the birch tents"),
    );
    let third = &h.meetings[0][2];
    let mut later = h.store.open_meeting(third).unwrap().content;
    later.transcript[0].text = "I will bring the cedar chains on Tuesday.".into();
    h.store.update(third, later).unwrap();
    h.close(&closed);

    for store in [&h.store, &h.folder.store()] {
        let listing = store.list_next_call().unwrap();
        assert!(listing.rows.is_empty(), "{:?}", shown(&listing));
        assert_eq!(listing.gone, gone(2, 1, 1));
        let read = store.read_series_loose_ends(&h.series[0]).unwrap();
        assert_eq!(read.chosen, SeriesChosen::default());
        assert!(read.commitments.is_empty());
        let answers = serde_json::to_string(&(&listing, &read.commitments, &read.chosen)).unwrap();
        for old in ["gate", "tents", "lamps", "ropes"] {
            assert!(!answers.contains(old), "{old} is still shown");
        }
    }

    // Putting the notes back does not bring the tick back: the revision of
    // the notes does not go back.
    h.edit(&h.meetings[0][0], &notes("amber"));
    assert!(h.listing().rows.is_empty());
    assert!(h.read(0).chosen.questions.is_empty());
}

#[test]
fn another_question_on_the_same_line_is_not_ticked() {
    let h = harbour("same-line");
    let first = &h.meetings[0][0];
    h.tick(&h.question(0, 0, &gate("amber")));
    // Line 2 now holds another open question.
    let replaced = notes("amber").replace(&gate("amber"), "Who locks the boathouse?");
    h.edit(first, &replaced);
    let read = h.read(0);
    let entry = read.meetings.iter().find(|m| &m.meeting_id == first);
    let at_line_2 = &entry.unwrap().items[0];
    assert_eq!(
        (at_line_2.section, at_line_2.citation.line_number),
        (LooseEndSection::OpenQuestions, 2)
    );
    assert!(read.chosen.questions.is_empty());
    let listing = h.listing();
    assert!(listing.rows.is_empty(), "{:?}", shown(&listing));
    assert_eq!(listing.gone, gone(1, 0, 0));

    // Ticked again from the page as it reads now, it takes the old one's
    // place.
    h.tick(&h.question(0, 0, "Who locks the boathouse?"));
    assert_eq!(h.stored().as_array().unwrap().len(), 1);
    assert_eq!(shown(&h.listing()), ["Who locks the boathouse?"]);
    assert_eq!(h.listing().gone, NONE_GONE);
    assert_eq!(h.read(0).chosen.questions.len(), 1);
}

#[test]
fn the_file_holds_ids_and_numbers_for_each_choice_and_nothing_else() {
    let Seven { harbour: h, .. } = seven("ids-only");
    let outside = h.confirm(1, 2, &lamps("flint"));
    h.tick(&h.commitment(&outside, None));
    let list = h.stored();
    let entries = list.as_array().unwrap();
    assert_eq!(entries.len(), 8);
    let id = |value: &Value| valid_id(value.as_str().unwrap());
    for (at, entry) in entries.iter().enumerate() {
        let fields: Vec<&str> = entry
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        match entry["kind"].as_str().unwrap() {
            "question" => {
                assert_eq!(
                    fields,
                    [
                        "kind",
                        "lineNumber",
                        "meetingId",
                        "notesRevision",
                        "seriesId"
                    ]
                );
                assert!(entry["lineNumber"].is_u64());
            }
            "commitment" if at == 7 => {
                // Ticked outside any series: it names none.
                assert_eq!(fields, ["actionId", "kind", "meetingId", "notesRevision"]);
            }
            "commitment" => {
                assert_eq!(
                    fields,
                    ["actionId", "kind", "meetingId", "notesRevision", "seriesId"]
                );
                assert!(id(&entry["actionId"]));
            }
            other => panic!("{other}"),
        }
        assert!(id(&entry["meetingId"]) && entry["notesRevision"].is_u64());
        assert!(entry.get("seriesId").is_none_or(id));
    }
    // One made from a marked line has no notes.
    assert_eq!(entries[2]["notesRevision"], json!(0));
    let text = list.to_string();
    for word in WORDS.iter().flatten().chain(&NAMES) {
        assert!(!text.contains(word), "{word} is stored");
    }
}

#[test]
fn unlinking_dissolving_and_deleting_take_the_choices_and_leave_the_others() {
    // Unlink: what was ticked under that link goes; a commitment ticked
    // outside any series stays chosen.
    let h = harbour("unlink");
    let under = h.confirm(0, 0, &tents("amber"));
    let outside = h.confirm(0, 0, &lamps("amber"));
    h.tick(&h.question(0, 0, &gate("amber")));
    h.tick(&h.commitment(&under, Some(0)));
    h.tick(&h.commitment(&outside, None));
    h.tick(&h.question(0, 1, &gate("birch")));
    h.tick(&h.question(1, 0, &gate("delta")));
    let first = h.meetings[0][0].clone();
    let files = h.files_but_the_index();
    h.store
        .unlink_meeting_from_series(&h.series[0], &first)
        .unwrap();
    let left = [lamps("amber"), gate("birch"), gate("delta")];
    assert_eq!(shown(&h.listing()), left);
    assert_eq!(h.listing().gone, NONE_GONE);
    assert_eq!(h.stored().as_array().unwrap().len(), 3);
    assert_eq!(h.stored()[0].get("seriesId"), None);
    // The meeting was not changed.
    assert_eq!(h.files_but_the_index(), files);
    // Linked again, nothing comes back.
    let again = h.store.open_meeting(&first).unwrap();
    let member = MeetingRef {
        id: again.id,
        revision: again.revision,
    };
    let add = |series: &str| {
        h.store
            .add_meetings_to_series(series, std::slice::from_ref(&member))
    };
    add(&h.series[0]).unwrap();
    assert_eq!(shown(&h.listing()), left);
    assert_eq!(h.read(0).chosen.questions.len(), 1);
    // Unlinked from one series and linked into another: not chosen there.
    h.store
        .unlink_meeting_from_series(&h.series[0], &first)
        .unwrap();
    add(&h.series[1]).unwrap();
    assert_eq!(h.read(1).chosen.questions.len(), 1);
    assert_eq!(
        h.read(1).chosen.commitments,
        std::slice::from_ref(&outside.id)
    );

    // Dissolve: every choice that names the series goes in that write.
    assert_eq!(
        h.store
            .unlink_meeting_from_series(&h.series[0], &h.meetings[0][1]),
        Ok(None)
    );
    assert_eq!(shown(&h.listing()), [lamps("amber"), gate("delta")]);
    assert!(!h.index().contains(&h.series[0]));
    assert_eq!(h.stored().as_array().unwrap().len(), 2);
    // Deleting its meeting takes the one ticked outside a series too.
    h.store.delete(&first).unwrap();
    assert_eq!(shown(&h.listing()), [gate("delta")]);
    assert!(!h.index().contains(&first));

    // Delete: the meeting's choices go, another meeting's stay.
    let h = harbour("delete");
    let theirs = h.confirm(1, 0, &tents("delta"));
    h.tick(&h.question(0, 0, &gate("amber")));
    h.tick(&h.commitment(&h.keep_line(0, 0), None));
    h.tick(&h.question(0, 1, &gate("birch")));
    h.tick(&h.question(0, 2, &gate("cedar")));
    h.tick(&h.commitment(&theirs, None));
    h.store.delete(&h.meetings[0][0]).unwrap();
    let left = [gate("birch"), gate("cedar"), tents("delta")];
    assert_eq!(shown(&h.listing()), left);
    assert!(!h.index().contains(&h.meetings[0][0]));
    // A deletion that leaves one meeting dissolves the series: the choice of
    // the meeting that is still there goes with the link it was ticked under.
    h.store.delete(&h.meetings[0][1]).unwrap();
    assert_eq!(shown(&h.listing()), [tents("delta")]);
    assert_eq!(h.stored().as_array().unwrap().len(), 1);
    for gone in [&h.meetings[0][1], &h.series[0]] {
        assert!(!h.index().contains(gone));
    }
    // After a restart it is the same.
    let reopened = h.folder.store();
    assert_eq!(shown(&reopened.list_next_call().unwrap()), [tents("delta")]);

    // A meeting whose file is missing at launch: the repair that drops it
    // from its series drops its choices in the same write.
    let h = harbour("missing-file");
    h.tick(&h.question(0, 0, &gate("amber")));
    h.tick(&h.commitment(&h.keep_line(0, 0), None));
    h.tick(&h.question(0, 1, &gate("birch")));
    fs::remove_dir_all(h.folder.root().join(&h.meetings[0][0])).unwrap();
    let reopened = h.folder.store();
    // The one ticked outside any series is no part of that repair. It stays
    // and is counted, before and after any read that repairs a series.
    assert_eq!(h.stored().as_array().unwrap().len(), 2);
    assert_eq!(h.stored()[0]["kind"], json!("commitment"));
    let missing = NextCallGone {
        unavailable: 1,
        ..Default::default()
    };
    for _ in 0..2 {
        let listing = reopened.list_next_call().unwrap();
        assert_eq!(shown(&listing), [gate("birch")]);
        assert_eq!(listing.gone, missing);
        reopened.list_series().unwrap();
        reopened.read_series_loose_ends(&h.series[0]).unwrap();
        reopened.create_folder("Fairs").ok();
    }
    assert_eq!(h.stored().as_array().unwrap().len(), 2);
    // Its file is gone, so the clear of what has no row takes it.
    let cleared = reopened.clear_next_call(true).unwrap();
    assert_eq!((cleared.removed, cleared.gone), (1, missing));
    assert_eq!(shown(&reopened.list_next_call().unwrap()), [gate("birch")]);

    // Delete all meetings: the list goes with the folder.
    let Seven { harbour: h, .. } = seven("delete-all");
    h.store.delete_all().unwrap();
    assert!(!h.folder.root().join(INDEX).exists());
    for store in [&h.store, &h.folder.store()] {
        let listing = store.list_next_call().unwrap();
        assert!(listing.rows.is_empty());
        assert_eq!(listing.gone, NONE_GONE);
    }
}

#[test]
fn an_interrupted_deletion_never_serves_the_choice_and_launch_removes_it() {
    let h = harbour("interrupted");
    let first = h.meetings[0][0].clone();
    h.tick(&h.question(0, 0, &gate("amber")));
    h.tick(&h.commitment(&h.keep_line(0, 0), None));
    h.tick(&h.question(0, 1, &gate("birch")));
    // The meeting goes, and the index that names it stays behind.
    h.store.fail_next_index_commit_for_test();
    h.store.delete(&first).unwrap();
    assert_eq!(h.stored().as_array().unwrap().len(), 3);
    let listing = h.listing();
    assert_eq!(shown(&listing), [gate("birch")]);
    assert_eq!(listing.gone, NONE_GONE);
    assert_eq!(h.store.clear_next_call(true).unwrap().removed, 0);
    assert_eq!(h.stored().as_array().unwrap().len(), 3);

    let reopened = h.folder.store();
    assert!(!h.index().contains(&first));
    assert_eq!(h.stored().as_array().unwrap().len(), 1);
    assert_eq!(shown(&reopened.list_next_call().unwrap()), [gate("birch")]);
}

#[test]
fn a_damaged_list_or_entry_drops_only_itself_and_meetings_still_open() {
    let h = harbour("damaged");
    let record = h.confirm(0, 1, &tents("birch"));
    h.tick(&h.question(0, 0, &gate("amber")));
    h.tick(&h.commitment(&record, Some(0)));
    let good = h.stored();
    for damaged in [
        json!(null),
        json!("none"),
        json!(7),
        json!({ "kind": "question" }),
        json!([null, 3, [], {}, "x", { "kind": "mark" }]),
    ] {
        h.store_list(damaged.clone());
        // It opens on a disk that cannot be written, and nothing is repaired.
        h.store.fail_next_index_commit_for_test();
        let listing = h.listing();
        assert!(listing.rows.is_empty(), "{damaged}");
        assert_eq!(listing.gone, NONE_GONE);
        assert_eq!(h.store.list(None).meetings.len(), 6, "{damaged}");
        assert_eq!(h.read(0).meetings.len(), 3);
        assert_eq!(h.stored(), damaged);
        let reopened = h.folder.store();
        assert_eq!(reopened.list(None).meetings.len(), 6, "{damaged}");
        assert_eq!(reopened.list_series().unwrap().series.len(), 2);
    }

    // One damaged entry beside two good ones.
    let with = |of: usize, pointer: &str, value: Value| {
        let mut bad = good[of].clone();
        *bad.pointer_mut(pointer).unwrap() = value;
        bad
    };
    let mut without = good[0].clone();
    without.as_object_mut().unwrap().remove("meetingId");
    for bad in [
        with(0, "/kind", json!("mark")),
        with(0, "/seriesId", json!("not an id")),
        with(0, "/seriesId", json!(null)),
        with(0, "/notesRevision", json!(0)),
        with(0, "/notesRevision", json!("1")),
        with(0, "/lineNumber", json!(0)),
        with(0, "/lineNumber", json!(-2)),
        with(0, "/lineNumber", json!(1e300)),
        with(1, "/actionId", json!("Mira books the birch tents.")),
        with(1, "/seriesId", json!(5)),
        with(1, "/meetingId", json!("c".repeat(31))),
        without,
        // The same choice twice is one.
        good[0].clone(),
        good[1].clone(),
    ] {
        h.store_list(json!([good[0], good[1], bad]));
        let listing = h.listing();
        assert_eq!(shown(&listing), [gate("amber"), tents("birch")], "{bad}");
        assert_eq!(listing.gone, NONE_GONE, "{bad}");
        assert_eq!(h.store.list(None).meetings.len(), 6);
    }

    // More than the limit: the first fifty are read.
    let many: Vec<Value> = (0..MAX_NEXT_CALL + 10)
        .map(|n| with(1, "/actionId", json!(format!("{n:032x}"))))
        .collect();
    h.store_list(json!(many));
    assert_eq!(h.listing().gone.removed, MAX_NEXT_CALL);

    // The cleanup at launch reads the list of meetings by itself. A damaged
    // list must not stop it: the deleted meeting leaves the index.
    for damaged in [
        json!({ "a": 1 }),
        json!([7, good[0], { "kind": "question", "meetingId": 3 }]),
    ] {
        let h = harbour("damaged-launch");
        let first = h.meetings[0][0].clone();
        h.tick(&h.question(0, 1, &gate("birch")));
        h.store.fail_next_index_commit_for_test();
        h.store.delete(&first).unwrap();
        assert!(h.index().contains(&first));
        h.store_list(damaged.clone());
        let reopened = h.folder.store();
        assert!(!h.index().contains(&first), "{damaged}");
        assert_eq!(reopened.list(None).meetings.len(), 5);
        assert!(reopened.list_next_call().unwrap().rows.is_empty());
    }
}

#[test]
fn an_index_from_before_choices_opens_and_unrelated_writes_keep_the_list() {
    let Seven {
        harbour: h,
        tents: tents_1,
        ..
    } = seven("upgrade");
    let list = h.stored();
    let rows = shown(&h.listing());
    // Every other kind of write of the list of meetings.
    h.store.create_folder("Fairs").unwrap();
    h.store
        .set_folder(&h.meetings[0][0], Some("Fairs"))
        .unwrap();
    h.store.rename(&h.meetings[1][2], "Renamed").unwrap();
    h.store.set_archived(&h.meetings[0][1], true).unwrap();
    let mut extra = content(1_799_000_000_000, "Fictional transcript.");
    extra.meeting_notes = Some(notes("gorse"));
    let extra = h.store.keep("Boat repairs", extra).unwrap();
    let sides = [
        h.item(0, 0, &gate("amber")).citation,
        h.item(0, 1, &gate("birch")).citation,
    ];
    h.store.add_series_change(&h.series[0], &sides).unwrap();
    h.confirm(1, 2, &tents("flint"));
    h.store.delete(&extra.id).unwrap();
    assert_eq!(h.stored(), list);
    let reopened = h.folder.store();
    assert_eq!(shown(&reopened.list_next_call().unwrap()), rows);
    assert!(h.read(0).chosen.commitments.contains(&tents_1.id));

    // A file written before choices existed has no such field and opens.
    let mut index: Value = serde_json::from_str(&h.index()).unwrap();
    index.as_object_mut().unwrap().remove("nextCall");
    fs::write(h.folder.root().join(INDEX), index.to_string()).unwrap();
    let older = h.folder.store();
    assert_eq!(older.list(None).meetings.len(), 6);
    let listing = older.list_next_call().unwrap();
    assert!(listing.rows.is_empty());
    assert_eq!(
        older.read_series_loose_ends(&h.series[0]).unwrap().chosen,
        SeriesChosen::default()
    );
    // The format versions are what they were.
    assert_eq!(index["version"], json!(super::super::VERSION));
    assert_eq!(index["seriesVersion"], json!(super::super::SERIES_VERSION));
}

#[test]
fn ticking_changes_no_meeting_file_and_no_revision() {
    let h = harbour("no-revision");
    let from_notes = h.confirm(0, 1, &tents("birch"));
    let closed = h.confirm(0, 1, &lamps("birch"));
    let from_line = h.keep_line(0, 2);
    let files = h.files_but_the_index();
    let revisions = |h: &Harbour| -> Vec<u64> {
        let listed = h.store.list(None).meetings;
        listed.iter().map(|meeting| meeting.revision).collect()
    };
    let before = revisions(&h);
    let deletions = h.store.deletion_counter();

    let question = h.question(0, 0, &gate("amber"));
    h.tick(&question);
    h.tick(&h.commitment(&from_notes, Some(0)));
    h.tick(&h.commitment(&closed, None));
    h.tick(&h.commitment(&from_line, None));
    h.listing();
    h.read(0);
    h.store.set_next_call_choice(&question, false).unwrap();
    assert_eq!(h.files_but_the_index(), files);
    h.close(&closed);
    let files = h.files_but_the_index();
    assert_eq!(h.store.clear_next_call(true).unwrap().removed, 1);
    assert_eq!(h.store.clear_next_call(false).unwrap().removed, 2);

    assert_eq!(h.files_but_the_index(), files);
    let mut after = revisions(&h);
    // Closing the commitment was the only change to a meeting.
    let closed_at = h
        .store
        .list(None)
        .meetings
        .iter()
        .position(|m| m.id == h.meetings[0][1]);
    after[closed_at.unwrap()] -= 1;
    assert_eq!(after, before);
    assert_eq!(h.store.deletion_counter(), deletions);
}

#[test]
fn a_tick_is_refused_unless_the_row_is_there_as_the_page_read_it() {
    let h = harbour("refused");
    let record = h.confirm(0, 1, &tents("birch"));
    let closed = h.confirm(0, 1, &lamps("birch"));
    h.close(&closed);
    let reworded = h.confirm(0, 2, &tents("cedar"));
    h.edit(
        &h.meetings[0][2],
        &notes("cedar").replace("books the cedar tents", "hires the cedar tents"),
    );
    h.tick(&h.question(0, 1, &gate("birch")));
    let before = h.index();
    let refused = |choice: &NextCallChoice, why: &str| {
        let answer = h.store.set_next_call_choice(choice, true);
        assert_eq!(answer, Err(Error::NextCallStale), "{why}");
        assert_eq!(h.index(), before, "{why}");
    };
    let good = h.question(0, 0, &gate("amber"));
    let NextCallChoice::Question {
        series_id,
        meeting_id,
        meeting_revision,
        line_number,
    } = good.clone()
    else {
        unreachable!()
    };
    let question = |series_id: &str, meeting_id: &str, meeting_revision, line_number| {
        NextCallChoice::Question {
            series_id: series_id.into(),
            meeting_id: meeting_id.into(),
            meeting_revision,
            line_number,
        }
    };
    refused(
        &question(&series_id, &meeting_id, meeting_revision + 1, line_number),
        "a revision the page did not read",
    );
    refused(
        &question(&series_id, &meeting_id, meeting_revision, 6),
        "an action item is not an open question",
    );
    refused(
        &question(&series_id, &meeting_id, meeting_revision, 4),
        "an empty line",
    );
    refused(
        &question(&series_id, &meeting_id, meeting_revision, 0),
        "no line",
    );
    refused(
        &question(&h.series[1], &meeting_id, meeting_revision, line_number),
        "a meeting outside the series",
    );
    refused(
        &question(&"0".repeat(32), &meeting_id, meeting_revision, line_number),
        "a series that is not there",
    );
    refused(
        &question(&series_id, "not an id", meeting_revision, line_number),
        "no meeting",
    );
    refused(&h.commitment(&closed, None), "a closed commitment");
    refused(&h.commitment(&reworded, None), "its notes changed");
    refused(
        &h.commitment(&record, Some(1)),
        "a commitment of a meeting outside the series",
    );
    let mut unknown = record.clone();
    unknown.id.action_id = "0".repeat(32);
    refused(
        &h.commitment(&unknown, None),
        "a commitment that is not there",
    );
    let mut as_line = record.clone();
    as_line.id.notes_revision = 0;
    refused(&h.commitment(&as_line, None), "not one made from a line");

    // The page read the meeting before it changed.
    h.store.rename(&meeting_id, "Renamed").unwrap();
    assert_eq!(
        h.store.set_next_call_choice(&good, true),
        Err(Error::NextCallStale)
    );
    h.tick(&h.question(0, 0, &gate("amber")));

    // A failed write leaves the list as it was.
    let before = h.index();
    h.store.fail_next_index_commit_for_test();
    assert_eq!(
        h.store
            .set_next_call_choice(&h.commitment(&record, None), true),
        Err(Error::NextCallWrite)
    );
    assert_eq!(h.index(), before);
    assert_eq!(h.listing().rows.len(), 2);
    for refusal in [
        Error::NextCallStale,
        Error::NextCallFull,
        Error::NextCallWrite,
    ] {
        for held in ["Harbour", "gate", "tents"] {
            assert!(!refusal.message().contains(held));
        }
    }
}

#[test]
fn the_list_stops_at_fifty_choices() {
    let h = harbour("full");
    let record = h.confirm(0, 1, &tents("birch"));
    h.tick(&h.commitment(&record, None));
    let one = h.stored()[0].clone();
    // Fifty stored, of which forty-nine lead to no row.
    let mut many: Vec<Value> = (1..MAX_NEXT_CALL)
        .map(|n| {
            let mut entry = one.clone();
            entry["actionId"] = json!(format!("{n:032x}"));
            entry
        })
        .collect();
    many.push(one);
    h.store_list(json!(many));
    let before = h.index();
    let question = h.question(0, 0, &gate("amber"));
    assert_eq!(
        h.store.set_next_call_choice(&question, true),
        Err(Error::NextCallFull)
    );
    assert_eq!(h.index(), before);
    // One that is already there is not a fifty-first.
    let again = h.commitment(&record, Some(0));
    assert_eq!(h.store.set_next_call_choice(&again, true), Ok(false));
    // Unticking makes room.
    assert_eq!(h.store.set_next_call_choice(&again, false), Ok(true));
    h.tick(&question);
    assert_eq!(h.stored().as_array().unwrap().len(), MAX_NEXT_CALL);
}

#[test]
fn a_stale_copy_of_the_app_changes_no_choice() {
    let h = harbour("stale-copy");
    let record = h.confirm(0, 1, &tents("birch"));
    let kept = h.question(0, 0, &gate("amber"));
    h.tick(&kept);
    let other = h.commitment(&record, None);
    let sibling = h.store.keep("Boat repairs", content(1, "Hi.")).unwrap();
    h.store.delete(&sibling.id).unwrap();
    // A second copy of the app opens and replaces a damaged deletion record.
    let root = h.folder.root();
    let journal = root.with_file_name(format!(
        "{}.deletions",
        root.file_name().unwrap().to_str().unwrap()
    ));
    fs::write(journal.join("ids.json"), b"{").unwrap();
    let second = h.folder.store();
    second.keep("Boat repairs", content(1, "Hi.")).unwrap();

    let before = h.index();
    let stale = Err(Error::ChangeCopyStale);
    assert_eq!(h.store.set_next_call_choice(&other, true), stale);
    assert_eq!(h.store.set_next_call_choice(&kept, false), stale);
    assert_eq!(h.store.clear_next_call(false), Err(Error::ChangeCopyStale));
    assert_eq!(h.store.clear_next_call(true), Err(Error::ChangeCopyStale));
    assert_eq!(h.index(), before);
    assert_eq!(second.set_next_call_choice(&other, true), Ok(true));
    assert_eq!(second.clear_next_call(false).unwrap().removed, 2);
}

#[test]
fn a_choice_changes_nothing_a_meeting_sends_exports_or_recovers() {
    let h = harbour("leak");
    let record = h.confirm(0, 1, &tents("birch"));
    let from_line = h.keep_line(0, 2);
    let recovery = Recovery {
        title: Some("Harbour Fair planning, week 4".into()),
        kept_id: None,
        content: content(1_799_000_000_000, "A fictional line of the next call."),
        recording: None,
    };
    h.store.write_recovery(&recovery).unwrap();
    // Ask, selected lines, notes requests, exports and prior context are all
    // built from a meeting as it is opened.
    let out = |h: &Harbour| {
        let meetings: Vec<_> = h
            .meetings
            .iter()
            .flatten()
            .map(|id| {
                let meeting = h.store.open_meeting(id).unwrap();
                let markdown = meeting.markdown();
                let prior = meeting.context_item().map(|item| item.excerpt);
                (meeting, markdown, prior)
            })
            .collect();
        let offered: Vec<_> = HistorySource::read(&h.store)
            .unwrap()
            .summaries()
            .into_iter()
            .map(|summary| (summary.title, summary.preview))
            .collect();
        (meetings, offered, h.store.read_recovery())
    };
    let before = out(&h);
    let files = h.files_but_the_index();
    let series = serde_json::to_string(&h.store.list_series().unwrap()).unwrap();

    h.tick(&h.question(0, 0, &gate("amber")));
    h.tick(&h.commitment(&record, Some(0)));
    h.tick(&h.commitment(&from_line, None));
    assert_eq!(h.listing().rows.len(), 3);

    assert!(out(&h) == before);
    assert_eq!(h.files_but_the_index(), files);
    // The copy of the running session holds the same with choices.
    h.store.write_recovery(&recovery).unwrap();
    assert!(out(&h) == before);
    let copy = fs::read_to_string(h.folder.root().join(super::super::RECOVERY)).unwrap();
    for id in h.series.iter().chain(h.meetings.iter().flatten()) {
        assert!(!copy.contains(id));
    }
    // What a command returns about a series holds no stored choice.
    assert_eq!(
        serde_json::to_string(&h.store.list_series().unwrap()).unwrap(),
        series
    );
    assert!(!series.contains("nextCall"));
    let companion = include_str!("../../capabilities/cue.json");
    assert!(!companion.contains("next-call"));
}

#[test]
fn a_choice_that_leads_to_no_row_is_counted_until_it_is_cleared_and_not_after() {
    let h = harbour("told-once");
    let closed = h.confirm(0, 1, &tents("birch"));
    let stays = h.confirm(0, 2, &tents("cedar"));
    h.tick(&h.question(0, 0, &gate("amber")));
    h.tick(&h.commitment(&closed, Some(0)));
    h.tick(&h.commitment(&stays, None));
    h.edit(&h.meetings[0][0], "Only a recap.");
    h.close(&closed);

    // Counted on every read, also by a copy opened later.
    for store in [&h.store, &h.store, &h.folder.store()] {
        let listing = store.list_next_call().unwrap();
        assert_eq!(shown(&listing), [tents("cedar")]);
        assert_eq!(listing.gone, gone(1, 0, 1));
    }
    assert_eq!(h.stored().as_array().unwrap().len(), 3);

    let cleared = h.store.clear_next_call(true).unwrap();
    assert_eq!((cleared.removed, cleared.gone), (2, gone(1, 0, 1)));
    for store in [&h.store, &h.folder.store()] {
        let listing = store.list_next_call().unwrap();
        // The row that still has its source stays.
        assert_eq!(shown(&listing), [tents("cedar")]);
        assert_eq!(listing.gone, NONE_GONE);
    }
    assert_eq!(h.stored().as_array().unwrap().len(), 1);
    assert_eq!(
        h.store.clear_next_call(true),
        Ok(NextCallCleared::default())
    );

    // A meeting that cannot be read, and a commitment removed from its
    // meeting, are counted too.
    h.tick(&h.question(0, 1, &gate("birch")));
    let third = h.store.open_meeting(&h.meetings[0][2]).unwrap();
    h.store
        .remove_commitment(&stays.id, third.revision)
        .unwrap();
    let second = h.folder.root().join(&h.meetings[0][1]).join(MEETING);
    let readable = fs::read(&second).unwrap();
    fs::write(&second, b"{").unwrap();
    let listing = h.listing();
    assert!(listing.rows.is_empty());
    let expected = NextCallGone {
        removed: 1,
        unavailable: 1,
        ..Default::default()
    };
    assert_eq!(listing.gone, expected);
    // The removed commitment goes. The meeting that cannot be read now has
    // its file, so its tick stays and is still counted.
    let cleared = h.store.clear_next_call(true).unwrap();
    let removed = NextCallGone {
        removed: 1,
        ..Default::default()
    };
    assert_eq!((cleared.removed, cleared.gone), (1, removed));
    let unavailable = NextCallGone {
        unavailable: 1,
        ..Default::default()
    };
    assert_eq!(h.listing().gone, unavailable);
    assert_eq!(h.store.clear_next_call(true).unwrap().removed, 0);
    // When the file reads again the tick is there.
    fs::write(&second, readable).unwrap();
    assert_eq!(shown(&h.listing()), [gate("birch")]);
    assert_eq!(h.listing().gone, NONE_GONE);
    assert_eq!(h.read(0).chosen.questions.len(), 1);
}

#[test]
fn a_tick_of_a_meeting_saved_by_a_newer_build_waits_for_it_to_read_again() {
    let h = harbour("newer-file");
    let first = h.folder.root().join(&h.meetings[0][0]).join(MEETING);
    let record = h.confirm(0, 0, &tents("amber"));
    h.tick(&h.question(0, 0, &gate("amber")));
    h.tick(&h.commitment(&record, None));
    let readable = fs::read_to_string(&first).unwrap();
    let mut newer: Value = serde_json::from_str(&readable).unwrap();
    newer["version"] = json!(newer["version"].as_u64().unwrap() + 1);
    fs::write(&first, newer.to_string()).unwrap();

    let unavailable = NextCallGone {
        unavailable: 2,
        ..Default::default()
    };
    for store in [&h.store, &h.folder.store()] {
        assert!(store.list_next_call().unwrap().rows.is_empty());
        assert_eq!(store.list_next_call().unwrap().gone, unavailable);
        assert_eq!(store.clear_next_call(true), Ok(NextCallCleared::default()));
    }
    fs::write(&first, &readable).unwrap();
    assert_eq!(shown(&h.listing()), [gate("amber"), tents("amber")]);

    // Only the full clear ends a tick whose meeting cannot be read.
    fs::write(&first, newer.to_string()).unwrap();
    assert_eq!(h.store.clear_next_call(false).unwrap().removed, 2);
    fs::write(&first, readable).unwrap();
    assert!(h.listing().rows.is_empty());
}

#[test]
fn a_question_ticked_on_one_series_page_is_not_ticked_on_another() {
    let h = harbour("two-series");
    let first = h.meetings[0][0].clone();
    // The meeting is linked in both series.
    let meeting = h.store.open_meeting(&first).unwrap();
    let member = MeetingRef {
        id: meeting.id,
        revision: meeting.revision,
    };
    h.store
        .add_meetings_to_series(&h.series[1], std::slice::from_ref(&member))
        .unwrap();
    let record = h.confirm(0, 0, &tents("amber"));
    h.tick(&h.question(0, 0, &gate("amber")));
    h.tick(&h.commitment(&record, Some(0)));

    for store in [&h.store, &h.folder.store()] {
        let here = store.read_series_loose_ends(&h.series[0]).unwrap();
        assert_eq!(here.chosen.questions.len(), 1);
        let there = store.read_series_loose_ends(&h.series[1]).unwrap();
        // The other page shows the same open question, unticked.
        let entry = there.meetings.iter().find(|m| m.meeting_id == first);
        assert!(entry.unwrap().items.iter().any(|i| i.text == gate("amber")));
        assert!(there.chosen.questions.is_empty());
        // A commitment is one commitment: ticked wherever it is listed.
        assert_eq!(there.chosen.commitments, std::slice::from_ref(&record.id));
        assert_eq!(here.chosen.commitments, there.chosen.commitments);
    }

    // Ticked there too, it is a second choice, and each names its series.
    let cited = h.item(0, 0, &gate("amber")).citation;
    h.tick(&NextCallChoice::Question {
        series_id: h.series[1].clone(),
        meeting_id: cited.meeting_id,
        meeting_revision: cited.revision,
        line_number: cited.line_number,
    });
    assert_eq!(h.read(1).chosen.questions.len(), 1);
    let names: Vec<String> = h
        .listing()
        .rows
        .iter()
        .filter_map(|row| match row {
            NextCallRow::Question { series_name, .. } => Some(series_name.clone()),
            NextCallRow::Commitment { .. } => None,
        })
        .collect();
    assert_eq!(names, NAMES);
}

#[test]
fn a_commitment_of_a_meeting_the_list_does_not_name_cannot_be_ticked() {
    let h = harbour("unlisted");
    let first = h.meetings[0][0].clone();
    let record = h.confirm(0, 0, &tents("amber"));
    // The meeting's file is in place and the list does not name it, as
    // after a save that was interrupted before the list was written.
    let mut index: Value = serde_json::from_str(&h.index()).unwrap();
    let listed = index["meetings"].as_array_mut().unwrap();
    listed.retain(|entry| entry["id"] != json!(first));
    fs::write(h.folder.root().join(INDEX), index.to_string()).unwrap();
    assert!(h.folder.root().join(&first).join(MEETING).exists());
    assert_eq!(h.store.list(None).meetings.len(), 5);

    let before = h.index();
    let choice = h.commitment(&record, None);
    assert_eq!(
        h.store.set_next_call_choice(&choice, true),
        Err(Error::NextCallStale)
    );
    assert_eq!(h.index(), before);
}
