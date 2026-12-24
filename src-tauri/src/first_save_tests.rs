//! A crash while a meeting is saved for the first time: its file is written
//! before the list of meetings names it. Fictional speech and a synthetic
//! encoder, through the app's own functions.
use super::*;

const PREPARED: &str = "before the first save's list is prepared";
const WRITTEN: &str = "after the first save's file";
const LISTED: &str = "after the first save's list";

/// No process has this ID.
const ENDED: u32 = 999_999_999;

/// A replacement for `name` in `dir` that the crash kept from its place.
fn unplaced(dir: &Path, name: &str) -> PathBuf {
    dir.join(format!(".{name}.{ENDED}.tmp"))
}

/// Everything the save writes that is not yet in place is named after the
/// process. The next launch is another one.
fn as_another_process(dir: &Path) {
    let own = format!(".{}.tmp", std::process::id());
    for path in files(dir).into_keys() {
        let name = path.file_name().unwrap().to_str().unwrap();
        if let Some(stem) = name.strip_suffix(&own) {
            fs::rename(&path, path.with_file_name(format!("{stem}.{ENDED}.tmp"))).unwrap();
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
    let mut folders =
        folders.filter(|path| path.is_dir() && !hidden(path) && !path.ends_with("undecided"));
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
            let cut = unplaced(&folder, "meeting.json");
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
    let before = unmarked(&app.root());
    let (_, offer) = launch(&app.root(), AfterSessionKeep::Ask);
    assert_eq!(offer, None);
    assert_eq!(unmarked(&app.root()), before);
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

#[cfg(unix)]
fn chmod(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

/// Only a file that was read in full can be known to be cut short.
#[cfg(unix)]
#[test]
fn a_complete_file_that_cannot_be_read_at_one_launch_is_saved_at_the_next() {
    for copy in [true, false] {
        let app = App::new();
        app.start(Some(SIBLING), copy, false);
        crash(&app, PREPARED, || {
            app.stop_as_app(AfterSessionKeep::Off, true)
        });
        assert_eq!(app.root().join("recovery.json").exists(), copy);
        let file = unplaced(&left_folder(&app.root()), "meeting.json");
        chmod(&file, 0);
        let app = relaunched(app, AfterSessionKeep::Off);
        assert!(file.exists(), "copy: {copy}");
        assert_eq!(on_screen(&app), NOTHING, "copy: {copy}");
        assert!(app.store.list(None).meetings.is_empty());
        chmod(&file, 0o600);
        let app = relaunched(app, AfterSessionKeep::Off);
        assert_eq!(on_screen(&app), NOTHING, "copy: {copy}");
        let saved = app.store.list(None).meetings;
        assert_eq!(saved.len(), 1, "copy: {copy}");
        assert_eq!(audio_files(&app.root()), usize::from(copy));
        assert_removable(app, "");
    }
}

#[cfg(target_os = "macos")]
#[test]
fn a_complete_file_whose_rename_is_refused_at_one_launch_is_saved_at_the_next() {
    let app = App::new();
    app.start(Some(SIBLING), false, false);
    crash(&app, PREPARED, || {
        app.stop_as_app(AfterSessionKeep::Off, true)
    });
    let folder = left_folder(&app.root());
    let refuse = |how| {
        let mut chmod = std::process::Command::new("/bin/chmod");
        let chmod = chmod.args([how, "everyone deny add_file"]).arg(&folder);
        assert!(chmod.status().unwrap().success());
    };
    refuse("+a");
    let app = relaunched(app, AfterSessionKeep::Off);
    assert!(unplaced(&folder, "meeting.json").exists());
    refuse("-a");
    let app = relaunched(app, AfterSessionKeep::Off);
    assert_eq!(app.store.list(None).meetings.len(), 1);
}

#[cfg(unix)]
#[test]
fn a_queued_keeps_file_that_cannot_be_read_waits_with_its_question() {
    let app = crashed(AfterSessionKeep::Ask);
    app.start(Some(SIBLING), true, false);
    app.checkpoint();
    crash(&app, PREPARED, || answer(&app, true));
    let file = unplaced(&left_folder(&app.root()), "meeting.json");
    chmod(&file, 0);
    let app = relaunched(app, AfterSessionKeep::Ask);
    assert!(file.exists());
    assert_eq!(on_screen(&app), showing(SIBLING, 0));
    chmod(&file, 0o600);
    let app = relaunched(app, AfterSessionKeep::Ask);
    assert_eq!(on_screen(&app), showing(RECOVERED, 1));
    answer(&app, false).unwrap();
    assert!(holding(&app.root(), RECOVERED).is_empty());
}

/// Another copy of the app launches at the worst moment and finishes the save.
#[test]
fn a_save_that_another_launch_finished_is_reported_saved() {
    for point in [PREPARED, WRITTEN] {
        for refused in [false, true] {
            let app = App::new();
            app.start(Some(SIBLING), true, false);
            let root = app.root();
            let store = Store::open(Some(app.root()), false);
            app.store.during_for_test(point, move || {
                store.finish_saved_recoveries();
                if refused {
                    store.fail_next_index_commit_for_test();
                }
            });
            let outcome = app.stop_as_app(AfterSessionKeep::Auto, false);
            assert_eq!(outcome, StopOutcome::Kept, "{point}, {refused}");
            assert_eq!(holding(&root, SIBLING).len(), 1, "{point}, {refused}");
            let app = relaunched(app, AfterSessionKeep::Auto);
            assert_saved_once(&app, SIBLING, point);
        }
    }
}

/// The list may name the meeting by then, so its file stays.
#[test]
fn a_refused_save_keeps_its_file_while_the_list_cannot_be_read() {
    let app = App::new();
    app.start(Some(SIBLING), true, false);
    let list = app.root().join("index.json");
    let damaged = list.clone();
    app.store.fail_next_index_commit_for_test();
    app.store
        .during_for_test(WRITTEN, move || fs::write(damaged, b"{").unwrap());
    let outcome = app.stop_as_app(AfterSessionKeep::Auto, false);
    assert_eq!(outcome, StopOutcome::Publish);
    assert!(left_folder(&app.root()).join("meeting.json").exists());
    fs::remove_file(list).unwrap();
    let app = relaunched(app, AfterSessionKeep::Auto);
    assert_saved_once(&app, SIBLING, "list read again");
}

/// Another copy of the app that runs now is this process's parent.
#[cfg(unix)]
#[test]
fn a_launch_leaves_a_save_that_is_still_running_alone() {
    for point in [PREPARED, WRITTEN] {
        let app = crashed_first_save(point, AfterSessionKeep::Ask);
        let mark = left_folder(&app.root()).join(".first-save");
        let ended = fs::read(&mark).unwrap();
        let text = String::from_utf8_lossy(&ended);
        let running = text.replace(
            &format!("\"process\":{}", std::process::id()),
            &format!("\"process\":{}", std::os::unix::process::parent_id()),
        );
        fs::write(&mark, running.as_bytes()).unwrap();
        let before = files(&app.root());
        let app = relaunched(app, AfterSessionKeep::Ask);
        assert_eq!(on_screen(&app), NOTHING, "{point}");
        assert_eq!(files(&app.root()), before, "{point}");
        fs::write(&mark, ended).unwrap();
        let app = relaunched(app, AfterSessionKeep::Ask);
        assert_saved_once(&app, SIBLING, point);
    }
}

#[cfg(unix)]
#[test]
fn nothing_is_asked_while_a_marked_folder_cannot_be_read() {
    for name in ["meeting.json", ".first-save"] {
        let app = crashed_first_save(WRITTEN, AfterSessionKeep::Ask);
        let file = left_folder(&app.root()).join(name);
        chmod(&file, 0);
        let app = relaunched(app, AfterSessionKeep::Ask);
        assert_eq!(on_screen(&app), NOTHING, "{name}");
        chmod(&file, 0o600);
        let app = relaunched(app, AfterSessionKeep::Ask);
        assert_saved_once(&app, SIBLING, name);
    }
}

#[test]
fn a_copy_of_the_app_already_open_does_not_ask_about_the_interrupted_save() {
    let app = App::new();
    let other = Store::open(Some(app.root()), false);
    app.start(Some(SIBLING), false, false);
    app.checkpoint();
    let offer = other.next_offer().unwrap();
    other.check_decision(&offer).unwrap();
    crash(&app, WRITTEN, || {
        app.stop_as_app(AfterSessionKeep::Ask, true)
    });
    assert_eq!(other.next_offer(), None);
    // Nor does it carry out an answer to a question it already showed.
    assert!(other.check_decision(&offer).is_err());
}

/// A build that does not know the mark asks about the meeting and saves it.
#[test]
fn a_meeting_answered_in_an_older_build_is_not_saved_twice() {
    for keep in [true, false] {
        let app = crashed_first_save(WRITTEN, AfterSessionKeep::Ask);
        let folder = left_folder(&app.root());
        let mark = folder.join(".first-save");
        let bytes = fs::read(&mark).unwrap();
        fs::remove_file(&mark).unwrap();
        let app = relaunched(app, AfterSessionKeep::Ask);
        answer(&app, keep).unwrap();
        fs::write(&mark, bytes).unwrap();
        let mut app = app;
        for _ in 0..2 {
            app = relaunched(app, AfterSessionKeep::Ask);
            assert_eq!(on_screen(&app), NOTHING);
            // Nothing on disk tells of a Discard in the older build.
            assert_eq!(app.store.list(None).meetings.len(), 1, "keep: {keep}");
        }
        assert!(folder.join("meeting.json").exists());
        assert_removable(app, &format!("keep: {keep}"));
    }
}

#[test]
fn a_save_is_not_listed_while_the_deletion_record_cannot_be_read() {
    let app = crashed_first_save(WRITTEN, AfterSessionKeep::Ask);
    let folder = left_folder(&app.root());
    let backup = files(&folder);
    let app = relaunched(app, AfterSessionKeep::Ask);
    let id = app.store.list(None).meetings[0].id.clone();
    app.store.delete(&id).unwrap();
    fs::create_dir(&folder).unwrap();
    for (path, bytes) in &backup {
        fs::write(path, bytes).unwrap();
    }
    // An offer holds the damaged record in place.
    app.start(Some("Marlgate"), false, false);
    app.checkpoint();
    let record = app.data.0.join("meetings.deletions/ids.json");
    let good = fs::read(&record).unwrap();
    fs::write(&record, b"{").unwrap();
    let app = relaunched(app, AfterSessionKeep::Ask);
    assert!(app.store.list(None).meetings.is_empty());
    assert_eq!(files(&folder), backup);
    fs::write(&record, good).unwrap();
    let app = relaunched(app, AfterSessionKeep::Ask);
    assert!(app.store.list(None).meetings.is_empty());
}

/// Its own waiting copy must not hold a damaged record in place for good.
#[test]
fn an_interrupted_save_is_finished_after_the_deletion_record_was_damaged() {
    let app = crashed_first_save(WRITTEN, AfterSessionKeep::Ask);
    let dir = app.data.0.join("meetings.deletions");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("ids.json"), b"{").unwrap();
    let app = relaunched(app, AfterSessionKeep::Ask);
    assert_saved_once(&app, SIBLING, "damaged record");
}

const COPIED: &str = "before the recovery copy is in place";
const LATER: &str = "Fictional larch notes.";

fn note(app: &App, notes: &str) {
    let engine = &mut app.state.0.lock().unwrap().engine;
    engine.edit_notes(engine.state.text, notes.into()).unwrap();
}

/// A crash while the recovery copy is written, after `earlier` copies.
fn crashed_copy(earlier: bool) -> App {
    let app = App::new();
    app.start(Some(SIBLING), true, false);
    if earlier {
        app.checkpoint();
    }
    note(&app, LATER);
    crash(&app, COPIED, || app.checkpoint());
    app
}

#[test]
fn a_crash_while_the_recovery_copy_is_written_leaves_one_question_for_all_of_it() {
    for earlier in [false, true] {
        for keep in [false, true] {
            let tag = format!("earlier: {earlier}, keep: {keep}");
            let mut app = crashed_copy(earlier);
            for _ in 0..2 {
                app = relaunched(app, AfterSessionKeep::Ask);
                assert_eq!(on_screen(&app), showing(SIBLING, 0), "{tag}");
                assert!(!unplaced(&app.root(), "recovery.json").exists(), "{tag}");
            }
            let saved = answer(&app, keep).unwrap();
            if let Some(saved) = saved {
                let content = app.store.open_meeting(&saved.id).unwrap().content;
                assert_eq!(content.notes, LATER, "{tag}");
                assert_saved_once(&app, SIBLING, &tag);
            }
            assert!(keep || holding(&app.root(), LATER).is_empty(), "{tag}");
            assert_removable(app, &tag);
        }
    }
}

#[test]
fn a_recovery_copy_cut_short_goes_and_the_one_before_it_is_offered() {
    let app = crashed_copy(true);
    let file = unplaced(&app.root(), "recovery.json");
    let whole = fs::read(&file).unwrap();
    fs::write(&file, &whole[..whole.len() - 20]).unwrap();
    let app = relaunched(app, AfterSessionKeep::Ask);
    assert!(!file.exists());
    assert_eq!(on_screen(&app), showing(SIBLING, 0));
    answer(&app, false).unwrap();
    assert!(holding(&app.root(), LATER).is_empty());
    assert_removable(app, "");
}

#[test]
fn an_unplaced_recovery_copy_never_takes_the_place_of_another_meetings() {
    let app = crashed_copy(false);
    let file = unplaced(&app.root(), "recovery.json");
    let bytes = fs::read(&file).unwrap();
    fs::remove_file(&file).unwrap();
    let other = crashed(AfterSessionKeep::Ask);
    let file = unplaced(&other.root(), "recovery.json");
    fs::write(&file, bytes).unwrap();
    let app = relaunched(other, AfterSessionKeep::Ask);
    assert!(!file.exists());
    assert_eq!(on_screen(&app).1, 1);
    for _ in 0..2 {
        answer(&app, false).unwrap();
    }
    assert_eq!(on_screen(&app), NOTHING);
    for text in [SIBLING, RECOVERED, LATER] {
        assert!(holding(&app.root(), text).is_empty());
    }
}

#[test]
fn an_unplaced_recovery_copy_of_a_saved_or_deleted_meeting_goes_unasked() {
    for deleted in [false, true] {
        let app = crashed_copy(true);
        let file = unplaced(&app.root(), "recovery.json");
        let bytes = fs::read(&file).unwrap();
        let app = relaunched(app, AfterSessionKeep::Ask);
        let id = answer(&app, true).unwrap().unwrap().id;
        if deleted {
            app.store.delete(&id).unwrap();
        }
        fs::write(&file, bytes).unwrap();
        let app = relaunched(app, AfterSessionKeep::Ask);
        assert_eq!(on_screen(&app), NOTHING, "deleted: {deleted}");
        assert!(!file.exists());
        assert!(!app.root().join("recovery.json").exists());
        assert_removable(app, &format!("deleted: {deleted}"));
    }
}

#[cfg(unix)]
#[test]
fn a_recovery_copy_that_is_being_written_or_cannot_be_read_is_left() {
    for running in [true, false] {
        let app = crashed_copy(true);
        let mut file = unplaced(&app.root(), "recovery.json");
        if running {
            let parent = std::os::unix::process::parent_id();
            let theirs = app.root().join(format!(".recovery.json.{parent}.tmp"));
            fs::rename(&file, &theirs).unwrap();
            file = theirs;
        } else {
            chmod(&file, 0);
        }
        let app = relaunched(app, AfterSessionKeep::Ask);
        assert!(file.exists(), "running: {running}");
        assert_eq!(on_screen(&app), showing(SIBLING, 0));
    }
}

/// Nothing else may name that audio.
#[cfg(unix)]
#[test]
fn the_audio_of_a_recovery_copy_that_waits_for_its_place_stays() {
    for mode in MODES {
        for unknown in ["the copy", "the folder"] {
            let app = crashed_copy(false);
            let (path, mode_before) = match unknown {
                "the copy" => (unplaced(&app.root(), "recovery.json"), 0o600),
                _ => (app.root(), 0o700),
            };
            // A folder that can be entered, but not listed.
            chmod(&path, if mode_before == 0o600 { 0 } else { 0o300 });
            let app = relaunched(app, mode);
            chmod(&path, mode_before);
            assert_eq!(on_screen(&app), NOTHING, "{mode:?}, {unknown}");
            assert_eq!(audio_files(&app.root()), 1, "{mode:?}, {unknown}");
            let app = relaunched(app, mode);
            assert_eq!(on_screen(&app), showing(SIBLING, 0), "{mode:?}, {unknown}");
            answer(&app, true).unwrap().unwrap();
            assert_saved_once(&app, SIBLING, unknown);
        }
    }
}

/// A mark that cannot be read may be of any meeting, so it does not show that
/// a waiting question is none.
#[cfg(unix)]
#[test]
fn an_unreadable_mark_does_not_let_a_damaged_deletion_record_go() {
    let app = crashed_first_save(WRITTEN, AfterSessionKeep::Ask);
    let mark = left_folder(&app.root()).join(".first-save");
    let other = crashed(AfterSessionKeep::Ask);
    let question = fs::read(other.root().join("recovery.json")).unwrap();
    fs::write(app.root().join("recovery.json"), question).unwrap();
    let dir = app.data.0.join("meetings.deletions");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("ids.json"), b"{").unwrap();
    chmod(&mark, 0);
    let app = relaunched(app, AfterSessionKeep::Ask);
    chmod(&mark, 0o600);
    assert_eq!(fs::read(dir.join("ids.json")).unwrap(), b"{");
    drop(app);
}

fn lines(app: &App, id: &str) -> Vec<String> {
    let saved = app.store.open_meeting(id).unwrap().content;
    let words = saved.transcript.iter().map(|line| line.text.split(' '));
    words
        .filter_map(|mut words| words.nth(1).map(str::to_owned))
        .collect()
}

/// A meeting of two parts whose first save crashed, beside a listed meeting
/// that holds only the first one.
fn longer_than_the_listed_one() -> (App, String) {
    let app = App::unsaved_first_part();
    app.start(Some(SIBLING), false, true);
    crash(&app, WRITTEN, || {
        app.stop_as_app(AfterSessionKeep::Ask, true)
    });
    let body = fs::read(left_folder(&app.root()).join("meeting.json")).unwrap();
    let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let ids = body["recordingIds"].as_array().unwrap();
    assert_eq!(ids.len(), 2);
    let first = Content {
        recording_ids: vec![ids[0].as_str().unwrap().into()],
        notes: "Fictional first part.".into(),
        ..Content::default()
    };
    let store = Store::open(Some(app.root()), false);
    let id = store.keep("First part", first).unwrap().id;
    (app, id)
}

#[test]
fn a_listed_first_part_does_not_stand_for_the_longer_meeting() {
    for deleted in [false, true] {
        let (app, first) = longer_than_the_listed_one();
        if deleted {
            let store = Store::open(Some(app.root()), false);
            store.delete(&first).unwrap();
        }
        let mut app = app;
        for _ in 0..2 {
            app = relaunched(app, AfterSessionKeep::Ask);
            assert_eq!(on_screen(&app), NOTHING, "deleted: {deleted}");
            let mut listed = app.store.list(None).meetings;
            listed.retain(|entry| entry.id != first);
            assert_eq!(listed.len(), 1, "deleted: {deleted}");
            assert_eq!(lines(&app, &listed[0].id), [RECOVERED, SIBLING]);
        }
        if !deleted {
            // Once listed, it outlasts the other one as any meeting does.
            app.store.delete(&first).unwrap();
            let app = relaunched(app, AfterSessionKeep::Ask);
            assert_eq!(app.store.list(None).meetings.len(), 1);
        }
    }
}

/// No recording IDs are no evidence that another meeting holds the recording.
#[test]
fn a_save_without_recording_ids_is_not_taken_for_a_listed_one() {
    let app = App::new();
    let notes = |notes: &str| Content {
        notes: notes.into(),
        ..Content::default()
    };
    let first = app.store.keep("Harbor", notes("Fictional one.")).unwrap();
    app.store.delete(&first.id).unwrap();
    app.store.keep("Orchard", notes("Fictional two.")).unwrap();
    crash(&app, WRITTEN, || {
        app.store.keep("Larch", notes("Fictional three."))
    });
    let app = relaunched(app, AfterSessionKeep::Ask);
    assert_eq!(app.store.list(None).meetings.len(), 2);
}

/// Locks `path`, or has a newer version write it. Returns what undoes it.
fn unreadable(path: &Path, newer: bool) -> impl FnOnce() {
    let path = path.to_path_buf();
    let good = fs::read(&path).unwrap();
    #[cfg(unix)]
    if !newer {
        chmod(&path, 0);
    }
    if newer || cfg!(not(unix)) {
        fs::write(&path, br#"{"version":99}"#).unwrap();
    }
    move || {
        #[cfg(unix)]
        chmod(&path, 0o600);
        fs::write(&path, good).unwrap();
    }
}

/// As `audio_files`, but reads none of the files.
fn tracks(root: &Path) -> usize {
    let is_track = |path: &&PathBuf| path.extension().is_some_and(|e| e == "aac");
    audio_paths(root).iter().filter(is_track).count()
}

/// The list names the meeting, but its audio was not moved before the crash.
/// While the list or the meeting cannot be read, no question is asked.
#[test]
fn a_saved_meeting_that_cannot_be_read_keeps_its_audio() {
    for mode in MODES {
        for (resumed, list) in [(false, false), (false, true), (true, false), (true, true)] {
            for newer in [false, true] {
                let tag = format!("{mode:?}, {resumed}, list: {list}, newer: {newer}");
                let (app, id, at) = crashed_after_text(resumed);
                let root = app.root();
                let file = if list {
                    root.join("index.json")
                } else {
                    root.join(&id).join("meeting.json")
                };
                let restore = unreadable(&file, newer);
                let app = relaunched(app, mode);
                let asked = offered(&app);
                if asked.is_some() {
                    let _ = answer(&app, false);
                }
                assert_eq!(tracks(&root), at.len(), "{tag}, asked: {asked:?}");
                assert_eq!(asked, None, "{tag}");
                restore();
                let app = relaunched(app, mode);
                assert_eq!(on_screen(&app), NOTHING, "{tag}");
                assert_eq!(audio(&root, &id), (at, vec![]), "{tag}");
                assert!(live_recordings(&root).is_empty(), "{tag}");
            }
        }
    }
}

/// Nor does it hold back a question about a meeting that is not saved, or
/// lose its place to that one's copy.
#[test]
fn an_unsaved_meeting_is_still_discarded_beside_a_saved_one_that_cannot_be_read() {
    let (app, id, _) = crashed_after_text(false);
    let root = app.root();
    let restore = unreadable(&root.join(&id).join("meeting.json"), true);
    let app = relaunched(app, AfterSessionKeep::Ask);
    app.start(Some("Marlgate"), true, false);
    app.checkpoint();
    let app = relaunched(app, AfterSessionKeep::Ask);
    assert_eq!(on_screen(&app), showing("Marlgate", 0));
    answer(&app, false).unwrap();
    assert!(holding(&root, "Marlgate").is_empty());
    assert_eq!(tracks(&root), 1);
    restore();
    let app = relaunched(app, AfterSessionKeep::Ask);
    assert_eq!(on_screen(&app), NOTHING);
    assert_eq!(audio(&root, &id), (vec![0], vec![]));
}

/// A question can still be on screen when its meeting is saved elsewhere.
#[test]
fn an_answer_about_a_meeting_that_cannot_be_read_changes_nothing() {
    for list in [false, true] {
        for keep in [false, true] {
            let (app, id, _) = crashed_after_text(false);
            let root = app.root();
            let copy = app.store.read_recovery();
            let file = root.join(if list { "index.json" } else { &id });
            let file = if list {
                file
            } else {
                file.join("meeting.json")
            };
            let restore = unreadable(&file, true);
            let app = relaunched(app, AfterSessionKeep::Ask);
            app.keeping.0.lock().unwrap().recovery = copy;
            assert_eq!(answer(&app, keep).unwrap_err(), Error::Unreadable);
            assert_eq!(audio_files(&root), 1);
            restore();
            let app = relaunched(app, AfterSessionKeep::Ask);
            assert_eq!(app.store.list(None).meetings.len(), 1);
            assert_eq!(audio(&root, &id), (vec![0], vec![]));
        }
    }
}

/// Then the copy holds all that is left of it.
#[test]
fn a_listed_meeting_whose_file_is_gone_is_still_asked_about() {
    for keep in [false, true] {
        let (app, id, _) = crashed_after_text(false);
        let root = app.root();
        fs::remove_file(root.join(&id).join("meeting.json")).unwrap();
        let app = relaunched(app, AfterSessionKeep::Ask);
        assert_eq!(on_screen(&app), showing(RECOVERED, 0));
        let saved = answer(&app, keep).unwrap();
        assert_eq!(audio_files(&root), usize::from(keep));
        if let Some(saved) = saved {
            assert_eq!(audio(&root, &saved.id), (vec![0], vec![]));
        }
    }
}

/// Discarding a resumed part must not take the audio of the part before it,
/// which is saved but still waits.
#[test]
fn a_discard_leaves_the_audio_of_an_earlier_part_that_cannot_be_read() {
    let (app, id, _) = crashed_after_text(false);
    let root = app.root();
    let mut ids = app.store.open_meeting(&id).unwrap().content.recording_ids;
    ids.push(crate::meeting_history::new_id().unwrap());
    let restore = unreadable(&root.join(&id).join("meeting.json"), true);
    let app = relaunched(app, AfterSessionKeep::Ask);
    let discarded = app.store.discard_copies(&ids);
    assert_eq!(audio_files(&root), 1);
    assert_eq!(discarded, Ok(false));
    restore();
    let app = relaunched(app, AfterSessionKeep::Ask);
    assert_eq!(on_screen(&app), NOTHING);
    assert_eq!(audio(&root, &id), (vec![0], vec![]));
}

/// Under Don't save a launch drops the part that the copy in place lacks. A
/// newer copy that cannot be read may hold it.
#[test]
fn a_part_that_an_unreadable_copy_may_hold_is_not_dropped() {
    for damaged_for_good in [false, true] {
        let app = App::unsaved_first_part();
        let root = app.root();
        let second = app.start(Some(SIBLING), true, true);
        crash(&app, COPIED, || app.checkpoint());
        let file = unplaced(&root, "recovery.json");
        let whole = fs::read(&file).unwrap();
        // A newer version's file, which this one leaves alone.
        fs::write(&file, br#"{"version":99}"#).unwrap();
        let app = relaunched(app, AfterSessionKeep::Off);
        assert_eq!(on_screen(&app), showing(RECOVERED, 0));
        assert_eq!(audio_files(&root), 2);
        // Cut short, it holds nothing, and the part goes as before.
        let bytes = if damaged_for_good { b"{" } else { &whole[..] };
        fs::write(&file, bytes).unwrap();
        let app = relaunched(app, AfterSessionKeep::Off);
        let saved = answer(&app, true).unwrap().unwrap();
        let parts = if damaged_for_good {
            vec![0]
        } else {
            vec![0, second]
        };
        assert_eq!(audio(&root, &saved.id), (parts, vec![]));
    }
}

/// The same, with a copy in the queue that cannot be read.
#[test]
fn a_part_that_an_unreadable_queued_copy_may_hold_is_not_dropped() {
    let app = App::unsaved_first_part();
    let root = app.root();
    app.start(Some(SIBLING), true, true);
    let queue = root.join("undecided");
    fs::create_dir(&queue).unwrap();
    let queued = queue.join(crate::meeting_history::new_id().unwrap());
    fs::write(&queued, b"{").unwrap();
    let app = relaunched(app, AfterSessionKeep::Off);
    assert_eq!(audio_files(&root), 2);
    fs::remove_file(queued).unwrap();
    let app = relaunched(app, AfterSessionKeep::Off);
    assert_eq!(on_screen(&app), showing(RECOVERED, 0));
    assert_eq!(audio_files(&root), 1);
}

/// The same, with the file locked at that launch.
#[cfg(unix)]
#[test]
fn a_part_that_a_locked_copy_may_hold_is_not_dropped() {
    let app = App::unsaved_first_part();
    let root = app.root();
    let second = app.start(Some(SIBLING), true, true);
    crash(&app, COPIED, || app.checkpoint());
    let restore = unreadable(&unplaced(&root, "recovery.json"), false);
    let app = relaunched(app, AfterSessionKeep::Off);
    assert_eq!(tracks(&root), 2);
    restore();
    let app = relaunched(app, AfterSessionKeep::Off);
    let saved = answer(&app, true).unwrap().unwrap();
    assert_eq!(audio(&root, &saved.id), (vec![0, second], vec![]));
}

/// Files that are read in full, and hold no meeting.
fn damaged_files(good: &[u8]) -> [(&'static str, Vec<u8>); 4] {
    [
        ("empty", Vec::new()),
        ("cut short", good[..good.len() / 2].to_vec()),
        ("not JSON", b"fictional".to_vec()),
        ("wrong shape", br#"{"version":1,"meeting":[]}"#.to_vec()),
    ]
}

/// The saved text is known to be lost, and the copy may be all that is left.
#[test]
fn a_listed_meeting_whose_file_is_damaged_is_still_asked_about() {
    for n in 0..4 {
        for keep in [true, false] {
            let (app, id, _) = crashed_after_text(false);
            let root = app.root();
            let body = root.join(&id).join("meeting.json");
            let (tag, bytes) = damaged_files(&fs::read(&body).unwrap())[n].clone();
            fs::write(&body, bytes).unwrap();
            let app = relaunched(app, AfterSessionKeep::Ask);
            assert_eq!(on_screen(&app), showing(RECOVERED, 0), "{tag}");
            let saved = answer(&app, keep).unwrap();
            assert_eq!(audio_files(&root), usize::from(keep), "{tag}");
            let app = relaunched(app, AfterSessionKeep::Ask);
            assert_eq!(on_screen(&app), NOTHING, "{tag}");
            let list = app.store.list(None);
            assert_eq!(list.unreadable, 1, "{tag}");
            assert_eq!(list.meetings.len(), usize::from(keep), "{tag}");
            if let Some(saved) = saved {
                assert!(lines(&app, &saved.id)[0].contains(RECOVERED), "{tag}");
                assert_eq!(audio(&root, &saved.id), (vec![0], vec![]), "{tag}");
            }
        }
    }
}

/// A newer version can read it, and this one cannot tell what it holds.
#[test]
fn a_listed_meeting_of_a_newer_version_or_over_the_limit_is_not_asked_about() {
    for newer in [true, false] {
        let (app, id, _) = crashed_after_text(false);
        let root = app.root();
        let body = root.join(&id).join("meeting.json");
        let good = fs::read(&body).unwrap();
        if newer {
            fs::write(&body, br#"{"version":99}"#).unwrap();
        } else {
            let file = fs::OpenOptions::new().write(true).open(&body).unwrap();
            file.set_len(1 << 30).unwrap();
        }
        let app = relaunched(app, AfterSessionKeep::Ask);
        assert_eq!(on_screen(&app), NOTHING, "newer: {newer}");
        fs::write(&body, good).unwrap();
        let app = relaunched(app, AfterSessionKeep::Ask);
        assert_eq!(on_screen(&app), NOTHING, "newer: {newer}");
        assert_eq!(audio(&root, &id), (vec![0], vec![]), "newer: {newer}");
    }
}

/// Nothing can be saved without the list, so there is nothing to offer yet.
#[test]
fn a_keep_is_refused_while_the_list_is_damaged() {
    let app = crashed(AfterSessionKeep::Ask);
    let copy = app.store.read_recovery().unwrap();
    let list = app.root().join("index.json");
    fs::write(&list, b"{").unwrap();
    let app = relaunched(app, AfterSessionKeep::Ask);
    assert_eq!(on_screen(&app), NOTHING);
    assert_eq!(
        app.store.keep("Fictional", copy.content),
        Err(Error::Unreadable)
    );
    let shown = app.store.list(None);
    assert_eq!((shown.meetings.len(), shown.unreadable), (0, 1));
    fs::remove_file(list).unwrap();
    let app = relaunched(app, AfterSessionKeep::Ask);
    assert_eq!(on_screen(&app), showing(RECOVERED, 0));
    assert_eq!(audio_files(&app.root()), 1);
}

/// The queue takes no answer about an update while its meeting is damaged.
#[test]
fn an_update_of_a_damaged_meeting_waits_unasked_with_its_files() {
    let (app, id, second) = failed_update(AfterSessionKeep::Ask);
    let root = app.root();
    let body = root.join(&id).join("meeting.json");
    let good = fs::read(&body).unwrap();
    for (tag, bytes) in damaged_files(&good) {
        fs::write(&body, bytes).unwrap();
        let (_, offer) = launch(&root, AfterSessionKeep::Ask);
        assert_eq!(offer, None, "{tag}");
        assert_eq!(audio_files(&root), 2, "{tag}");
    }
    fs::write(&body, good).unwrap();
    let app = relaunched(app, AfterSessionKeep::Ask);
    assert_eq!(answer(&app, true).unwrap().unwrap().id, id);
    assert_eq!(audio(&root, &id), (vec![0, second], vec![]));
}

/// Both meetings are then listed with the same recording.
#[test]
fn a_recovery_kept_beside_its_damaged_meeting_is_not_asked_about_again() {
    for damaged_first in [false, true] {
        let (app, id, _) = crashed_after_text(false);
        let root = app.root();
        fs::write(root.join(&id).join("meeting.json"), b"").unwrap();
        let app = relaunched(app, AfterSessionKeep::Ask);
        crash(&app, LISTED, || answer(&app, true));
        // The person can order the list.
        let list = root.join("index.json");
        let mut index: serde_json::Value =
            serde_json::from_slice(&fs::read(&list).unwrap()).unwrap();
        let ids = index["meetings"].as_array().unwrap().iter();
        let mut order: Vec<_> = ids.map(|entry| entry["id"].clone()).collect();
        assert_eq!(order.len(), 2);
        order.sort_by_key(|entry| (*entry == id.as_str()) != damaged_first);
        index["order"] = order.into();
        fs::write(&list, serde_json::to_vec(&index).unwrap()).unwrap();
        let app = relaunched(app, AfterSessionKeep::Ask);
        assert_eq!(on_screen(&app), NOTHING, "{damaged_first}");
        let saved = app.store.list(None).meetings;
        assert_eq!(saved.len(), 1);
        assert_eq!(audio(&root, &saved[0].id), (vec![0], vec![]));
    }
}

/// Discarding a resumed part is no answer about the saved part before it.
#[test]
fn a_discard_leaves_the_last_text_of_an_earlier_part_whose_file_is_damaged() {
    let (app, id, _) = crashed_after_text(false);
    let root = app.root();
    let mut ids = app.store.open_meeting(&id).unwrap().content.recording_ids;
    ids.push(crate::meeting_history::new_id().unwrap());
    fs::write(root.join(&id).join("meeting.json"), b"").unwrap();
    let app = relaunched(app, AfterSessionKeep::Ask);
    assert_eq!(app.store.discard_copies(&ids), Ok(true));
    assert_eq!(audio_files(&root), 1);
    let app = relaunched(app, AfterSessionKeep::Ask);
    assert_eq!(on_screen(&app), showing(RECOVERED, 0));
}

/// The app's own Discard. The part before is saved, and its audio waits.
#[test]
fn a_resumed_part_is_discarded_whole_beside_an_earlier_one_that_cannot_be_read() {
    let (app, id, _) = crashed_after_text(false);
    // The save let go of its recording, which only its copy names now.
    let app = App {
        recordings: Mutex::default(),
        ..app
    };
    let root = app.root();
    let content = app.store.open_meeting(&id).unwrap().content;
    let kept = Some((id.clone(), content));
    app.start_from(Some(SIBLING), true, true, kept);
    app.fail_update(&id, AfterSessionKeep::Ask);
    assert_eq!(audio_files(&root), 2);
    assert_eq!(queued(&root), 1);
    let restore = unreadable(&root.join(&id).join("meeting.json"), true);
    let home = {
        let mut runtime = app.state.0.lock().unwrap();
        go_home_in(&mut runtime, Some(&app.store), &app.recordings, true)
    };
    assert!(holding(&root, SIBLING).is_empty(), "{home:?}");
    assert_eq!(audio_files(&root), 1);
    assert!(home.unwrap().notice.unwrap().starts_with("Discarded. "));
    restore();
    let app = relaunched(app, AfterSessionKeep::Ask);
    assert_eq!(on_screen(&app), NOTHING);
    assert_eq!(audio(&root, &id), (vec![0], vec![]));
}

/// Nor about one whose meeting is gone.
#[test]
fn an_update_of_a_meeting_whose_file_is_gone_waits_unasked_with_its_files() {
    let (app, id, second) = failed_update(AfterSessionKeep::Ask);
    let root = app.root();
    let body = root.join(&id).join("meeting.json");
    let good = fs::read(&body).unwrap();
    fs::remove_file(&body).unwrap();
    let app = relaunched(app, AfterSessionKeep::Ask);
    assert_eq!(on_screen(&app), NOTHING);
    assert!(!holding(&root, SIBLING).is_empty());
    assert_eq!(audio_files(&root), 2);
    fs::write(&body, good).unwrap();
    let app = relaunched(app, AfterSessionKeep::Ask);
    assert_eq!(answer(&app, true).unwrap().unwrap().id, id);
    assert_eq!(audio(&root, &id), (vec![0, second], vec![]));
}

/// A damaged or missing meeting does not stand for the one being saved. One
/// that is only unreadable now does.
#[test]
fn a_keep_beside_a_lost_meeting_that_crashes_is_finished_once() {
    for gone in [false, true] {
        for unknown in [false, true] {
            let tag = format!("gone: {gone}, unknown: {unknown}");
            let (app, id, _) = crashed_after_text(false);
            let root = app.root();
            let body = root.join(&id).join("meeting.json");
            let good = fs::read(&body).unwrap();
            if gone {
                fs::remove_file(&body).unwrap();
            } else {
                fs::write(&body, b"").unwrap();
            }
            let app = relaunched(app, AfterSessionKeep::Ask);
            crash(&app, WRITTEN, || answer(&app, true));
            if unknown {
                fs::write(&body, br#"{"version":99}"#).unwrap();
            }
            let app = relaunched(app, AfterSessionKeep::Ask);
            assert_eq!(on_screen(&app), NOTHING, "{tag}");
            if unknown {
                assert!(app.store.list(None).meetings.is_empty(), "{tag}");
                fs::write(&body, good).unwrap();
            }
            let app = relaunched(app, AfterSessionKeep::Ask);
            let saved = app.store.list(None).meetings;
            assert_eq!(saved.len(), 1, "{tag}");
            assert_eq!(saved[0].id == id, unknown, "{tag}");
            assert_eq!(audio(&root, &saved[0].id), (vec![0], vec![]), "{tag}");
        }
    }
}
