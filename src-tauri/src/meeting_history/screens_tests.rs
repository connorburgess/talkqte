//! Screens in the meeting store: what reads them, what does not, the limits
//! of a file, and removal from each file. All content is fictional.
use super::tests::{content, Folder};
use super::*;
use crate::screen_text::{Screen, MAX_BYTES, MAX_SCREENS};

/// Stands on the screens only.
const SHOWN: &str = "Quillhaven";

fn screen(n: usize, at_ms: u64) -> Screen {
    Screen {
        id: format!("{n:032x}"),
        at_ms,
        text: format!("{SHOWN} slide {n}\nCafé | 14 March"),
        picture: None,
    }
}

fn with_screens(started_at_ms: u64, count: usize) -> Content {
    let mut content = content(started_at_ms, "The café date is on the slide.");
    content.meeting_notes = Some("### Action items\n\n- Check the café date.\n".into());
    content.screens = (1..=count).map(|n| screen(n, n as u64 * 60_000)).collect();
    content
}

fn body(folder: &Folder, id: &str) -> PathBuf {
    folder.root().join(id).join(MEETING)
}

/// Every file under the store that holds `text`, temporary ones included.
fn holding(folder: &Folder, text: &str) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut folders = vec![folder.root()];
    while let Some(dir) = folders.pop() {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else if String::from_utf8_lossy(&fs::read(&path).unwrap()).contains(text) {
                found.push(path);
            }
        }
    }
    found
}

#[test]
fn screens_are_kept_with_the_meeting_and_older_files_load_without_them() {
    let folder = Folder::new("screens-kept");
    let store = folder.store();
    let id = store.keep("Café works", with_screens(1_000, 2)).unwrap().id;
    let meeting = folder.store().open_meeting(&id).unwrap();
    assert_eq!(
        meeting.content.screens,
        [screen(1, 60_000), screen(2, 120_000)]
    );
    // A meeting without any is written exactly as before the field.
    let plain = store.keep("No screen", with_screens(2_000, 0)).unwrap().id;
    let text = fs::read_to_string(body(&folder, &plain)).unwrap();
    assert!(!text.contains("screens"));
    let meeting = folder.store().open_meeting(&plain).unwrap();
    assert!(meeting.content.screens.is_empty());
}

#[test]
fn a_meeting_with_nothing_skipped_is_opened_as_before() {
    let folder = Folder::new("screens-opened");
    let store = folder.store();
    for (count, notes) in [(0, "The \"screens\" are booked."), (2, "")] {
        let mut content = with_screens(1_000, count);
        content.notes = notes.into();
        let id = store.keep("Café works", content).unwrap().id;
        assert_eq!(
            serde_json::to_string(&store.open_for_page(&id).unwrap()).unwrap(),
            serde_json::to_string(&store.open_meeting(&id).unwrap()).unwrap()
        );
    }
    assert!(store.open_for_page("../x").is_err());
}

#[test]
fn damaged_screens_never_cost_the_meeting() {
    let folder = Folder::new("screens-damaged");
    let store = folder.store();
    let id = store.keep("Café works", with_screens(1_000, 1)).unwrap().id;
    let path = body(&folder, &id);
    let good: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let one = good["screens"][0].clone();
    let with = |key: &str, value: Value| {
        let mut screen = one.clone();
        screen["id"] = Value::from("f".repeat(32));
        screen[key] = value;
        screen
    };
    let long = "x".repeat(2_001);
    for (screens, left) in [
        (Value::Null, 0),
        (Value::from("text"), 0),
        (serde_json::json!([3, one, one]), 1),
        (serde_json::json!([with("id", "../x".into()), one]), 1),
        (serde_json::json!([with("text", " ".into()), one]), 1),
        (serde_json::json!([with("text", "a\u{0}b".into()), one]), 1),
        (serde_json::json!([with("text", long.into()), one]), 1),
        (serde_json::json!([with("atMs", (-1).into()), one]), 1),
    ] {
        let mut file = good.clone();
        file["screens"] = screens.clone();
        fs::write(&path, serde_json::to_vec(&file).unwrap()).unwrap();
        let meeting = folder.store().open_meeting(&id).unwrap();
        assert_eq!(meeting.content.screens.len(), left, "{screens}");
        assert_eq!(meeting.content.transcript.len(), 1);
    }
}

#[test]
fn nothing_but_ask_reads_a_screen() {
    let folder = Folder::new("screens-apart");
    let store = folder.store();
    let mut refs = Vec::new();
    for count in [2, 0] {
        let content = with_screens(1_000, count);
        let summary = store.keep("Café works", content).unwrap();
        refs.push(MeetingRef {
            id: summary.id,
            revision: summary.revision,
        });
    }
    let open = |at: usize| store.open_meeting(&refs[at].id).unwrap();
    let (shown, plain) = (open(0), open(1));
    assert_eq!(shown.content.screens.len(), 2);
    // The export, search, prior context and the list entry.
    assert_eq!(shown.markdown(), plain.markdown());
    assert!(!shown.markdown().contains(SHOWN));
    assert!(store.list(Some(SHOWN)).meetings.is_empty());
    assert_eq!(store.list(Some("café date")).meetings.len(), 2);
    assert_eq!(
        shown.context_item().unwrap().excerpt,
        plain.context_item().unwrap().excerpt
    );
    let context = store
        .suggest_prior_context(&[SHOWN.into()], Some("Café"), 5)
        .unwrap();
    assert_eq!(context.len(), 2);
    assert!(!serde_json::to_string(&context).unwrap().contains(SHOWN));
    // Series pages.
    let series = store.create_series("Café works", &refs).unwrap();
    let page = store.read_series_loose_ends(&series.id).unwrap();
    let page = serde_json::to_string(&page).unwrap();
    assert!(page.contains("Check the café date") && !page.contains(SHOWN));
    assert_eq!(holding(&folder, SHOWN), [body(&folder, &refs[0].id)]);
}

#[test]
fn a_full_set_of_screens_leaves_the_file_far_under_its_limit() {
    let folder = Folder::new("screens-full");
    let store = folder.store();
    let mut content = with_screens(1_000, 0);
    let text = "\"".repeat(2_000);
    content.screens = (0..MAX_SCREENS)
        .map(|n| Screen {
            text: text.clone(),
            ..screen(n, n as u64)
        })
        .collect();
    assert!(!content.valid());
    assert_eq!(store.keep("Too many", content.clone()), Err(Error::Invalid));
    crate::screen_text::fit(&mut content.screens);
    let id = store.keep("Full", content).unwrap().id;
    let size = fs::metadata(body(&folder, &id)).unwrap().len();
    assert!(size > MAX_BYTES as u64 / 2 && size < MAX_MEETING_BYTES / 32);
}

#[test]
fn screens_give_way_before_a_large_meeting_is_refused() {
    let folder = Folder::new("screens-large");
    let store = folder.store();
    // A transcript that alone is just under the file's limit.
    let mut large = with_screens(1_000, 0);
    let line = large.transcript[0].clone();
    let text = "y".repeat(MAX_LINE_CHARS);
    let lines = usize::try_from(MAX_MEETING_BYTES).unwrap() / (MAX_LINE_CHARS + 70) - 2;
    large.transcript = vec![Line { text, ..line }; lines];
    large.cue_outcome_history = Some(super::tests::cue_history(1, 0));
    let plain = store.keep("Large", large.clone()).unwrap().id;
    let room = MAX_MEETING_BYTES - fs::metadata(body(&folder, &plain)).unwrap().len();
    let fits = usize::try_from(room).unwrap() / 2_000;
    let count = fits + 20;
    large.screens = (1..=count)
        .map(|n| Screen {
            text: "z".repeat(2_000),
            ..screen(n, n as u64)
        })
        .collect();
    assert!(large.valid(), "{count} screens");
    let id = store.keep("Large with screens", large.clone()).unwrap().id;
    let saved = store.open_meeting(&id).unwrap().content;
    assert_eq!(saved.transcript.len(), lines);
    assert!(saved.screens.len() < count);
    // They go before the record of cues.
    let recorded = |content: &Content| {
        let history = content.cue_outcome_history.as_ref();
        history.is_some_and(|history| history.unavailable.is_none())
    };
    assert!(recorded(&saved));
    // The newest stay.
    assert_eq!(saved.screens.last(), large.screens.last());
    // The recovery copy the same way.
    let copy = Recovery {
        title: None,
        kept_id: None,
        content: large,
        recording: None,
    };
    store.write_recovery(&copy).unwrap();
    let copy = store.read_recovery().unwrap().content;
    assert_eq!(copy.transcript.len(), lines);
    assert!(copy.screens.len() < count);
    assert!(recorded(&copy));
}

#[test]
fn removing_all_clears_what_the_reader_skipped_and_opening_clears_nothing() {
    let folder = Folder::new("screens-skipped");
    let store = folder.store();
    let id = store.keep("Café works", with_screens(1_000, 1)).unwrap().id;
    let path = body(&folder, &id);
    let good: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let one = good["screens"][0].clone();
    let damaged = serde_json::json!({"id":"x","atMs":1,"text":SHOWN});
    let over: Vec<Value> = (0..=MAX_SCREENS)
        .map(|n| serde_json::to_value(screen(n + 1, n as u64)).unwrap())
        .collect();
    for (screens, shown) in [
        (serde_json::json!([damaged]), 0),
        (serde_json::json!([damaged, one]), 1),
        (serde_json::json!({"text":SHOWN}), 0),
        (Value::from(SHOWN), 0),
        (Value::from(over), MAX_SCREENS),
    ] {
        let mut file = good.clone();
        file["screens"] = screens;
        let bytes = serde_json::to_vec(&file).unwrap();
        fs::write(&path, &bytes).unwrap();
        let store = folder.store();
        let open = store.open_meeting(&id).unwrap();
        assert_eq!(open.content.screens.len(), shown);
        let page = |store: &Store| serde_json::to_value(store.open_for_page(&id).unwrap()).unwrap();
        assert_eq!(page(&store)["screensSkipped"], true);
        assert_eq!(fs::read(&path).unwrap(), bytes);
        let (now, gone) = store.remove_screens(&id, open.revision, None).unwrap();
        assert_eq!((gone.len(), now.revision), (shown, open.revision + 1));
        assert!(holding(&folder, SHOWN).is_empty());
        assert!(page(&store).get("screensSkipped").is_none());
        assert_eq!(now.content.transcript, open.content.transcript);
        // With nothing left, nothing is written.
        let bytes = fs::read(&path).unwrap();
        let (same, _) = store.remove_screens(&id, now.revision, None).unwrap();
        assert_eq!((same, fs::read(&path).unwrap()), (now, bytes));
    }
}

#[test]
fn removing_one_screen_and_then_all_leaves_none_on_disk() {
    let folder = Folder::new("screens-removed");
    let store = folder.store();
    let saved = store.keep("Café works", with_screens(1_000, 3)).unwrap();
    // What a crash in an earlier version of the file left beside it.
    let left = body(&folder, &saved.id).with_file_name(".meeting.json.999999999.tmp");
    fs::copy(body(&folder, &saved.id), &left).unwrap();
    let question = Arc::new(AtomicBool::new(false));
    store.track_question(&saved.id, question.clone()).unwrap();

    let two = screen(2, 0).id;
    let (now, gone) = store
        .remove_screens(&saved.id, saved.revision, Some(&two))
        .unwrap();
    assert_eq!(gone, std::slice::from_ref(&two));
    assert_eq!(now.content.screens, [screen(1, 60_000), screen(3, 180_000)]);
    assert_eq!(now.revision, saved.revision + 1);
    assert_eq!(store.open_meeting(&saved.id).unwrap(), now);
    assert!(question.load(Ordering::Acquire), "it would have sent it");
    assert!(holding(&folder, &format!("{SHOWN} slide 2")).is_empty());

    // The page it was asked from is out of date.
    let stale = store.remove_screens(&saved.id, saved.revision, None);
    assert_eq!(stale.unwrap_err(), Error::Revision);
    // One that is not there changes nothing.
    let same = store.remove_screens(&saved.id, now.revision, Some(&two));
    assert_eq!(same.unwrap(), (now.clone(), vec![]));
    let (now, gone) = store.remove_screens(&saved.id, now.revision, None).unwrap();
    assert_eq!((now.content.screens.len(), gone.len()), (0, 2));
    assert!(holding(&folder, SHOWN).is_empty());
    assert!(holding(&folder, "\"screens\"").is_empty());
    assert_eq!(now.content.transcript.len(), 1);
}

#[test]
fn a_removal_the_disk_refuses_leaves_the_meeting_as_it_was() {
    let folder = Folder::new("screens-refused");
    let store = folder.store();
    let saved = store.keep("Café works", with_screens(1_000, 2)).unwrap();
    let before = fs::read(body(&folder, &saved.id)).unwrap();
    store.fail_next_summary_commit_for_test(&saved.id);
    let refused = store.remove_screens(&saved.id, saved.revision, None);
    assert_eq!(refused.unwrap_err(), Error::Write);
    assert_eq!(fs::read(body(&folder, &saved.id)).unwrap(), before);
    // If only the list is refused, the screens are gone all the same.
    store.fail_next_index_commit_for_test();
    store
        .remove_screens(&saved.id, saved.revision, None)
        .unwrap();
    assert!(holding(&folder, SHOWN).is_empty());
    let after = folder.store().open_meeting(&saved.id).unwrap();
    assert!(after.content.screens.is_empty());
}
