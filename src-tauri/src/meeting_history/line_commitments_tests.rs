//! All content is fictional; every store is a temporary folder.

use super::super::commitments::{CommitmentFilter, ConfirmCommitmentInput};
use super::super::tests::{content, Folder};
use super::super::{series, Availability, Content, Label, Sources, INDEX, MEETING};
use super::*;
use std::{
    fs,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};

const VALVE: &str = "I will send the Larch Lane deposit back by the 14th.";
const LADDER: &str = "The brass ladder is behind the shed.";
const TWINE: &str = "Order twine for the orchard by Friday.";

fn line(at_ms: u64, text: &str, marked: bool) -> Line {
    Line {
        at_ms,
        end_ms: None,
        label: Some(Label::Them),
        echo: false,
        marked,
        speaker_id: None,
        text: text.into(),
    }
}

fn echo(at_ms: u64, text: &str) -> Line {
    Line {
        label: Some(Label::You),
        echo: true,
        ..line(at_ms, text, false)
    }
}

/// A call with no notes of any kind: nothing was asked of a provider.
fn holding(started_at_ms: u64, lines: Vec<Line>) -> Content {
    let mut kept = content(started_at_ms, "unused");
    kept.sources = Sources::Both;
    kept.transcript = lines;
    kept.meeting_notes = None;
    kept
}

fn orchard() -> Content {
    holding(
        1_796_000_000_000,
        vec![
            line(4_000, VALVE, true),
            line(9_000, LADDER, false),
            echo(9_200, LADDER),
            line(20_000, TWINE, true),
        ],
    )
}

/// Its notes can be edited: there are some.
fn with_notes() -> Content {
    let mut kept = orchard();
    kept.meeting_notes = Some("## Decisions\n\n- Order twine for the orchard.".into());
    kept
}

fn kept(name: &str, content: Content) -> (Folder, Store, String) {
    let folder = Folder::new(name);
    let store = folder.store();
    let id = store.keep("Orchard plan", content).unwrap().id;
    (folder, store, id)
}

fn body(folder: &Folder, id: &str) -> PathBuf {
    folder.root().join(id).join(MEETING)
}

fn for_person(who: &str) -> CommitmentCorrection {
    CommitmentCorrection {
        owner: Some(who.into()),
        ..Default::default()
    }
}

/// As the page would: the line as the saved meeting shows it now.
fn keep_as(
    store: &Store,
    id: &str,
    index: usize,
    correction: CommitmentCorrection,
) -> Result<CommitmentRecord, Error> {
    let meeting = store.open_meeting(id).unwrap();
    let shown = &meeting.content.transcript[index];
    store.keep_line_commitment(KeepLineCommitmentInput {
        meeting_id: id.into(),
        line_index: index,
        at_ms: shown.at_ms,
        text: shown.text.clone(),
        correction,
    })
}

fn keep(store: &Store, id: &str, index: usize, who: &str) -> CommitmentRecord {
    keep_as(store, id, index, for_person(who)).unwrap()
}

fn every(store: &Store) -> Vec<CommitmentRecord> {
    let filter = CommitmentFilter {
        include_stale: true,
        ..Default::default()
    };
    store.list_commitments(Some(filter)).unwrap().commitments
}

fn listed(store: &Store) -> Vec<CommitmentRecord> {
    store.list_commitments(None).unwrap().commitments
}

fn change(
    store: &Store,
    record: &CommitmentRecord,
    correction: Option<CommitmentCorrection>,
    status: Option<CommitmentStatus>,
) -> Result<CommitmentRecord, Error> {
    store.update_commitment(UpdateCommitmentInput {
        id: record.id.clone(),
        meeting_revision: store.open_meeting(&record.id.meeting_id)?.revision,
        correction,
        status,
    })
}

fn source(index: usize, at_ms: u64, text: &str) -> Vec<CommitmentSourceRef> {
    vec![CommitmentSourceRef::Transcript {
        line_index: index,
        at_ms,
        text: text.into(),
    }]
}

/// The meeting's file without its transcript and without the new field.
fn outside_the_lines(folder: &Folder, id: &str) -> (String, Option<Value>) {
    let mut file: Value = serde_json::from_slice(&fs::read(body(folder, id)).unwrap()).unwrap();
    let whole = file.as_object_mut().unwrap();
    whole.remove("transcript").unwrap();
    let field = whole.remove("lineCommitments");
    (file.to_string(), field)
}

/// The proposal's proof: three calls, seven marks, four commitments, one
/// corrected and one closed, and exactly three open after starting again.
#[test]
fn three_calls_four_kept_one_corrected_one_closed_leave_three_open_after_reopening() {
    let folder = Folder::new("line-proof");
    let store = folder.store();
    let deposit = "I will send the Larch Lane deposit back by the 14th.";
    let keys = "The spare keys go to the letting office on Monday.";
    let boiler = "Someone needs to book the boiler service.";
    let survey = "We agreed to share the damp survey with the tenant.";
    let calls = [
        (
            "Larch Lane move-out call",
            1_796_000_000_000,
            vec![
                line(4_000, deposit, true),
                line(9_000, "The carpet was cleaned last week.", false),
                line(15_000, keys, true),
                line(21_000, "The meter reading is on the fridge.", true),
            ],
        ),
        (
            "Larch Lane repairs call",
            1_796_100_000_000,
            vec![
                line(3_000, "The gutter at the back is loose.", true),
                line(8_000, boiler, true),
            ],
        ),
        (
            "Larch Lane survey call",
            1_796_200_000_000,
            vec![
                line(5_000, survey, true),
                line(11_000, "The loft hatch sticks.", false),
                line(19_000, "The fence panel is on order.", true),
            ],
        ),
    ];
    let ids: Vec<String> = calls
        .iter()
        .map(|(title, started, lines)| {
            store
                .keep(title, holding(*started, lines.clone()))
                .unwrap()
                .id
        })
        .collect();
    let marked: usize = calls
        .iter()
        .flat_map(|(_, _, lines)| lines)
        .filter(|line| line.marked)
        .count();
    assert_eq!(marked, 7);
    // A mark alone is not a commitment.
    assert!(every(&store).is_empty());
    assert_eq!(store.list(None).open_commitments, 0);

    let sent = keep(&store, &ids[0], 0, "Priya");
    let handed = keep(&store, &ids[0], 2, "Marek");
    let booked = keep(&store, &ids[1], 1, "Priya");
    let shared = keep(&store, &ids[2], 0, "Odile");
    assert_eq!(sent.id.notes_revision, 0);
    assert_eq!(sent.sources, source(0, 4_000, deposit));
    assert_eq!(sent.quoted_text, deposit);

    let wording = "Refund the Larch Lane deposit";
    let corrected = CommitmentCorrection {
        owner: Some("Priya".into()),
        due: Some("the 14th".into()),
        text: Some(wording.into()),
    };
    let sent = change(&store, &sent, Some(corrected.clone()), None).unwrap();
    let closed = Some(CommitmentStatus::Closed);
    let handed = change(&store, &handed, None, closed).unwrap();
    assert_eq!(handed.status, CommitmentStatus::Closed);
    assert!(handed.closed_at_ms.is_some());

    drop(store);
    let fresh = folder.store();
    let open = fresh
        .list_commitments(Some(CommitmentFilter {
            status: Some(CommitmentStatus::Open),
            ..Default::default()
        }))
        .unwrap();
    assert_eq!(open.availability, Availability::On);
    assert_eq!(open.owners, ["Marek", "Odile", "Priya"]);
    // Newest call first.
    let expected = [
        (&shared, 2, 0, 5_000, survey),
        (&booked, 1, 1, 8_000, boiler),
        (&sent, 0, 0, 4_000, deposit),
    ];
    assert_eq!(open.commitments.len(), 3);
    for (record, (made, call, index, at_ms, words)) in open.commitments.iter().zip(expected) {
        assert_eq!(record.id, made.id);
        assert_eq!(record.meeting_title, calls[call].0);
        // The line as its own meeting holds it.
        let meeting = fresh.open_meeting(&ids[call]).unwrap();
        let held = &meeting.content.transcript[index];
        assert_eq!((held.at_ms, held.text.as_str()), (at_ms, words));
        assert_eq!(record.sources, source(index, at_ms, words));
        assert_eq!(record.quoted_text, words);
        assert_eq!(record.status, CommitmentStatus::Open);
        assert!(!record.needs_reconfirmation);
        // No commitment was confirmed from notes: there are no notes.
        assert!(meeting.content.commitments.is_empty());
        assert_eq!(meeting.content.effective_meeting_notes(), None);
    }
    // The corrected one shows both its wording and the line.
    assert_eq!(open.commitments[2].correction, corrected);
    assert_eq!(open.commitments[2].quoted_text, deposit);
    assert_eq!(fresh.list(None).open_commitments, 3);
    assert_eq!(fresh.list(Some("zeppelin")).open_commitments, 3);

    let closed = fresh
        .list_commitments(Some(CommitmentFilter {
            status: Some(CommitmentStatus::Closed),
            ..Default::default()
        }))
        .unwrap();
    assert_eq!(closed.commitments.len(), 1);
    assert_eq!(closed.commitments[0].id, handed.id);
    assert_eq!(closed.commitments[0].quoted_text, keys);
    let priya = fresh
        .list_commitments(Some(CommitmentFilter {
            owner: Some("Priya".into()),
            ..Default::default()
        }))
        .unwrap();
    assert_eq!(priya.commitments.len(), 2);
}

/// Stop rule: saving, updating and resuming a meeting with marks stores no
/// commitment, and only a marked line that is there as shown can become one.
#[test]
fn a_mark_alone_never_makes_a_commitment() {
    let (folder, store, id) = kept("line-mark-alone", orchard());
    let mut longer = orchard();
    longer.transcript.push(line(30_000, "Bring it.", true));
    store.update(&id, longer.clone()).unwrap();
    longer.duration_ms += 60_000;
    longer.transcript.push(line(1_900_000, "And twine.", true));
    store.update_resumed(&id, longer, true).unwrap();
    for at in [1, 4] {
        store.set_line_mark(&id, 3, at, at == 1).unwrap();
    }
    let before = fs::read(body(&folder, &id)).unwrap();
    assert!(!String::from_utf8_lossy(&before).contains("ommitments"));
    assert!(every(&folder.store()).is_empty());

    let shown = |index: usize, at_ms: u64, text: &str| KeepLineCommitmentInput {
        meeting_id: id.clone(),
        line_index: index,
        at_ms,
        text: text.into(),
        correction: for_person("Priya"),
    };
    let refused = [
        ("not marked", shown(4, 30_000, "Bring it.")),
        ("a likely echo", shown(2, 9_200, LADDER)),
        ("another time", shown(0, 4_001, VALVE)),
        ("other words", shown(0, 4_000, TWINE)),
        ("another place", shown(3, 4_000, VALVE)),
        ("no such line", shown(9, 4_000, VALVE)),
    ];
    for (tag, input) in refused {
        let answer = store.keep_line_commitment(input);
        assert_eq!(answer, Err(Error::LineCommitmentLine), "{tag}");
    }
    let mut elsewhere = shown(0, 4_000, VALVE);
    elsewhere.meeting_id = "0123456789abcdef0123456789abcdef".into();
    assert_eq!(store.keep_line_commitment(elsewhere), Err(Error::Missing));
    assert_eq!(fs::read(body(&folder, &id)).unwrap(), before);
    assert_eq!(store.list(None).open_commitments, 0);
}

/// A likely echo is refused even where a file marks it, and so is a marked
/// line without words.
#[test]
fn a_marked_echo_and_a_marked_line_without_words_are_refused() {
    let lines = vec![
        line(4_000, VALVE, true),
        echo(9_200, LADDER),
        line(12_000, "   ", true),
    ];
    let (folder, store, id) = kept("line-echo-blank", holding(1_796_000_000_000, lines));
    // No command marks an echo, so the file is made to.
    let path = body(&folder, &id);
    let mut file: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    file["transcript"][1]["marked"] = Value::Bool(true);
    fs::write(&path, file.to_string()).unwrap();
    let before = fs::read(&path).unwrap();
    let held = store.open_meeting(&id).unwrap().content.transcript;
    assert!(held[1].marked && held[1].echo);
    assert!(held[2].marked && !held[2].echo && held[2].text == "   ");

    for (tag, index) in [("a marked echo", 1), ("no words", 2)] {
        let answer = keep_as(&store, &id, index, for_person("Priya"));
        assert_eq!(answer, Err(Error::LineCommitmentLine), "{tag}");
    }
    assert_eq!(fs::read(&path).unwrap(), before);
    assert!(every(&store).is_empty());
}

/// Two lines with the same time and words share one commitment at most, also
/// while the one that was made is not found: it would find the other line
/// once its own is gone.
#[test]
fn lines_with_the_same_time_and_words_never_get_two() {
    let yes = "Yes, by Friday.";
    let twins = || vec![line(5_000, yes, true), line(5_000, yes, true)];
    let rest = || vec![line(9_000, LADDER, false)];
    let (folder, store, id) = kept(
        "line-twins",
        holding(1_796_000_000_000, [twins(), rest()].concat()),
    );
    let update = |lines: Vec<Line>| {
        let content = holding(1_796_000_000_000, lines);
        store.update(&id, content).unwrap();
    };
    let made = keep(&store, &id, 0, "Priya");
    let twin = Err(Error::LineCommitmentTwin);
    // While it is found, at the other of the two.
    assert_eq!(keep_as(&store, &id, 1, for_person("Marek")), twin);

    // A line arrives above: which of the two it was is no longer known.
    let hello = vec![line(1_000, "Hello.", false)];
    update([hello.clone(), twins(), rest()].concat());
    let held = store.open_meeting(&id).unwrap().content.transcript;
    assert!(held[1].marked && held[2].marked);
    assert!(every(&store)[0].needs_reconfirmation);
    for place in [1, 2] {
        assert_eq!(keep_as(&store, &id, place, for_person("Marek")), twin);
    }
    // One of the two and the line above go: one line, one commitment.
    update([vec![line(5_000, yes, true)], rest()].concat());
    let all = every(&folder.store());
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].id, made.id);
    assert_eq!(all[0].sources, source(0, 5_000, yes));
    let answer = keep_as(&store, &id, 0, for_person("Marek"));
    assert_eq!(answer, Err(Error::CommitmentExists));

    // Removing the one that is not found makes room, in its own meeting.
    update([hello, twins(), rest()].concat());
    let hidden = every(&store).remove(0);
    assert!(hidden.needs_reconfirmation);
    store
        .remove_commitment(&hidden.id, hidden.meeting_revision)
        .unwrap();
    let again = keep(&store, &id, 2, "Marek");
    assert_eq!(again.sources, source(2, 5_000, yes));
    assert_eq!(every(&store).len(), 1);
}

/// It is stored beside the commitments from notes and never among them, and
/// only as a time, a place and a fingerprint.
#[test]
fn it_is_stored_apart_and_without_the_lines_words() {
    let (folder, store, id) = kept("line-stored", orchard());
    let before = outside_the_lines(&folder, &id);
    assert_eq!(before.1, None);

    let made = store
        .keep_line_commitment_at(
            KeepLineCommitmentInput {
                meeting_id: id.clone(),
                line_index: 0,
                at_ms: 4_000,
                text: VALVE.into(),
                correction: CommitmentCorrection {
                    owner: Some("  Priya ".into()),
                    due: Some("   ".into()),
                    text: None,
                },
            },
            1_796_000_500_000,
        )
        .unwrap();
    let (rest, field) = outside_the_lines(&folder, &id);
    // Everything else in the file is as it was, the revision included: a
    // build that does not know the field reads the meeting it read before.
    assert_eq!(rest, before.0);
    assert!(!rest.contains("ommitments"));
    assert_eq!(
        field,
        Some(serde_json::json!([{
            "id": made.id.action_id,
            "atMs": 4_000,
            "line": 0,
            "words": fingerprint(VALVE),
            "correction": {"owner": "Priya"},
            "status": "open",
            "madeAtMs": 1_796_000_500_000_u64,
            "updatedAtMs": 1_796_000_500_000_u64,
        }]))
    );
    for words in [VALVE, "Larch", "deposit"] {
        assert!(!field.as_ref().unwrap().to_string().contains(words));
    }
    let meeting = store.open_meeting(&id).unwrap();
    assert!(meeting.content.commitments.is_empty());
    // What a command returns for the meeting holds the stored form nowhere.
    let page = serde_json::to_string(&meeting).unwrap();
    for stored in ["lineCommitments", &made.id.action_id, &fingerprint(VALVE)] {
        assert!(!page.contains(stored), "{stored}");
    }

    // Removing it leaves the file as it was before there was one.
    store.remove_commitment(&made.id, 1).unwrap();
    assert_eq!(outside_the_lines(&folder, &id), before);
    assert!(every(&store).is_empty());
}

/// Stop rule: an edited, echoed or removed line never shows its old quote,
/// and another line at the same place and time is never shown in its stead.
#[test]
fn a_changed_echoed_or_removed_line_shows_no_words() {
    let (folder, store, id) = kept("line-changed", orchard());
    let made = keep(&store, &id, 0, "Priya");
    let other = "I will send the Elm Row deposit back by the 14th.";
    let gone = |tag: &str, store: &Store| {
        let all = every(store);
        assert_eq!(all.len(), 1, "{tag}");
        let record = &all[0];
        assert_eq!(record.id, made.id, "{tag}");
        assert!(record.needs_reconfirmation, "{tag}");
        assert_eq!(record.sources, [], "{tag}");
        assert_eq!(record.quoted_text, "", "{tag}");
        // What the person typed is theirs and stays.
        assert_eq!(record.correction, for_person("Priya"), "{tag}");
        assert!(!serde_json::to_string(record).unwrap().contains("Larch"));
        assert!(listed(store).is_empty(), "{tag}");
        assert_eq!(store.list(None).open_commitments, 0, "{tag}");
        let closed = Some(CommitmentStatus::Closed);
        let answer = change(store, record, None, closed);
        assert_eq!(answer, Err(Error::LineCommitmentGone), "{tag}");
        let answer = change(store, record, Some(for_person("Marek")), None);
        assert_eq!(answer, Err(Error::LineCommitmentGone), "{tag}");
    };
    let update = |lines: Vec<Line>| {
        let content = holding(1_796_000_000_000, lines);
        store.update(&id, content).unwrap();
    };
    let rest = || {
        vec![
            line(9_000, LADDER, false),
            echo(9_200, LADDER),
            line(20_000, TWINE, true),
        ]
    };
    let with = |first: Line| [vec![first], rest()].concat();

    // Other words at the same place and time.
    update(with(line(4_000, other, true)));
    gone("other words", &store);
    assert!(!fs::read_to_string(body(&folder, &id))
        .unwrap()
        .contains("Larch"));
    // The same words at the same place, at another time.
    update(with(line(4_500, VALVE, true)));
    gone("another time", &store);
    // The line is now a likely echo.
    update(with(echo(4_000, VALVE)));
    gone("an echo", &store);
    // The line is gone.
    update(rest());
    gone("removed", &folder.store());

    // It comes back with the same time and words: shown again.
    update(with(line(4_000, VALVE, false)));
    let back = listed(&folder.store());
    assert_eq!(back.len(), 1);
    assert_eq!(back[0].id, made.id);
    assert_eq!(back[0].sources, source(0, 4_000, VALVE));
    assert_eq!(back[0].quoted_text, VALVE);
    assert_eq!(store.list(None).open_commitments, 1);

    // One whose line is gone can still be removed, and only then is it gone.
    update(rest());
    let record = every(&store).remove(0);
    store
        .remove_commitment(&record.id, record.meeting_revision)
        .unwrap();
    assert!(every(&folder.store()).is_empty());
}

#[test]
fn it_follows_its_line_to_another_place_and_never_guesses() {
    let (folder, store, id) = kept("line-moved", orchard());
    let made = keep(&store, &id, 3, "Priya");
    let update = |lines: Vec<Line>| {
        let content = holding(1_796_000_000_000, lines);
        store.update(&id, content).unwrap();
    };
    let found = |store: &Store| {
        let all = every(store);
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].id, made.id);
        all[0].sources.clone()
    };

    // The echo above it was answered "It was not me" and its line removed.
    update(vec![
        line(4_000, VALVE, true),
        line(9_000, LADDER, false),
        line(20_000, TWINE, true),
    ]);
    assert_eq!(found(&folder.store()), source(2, 20_000, TWINE));
    assert_eq!(found(&store)[0], listed(&store)[0].sources[0]);
    // And restored.
    update(orchard().transcript);
    assert_eq!(found(&store), source(3, 20_000, TWINE));

    // Two lines with its time and words: the one at its place.
    update([orchard().transcript, vec![line(20_000, TWINE, false)]].concat());
    assert_eq!(found(&store), source(3, 20_000, TWINE));
    // Neither is at its place any more: which of them is not known.
    update(vec![
        line(9_000, LADDER, false),
        line(20_000, TWINE, true),
        line(20_000, TWINE, false),
    ]);
    assert_eq!(found(&store), []);
    assert!(listed(&store).is_empty());
    // A line beside its place is never taken for it.
    update(vec![
        line(4_000, VALVE, true),
        line(9_000, LADDER, false),
        line(20_000, "Order string instead.", true),
        line(20_500, TWINE, true),
    ]);
    assert_eq!(found(&store), []);
}

/// What rewrites the meeting keeps them: an update, a resumed part, and the
/// other edits of a saved meeting. A copy kept as another meeting has none.
#[test]
fn an_update_a_resumed_part_and_other_edits_keep_them() {
    let (folder, store, id) = kept("line-kept", with_notes());
    let first = keep(&store, &id, 0, "Priya");
    let second = keep(&store, &id, 3, "Marek");
    let second = change(&store, &second, None, Some(CommitmentStatus::Closed)).unwrap();
    let ids = |store: &Store| -> Vec<(String, CommitmentStatus, String)> {
        let all = every(store).into_iter();
        all.map(|record| (record.id.action_id, record.status, record.quoted_text))
            .collect()
    };
    let expected = vec![
        (
            first.id.action_id.clone(),
            CommitmentStatus::Open,
            VALVE.to_string(),
        ),
        (
            second.id.action_id.clone(),
            CommitmentStatus::Closed,
            TWINE.to_string(),
        ),
    ];
    let mut both = ids(&store);
    both.sort_by_key(|(_, status, _)| *status == CommitmentStatus::Closed);
    assert_eq!(both, expected);
    let stored = || outside_the_lines(&folder, &id).1.unwrap();
    let before = stored();

    // Update saved meeting.
    let mut longer = with_notes();
    longer.transcript.push(line(30_000, "Bring it.", true));
    store.update(&id, longer.clone()).unwrap();
    assert_eq!(stored(), before);
    // A resumed part.
    longer.duration_ms += 60_000;
    longer.transcript.push(line(1_900_000, "And twine.", false));
    store.update_resumed(&id, longer, true).unwrap();
    assert_eq!(stored(), before);
    // The mark is removed: its commitment stays.
    let revision = store.open_meeting(&id).unwrap().revision;
    store.set_line_mark(&id, revision, 0, false).unwrap();
    store.rename(&id, "Orchard and deposit").unwrap();
    store.set_archived(&id, true).unwrap();
    let revision = store.open_meeting(&id).unwrap().revision;
    store
        .edit_meeting_notes(&id, revision, Some("- Order twine.".into()))
        .unwrap();
    assert_eq!(stored(), before);

    let fresh = folder.store();
    let mut after = ids(&fresh);
    after.sort_by_key(|(_, status, _)| *status == CommitmentStatus::Closed);
    assert_eq!(after, expected);
    assert_eq!(listed(&fresh)[0].meeting_title, "Orchard and deposit");
    assert_eq!(fresh.list(None).open_commitments, 1);

    // The same content kept as another meeting brings none along.
    let copy = fresh.open_meeting(&id).unwrap().content;
    let copy = fresh.keep("A separate copy", copy).unwrap().id;
    assert_eq!(outside_the_lines(&folder, &copy).1, None);
    assert_eq!(every(&fresh).len(), 2);
}

/// A damaged value is no entries and a damaged entry is only itself. The
/// meeting stays readable either way.
#[test]
fn a_damaged_value_or_entry_never_makes_the_meeting_unreadable() {
    let (folder, store, id) = kept("line-damaged", orchard());
    let made = keep(&store, &id, 0, "Priya");
    let path = body(&folder, &id);
    let good: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let entry = good["lineCommitments"][0].clone();
    let write = |value: Value| {
        let mut file = good.clone();
        file["lineCommitments"] = value;
        fs::write(&path, file.to_string()).unwrap();
    };
    let readable = |tag: &str| {
        let fresh = folder.store();
        assert_eq!(fresh.list(None).unreadable, 0, "{tag}");
        let meeting = fresh.open_meeting(&id).expect(tag);
        assert_eq!(meeting.content.transcript.len(), 4, "{tag}");
        every(&fresh)
    };

    let odd = [
        "null",
        "0",
        "true",
        "\"x\"",
        "{}",
        "{\"id\": 1}",
        "[]",
        "[null]",
        "[1, \"x\", [], {}]",
    ];
    for value in odd {
        write(serde_json::from_str(value).unwrap());
        assert_eq!(readable(value), [], "{value}");
    }

    let with = |key: &str, value: Value| {
        let mut damaged = entry.clone();
        damaged[key] = value;
        damaged
    };
    let without = |key: &str| {
        let mut damaged = entry.clone();
        damaged.as_object_mut().unwrap().remove(key);
        damaged
    };
    let json = |text: &str| serde_json::from_str::<Value>(text).unwrap();
    let damaged = [
        ("no id", without("id")),
        ("an odd id", with("id", json("\"../escape\""))),
        ("no words", without("words")),
        (
            "the words themselves",
            with("words", json(&format!("{VALVE:?}"))),
        ),
        ("no time", without("atMs")),
        ("a negative time", with("atMs", json("-1"))),
        ("a place that is no number", with("line", json("\"0\""))),
        ("no person", with("correction", json("{}"))),
        (
            "a blank person",
            with("correction", json("{\"owner\": \" \"}")),
        ),
        ("an odd person", with("correction", json("{\"owner\": 7}"))),
        (
            "a long person",
            with(
                "correction",
                json(&format!("{{\"owner\": \"{}\"}}", "p".repeat(81))),
            ),
        ),
        ("an unknown status", with("status", json("\"done\""))),
        ("changed before it was made", with("updatedAtMs", json("0"))),
        ("its own id again", entry.clone()),
    ];
    for (tag, bad) in damaged {
        write(Value::Array(vec![entry.clone(), bad]));
        let left = readable(tag);
        assert_eq!(left.len(), 1, "{tag}");
        assert_eq!(left[0].id, made.id, "{tag}");
        assert_eq!(left[0].quoted_text, VALVE, "{tag}");
    }

    // More than the limit: the first 200, and fewer beside ones from notes.
    let many = |count: usize| {
        let entries = (0..count).map(|at| with("id", Value::String(format!("{at:032x}"))));
        Value::Array(entries.collect())
    };
    write(many(260));
    assert_eq!(readable("too many").len(), MAX_COMMITMENTS_PER_MEETING);
}

/// Like a mark: the revision stands for the lines, notes and names, and the
/// list of meetings holds nothing about commitments.
#[test]
fn keeping_correcting_and_closing_leave_the_revision_and_the_list_alone() {
    let (folder, store, id) = kept("line-revision", with_notes());
    let index = folder.root().join(INDEX);
    let listed_before = fs::read(&index).unwrap();
    let found = store.list(Some("twine"));
    let asked = Arc::new(AtomicBool::new(false));
    store.track_question(&id, asked.clone()).unwrap();
    let notes = Arc::new(AtomicBool::new(false));
    store.track_notes(&id, notes.clone()).unwrap();

    let made = keep(&store, &id, 3, "Priya");
    let corrected = CommitmentCorrection {
        owner: Some("Marek".into()),
        due: Some("Friday".into()),
        text: Some("Buy twine".into()),
    };
    let made = change(&store, &made, Some(corrected), None).unwrap();
    let made = change(&store, &made, None, Some(CommitmentStatus::Closed)).unwrap();
    let made = change(&store, &made, None, Some(CommitmentStatus::Open)).unwrap();
    assert_eq!(made.meeting_revision, 1);
    assert_eq!(made.closed_at_ms, None);
    assert!(made.updated_at_ms >= made.confirmed_at_ms);

    assert_eq!(store.open_meeting(&id).unwrap().revision, 1);
    assert_eq!(fs::read(&index).unwrap(), listed_before);
    assert!(!asked.load(Ordering::Acquire) && !notes.load(Ordering::Acquire));
    let after = store.list(Some("twine"));
    assert_eq!(after.meetings, found.meetings);
    assert_eq!(after.found, found.found);
    // Notes reviewed at that revision are still saved, and leave it alone.
    let edited = store
        .edit_meeting_notes(&id, 1, Some("- Order twine.".into()))
        .unwrap();
    assert_eq!(edited.revision, 2);
    assert_eq!(listed(&store)[0].id, made.id);
    // A page that still shows the older revision is told so.
    let stale = UpdateCommitmentInput {
        id: made.id.clone(),
        meeting_revision: 1,
        correction: None,
        status: Some(CommitmentStatus::Closed),
    };
    assert_eq!(store.update_commitment(stale), Err(Error::Revision));
    assert_eq!(store.remove_commitment(&made.id, 1), Err(Error::Revision));
    store.remove_commitment(&made.id, 2).unwrap();
    assert_eq!(fs::read(&index).unwrap().len(), listed_before.len());
}

#[test]
fn deleting_a_meeting_or_all_of_them_leaves_nothing_after_a_restart() {
    let folder = Folder::new("line-deleted");
    let store = folder.store();
    let first = store.keep("Orchard plan", orchard()).unwrap().id;
    let mut later = orchard();
    later.started_at_ms += 86_400_000;
    let second = store.keep("Orchard follow-up", later).unwrap().id;
    let gone = keep(&store, &first, 0, "SENTINEL_OWNER_Q4");
    keep(&store, &first, 3, "Marek");
    let stays = keep(&store, &second, 0, "Odile");

    store.delete(&first).unwrap();
    drop(store);
    let fresh = folder.store();
    let all = every(&fresh);
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].id, stays.id);
    assert_eq!(fresh.list_commitments(None).unwrap().owners, ["Odile"]);
    assert_eq!(fresh.list(None).open_commitments, 1);
    assert_eq!(fresh.remove_commitment(&gone.id, 1), Err(Error::Missing));
    assert!(!folder.root().join(&first).exists());

    fresh.delete_all().unwrap();
    drop(fresh);
    let empty = folder.store();
    assert!(every(&empty).is_empty());
    assert_eq!(empty.list(None).open_commitments, 0);
    assert!(!folder.root().join(&second).exists());
}

/// A file as every earlier build wrote it has no field, and gains none.
#[test]
fn a_meeting_without_the_field_opens_and_is_written_back_without_it() {
    let (folder, store, id) = kept("line-older", orchard());
    let path = body(&folder, &id);
    let before = fs::read_to_string(&path).unwrap();
    assert!(!before.contains("lineCommitments"));
    assert!(every(&store).is_empty());
    store.set_line_mark(&id, 1, 0, false).unwrap();
    store.rename(&id, "Orchard, renamed").unwrap();
    store.update(&id, orchard()).unwrap();
    assert!(!fs::read_to_string(&path).unwrap().contains("ommitments"));
    assert_eq!(folder.store().list(None).unreadable, 0);
}

/// What leaves the meeting's own page is the same with and without one.
#[test]
fn exports_search_earlier_meetings_ask_and_notes_hold_nothing_of_it() {
    let folder = Folder::new("line-outside");
    let store = folder.store();
    let id = store.keep("Orchard plan", with_notes()).unwrap().id;
    let outside = || {
        let meeting = store.open_meeting(&id).unwrap();
        let focus = ["Order twine for the orchard".to_string()];
        let context = store
            .suggest_prior_context(&focus, Some("Orchard"), 5)
            .unwrap();
        assert!(!context.is_empty());
        let listing = store.list(Some("deposit"));
        assert_eq!(listing.meetings.len(), 1);
        // Ask and a question about selected lines read the same saved lines.
        let ask: Vec<_> = crate::meeting_qa::saved_lines(&meeting).collect();
        let transcript: Vec<crate::engine::Segment> = meeting
            .content
            .transcript
            .iter()
            .enumerate()
            .map(|(index, line)| crate::engine::Segment {
                id: format!("s{index}"),
                at_ms: line.at_ms,
                end_ms: line.end_ms,
                speaker: "Unknown speaker".into(),
                speaker_id: line.speaker_id,
                text: line.text.clone(),
            })
            .collect();
        let notes = crate::meeting_notes::prepare_for_with_speakers(
            crate::meeting_notes::active_target(),
            &transcript,
            Some(meeting.content.notes.as_str()),
            &meeting.content.speaker_names,
            &meeting.content.speaker_merges,
        )
        .unwrap();
        [
            meeting.markdown(),
            format!("{:?}", meeting.context_item()),
            format!("{context:?}"),
            serde_json::to_string(&(listing.meetings, listing.found)).unwrap(),
            serde_json::to_string(&ask).unwrap(),
            serde_json::to_string(&notes.body()).unwrap(),
            serde_json::to_string(&meeting).unwrap(),
        ]
    };
    let without = outside();
    assert!(without[0].contains("Larch Lane deposit"));

    let typed = CommitmentCorrection {
        owner: Some("SENTINEL_OWNER_Q4".into()),
        due: Some("SENTINEL_DUE_Q4".into()),
        text: Some("SENTINEL_WORDING_Q4".into()),
    };
    let made = keep_as(&store, &id, 0, typed).unwrap();
    change(&store, &made, None, Some(CommitmentStatus::Closed)).unwrap();
    let file = fs::read_to_string(body(&folder, &id)).unwrap();
    assert!(file.contains("SENTINEL_OWNER_Q4") && file.contains("lineCommitments"));

    let with = outside();
    assert_eq!(with, without);
    let stored = [
        "SENTINEL",
        "ommitment",
        made.id.action_id.as_str(),
        &fingerprint(VALVE),
    ];
    for text in &with {
        for marker in stored {
            assert!(!text.contains(marker), "{marker}");
        }
    }
    // Neither do the words to search for find what the person typed.
    assert!(store.list(Some("SENTINEL_OWNER_Q4")).meetings.is_empty());
}

#[test]
fn one_per_line_a_person_and_the_field_lengths_are_required() {
    let (folder, store, id) = kept("line-limits", orchard());
    let before = fs::read(body(&folder, &id)).unwrap();
    let typed = |owner: Option<&str>, due: Option<&str>, text: Option<&str>| {
        let correction = CommitmentCorrection {
            owner: owner.map(str::to_string),
            due: due.map(str::to_string),
            text: text.map(str::to_string),
        };
        keep_as(&store, &id, 0, correction).map(|_| ())
    };
    for who in [None, Some(""), Some("   ")] {
        assert_eq!(typed(who, None, None), Err(Error::LineCommitmentOwner));
    }
    let long = |count: usize| "p".repeat(count);
    let refused = [
        typed(Some(&long(81)), None, None),
        typed(Some("Priya"), Some(&long(81)), None),
        typed(Some("Priya"), None, Some(&long(1_001))),
        typed(Some("Pri\u{0007}ya"), None, None),
        typed(Some("Priya"), Some("the\u{202e}14th"), None),
    ];
    assert_eq!(refused, [Err(Error::CommitmentField); 5]);
    assert_eq!(fs::read(body(&folder, &id)).unwrap(), before);

    typed(Some(&long(80)), Some(&long(80)), Some(&long(1_000))).unwrap();
    // A second for the same line, also after the line moved.
    assert_eq!(
        typed(Some("Marek"), None, None),
        Err(Error::CommitmentExists)
    );
    let mut moved = orchard();
    moved.transcript.insert(0, line(1_000, "Hello.", false));
    store.update(&id, moved).unwrap();
    let again = keep_as(&store, &id, 1, for_person("Marek"));
    assert_eq!(again.unwrap_err(), Error::CommitmentExists);
    assert_eq!(every(&store).len(), 1);

    // A correction cannot take the person away, or pass the lengths.
    let made = every(&store).remove(0);
    let emptied = CommitmentCorrection {
        due: Some("Friday".into()),
        ..Default::default()
    };
    let answer = change(&store, &made, Some(emptied), None);
    assert_eq!(answer, Err(Error::LineCommitmentOwner));
    let answer = change(&store, &made, Some(for_person(&long(81))), None);
    assert_eq!(answer, Err(Error::CommitmentField));
    assert_eq!(every(&store), std::slice::from_ref(&made));

    // Its ID is not one of a commitment from notes, and the reverse.
    let mut as_notes = made.id.clone();
    as_notes.notes_revision = 1;
    let revision = made.meeting_revision;
    let answer = store.remove_commitment(&as_notes, revision);
    assert_eq!(answer, Err(Error::CommitmentMissing));
    let mut unknown = made.id.clone();
    unknown.action_id = "0123456789abcdef0123456789abcdef".into();
    let answer = store.remove_commitment(&unknown, revision);
    assert_eq!(answer, Err(Error::CommitmentMissing));
    unknown.action_id = "../escape".into();
    let answer = store.remove_commitment(&unknown, revision);
    assert_eq!(answer, Err(Error::CommitmentMissing));
    assert_eq!(every(&store), [made]);
}

/// Both kinds count towards the 200 of one meeting, whichever comes last.
#[test]
fn the_201st_across_both_kinds_is_refused() {
    let folder = Folder::new("line-full");
    let store = folder.store();
    let lines = (0..201).map(|at| line(at * 1_000, &format!("Fictional line {at}."), true));
    let mut call = holding(1_796_000_000_000, lines.collect());
    call.meeting_notes =
        Some("### Action items\n\n- Count the crates.\n- Weigh the crates.\n".into());
    let id = store.keep("Crate count", call).unwrap().id;
    let from_notes = |action: usize| {
        let meeting = store.open_meeting(&id).unwrap();
        let items = series::extract_meeting_loose_ends(&meeting).items;
        let item = items
            .into_iter()
            .filter(|item| item.section == series::LooseEndSection::ActionItems)
            .nth(action)
            .unwrap();
        store.confirm_commitment(ConfirmCommitmentInput {
            meeting_id: id.clone(),
            meeting_revision: meeting.revision,
            notes_revision: 1,
            sources: vec![CommitmentSourceRef::Note {
                line_number: item.citation.line_number,
                section_heading: item.citation.section_heading,
                line_text: item.citation.line_text,
            }],
            quoted_text: item.text,
            correction: CommitmentCorrection::default(),
        })
    };
    from_notes(0).unwrap();
    for at in 0..199 {
        keep(&store, &id, at, "Priya");
    }
    assert_eq!(every(&store).len(), 200);
    let full = Err(Error::CommitmentsFull);
    assert_eq!(keep_as(&store, &id, 199, for_person("Priya")), full);
    assert_eq!(from_notes(1).map(|_| ()), Err(Error::CommitmentsFull));
    assert_eq!(folder.store().list(None).open_commitments, 200);

    // A file that holds one more gives 200 all the same, the one from notes
    // among them.
    let path = body(&folder, &id);
    let full_file = fs::read(&path).unwrap();
    let mut file: Value = serde_json::from_slice(&full_file).unwrap();
    let entries = file["lineCommitments"].as_array_mut().unwrap();
    let mut extra = entries[0].clone();
    extra["id"] = Value::String("0123456789abcdef0123456789abcdef".into());
    entries.push(extra);
    fs::write(&path, file.to_string()).unwrap();
    let read = every(&folder.store());
    assert_eq!(read.len(), 200);
    assert_eq!(read.iter().filter(|r| r.id.notes_revision > 0).count(), 1);
    fs::write(&path, full_file).unwrap();

    // Removing either kind makes room for either.
    let last = listed(&store).pop().unwrap();
    store
        .remove_commitment(&last.id, last.meeting_revision)
        .unwrap();
    keep(&store, &id, 200, "Marek");
    assert_eq!(every(&folder.store()).len(), 200);
}

/// The saved meeting's own page asks for its commitments each time it opens.
#[test]
fn asking_for_one_meeting_reads_only_that_meeting() {
    let (folder, store, orchard_id) = kept("line-commitments-one-meeting", orchard());
    let cellar_id = store
        .keep(
            "Cellar plan",
            holding(1_796_100_000_000, vec![line(2_000, LADDER, true)]),
        )
        .unwrap()
        .id;
    keep(&store, &orchard_id, 0, "Priya");
    keep(&store, &cellar_id, 0, "Sasha");

    let only = |id: &str| {
        store
            .list_commitments(Some(CommitmentFilter {
                meeting_id: Some(id.into()),
                include_stale: true,
                ..Default::default()
            }))
            .unwrap()
    };
    let orchard_only = only(&orchard_id);
    assert_eq!(orchard_only.commitments.len(), 1);
    assert_eq!(orchard_only.commitments[0].id.meeting_id, orchard_id);
    // The other meeting's person is not there: its file was not read.
    assert_eq!(orchard_only.owners, ["Priya"]);
    assert_eq!(only(&cellar_id).owners, ["Sasha"]);
    // Without a meeting, every one is read, as before.
    assert_eq!(
        store.list_commitments(None).unwrap().owners,
        ["Priya", "Sasha"]
    );
    drop(folder);
}

#[test]
fn nothing_is_kept_in_a_lab_run_or_without_a_history_folder() {
    let folder = Folder::new("line-off");
    let input = || KeepLineCommitmentInput {
        meeting_id: "0123456789abcdef0123456789abcdef".into(),
        line_index: 0,
        at_ms: 4_000,
        text: VALVE.into(),
        correction: for_person("Priya"),
    };
    let from_line = CommitmentId {
        meeting_id: input().meeting_id,
        notes_revision: 0,
        action_id: "fedcba9876543210fedcba9876543210".into(),
    };
    for store in [
        Store::open(Some(folder.root()), true),
        Store::open(None, false),
    ] {
        assert_eq!(store.keep_line_commitment(input()), Err(Error::Off));
        assert_eq!(store.remove_commitment(&from_line, 1), Err(Error::Off));
        let closed = UpdateCommitmentInput {
            id: from_line.clone(),
            meeting_revision: 1,
            correction: None,
            status: Some(CommitmentStatus::Closed),
        };
        assert_eq!(store.update_commitment(closed), Err(Error::Off));
    }
    assert!(!folder.root().exists());
}
