//! A crash while a meeting is saved for the first time: its file is written
//! before the list of meetings names it. Fictional speech and a synthetic
//! encoder, through the app's own functions.
use super::*;

const PREPARED: &str = "before the first save's list is prepared";
const WRITTEN: &str = "after the first save's file";
const LISTED: &str = "after the first save's list";

/// Everything the save writes that is not yet in place is named after the
/// process. The next launch is another one.
fn as_another_process(dir: &Path) {
    let own = format!(".{}.tmp", std::process::id());
    for path in files(dir).into_keys() {
        let name = path.file_name().unwrap().to_str().unwrap();
        if let Some(stem) = name.strip_suffix(&own) {
            fs::rename(&path, path.with_file_name(format!("{stem}.1.tmp"))).unwrap();
        }
    }
}

/// The app crashes at `point` while `save` runs.
fn crash<T>(app: &App, point: &'static str, save: impl FnOnce() -> T) {
    app.store.interrupt_linked_for_test(point);
    let save = std::panic::AssertUnwindSafe(save);
    assert!(std::panic::catch_unwind(save).is_err(), "{point}");
    as_another_process(&app.root());
}

/// A recorded meeting whose first save, at Stop, crashes at `point`.
fn crashed_first_save(point: &'static str, mode: AfterSessionKeep) -> App {
    let app = App::new();
    app.start(Some(SIBLING), true, false);
    crash(&app, point, || {
        app.stop_as_app(mode, mode != AfterSessionKeep::Auto)
    });
    app
}

/// Deletes the one saved meeting, or discards the offer. Then nothing said or
/// recorded is on disk.
fn assert_removable(app: App, tag: &str) {
    if offered(&app).is_some() {
        answer(&app, false).unwrap();
    }
    for meeting in app.store.list(None).meetings {
        app.store.delete(&meeting.id).unwrap();
    }
    assert_eq!(
        holding(&app.data.0, SIBLING),
        Vec::<PathBuf>::new(),
        "{tag}"
    );
    assert_eq!(audio_files(&app.data.0), 0, "{tag}");
}

fn removable_after_a_crash(point: &'static str) {
    for mode in MODES {
        let app = relaunched(crashed_first_save(point, mode), mode);
        assert_removable(app, &format!("{mode:?}, {point}"));
    }
}

#[test]
fn a_crash_before_the_file_is_in_place_leaves_no_text_that_cannot_be_removed() {
    removable_after_a_crash(PREPARED);
}

#[test]
fn a_crash_between_the_file_and_the_list_leaves_no_text_that_cannot_be_removed() {
    removable_after_a_crash(WRITTEN);
}

/// One meeting, with its text once and its audio, and nothing to answer.
fn assert_saved_once(app: &App, word: &str, tag: &str) {
    assert_eq!(on_screen(app), NOTHING, "{tag}");
    let list = app.store.list(None);
    assert_eq!((list.meetings.len(), list.unreadable), (1, 0), "{tag}");
    let id = &list.meetings[0].id;
    let text = app.store.open_meeting(id).unwrap().content.transcript;
    assert_eq!(text.len(), 1, "{tag}");
    assert!(text[0].text.contains(word), "{tag}");
    assert_eq!(audio(&app.root(), id), (vec![0], vec![]), "{tag}");
    assert!(live_recordings(&app.root()).is_empty(), "{tag}");
    let held = holding(&app.root(), word);
    let own = [
        app.root().join("index.json"),
        app.root().join(id).join("meeting.json"),
    ];
    assert!(
        held.iter().all(|path| own.contains(path)),
        "{tag}: {held:?}"
    );
}

/// The save was asked for, so the next launch finishes it.
#[test]
fn the_next_launch_finishes_a_first_save_once() {
    for mode in MODES {
        for point in [PREPARED, WRITTEN, LISTED] {
            let tag = format!("{mode:?}, {point}");
            let mut app = crashed_first_save(point, mode);
            for _ in 0..2 {
                app = relaunched(app, mode);
                assert_saved_once(&app, SIBLING, &tag);
            }
        }
    }
}

#[test]
fn a_keep_of_an_offer_that_crashes_saves_the_meeting_once() {
    for queued in [false, true] {
        for point in [PREPARED, "after a queued copy's intent", WRITTEN, LISTED] {
            if !queued && point.contains("queued") {
                continue;
            }
            let tag = format!("queued: {queued}, {point}");
            let mut app = crashed(AfterSessionKeep::Ask);
            if queued {
                app.start(Some(SIBLING), true, false);
                app.checkpoint();
            }
            crash(&app, point, || answer(&app, true));
            app = relaunched(app, AfterSessionKeep::Ask);
            if queued {
                if point == PREPARED {
                    // Nothing of it was saved yet, so it is asked again.
                    assert_eq!(on_screen(&app), showing(RECOVERED, 1), "{tag}");
                    answer(&app, true).unwrap().unwrap();
                }
                assert_eq!(on_screen(&app), showing(SIBLING, 0), "{tag}");
                answer(&app, false).unwrap();
            }
            assert_saved_once(&app, RECOVERED, &tag);
        }
    }
}

#[test]
fn a_queued_copy_discarded_after_its_keep_crashed_leaves_nothing() {
    let app = crashed(AfterSessionKeep::Ask);
    app.start(Some(SIBLING), true, false);
    app.checkpoint();
    crash(&app, PREPARED, || answer(&app, true));
    let app = relaunched(app, AfterSessionKeep::Ask);
    assert_eq!(on_screen(&app), showing(RECOVERED, 1));
    answer(&app, false).unwrap();
    let left = holding(&app.root(), RECOVERED);
    assert_eq!(left, Vec::<PathBuf>::new());
}

/// The meeting folder that a crash left.
fn left_folder(root: &Path) -> PathBuf {
    let folders = fs::read_dir(root).unwrap().flatten().map(|e| e.path());
    let hidden = |path: &PathBuf| path.file_name().unwrap().to_str().unwrap().starts_with('.');
    let mut folders = folders.filter(|path| path.is_dir() && !hidden(path));
    let folder = folders.next().unwrap();
    assert_eq!(folders.next(), None);
    folder
}

#[test]
fn a_file_cut_short_by_the_crash_leaves_the_question_and_goes() {
    for crash_again in [false, true] {
        for keep in [false, true] {
            let tag = format!("crash again: {crash_again}, keep: {keep}");
            let app = crashed_first_save(PREPARED, AfterSessionKeep::Ask);
            let folder = left_folder(&app.root());
            let cut = folder.join(".meeting.json.1.tmp");
            let whole = fs::read(&cut).unwrap();
            fs::write(&cut, &whole[..whole.len() - 20]).unwrap();
            if crash_again {
                crash(&app, "while clearing a first save", || {
                    launch(&app.root(), AfterSessionKeep::Ask)
                });
            }
            let app = relaunched(app, AfterSessionKeep::Ask);
            assert!(!folder.exists(), "{tag}");
            assert_eq!(on_screen(&app), showing(SIBLING, 0), "{tag}");
            answer(&app, keep).unwrap();
            if keep {
                assert_saved_once(&app, SIBLING, &tag);
            } else {
                assert_removable(app, &tag);
            }
        }
    }
}

#[test]
fn a_crash_while_a_first_save_is_finished_or_taken_back_loses_nothing() {
    for point in [
        "before a first save is listed",
        "after a first save is listed",
    ] {
        let app = crashed_first_save(WRITTEN, AfterSessionKeep::Ask);
        crash(&app, point, || launch(&app.root(), AfterSessionKeep::Ask));
        let app = relaunched(app, AfterSessionKeep::Ask);
        assert_saved_once(&app, SIBLING, point);
    }
    for (point, saved) in [
        ("before taking back a first save", true),
        ("while clearing a first save", false),
    ] {
        let app = App::new();
        app.start(Some(SIBLING), true, false);
        app.store.fail_next_index_commit_for_test();
        crash(&app, point, || {
            app.stop_as_app(AfterSessionKeep::Auto, false)
        });
        let app = relaunched(app, AfterSessionKeep::Auto);
        if !saved {
            assert_eq!(on_screen(&app), showing(SIBLING, 0), "{point}");
            answer(&app, true).unwrap().unwrap();
        }
        assert_saved_once(&app, SIBLING, point);
    }
}

/// The list was refused, and the disk does not let go of the file either.
#[test]
fn a_first_save_that_cannot_be_taken_back_is_kept_once_or_discarded_whole() {
    for way in ["keep", "discard", "discard, refused once", "quit"] {
        let app = App::new();
        app.start(Some(SIBLING), true, false);
        app.store.refuse_undo_for_test();
        failed_save(&app, AfterSessionKeep::Auto);
        let folder = left_folder(&app.root());
        assert!(folder.join("meeting.json").exists(), "{way}");
        match way {
            "keep" => {
                app.keep();
            }
            "quit" => {}
            _ => {
                if way != "discard" {
                    app.store.refuse_undo_for_test();
                    assert!(go_home(&app, true).is_err(), "{way}");
                    assert_eq!(audio_files(&app.root()), 1, "{way}");
                }
                go_home(&app, true).unwrap();
                assert!(holding(&app.root(), SIBLING).is_empty(), "{way}");
                assert_eq!(audio_files(&app.root()), 0, "{way}");
            }
        }
        let app = relaunched(app, AfterSessionKeep::Auto);
        if way.starts_with("discard") {
            assert_eq!(on_screen(&app), NOTHING, "{way}");
            assert_removable(app, way);
        } else {
            assert_saved_once(&app, SIBLING, way);
        }
    }
}

/// Every file but the mark that a first save leaves until it is listed.
fn unmarked(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut files = files(root);
    files.retain(|path, _| !path.ends_with(".first-save"));
    files
}

#[test]
fn a_list_that_cannot_be_read_costs_nothing_and_asks_nothing() {
    let app = App::new();
    let other = Content {
        notes: "Fictional harbor notes.".into(),
        ..Content::default()
    };
    app.store.keep("Harbor", other).unwrap();
    app.start(Some(SIBLING), true, false);
    crash(&app, WRITTEN, || {
        app.stop_as_app(AfterSessionKeep::Ask, true)
    });
    let list = app.root().join("index.json");
    let good = fs::read(&list).unwrap();
    for damaged in [&b"{"[..], br#"{"version":99,"meetings":[]}"#] {
        fs::write(&list, damaged).unwrap();
        let before = files(&app.root());
        let store = launch(&app.root(), AfterSessionKeep::Ask);
        // Discard could not take the text back, so there is no question yet.
        assert_eq!(store.1, None);
        assert_eq!(files(&app.root()), before);
    }
    fs::write(&list, good).unwrap();
    let app = relaunched(app, AfterSessionKeep::Ask);
    assert_eq!(on_screen(&app), NOTHING);
    assert_eq!(app.store.list(None).meetings.len(), 2);
    assert_eq!(audio_files(&app.root()), 1);
}

/// A full list, or one the disk refuses, is tried again at the next launch.
#[test]
fn a_first_save_that_cannot_be_listed_yet_waits_unasked() {
    let app = crashed_first_save(WRITTEN, AfterSessionKeep::Ask);
    app.store.fail_next_index_commit_for_test();
    let (store, offer) = launch(&app.root(), AfterSessionKeep::Ask);
    assert_eq!(offer, None);
    let list = store.list(None);
    assert_eq!((list.meetings.len(), list.unreadable), (0, 1));
    drop(store);
    let app = relaunched(app, AfterSessionKeep::Ask);
    assert_saved_once(&app, SIBLING, "listed later");
}

#[test]
fn a_first_save_waits_until_a_full_list_has_room() {
    let app = App::new();
    app.start(Some(SIBLING), true, false);
    crash(&app, LISTED, || {
        app.stop_as_app(AfterSessionKeep::Ask, true)
    });
    let index = app.root().join("index.json");
    let mut list: serde_json::Value = serde_json::from_slice(&fs::read(&index).unwrap()).unwrap();
    let mut entry = list["meetings"][0].clone();
    entry["recordingIds"] = serde_json::json!([]);
    let entries = (0..crate::meeting_history::MAX_MEETINGS).map(|n| {
        entry["id"] = format!("{n:032x}").into();
        entry.clone()
    });
    list["meetings"] = entries.collect();
    list["order"] = serde_json::json!([]);
    fs::write(&index, serde_json::to_vec(&list).unwrap()).unwrap();
    let app = relaunched(app, AfterSessionKeep::Ask);
    assert_eq!(on_screen(&app), NOTHING);
    assert!(app.store.list(None).meetings.is_empty());
    list["meetings"].as_array_mut().unwrap().pop();
    fs::write(&index, serde_json::to_vec(&list).unwrap()).unwrap();
    let app = relaunched(app, AfterSessionKeep::Ask);
    assert_eq!(on_screen(&app), NOTHING);
    assert_eq!(app.store.list(None).meetings.len(), 1);
    assert_eq!(audio_files(&app.root()), 1);
}

#[test]
fn an_older_or_missing_list_never_costs_a_saved_meeting() {
    for marked in [false, true] {
        for list in ["older", "missing"] {
            let tag = format!("marked: {marked}, {list}");
            let app = App::new();
            let notes = |notes: &str| Content {
                notes: notes.into(),
                ..Content::default()
            };
            app.store.keep("Harbor", notes("Fictional one.")).unwrap();
            let index = app.root().join("index.json");
            let older = fs::read(&index).unwrap();
            app.start(Some(SIBLING), true, false);
            let id = if marked {
                // Listed, but the crash left the mark.
                crash(&app, LISTED, || {
                    app.stop_as_app(AfterSessionKeep::Ask, true)
                });
                app.store.list(None).meetings[0].id.clone()
            } else {
                app.stop(AfterSessionKeep::Ask, false);
                app.keep().0
            };
            if list == "older" {
                fs::write(&index, older).unwrap();
            } else {
                fs::remove_file(&index).unwrap();
            }
            let folders = |files: BTreeMap<PathBuf, Vec<u8>>| -> Vec<_> {
                let bodies = files.into_iter();
                bodies
                    .filter(|(path, _)| path.ends_with("meeting.json"))
                    .collect()
            };
            let before = folders(unmarked(&app.root()));
            assert_eq!(before.len(), 2, "{tag}");
            let mut app = app;
            for _ in 0..2 {
                app = relaunched(app, AfterSessionKeep::Ask);
                assert_eq!(on_screen(&app), NOTHING, "{tag}");
                assert_eq!(folders(unmarked(&app.root())), before, "{tag}");
                assert_eq!(audio_files(&app.root()), 1, "{tag}");
            }
            let listed = app.store.list(None).meetings;
            assert_eq!(listed.iter().any(|entry| entry.id == id), marked, "{tag}");
        }
    }
}

/// Changed since its first save, so the mark no longer proves anything.
#[test]
fn a_marked_meeting_that_was_changed_later_is_left_alone() {
    let app = App::new();
    app.start(Some(SIBLING), false, false);
    crash(&app, LISTED, || {
        app.stop_as_app(AfterSessionKeep::Ask, true)
    });
    let store = Store::open(Some(app.root()), false);
    let id = store.list(None).meetings[0].id.clone();
    store.rename(&id, "Harbor review").unwrap();
    fs::remove_file(app.root().join("index.json")).unwrap();
    let _ = fs::remove_file(app.root().join("recovery.json"));
    let before = files(&app.root());
    let (_, offer) = launch(&app.root(), AfterSessionKeep::Ask);
    assert_eq!(offer, None);
    assert_eq!(files(&app.root()), before);
}

#[test]
fn a_deleted_meeting_put_back_from_a_backup_is_not_listed_again() {
    let app = crashed_first_save(WRITTEN, AfterSessionKeep::Ask);
    let folder = left_folder(&app.root());
    let backup = files(&folder);
    let app = relaunched(app, AfterSessionKeep::Ask);
    let id = app.store.list(None).meetings[0].id.clone();
    app.store.delete(&id).unwrap();
    fs::create_dir(&folder).unwrap();
    for (path, bytes) in backup {
        fs::write(path, bytes).unwrap();
    }
    let app = relaunched(app, AfterSessionKeep::Ask);
    assert!(app.store.list(None).meetings.is_empty());
    assert_eq!(on_screen(&app), NOTHING);
}

/// Left by a build without the mark. It looks like a saved meeting whose list
/// was lost, so it stays until **Delete all meetings**.
#[test]
fn a_leftover_of_an_earlier_build_is_left_alone() {
    let app = crashed_first_save(WRITTEN, AfterSessionKeep::Ask);
    let folder = left_folder(&app.root());
    let _ = fs::remove_file(folder.join(".first-save"));
    let before = files(&folder);
    let app = relaunched(app, AfterSessionKeep::Ask);
    assert_eq!(on_screen(&app), showing(SIBLING, 0));
    answer(&app, false).unwrap();
    assert_eq!(files(&folder), before);
    assert_eq!(audio_files(&app.root()), 0);
    app.store.delete_all().unwrap();
    assert!(holding(&app.data.0, SIBLING).is_empty());
}
