//! All content is fictional; every store is a temporary folder.

use super::*;
use crate::meeting_history::{
    tests::{content, Folder},
    CommitmentCorrection, CommitmentSourceRef, CommitmentStatus, ConfirmCommitmentInput, Meeting,
    MeetingRef, SeriesLooseEnds, UpdateCommitmentInput, INDEX, MEETING,
};
use serde_json::json;
use std::fs;

const WEEK_1: &str = "## Decisions\n- Hold the fair in Alder Hall.\n- Open the doors at six.\n\n## Action items\n- Rowan books the lanterns.\n";
const WEEK_3: &str = "## Decisions\n- Hold the fair in the Quayside Rooms.\n\n## Open questions\n- Who collects the stage keys?\n";
const ALDER: &str = "Hold the fair in Alder Hall.";
const QUAYSIDE: &str = "Hold the fair in the Quayside Rooms.";

struct Fair {
    folder: Folder,
    store: Store,
    series: String,
    week_1: String,
    week_3: String,
}

fn keep(store: &Store, title: &str, started_at_ms: u64, notes: &str) -> MeetingRef {
    let mut kept = content(started_at_ms, "Fictional transcript.");
    kept.meeting_notes = Some(notes.into());
    let summary = store.keep(title, kept).unwrap();
    MeetingRef {
        id: summary.id,
        revision: summary.revision,
    }
}

fn fair_with(name: &str, week_1: &str, week_3: &str) -> Fair {
    let folder = Folder::new(name);
    let store = folder.store();
    let first = keep(&store, "Lantern fair, week 1", 1_796_000_000_000, week_1);
    let third = keep(&store, "Lantern fair, week 3", 1_797_000_000_000, week_3);
    let series = store
        .create_series("Lantern fair", &[first.clone(), third.clone()])
        .unwrap()
        .id;
    Fair {
        folder,
        store,
        series,
        week_1: first.id,
        week_3: third.id,
    }
}

fn fair(name: &str) -> Fair {
    fair_with(name, WEEK_1, WEEK_3)
}

impl Fair {
    fn read(&self) -> SeriesLooseEnds {
        self.store.read_series_loose_ends(&self.series).unwrap()
    }

    fn cite(&self, meeting: &str, text: &str) -> LooseEndCitation {
        self.read()
            .meetings
            .iter()
            .find(|entry| entry.meeting_id == meeting)
            .unwrap()
            .items
            .iter()
            .find(|item| item.text == text)
            .unwrap()
            .citation
            .clone()
    }

    fn sides(&self) -> [LooseEndCitation; 2] {
        [
            self.cite(&self.week_1, ALDER),
            self.cite(&self.week_3, QUAYSIDE),
        ]
    }

    fn pair(&self) -> String {
        self.store
            .add_series_change(&self.series, &self.sides())
            .unwrap()
    }

    /// The words each side shows, the earlier first.
    fn shown(&self) -> Vec<[Option<String>; 2]> {
        shown(&self.read())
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

    /// Rewrites the stored pairs, as a damaged or foreign file could hold them.
    fn store_changes(&self, changes: Value) {
        let mut index: Value = serde_json::from_str(&self.index()).unwrap();
        index["series"][0]["changes"] = changes;
        fs::write(self.folder.root().join(INDEX), index.to_string()).unwrap();
    }

    fn stored_changes(&self) -> Value {
        let index: Value = serde_json::from_str(&self.index()).unwrap();
        index["series"][0]["changes"].clone()
    }

    fn assert_no_trace(&self, change: &str) {
        let index = self.index();
        for trace in [
            change,
            &fingerprint(ALDER),
            &fingerprint(QUAYSIDE),
            "changes",
        ] {
            assert!(!index.contains(trace), "{trace} is still in {index}");
        }
    }
}

fn shown(read: &SeriesLooseEnds) -> Vec<[Option<String>; 2]> {
    read.changes
        .iter()
        .map(|change| {
            change
                .sides
                .clone()
                .map(|side| side.item.map(|item| item.text))
        })
        .collect()
}

fn both() -> Vec<[Option<String>; 2]> {
    vec![[Some(ALDER.into()), Some(QUAYSIDE.into())]]
}

#[test]
fn a_pair_is_kept_without_its_words_and_shows_the_earlier_meeting_first() {
    let fair = fair("pair-kept");
    let meetings_before = [&fair.week_1, &fair.week_3]
        .map(|id| fs::read(fair.folder.root().join(id).join(MEETING)).unwrap());
    let [first, third] = fair.sides();
    // The later entry may be chosen first.
    let id = fair
        .store
        .add_series_change(&fair.series, &[third.clone(), first.clone()])
        .unwrap();

    let read = fair.read();
    assert_eq!(shown(&read), both());
    assert_eq!(read.changes[0].id, id);
    assert_eq!(read.changes[0].sides[0].meeting_id, fair.week_1);
    let cited = &read.changes[0].sides[1].item.as_ref().unwrap().citation;
    assert_eq!(cited, &third);

    // The same two entries, in either order, are the same pair.
    assert_eq!(
        fair.store.add_series_change(&fair.series, &[first, third]),
        Ok(id)
    );
    assert_eq!(fair.read().changes.len(), 1);

    let index = fair.index();
    assert!(index.contains("\"seriesVersion\": 1"));
    assert!(index.contains(&fingerprint(ALDER)));
    for words in ["Alder", "Quayside"] {
        assert!(!index.contains(words), "{words} is in the index");
    }
    // Every request, export and recovery copy is built from a meeting's own
    // content, which a pair does not touch.
    let meetings_after = [&fair.week_1, &fair.week_3]
        .map(|id| fs::read(fair.folder.root().join(id).join(MEETING)).unwrap());
    assert_eq!(meetings_before, meetings_after);
    // What a command returns about a series has no stored pair in it.
    let listed = serde_json::to_string(&fair.store.list_series().unwrap()).unwrap();
    assert!(!listed.contains("changes") && !listed.contains(&fingerprint(ALDER)));
    let page = serde_json::to_string(&fair.read()).unwrap();
    assert!(!page.contains(&fingerprint(ALDER)));

    let reopened = fair.folder.store();
    assert_eq!(
        shown(&reopened.read_series_loose_ends(&fair.series).unwrap()),
        both()
    );
}

#[test]
fn a_pair_survives_what_does_not_change_its_lines() {
    let fair = fair("pair-survives");
    fair.pair();
    fair.store
        .rename(&fair.week_1, "Lantern fair, opening")
        .unwrap();
    fair.store.set_archived(&fair.week_1, true).unwrap();
    fair.store.create_folder("Fairs").unwrap();
    fair.store.set_folder(&fair.week_3, Some("Fairs")).unwrap();
    assert_eq!(fair.shown(), both());

    let meeting = fair.store.open_meeting(&fair.week_1).unwrap();
    let action = fair.cite(&fair.week_1, "Rowan books the lanterns.");
    let record = fair
        .store
        .confirm_commitment(ConfirmCommitmentInput {
            meeting_id: fair.week_1.clone(),
            meeting_revision: meeting.revision,
            notes_revision: 1,
            sources: vec![CommitmentSourceRef::Note {
                line_number: action.line_number,
                section_heading: action.section_heading,
                line_text: action.line_text,
            }],
            quoted_text: "Rowan books the lanterns.".into(),
            correction: CommitmentCorrection::default(),
        })
        .unwrap();
    fair.store
        .update_commitment(UpdateCommitmentInput {
            id: record.id,
            meeting_revision: record.meeting_revision,
            correction: None,
            status: Some(CommitmentStatus::Closed),
        })
        .unwrap();
    assert_eq!(fair.shown(), both());

    // A line above moves it, and another line changes.
    fair.edit(
        &fair.week_1,
        "## Decisions\n- Print the posters.\n- Hold the fair in Alder Hall.\n- Open the doors at five.\n",
    );
    let read = fair.read();
    assert_eq!(shown(&read), both());
    let moved = read.changes[0].sides[0].item.clone().unwrap();
    assert_eq!(moved.citation.line_number, 3);

    // Pairing the same two again, from where they are now, adds nothing.
    fair.pair();
    assert_eq!(fair.read().changes.len(), 1);
}

#[test]
fn a_side_whose_words_are_gone_is_blank_until_they_return() {
    let fair = fair("pair-gone");
    fair.pair();
    let blank = vec![[None, Some(QUAYSIDE.to_string())]];
    for notes in [
        // Edited in place.
        "## Decisions\n- Hold the fair in Alder Hall?\n- Open the doors at six.\n",
        // Another entry moved to its line.
        "## Decisions\n- Open the doors at six.\n",
        // The same words under another heading.
        "## Action items\n- Hold the fair in Alder Hall.\n",
        // Replaced by notes without entries.
        "Only a recap.",
    ] {
        fair.edit(&fair.week_1, notes);
        assert_eq!(fair.shown(), blank, "{notes}");
        assert_eq!(fair.read().changes[0].sides[0].meeting_id, fair.week_1);
    }
    let revision = fair.store.open_meeting(&fair.week_1).unwrap().revision;
    fair.store
        .edit_meeting_notes(&fair.week_1, revision, None)
        .unwrap();
    assert_eq!(fair.shown(), both());
}

#[test]
fn two_entries_with_the_same_words_are_told_apart_by_line() {
    let twice = "## Decisions\n- Ask Rowan.\n- Open the doors at six.\n- Ask Rowan.\n";
    let fair = fair_with("pair-twins", twice, WEEK_3);
    let read = fair.read();
    let twins: Vec<_> = read
        .meetings
        .iter()
        .flat_map(|meeting| &meeting.items)
        .filter(|item| item.text == "Ask Rowan.")
        .map(|item| item.citation.clone())
        .collect();
    let later = fair.cite(&fair.week_3, QUAYSIDE);
    for twin in &twins {
        fair.store
            .add_series_change(&fair.series, &[twin.clone(), later.clone()])
            .unwrap();
    }
    let lines = |fair: &Fair| -> Vec<Option<usize>> {
        fair.read()
            .changes
            .iter()
            .map(|change| {
                let item = change.sides[0].item.as_ref()?;
                assert_eq!(item.text, "Ask Rowan.");
                Some(item.citation.line_number)
            })
            .collect()
    };
    assert_eq!(lines(&fair), [Some(2), Some(4)]);

    // Both moved: which was which is not known, so neither is guessed.
    fair.edit(
        &fair.week_1,
        "## Decisions\n- Print the posters.\n- Ask Rowan.\n- Open the doors at six.\n- Ask Rowan.\n",
    );
    assert_eq!(lines(&fair), [None, None]);
}

#[test]
fn a_pair_is_refused_unless_both_entries_are_there_now() {
    let fair = fair("pair-refused");
    let [first, third] = fair.sides();
    let outside = keep(&fair.store, "Boat repairs", 1_796_500_000_000, WEEK_1);
    let elsewhere = LooseEndCitation {
        meeting_id: outside.id,
        ..first.clone()
    };
    let same_meeting = fair.cite(&fair.week_1, "Open the doors at six.");
    let add = |sides| fair.store.add_series_change(&fair.series, &sides);
    assert_eq!(add([first.clone(), same_meeting]), Err(Error::ChangeSides));
    assert_eq!(add([elsewhere, third.clone()]), Err(Error::ChangeSides));
    assert_eq!(
        fair.store
            .add_series_change(&"0".repeat(32), &[first.clone(), third.clone()]),
        Err(Error::SeriesMissing)
    );

    // The right words, cited on another line or under another heading.
    for wrong in [
        LooseEndCitation {
            line_number: first.line_number + 1,
            ..first.clone()
        },
        LooseEndCitation {
            section: LooseEndSection::ActionItems,
            ..first.clone()
        },
    ] {
        assert_eq!(add([wrong, third.clone()]), Err(Error::ChangeStale));
    }

    // A higher revision with the same line is accepted; a changed line is not.
    fair.store
        .rename(&fair.week_1, "Lantern fair, opening")
        .unwrap();
    add([first.clone(), third.clone()]).unwrap();
    fair.edit(&fair.week_3, "## Decisions\n- Hold the fair outdoors.\n");
    assert_eq!(add([first.clone(), third.clone()]), Err(Error::ChangeStale));

    // Undo after a deletion.
    fair.store.delete(&fair.week_3).unwrap();
    assert_eq!(add([first, third]), Err(Error::SeriesMissing));
}

#[test]
fn a_removed_pair_can_be_added_again_and_removing_twice_is_harmless() {
    let fair = fair("pair-remove");
    let id = fair.pair();
    fair.store.remove_series_change(&fair.series, &id).unwrap();
    fair.assert_no_trace(&id);
    fair.store.remove_series_change(&fair.series, &id).unwrap();
    fair.pair();
    assert_eq!(fair.shown(), both());

    // A failed write leaves the pair as it was.
    let kept = fair.read().changes[0].id.clone();
    fair.store.fail_next_index_commit_for_test();
    assert_eq!(
        fair.store.remove_series_change(&fair.series, &kept),
        Err(Error::ChangeWrite)
    );
    assert_eq!(fair.shown(), both());
}

/// Adds a third linked meeting, so the series outlives losing one.
fn add_week_4(fair: &Fair) -> String {
    let fourth = keep(
        &fair.store,
        "Lantern fair, week 4",
        1_798_000_000_000,
        WEEK_3,
    );
    fair.store
        .add_meetings_to_series(&fair.series, std::slice::from_ref(&fourth))
        .unwrap();
    fourth.id
}

#[test]
fn unlinking_takes_only_the_pairs_that_used_the_meeting() {
    let fair = fair("pair-unlink");
    let week_4 = add_week_4(&fair);
    let gone = fair.pair();
    let stays = fair
        .store
        .add_series_change(
            &fair.series,
            &[
                fair.cite(&fair.week_3, QUAYSIDE),
                fair.cite(&week_4, "Who collects the stage keys?"),
            ],
        )
        .unwrap();
    // The pair with the newest later meeting comes first.
    let ids =
        |fair: &Fair| -> Vec<String> { fair.read().changes.into_iter().map(|c| c.id).collect() };
    assert_eq!(ids(&fair), [stays.clone(), gone.clone()]);

    fair.store
        .unlink_meeting_from_series(&fair.series, &fair.week_1)
        .unwrap();
    assert_eq!(ids(&fair), [stays]);
    assert!(!fair.index().contains(&gone));
    assert!(!fair.index().contains(&fingerprint(ALDER)));

    // Linked again, it does not come back.
    let again = fair.store.open_meeting(&fair.week_1).unwrap();
    fair.store
        .add_meetings_to_series(
            &fair.series,
            &[MeetingRef {
                id: again.id,
                revision: again.revision,
            }],
        )
        .unwrap();
    assert_eq!(fair.read().changes.len(), 1);
}

#[test]
fn dissolving_and_every_deletion_leave_no_trace_of_a_pair() {
    let dissolved = fair("pair-dissolve");
    let id = dissolved.pair();
    assert_eq!(
        dissolved
            .store
            .unlink_meeting_from_series(&dissolved.series, &dissolved.week_1),
        Ok(None)
    );
    dissolved.assert_no_trace(&id);

    for either in [0, 1] {
        let fair = fair("pair-delete");
        add_week_4(&fair);
        let id = fair.pair();
        let meeting = [&fair.week_1, &fair.week_3][either];
        fair.store.delete(meeting).unwrap();
        fair.assert_no_trace(&id);
        assert!(fair.read().changes.is_empty());
    }

    let all = fair("pair-delete-all");
    all.pair();
    all.store.delete_all().unwrap();
    assert!(!all.folder.root().join(INDEX).exists());
}

#[test]
fn an_interrupted_deletion_never_serves_the_pair_and_launch_removes_it() {
    let fair = fair("pair-interrupted");
    add_week_4(&fair);
    let id = fair.pair();
    // The meeting goes, and the index that names it stays behind.
    fair.store.fail_next_index_commit_for_test();
    fair.store.delete(&fair.week_1).unwrap();
    assert!(fair.index().contains(&id));
    let reopened = fair.folder.store();
    fair.assert_no_trace(&id);
    let read = reopened.read_series_loose_ends(&fair.series).unwrap();
    assert!(read.changes.is_empty());

    // The same without a relaunch: the first read repairs the index.
    let fair = self::fair("pair-interrupted-read");
    add_week_4(&fair);
    let id = fair.pair();
    fair.store.fail_next_index_commit_for_test();
    fair.store.delete(&fair.week_3).unwrap();
    assert!(fair.read().changes.is_empty());
    fair.assert_no_trace(&id);
}

#[test]
fn a_damaged_pair_drops_only_itself_and_meetings_still_open() {
    let fair = fair("pair-damaged");
    fair.pair();
    let good = fair.stored_changes()[0].clone();
    for damaged in [
        json!(null),
        json!("none"),
        json!(7),
        json!({ "id": "x" }),
        json!([null, 3, [], {}]),
    ] {
        fair.store_changes(damaged.clone());
        // It opens on a disk that cannot be written, and nothing is repaired.
        fair.store.fail_next_index_commit_for_test();
        assert!(fair.read().changes.is_empty(), "{damaged}");
        assert_eq!(fair.stored_changes(), damaged);
        assert_eq!(fair.store.list(None).meetings.len(), 2);
        let reopened = fair.folder.store();
        assert_eq!(reopened.list(None).meetings.len(), 2);
    }

    let with = |pointer: &str, value: Value| {
        let mut bad = good.clone();
        bad["id"] = json!("b".repeat(32));
        *bad.pointer_mut(pointer).unwrap() = value;
        bad
    };
    for bad in [
        with("/id", json!("not an id")),
        with("/id", good["id"].clone()),
        with("/sides", json!([good["sides"][0]])),
        with("/sides/1", good["sides"][0].clone()),
        with("/sides/0/section", json!("risks")),
        with("/sides/0/lineNumber", json!(0)),
        with("/sides/0/lineNumber", json!(-2)),
        with("/sides/0/lineNumber", json!(1e300)),
        with("/sides/0/words", json!("Alder")),
        with("/sides/0/meetingId", json!("c".repeat(32))),
    ] {
        fair.store_changes(json!([good, bad]));
        assert_eq!(fair.shown(), both(), "{bad}");
        assert_eq!(fair.store.list_series().unwrap().series.len(), 1);
    }
}

#[test]
fn an_index_from_before_pairs_and_unrelated_writes_keep_what_there_is() {
    let fair = fair("pair-upgrade");
    // Without a pair the file is what it was before pairs existed.
    assert!(!fair.index().contains("changes"));
    let id = fair.pair();
    fair.store.create_folder("Fairs").unwrap();
    keep(&fair.store, "Boat repairs", 1_796_500_000_000, WEEK_1);
    assert_eq!(fair.read().changes[0].id, id);
}

#[test]
fn pairs_stop_at_200_over_all_series() {
    let fair = fair("pair-limits");
    let first = fair.cite(&fair.week_1, "Open the doors at six.");
    let third = fair.cite(&fair.week_3, "Who collects the stage keys?");
    fair.pair();
    let good = fair.stored_changes()[0].clone();
    let many = |count: usize| -> Value {
        (0..count)
            .map(|n| {
                let mut pair = good.clone();
                pair["id"] = json!(format!("{n:032x}"));
                pair
            })
            .collect()
    };
    fair.store_changes(many(MAX_SERIES_CHANGES + 5));
    assert_eq!(fair.read().changes.len(), MAX_SERIES_CHANGES);
    let add = || {
        fair.store
            .add_series_change(&fair.series, &[first.clone(), third.clone()])
    };
    assert_eq!(add(), Err(Error::ChangesFull));

    // An older pair can go, and then there is room.
    let oldest = fair.read().changes[0].id.clone();
    fair.store
        .remove_series_change(&fair.series, &oldest)
        .unwrap();
    add().unwrap();

    // The limit is for all series together.
    let boats = ["Boat repairs", "Boat repairs, part two"]
        .map(|title| keep(&fair.store, title, 1_796_500_000_000, WEEK_1));
    let other = fair.store.create_series("Boats", &boats).unwrap().id;
    let entries: Vec<_> = fair
        .store
        .read_series_loose_ends(&other)
        .unwrap()
        .meetings
        .iter()
        .map(|entry| entry.items[0].citation.clone())
        .collect();
    let sides: [LooseEndCitation; 2] = entries.try_into().unwrap();
    assert_eq!(
        fair.store.add_series_change(&other, &sides),
        Err(Error::ChangesFull)
    );
}

#[test]
fn a_stale_copy_of_the_app_can_neither_add_nor_remove_a_pair() {
    let fair = fair("pair-stale-copy");
    let kept = fair.pair();
    let other = [
        fair.cite(&fair.week_1, "Open the doors at six."),
        fair.cite(&fair.week_3, QUAYSIDE),
    ];
    let sibling = keep(&fair.store, "Boat repairs", 1_796_500_000_000, WEEK_1);
    fair.store.delete(&sibling.id).unwrap();
    // A second copy of the app opens and replaces a damaged deletion record.
    let root = fair.folder.root();
    let journal = root.with_file_name(format!(
        "{}.deletions",
        root.file_name().unwrap().to_str().unwrap()
    ));
    fs::write(journal.join("ids.json"), b"{").unwrap();
    let second = fair.folder.store();
    keep(&second, "Boat repairs", 1_796_500_000_000, WEEK_1);

    let before = fair.index();
    assert_eq!(
        fair.store.add_series_change(&fair.series, &other),
        Err(Error::ChangeCopyStale)
    );
    assert_eq!(
        fair.store.remove_series_change(&fair.series, &kept),
        Err(Error::ChangeCopyStale)
    );
    assert!(!Error::ChangeCopyStale.message().contains("delet"));
    assert_eq!(fair.index(), before);
    second.add_series_change(&fair.series, &other).unwrap();
    second.remove_series_change(&fair.series, &kept).unwrap();
}

#[test]
fn a_pair_changes_nothing_a_meeting_sends_or_exports() {
    let fair = fair("pair-leak");
    let out = |fair: &Fair| -> Vec<(Meeting, String, Option<String>)> {
        [&fair.week_1, &fair.week_3]
            .map(|id| {
                let meeting = fair.store.open_meeting(id).unwrap();
                let markdown = meeting.markdown();
                let prior = meeting.context_item().map(|item| item.excerpt);
                (meeting, markdown, prior)
            })
            .into()
    };
    let before = out(&fair);
    fair.pair();
    // Ask, notes requests, exports and prior context are all built from this.
    assert_eq!(out(&fair), before);
    let companion = include_str!("../../capabilities/cue.json");
    assert!(!companion.contains("series"));
}
