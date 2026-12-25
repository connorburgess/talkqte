//! All content is fictional; every store is a temporary folder.

use super::search::{FoundIn, Hit, Place, MAX_EXCERPT_CHARS, MAX_PLACED_MEETINGS};
use super::tests::{content, Folder};
use super::*;

fn line(at_ms: u64, text: &str) -> Line {
    Line {
        at_ms,
        end_ms: None,
        label: Some(Label::Them),
        echo: false,
        marked: false,
        speaker_id: None,
        text: text.into(),
    }
}

/// A meeting in the folder Harvest with a word of its own in every place.
fn orchard() -> Content {
    let mut kept = content(1_000, "unused");
    kept.sources = Sources::Both;
    kept.transcript = vec![
        line(4_000, "The north valve sticks when it rains."),
        Line {
            speaker_id: Some(1),
            ..line(9_000, "The brass ladder is behind the shed.")
        },
        Line {
            label: Some(Label::You),
            echo: true,
            ..line(12_000, "The brass ladder and the rope are behind the shed.")
        },
        line(20_000, "A second brass ladder arrives Friday."),
    ];
    kept.speaker_names = BTreeMap::from([(1, "Priya".to_string())]);
    kept.notes = "Bring gloves.\n\nAsk about the brass key.".into();
    kept.meeting_notes = Some("## Decisions\n\n- Paint the ladder green.\n- Order twine.".into());
    kept.cues = vec![Cue {
        at_ms: 21_000,
        kind: "Timing".into(),
        question: "Which Friday do we mean?".into(),
        evidence: "A second brass ladder arrives Friday.".into(),
    }];
    kept
}

fn kept(name: &str, title: &str, content: Content) -> (Folder, Store, String) {
    let folder = Folder::new(name);
    let store = folder.store();
    let id = store.keep(title, content).unwrap().id;
    (folder, store, id)
}

fn found(store: &Store, query: &str) -> FoundIn {
    let listing = store.list(Some(query));
    assert_eq!(listing.found.len(), 1, "{query}");
    listing.found.into_iter().next().unwrap()
}

fn hit(found: &FoundIn, place: Place) -> &Hit {
    found.hits.iter().find(|hit| hit.place == place).unwrap()
}

fn places(found: &FoundIn) -> Vec<Place> {
    found.hits.iter().map(|hit| hit.place).collect()
}

#[test]
fn a_line_with_every_word_is_offered_once_per_place_with_its_time_and_speaker() {
    let (_folder, store, id) = kept("whole", "Orchard planning", orchard());
    let result = found(&store, "LADDER  brass ladder");
    assert_eq!(result.id, id);
    assert_eq!(result.revision, store.open_meeting(&id).unwrap().revision);
    assert!(result.whole);
    // The notes hold only one of the words each, so they are not offered.
    assert_eq!(places(&result), [Place::Transcript, Place::Cue]);
    let spoken = hit(&result, Place::Transcript);
    assert_eq!((spoken.line, spoken.at_ms), (Some(1), Some(9_000)));
    assert_eq!(spoken.speaker.as_deref(), Some("Priya"));
    assert_eq!(spoken.excerpt, "The brass ladder is behind the shed.");
    // One other spoken line; the echo is not counted.
    assert_eq!((spoken.words, spoken.more, spoken.echo), (2, 1, false));
    assert_eq!(hit(&result, Place::Cue).line, Some(0));
}

#[test]
fn words_found_only_in_different_lines_are_never_called_a_whole_match() {
    let (_folder, store, _) = kept("partial", "Orchard planning", orchard());
    let result = found(&store, "orchard brass gloves shed");
    assert!(!result.whole);
    // Closest first, then in the places' order.
    assert_eq!(
        places(&result),
        [Place::Transcript, Place::Notes, Place::Cue, Place::Title]
    );
    assert_eq!(
        result.hits.iter().map(|hit| hit.words).collect::<Vec<_>>(),
        [2, 1, 1, 1]
    );
    assert_eq!(hit(&result, Place::Notes).excerpt, "Bring gloves.");
    assert!(result.hits.iter().all(|hit| hit.more == 0));
    // Every word must still occur somewhere for the meeting to match.
    let none = store.list(Some("orchard brass zeppelin"));
    assert!(none.meetings.is_empty() && none.found.is_empty());
}

#[test]
fn an_echo_is_offered_only_when_no_spoken_line_holds_as_many_words() {
    let (_folder, store, _) = kept("echo", "Orchard planning", orchard());
    assert!(!hit(&found(&store, "shed"), Place::Transcript).echo);
    let echo = found(&store, "rope");
    let echo = hit(&echo, Place::Transcript);
    assert_eq!((echo.line, echo.echo), (Some(2), true));
    assert_eq!(echo.speaker.as_deref(), Some("You"));
}

#[test]
fn notes_title_folder_and_speaker_names_name_their_own_line() {
    let (_folder, store, id) = kept("places", "Orchard planning", orchard());
    store.create_folder("Harvest").unwrap();
    store.set_folder(&id, Some("Harvest")).unwrap();

    let notes = found(&store, "brass key");
    assert_eq!(hit(&notes, Place::Notes).line, Some(2));
    let summary = found(&store, "green");
    let summary = hit(&summary, Place::MeetingNotes);
    assert_eq!(summary.line, Some(2));
    assert_eq!(summary.excerpt, "Paint the ladder green.", "no list mark");
    let folder = found(&store, "harvest");
    assert_eq!(places(&folder), [Place::Folder]);
    assert_eq!(folder.hits[0].line, None);
    let title = found(&store, "orchard");
    assert_eq!(places(&title), [Place::Title]);
    // A name leads to that person's first line.
    let name = found(&store, "priya");
    assert_eq!(places(&name), [Place::Speaker]);
    assert_eq!(name.hits[0].line, Some(1));

    // Once joined to another speaker, the name is no longer on those lines.
    store.rename_speaker(&id, 1, "Priya").unwrap();
    let mut joined = orchard();
    joined.speaker_names.insert(2, "Sam".into());
    joined.speaker_merges = BTreeMap::from([(1, 2)]);
    joined.transcript.push(Line {
        speaker_id: Some(2),
        ..line(30_000, "Noted.")
    });
    let (_folder, store, _) = kept("joined", "Orchard planning", joined);
    assert_eq!(
        found(&store, "priya").hits[0].excerpt,
        "Priya, now shown as Sam"
    );
}

#[test]
fn a_kept_edit_of_the_meeting_notes_is_what_a_line_counts_in() {
    let (_folder, store, id) = kept("edited", "Orchard planning", orchard());
    let revision = store.open_meeting(&id).unwrap().revision;
    store
        .edit_meeting_notes(&id, revision, Some("One.\nTwo.\nPaint it green.".into()))
        .unwrap();
    let result = found(&store, "green");
    assert_eq!(hit(&result, Place::MeetingNotes).line, Some(2));
    assert_eq!(result.revision, revision + 1);
}

#[test]
fn a_long_line_is_cut_around_the_word_without_breaking_a_character() {
    let mut long = orchard();
    // Characters of several bytes, and one whose lowercase is longer.
    let padding = "İstanbul çiçek 🌱 ".repeat(40);
    long.transcript = vec![line(1_000, &format!("{padding}zeppelin {padding}"))];
    let (_folder, store, _) = kept("long", "Orchard planning", long);
    let result = found(&store, "zeppelin");
    let excerpt = &hit(&result, Place::Transcript).excerpt;
    assert!(excerpt.contains(" zeppelin "), "{excerpt}");
    assert!(excerpt.starts_with('…') && excerpt.ends_with('…'));
    assert!(excerpt.chars().count() <= MAX_EXCERPT_CHARS + 2);

    let mut unbroken = orchard();
    unbroken.transcript = vec![line(1_000, &"x".repeat(1_000))];
    let (_folder, store, _) = kept("unbroken", "Orchard planning", unbroken);
    let result = found(&store, &"x".repeat(200));
    let excerpt = &hit(&result, Place::Transcript).excerpt;
    assert_eq!(excerpt.chars().count(), MAX_EXCERPT_CHARS + 1);
}

#[test]
fn excerpts_are_bounded_never_written_and_absent_without_a_search() {
    let folder = Folder::new("bounded");
    let store = folder.store();
    for meeting in 0..MAX_PLACED_MEETINGS as u64 + 5 {
        let mut kept = orchard();
        kept.started_at_ms = meeting;
        store.keep("Orchard planning", kept).unwrap();
    }
    let all = store.list(Some("ladder"));
    assert_eq!(all.meetings.len(), MAX_PLACED_MEETINGS + 5);
    assert_eq!(all.found.len(), MAX_PLACED_MEETINGS);
    let listed = all.meetings.iter().map(|meeting| &meeting.id);
    assert!(listed.zip(&all.found).all(|(id, found)| *id == found.id));

    let index = fs::read_to_string(folder.root().join(INDEX)).unwrap();
    assert!(!index.contains("brass"));
    let plain = serde_json::to_value(store.list(Some("  "))).unwrap();
    assert!(plain.get("found").is_none() && plain.get("searchWords").is_none());
}

#[test]
fn a_result_reaches_the_page_with_only_the_fields_that_apply() {
    let (_folder, store, id) = kept("wire", "Orchard planning", orchard());
    let sent = serde_json::to_value(store.list(Some("rope"))).unwrap();
    assert_eq!(sent["searchWords"], serde_json::json!(["rope"]));
    assert_eq!(
        sent["found"],
        serde_json::json!([{
            "id": id,
            "revision": 1,
            "whole": true,
            "hits": [{
                "place": "transcript",
                "line": 2,
                "atMs": 12_000,
                "speaker": "You",
                "echo": true,
                "excerpt": "The brass ladder and the rope are behind the shed.",
                "words": 1,
            }],
        }])
    );
}
