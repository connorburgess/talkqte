//! All content is fictional; every store is a temporary folder.

use super::tests::{content, Folder};
use super::*;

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

fn holding(lines: Vec<Line>) -> Content {
    let mut kept = content(1_000, "unused");
    kept.sources = Sources::Both;
    kept.transcript = lines;
    kept
}

fn orchard() -> Content {
    holding(vec![
        line(4_000, "The north valve sticks when it rains.", true),
        line(9_000, "The brass ladder is behind the shed.", false),
        echo(9_200, "The brass ladder is behind the shed."),
        line(20_000, "Order twine for the orchard by Friday.", true),
    ])
}

fn kept(name: &str, content: Content) -> (Folder, Store, String) {
    let folder = Folder::new(name);
    let store = folder.store();
    let id = store.keep("Orchard plan", content).unwrap().id;
    (folder, store, id)
}

fn marks(content: &Content) -> Vec<bool> {
    content.transcript.iter().map(|line| line.marked).collect()
}

fn saved_marks(store: &Store, id: &str) -> Vec<bool> {
    marks(&store.open_meeting(id).unwrap().content)
}

fn body(folder: &Folder, id: &str) -> PathBuf {
    folder.root().join(id).join(MEETING)
}

#[test]
fn a_mark_is_kept_and_written_only_on_marked_lines() {
    let (folder, _, id) = kept("marks-kept", orchard());
    assert_eq!(
        saved_marks(&folder.store(), &id),
        [true, false, false, true]
    );
    let file = fs::read_to_string(body(&folder, &id)).unwrap();
    assert_eq!(file.matches("\"marked\"").count(), 2);
    assert!(file.contains("\"version\": 1"));
}

#[test]
fn a_meeting_without_marks_or_with_an_odd_one_still_opens() {
    let (folder, store, id) = kept("marks-odd", orchard());
    let path = body(&folder, &id);
    let good = fs::read_to_string(&path).unwrap();
    let odd = [
        "null",
        "0",
        "1",
        "\"true\"",
        "[true]",
        "{\"at\": 4000}",
        "false",
    ];
    for value in odd {
        fs::write(
            &path,
            good.replace("\"marked\": true", &format!("\"marked\": {value}")),
        )
        .unwrap();
        assert_eq!(saved_marks(&store, &id), [false; 4], "{value}");
        assert_eq!(folder.store().list(None).unreadable, 0, "{value}");
    }
    // As every earlier version wrote it.
    let mut older: Value = serde_json::from_str(&good).unwrap();
    for line in older["transcript"].as_array_mut().unwrap() {
        line.as_object_mut().unwrap().remove("marked");
    }
    fs::write(&path, older.to_string()).unwrap();
    assert_eq!(saved_marks(&store, &id), [false; 4]);
}

#[test]
fn removing_and_undoing_changes_only_that_mark_in_the_meetings_file() {
    let (folder, store, id) = kept("marks-remove", orchard());
    let index = folder.root().join(INDEX);
    let listed = fs::read(&index).unwrap();
    let before = fs::read(body(&folder, &id)).unwrap();
    let mut expected = store.open_meeting(&id).unwrap();

    store.set_line_mark(&id, 1, 0, false).unwrap();
    expected.content.transcript[0].marked = false;
    assert_eq!(folder.store().open_meeting(&id).unwrap(), expected);
    // Asked twice, as by a second press.
    store.set_line_mark(&id, 1, 0, false).unwrap();
    assert_eq!(store.open_meeting(&id).unwrap(), expected);

    store.set_line_mark(&id, 1, 0, true).unwrap();
    assert_eq!(fs::read(body(&folder, &id)).unwrap(), before);
    assert_eq!(fs::read(&index).unwrap(), listed);
}

#[test]
fn a_mark_is_refused_for_another_revision_a_missing_line_or_an_echo() {
    let (folder, store, id) = kept("marks-refused", orchard());
    let before = fs::read(body(&folder, &id)).unwrap();
    for (revision, index, marked) in [(2, 0, false), (0, 0, false), (1, 4, false), (1, 2, true)] {
        let refused = store.set_line_mark(&id, revision, index, marked);
        assert_eq!(refused, Err(Error::MarkRevision), "{revision}, {index}");
    }
    assert!(store.set_line_mark("../escape", 1, 0, false).is_err());
    assert_eq!(fs::read(body(&folder, &id)).unwrap(), before);
    store.delete(&id).unwrap();
    assert!(store.set_line_mark(&id, 1, 0, false).is_err());
    assert!(!folder.root().join(&id).exists());
}

/// The revision stays, so what was made from it is still good, and an edit
/// that carries it still lands on the meeting without the mark.
#[test]
fn a_removal_leaves_everything_made_from_that_revision_usable() {
    let (_folder, store, id) = kept("marks-revision", orchard());
    let found = store.list(Some("twine"));
    let asked = Arc::new(AtomicBool::new(false));
    store.track_question(&id, asked.clone()).unwrap();
    let notes = Arc::new(AtomicBool::new(false));
    store.track_notes(&id, notes.clone()).unwrap();

    store.set_line_mark(&id, 1, 3, false).unwrap();
    assert!(!asked.load(Ordering::Acquire) && !notes.load(Ordering::Acquire));
    let after = store.list(Some("twine"));
    assert_eq!(after.meetings, found.meetings);
    assert_eq!(after.found, found.found);

    // Notes reviewed before the removal are saved, and leave it alone.
    let edited = store
        .edit_meeting_notes(&id, 1, Some("- Order twine.".into()))
        .unwrap();
    assert_eq!(edited.revision, 2);
    assert_eq!(saved_marks(&store, &id), [true, false, false, false]);
    // The Undo of the older page is refused.
    let undo = store.set_line_mark(&id, 1, 3, true);
    assert_eq!(undo, Err(Error::MarkRevision));
}

/// A mark and another edit at the same moment: both hold, or the mark is
/// refused. Neither is lost silently.
#[test]
fn a_removal_racing_another_edit_loses_neither() {
    for round in 0..20 {
        let (_folder, store, id) = kept("marks-race", orchard());
        let gate = std::sync::Barrier::new(2);
        let removed = std::thread::scope(|scope| {
            let edit = scope.spawn(|| {
                gate.wait();
                store.edit_meeting_notes(&id, 1, Some("- Order twine.".into()))
            });
            gate.wait();
            let removed = store.set_line_mark(&id, 1, 0, false);
            edit.join().unwrap().unwrap();
            removed
        });
        let now = store.open_meeting(&id).unwrap();
        assert_eq!(now.revision, 2, "{round}");
        let notes = now.content.effective_meeting_notes();
        assert_eq!(notes, Some("- Order twine."), "{round}");
        assert_eq!(now.content.transcript[0].marked, removed.is_err());
    }
}

/// The newer copy still holds every mark of its session; the saved meeting
/// lost one. Lines it lacks bring their own.
#[test]
fn the_saved_marks_win_for_lines_the_meeting_holds() {
    let (_folder, store, id) = kept("marks-update", orchard());
    store.set_line_mark(&id, 1, 0, false).unwrap();
    let mut newer = orchard();
    newer.transcript[1].marked = true;
    newer
        .transcript
        .push(line(30_000, "Bring the ladder.", true));
    for _ in 0..2 {
        store.update(&id, newer.clone()).unwrap();
        assert_eq!(saved_marks(&store, &id), [false, false, false, true, true]);
    }
}

#[test]
fn an_update_the_list_refuses_leaves_the_marks_as_they_were() {
    let (_folder, store, id) = kept("marks-refused-update", orchard());
    store.set_line_mark(&id, 1, 0, false).unwrap();
    store.fail_next_index_commit_for_test();
    let mut newer = orchard();
    newer
        .transcript
        .push(line(30_000, "Bring the ladder.", true));
    assert!(store.update(&id, newer).is_err());
    assert_eq!(saved_marks(&store, &id), [false, false, false, true]);
}

#[test]
fn lines_with_equal_times_or_words_keep_their_own_marks() {
    let yes = "Yes.";
    let by = |speaker, marked| Line {
        speaker_id: Some(speaker),
        ..line(5_000, yes, marked)
    };
    /// What it is, the saved lines, the newer copy's and the marks expected.
    type Case = (&'static str, Vec<Line>, Vec<Line>, Vec<bool>);
    let cases: Vec<Case> = vec![
        (
            "same words, other times",
            vec![line(1_000, yes, false), line(2_000, yes, true)],
            vec![line(1_000, yes, true), line(2_000, yes, false)],
            vec![false, true],
        ),
        (
            "same time, other words",
            vec![line(5_000, "No.", true), line(5_000, yes, false)],
            vec![line(5_000, "No.", false), line(5_000, yes, true)],
            vec![true, false],
        ),
        (
            "a later line with the same words",
            vec![line(1_000, yes, true), line(2_000, yes, false)],
            vec![line(2_000, yes, true)],
            vec![false],
        ),
        (
            "another line at the same time",
            vec![line(5_000, "No.", true), line(5_000, yes, false)],
            vec![line(5_000, yes, true)],
            vec![false],
        ),
        (
            "alike in everything: in order",
            vec![line(5_000, yes, false), line(5_000, yes, true)],
            vec![line(5_000, yes, true), line(5_000, yes, true)],
            vec![false, true],
        ),
        (
            "told apart by speaker, in another order",
            vec![by(0, true), by(1, false)],
            vec![by(1, true), by(0, false)],
            vec![false, true],
        ),
        (
            "one more of the same, said after the save",
            vec![line(5_000, yes, false)],
            vec![line(5_000, yes, true), line(5_000, yes, true)],
            vec![false, true],
        ),
        (
            "the copy of the echo was removed since",
            vec![echo(5_000, yes), line(5_000, yes, false)],
            vec![line(5_000, yes, true)],
            vec![false],
        ),
        (
            "the echo was kept as the person's own since",
            vec![line(5_000, yes, false), echo(5_000, yes)],
            vec![
                line(5_000, yes, true),
                Line {
                    echo: false,
                    ..echo(5_000, yes)
                },
            ],
            vec![false, false],
        ),
        (
            "a marked line is now a likely echo",
            vec![line(5_000, yes, true)],
            vec![echo(5_000, yes)],
            vec![false],
        ),
        (
            "nothing saved yet at that time",
            vec![line(1_000, "No.", false)],
            vec![line(5_000, yes, true)],
            vec![true],
        ),
    ];
    for (tag, saved, newer, expected) in cases {
        let mut newer = holding(newer);
        newer.take_saved_marks(&holding(saved));
        assert_eq!(marks(&newer), expected, "{tag}");
    }
}

/// What leaves the meeting's own page is the same with and without marks.
#[test]
fn exports_search_and_earlier_meetings_hold_nothing_about_marks() {
    let folder = Folder::new("marks-outside");
    let store = folder.store();
    let mut kept = orchard();
    kept.started_at_ms = 1_796_000_000_000;
    kept.meeting_notes = Some("## Decisions\n\n- Order twine for the orchard.".into());
    let id = store.keep("Orchard plan", kept).unwrap().id;
    let outside = || {
        let meeting = store.open_meeting(&id).unwrap();
        let focus = ["Order twine for the orchard".to_string()];
        let context = store
            .suggest_prior_context(&focus, Some("Orchard"), 5)
            .unwrap();
        assert!(!context.is_empty());
        let listing = store.list(Some("valve"));
        (
            meeting.markdown(),
            format!("{context:?}"),
            serde_json::to_string(&(listing.meetings, listing.found)).unwrap(),
        )
    };
    let with = outside();
    assert!(with.0.contains("The north valve sticks"));
    for index in [0, 3] {
        store.set_line_mark(&id, 1, index, false).unwrap();
    }
    assert_eq!(saved_marks(&store, &id), [false; 4]);
    assert_eq!(outside(), with);
}
