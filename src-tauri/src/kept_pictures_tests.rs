//! Pictures of shared screens through the app's own Stop, Keep, Resume,
//! launch, offer, removal and deletion. Made-up pictures (`jpeg`), no capture.
//! Nothing in the app takes one: these tests are the only callers of `keep`.
use super::*;
use crate::screen_pictures::{
    keep,
    tests::{jpeg, jpeg_bytes, piece, sample},
    Jpeg, Shown, MAX_PICTURES,
};
use crate::screen_text::{Screen, NO_TEXT, SPACING_MS};
use std::collections::BTreeSet;

const ASK: AfterSessionKeep = AfterSessionKeep::Ask;
/// In the text of each screen, and `SEEN` in the file of its picture.
const SEEN: &str = "Marrowick";

/// The running session is shown a screen that looks like `look`, at its own
/// time, with `text` read from it, or none.
fn seen(app: &App, look: u8, text: &str, mode: AfterSessionKeep) -> Result<String, NotKept> {
    let shown = {
        let mut runtime = app.state.0.lock().unwrap();
        let engine = &mut runtime.engine;
        engine.advance(SPACING_MS);
        let pieces = if text.is_empty() {
            vec![]
        } else {
            vec![piece(text)]
        };
        Shown {
            reading: Reading {
                session: engine.state.session.clone(),
                at_ms: engine.state.elapsed_ms,
                pieces,
            },
            jpeg: jpeg(&format!("{SEEN} {look}")),
            sample: sample(look),
        }
    };
    keep(&app.state, &app.store, &shown, mode, false)?;
    let runtime = app.state.0.lock().unwrap();
    let screens = runtime.engine.session_screens().screens;
    Ok(screens.last().unwrap().id.clone())
}

fn look(app: &App, look: u8) -> String {
    seen(app, look, &format!("{ONE} chart {look}"), ASK).unwrap()
}

/// A running, recorded session with `count` pictures.
fn with_pictures(count: u8) -> App {
    let app = App::new();
    app.start(Some(SIBLING), true, false);
    for n in 1..=count {
        look(&app, n);
    }
    app
}

fn pictures_in(dir: PathBuf) -> BTreeSet<String> {
    let names = fs::read_dir(dir).into_iter().flatten().flatten();
    names
        .filter_map(|entry| {
            let name = entry.file_name().into_string().unwrap();
            name.strip_suffix(".jpg").map(str::to_owned)
        })
        .collect()
}

fn waiting(app: &App) -> BTreeSet<String> {
    pictures_in(app.root().join(".screens"))
}

fn joined(app: &App, id: &str) -> BTreeSet<String> {
    pictures_in(app.root().join(id).join("screens"))
}

fn named(content: &Content) -> BTreeSet<String> {
    let with = content.screens.iter().filter(|s| s.picture.is_some());
    with.map(|screen| screen.id.clone()).collect()
}

/// Every saved meeting has the pictures it names, and no others. What waits
/// is named by a recovery copy.
fn assert_whole(app: &App, tag: &str) {
    for meeting in app.store.list(None).meetings {
        let content = app.store.open_meeting(&meeting.id).unwrap().content;
        assert_eq!(joined(app, &meeting.id), named(&content), "{tag}");
        for screen in named(&content) {
            app.store.screen_picture(&meeting.id, &screen).unwrap();
        }
    }
    for id in waiting(app) {
        let copies = holding(&app.root(), &format!("\"{id}\""));
        assert!(!copies.is_empty(), "{tag}: {id} waits for nothing");
    }
    // Whole files only.
    for path in files(&app.root()).into_keys() {
        let name = path.file_name().unwrap().to_str().unwrap();
        assert!(!name.contains(".jpg."), "{tag}: {path:?}");
    }
}

fn pictures(app: &App) -> usize {
    holding(&app.data.0, SEEN).len()
}

#[test]
fn a_picture_is_there_however_the_meeting_is_saved() {
    for way in [
        "at stop",
        "stop and save",
        "kept",
        "quit, kept",
        "crash, kept",
        "refused, kept",
        "refused, crash, kept",
    ] {
        let mut app = with_pictures(2);
        assert_eq!(waiting(&app).len(), 2);
        match way {
            "at stop" => {
                app.stop_as_app(AfterSessionKeep::Auto, false);
            }
            "stop and save" => {
                app.stop_as_app(AfterSessionKeep::Off, true);
            }
            "kept" => {
                app.stop(ASK, false);
                app.keep();
            }
            "refused, kept" => {
                failed_save(&app, AfterSessionKeep::Auto);
                assert_eq!(pictures(&app), 2, "{way}");
                app.keep();
            }
            _ => {
                app.checkpoint();
                if way.contains("quit") {
                    app.stop(ASK, false);
                }
                if way.contains("refused") {
                    failed_save(&app, AfterSessionKeep::Auto);
                }
                app = relaunched(app, ASK);
                assert_eq!(waiting(&app).len(), 2, "{way}");
                answer(&app, true).unwrap().unwrap();
            }
        }
        let id = only_meeting(&app);
        assert_eq!(joined(&app, &id).len(), 2, "{way}");
        assert!(waiting(&app).is_empty(), "{way}");
        assert_whole(&app, way);
        let app = relaunched(app, ASK);
        assert_eq!(joined(&app, &id).len(), 2, "{way}");
        assert_whole(&app, way);
        assert!(!app.root().join(".screens").exists(), "{way}");
    }
}

#[cfg(unix)]
#[test]
fn a_picture_is_the_owners_alone() {
    use std::os::unix::fs::PermissionsExt;
    let app = with_pictures(1);
    let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
    let check = |app: &App| {
        for file in holding(&app.root(), SEEN) {
            assert_eq!((mode(&file), mode(file.parent().unwrap())), (0o600, 0o700));
        }
    };
    check(&app);
    app.stop_as_app(AfterSessionKeep::Auto, false);
    assert_eq!(pictures(&app), 1);
    check(&app);
}

#[test]
fn a_resumed_part_adds_its_pictures_to_the_same_meeting() {
    for was_saved in [false, true] {
        for crash in [false, true] {
            let tag = format!("saved: {was_saved}, crash: {crash}");
            let mut app = with_pictures(1);
            app.stop(ASK, false);
            if was_saved {
                app.keep();
            }
            app.start(Some(RECOVERED), true, true);
            assert_eq!(pictures(&app), 1, "{tag}");
            look(&app, 2);
            app.checkpoint();
            if crash {
                app = relaunched(app, ASK);
                answer(&app, true).unwrap().unwrap();
            } else {
                app.stop_as_app(AfterSessionKeep::Auto, false);
            }
            let id = only_meeting(&app);
            assert_eq!(joined(&app, &id).len(), 2, "{tag}");
            assert_whole(&relaunched(app, ASK), &tag);
        }
    }
}

#[test]
fn dont_save_writes_no_picture_and_keeps_the_text_in_memory() {
    let off = AfterSessionKeep::Off;
    let app = with_pictures(0);
    let words = "the fictional café reopens on the fourteenth of March at noon after works";
    seen(&app, 1, words, off).unwrap();
    assert_eq!(pictures(&app), 0);
    assert!(!app.root().join(".screens").exists());
    // As without a picture: too few words, or none, are not kept.
    assert_eq!(seen(&app, 2, "", off), Err(NotKept::TooFewWords));
    let held = app.state.0.lock().unwrap().engine.session_screens().screens;
    assert_eq!((held.len(), held[0].picture), (1, None));
    // Switched on for a while: what that wrote goes at the end.
    look(&app, 3);
    assert_eq!(pictures(&app), 1);
    app.stop_as_app(off, false);
    assert_eq!(pictures(&app), 0);
}

#[test]
fn discard_delete_and_delete_all_take_the_pictures() {
    for way in [
        "home",
        "offer",
        "one",
        "all",
        "another session",
        "home, saved",
    ] {
        let app = with_pictures(2);
        app.checkpoint();
        let app = match way {
            "home" | "another session" | "home, saved" => {
                app.stop(ASK, false);
                match way {
                    "home" => {
                        go_home(&app, true).unwrap();
                    }
                    "home, saved" => {
                        app.keep();
                        go_home(&app, false).unwrap();
                        assert_eq!(pictures(&app), 2, "a saved meeting keeps them");
                        delete_meeting_in(&app.store, &app.state, &only_meeting(&app)).unwrap();
                    }
                    _ => {
                        app.start(Some("Marlgate"), true, false);
                    }
                }
                app
            }
            "offer" => {
                let app = relaunched(app, ASK);
                answer(&app, false).unwrap();
                app
            }
            _ => {
                app.stop_as_app(AfterSessionKeep::Auto, false);
                assert_eq!(pictures(&app), 2);
                if way == "all" {
                    delete_all_in(&app.store, &app.state, &app.keeping, None).unwrap();
                } else {
                    delete_meeting_in(&app.store, &app.state, &only_meeting(&app)).unwrap();
                }
                app
            }
        };
        assert_eq!(pictures(&app), 0, "{way}");
        assert_whole(&app, way);
        // A session after it can keep pictures again.
        if way == "all" {
            app.start(Some("Marlgate"), true, false);
            look(&app, 5);
            app.stop_as_app(AfterSessionKeep::Auto, false);
            assert_eq!(pictures(&app), 1);
            assert_whole(&app, way);
        }
    }
}

#[test]
fn a_failed_save_waits_with_its_pictures_while_others_come_and_go() {
    let app = with_pictures(1);
    failed_save(&app, AfterSessionKeep::Auto);
    // Another meeting, left without an answer: only its own go.
    app.start(Some("Marlgate"), true, false);
    look(&app, 2);
    assert_eq!(pictures(&app), 2);
    app.checkpoint();
    app.stop(ASK, false);
    app.start(Some("Tarnwell"), true, false);
    assert_eq!(pictures(&app), 1);
    app.stop_as_app(AfterSessionKeep::Off, false);
    let app = relaunched(app, ASK);
    assert_eq!(pictures(&app), 1);
    answer(&app, true).unwrap().unwrap();
    assert_eq!(joined(&app, &only_meeting(&app)).len(), 1);
    assert_whole(&app, "kept at last");
}

/// Another copy of the app deletes the meeting that this session continues.
#[test]
fn a_part_whose_meeting_was_deleted_leaves_no_picture() {
    let app = with_pictures(1);
    app.stop_as_app(AfterSessionKeep::Auto, false);
    let id = only_meeting(&app);
    app.start(Some(RECOVERED), true, true);
    look(&app, 2);
    app.checkpoint();
    app.store.delete(&id).unwrap();
    assert!(joined(&app, &id).is_empty());
    let stopped = app.stop_as_app(AfterSessionKeep::Auto, false);
    assert_eq!(stopped, StopOutcome::ResumedFailed);
    assert_eq!(pictures(&app), 0);
    assert_whole(&relaunched(app, ASK), "deleted");
}

/// Whatever is on the disk after a crash, the next launches and one answer
/// end with whole meetings.
fn settled(app: App, keep: bool, tag: &str) -> App {
    let mut app = relaunched(app, ASK);
    assert_whole(&app, tag);
    if offered(&app).is_some() {
        answer(&app, keep).unwrap();
    }
    assert_whole(&app, tag);
    app = relaunched(app, ASK);
    assert_whole(&app, tag);
    assert!(waiting(&app).is_empty(), "{tag}");
    app
}

#[test]
fn a_crash_during_a_save_loses_no_picture_and_leaves_none_over() {
    for point in [
        "before the first save's list is prepared",
        "after the first save's file",
        "after the first save's list",
        "before a picture joins its meeting",
        "after a picture joined its meeting",
    ] {
        for copied in [false, true] {
            let tag = format!("{point}, copied: {copied}");
            let app = with_pictures(2);
            if copied {
                app.checkpoint();
            }
            crash(&app, point, || {
                app.stop_as_app(AfterSessionKeep::Auto, false)
            });
            let app = settled(app, true, &tag);
            for meeting in app.store.list(None).meetings {
                assert_eq!(joined(&app, &meeting.id).len(), 2, "{tag}");
            }
            // Without a copy, a save that never reached its file is lost whole.
            let meetings = app.store.list(None).meetings.len();
            assert!(meetings == 1 || (!copied && meetings == 0), "{tag}");
            assert_eq!(pictures(&app), 2 * meetings, "{tag}");
        }
    }
}

#[test]
fn a_crash_during_an_update_or_an_answer_loses_no_picture() {
    for point in [
        "before a changed meeting is in place",
        "after a changed meeting is in place",
        "before a picture joins its meeting",
        "after a picture joined its meeting",
    ] {
        let app = with_pictures(1);
        app.stop_as_app(AfterSessionKeep::Auto, false);
        app.start(Some(RECOVERED), true, true);
        look(&app, 2);
        look(&app, 3);
        app.checkpoint();
        crash(&app, point, || {
            app.stop_as_app(AfterSessionKeep::Auto, false)
        });
        let app = settled(app, true, point);
        assert_eq!(joined(&app, &only_meeting(&app)).len(), 3, "{point}");
    }
    for keep in [false, true] {
        for point in [
            "before a picture joins its meeting",
            "after a picture joined its meeting",
            "after discard",
        ] {
            if keep == (point == "after discard") {
                continue;
            }
            let app = with_pictures(2);
            app.checkpoint();
            let app = relaunched(app, ASK);
            // Queued, so that the answer is a rename that can be interrupted.
            app.start(Some("Marlgate"), true, false);
            app.checkpoint();
            app.stop_as_app(AfterSessionKeep::Off, false);
            crash(&app, point, || answer(&app, keep));
            let app = settled(app, keep, point);
            assert_eq!(pictures(&app), if keep { 2 } else { 0 }, "{point}");
        }
    }
}

#[test]
fn a_crash_before_anything_names_a_picture_leaves_none() {
    let app = with_pictures(0);
    crash(&app, "after a picture is written", || look(&app, 1));
    assert_eq!(pictures(&app), 1);
    // And one that was still being written.
    let half = app.root().join(".screens");
    let half = half.join(format!(".{}.jpg.{ENDED}.tmp", "b".repeat(32)));
    fs::write(&half, SEEN).unwrap();
    let app = relaunched(app, ASK);
    assert_eq!(pictures(&app), 0);
    assert!(!app.root().join(".screens").exists());
}

#[test]
fn a_picture_the_session_no_longer_takes_is_not_left() {
    for ended in [false, true] {
        let app = with_pictures(1);
        let runtime = std::rc::Rc::new(app);
        let during = runtime.clone();
        runtime
            .store
            .during_for_test("after a picture is written", move || {
                if ended {
                    during.state.0.lock().unwrap().engine.end();
                } else {
                    // Another screen was kept first.
                    let mut runtime = during.state.0.lock().unwrap();
                    let at_ms = runtime.engine.state.elapsed_ms;
                    show_in(&mut runtime.engine, TWO, at_ms).unwrap();
                }
            });
        let refused = seen(&runtime, 2, "", ASK);
        let expected = if ended {
            NotKept::NoSession
        } else {
            NotKept::TooSoon
        };
        assert_eq!(refused, Err(expected));
        assert_eq!(pictures(&runtime), 1);
    }
}

#[test]
fn removing_a_picture_removes_its_file_wherever_it_is() {
    for when in [
        "running",
        "ended",
        "saved",
        "saved, from the session",
        "resumed",
    ] {
        for all in [false, true] {
            let tag = format!("{when}, all: {all}");
            let app = with_pictures(2);
            app.checkpoint();
            let one = waiting(&app)
                .into_iter()
                .find(|id| {
                    let path = app.root().join(".screens").join(format!("{id}.jpg"));
                    let bytes = fs::read(path).unwrap();
                    String::from_utf8_lossy(&bytes).contains(&format!("{SEEN} 1"))
                })
                .unwrap();
            let which = (!all).then_some(one.as_str());
            match when {
                "running" => {
                    remove_live(&app, which).unwrap();
                }
                "ended" => {
                    app.stop(ASK, false);
                    remove_live(&app, which).unwrap();
                }
                "resumed" => {
                    app.stop_as_app(AfterSessionKeep::Auto, false);
                    app.start(Some(RECOVERED), true, true);
                    app.checkpoint();
                    remove_live(&app, which).unwrap();
                }
                _ => {
                    app.stop_as_app(AfterSessionKeep::Auto, false);
                    let id = only_meeting(&app);
                    if when == "saved" {
                        remove_kept(&app, &id, which).unwrap();
                    } else {
                        remove_live(&app, which).unwrap();
                    }
                    let gone = app.store.screen_picture(&id, &one);
                    assert_eq!(gone.err(), Some(Error::PictureMissing));
                }
            }
            assert_eq!(pictures(&app), usize::from(!all), "{tag}");
            assert!(holding(&app.root(), &one).is_empty(), "{tag}");
            assert_whole(&app, &tag);
        }
    }
}

#[test]
fn a_removal_that_stops_halfway_has_deleted_the_picture_and_can_be_finished() {
    for (crashed, resumed) in [(false, false), (true, false), (false, true), (true, true)] {
        let mut app = with_pictures(1);
        app.stop_as_app(AfterSessionKeep::Auto, false);
        let id = only_meeting(&app);
        let one = joined(&app, &id).pop_first().unwrap();
        if resumed {
            app.start(Some(RECOVERED), true, true);
            app.checkpoint();
        }
        if crashed {
            crash(&app, "after a picture is deleted", || {
                remove_kept(&app, &id, Some(&one))
            });
            app = relaunched(app, ASK);
        } else {
            app.store.fail_next_summary_commit_for_test(&id);
            let refused = remove_kept(&app, &id, Some(&one));
            assert_eq!(refused.unwrap_err(), Error::PictureGone);
        }
        assert_eq!(pictures(&app), 0);
        // The page still has the entry, and is told that the file is gone.
        let content = app.store.open_meeting(&id).unwrap().content;
        assert_eq!(named(&content), BTreeSet::from([one.clone()]));
        let missing = app.store.screen_picture(&id, &one).err();
        assert_eq!(missing, Some(Error::PictureMissing));
        remove_kept(&app, &id, Some(&one)).unwrap();
        assert!(holding(&app.root(), &one).is_empty());
        assert_whole(&app, "finished");
    }
}

#[test]
fn a_removed_picture_is_not_kept_again_in_that_session_with_or_without_words() {
    for text in ["", "Sales by month"] {
        for resumed in [false, true] {
            let app = with_pictures(0);
            let one = seen(&app, 1, text, ASK).unwrap();
            if resumed {
                app.stop(ASK, false);
                app.keep();
                app.start(Some(RECOVERED), true, true);
            }
            remove_live(&app, Some(&one)).unwrap();
            assert_eq!(seen(&app, 1, text, ASK), Err(NotKept::Removed));
            assert_eq!(pictures(&app), 0);
            // Another chart with none, or other words, is another picture.
            let other = if text.is_empty() { "" } else { "Visits by day" };
            seen(&app, 2, other, ASK).unwrap();
            assert_eq!(seen(&app, 1, text, ASK), Err(NotKept::Removed));
            assert_eq!(pictures(&app), 1);
            app.stop_as_app(AfterSessionKeep::Auto, false);
            assert_whole(&app, text);
        }
    }
}

#[test]
fn the_same_picture_is_kept_once_and_two_charts_without_words_are_two() {
    let app = with_pictures(0);
    seen(&app, 1, "", ASK).unwrap();
    assert_eq!(seen(&app, 1, "", ASK), Err(NotKept::Same));
    seen(&app, 2, "", ASK).unwrap();
    // The same words under another chart.
    seen(&app, 3, "Sales by month", ASK).unwrap();
    seen(&app, 4, "Sales by month", ASK).unwrap();
    assert_eq!(seen(&app, 4, "Sales by month", ASK), Err(NotKept::Same));
    assert_eq!(pictures(&app), 4);
    let held = app.state.0.lock().unwrap().engine.session_screens().screens;
    assert_eq!(held[0].text, NO_TEXT);
}

#[test]
fn the_limits_on_how_often_hold_for_pictures() {
    let app = with_pictures(1);
    let shown = |after: u64, look: u8| {
        let mut runtime = app.state.0.lock().unwrap();
        runtime.engine.advance(after);
        let reading = Reading {
            session: runtime.engine.state.session.clone(),
            at_ms: runtime.engine.state.elapsed_ms,
            pieces: vec![],
        };
        drop(runtime);
        let shown = Shown {
            reading,
            jpeg: jpeg(SEEN),
            sample: sample(look),
        };
        keep(&app.state, &app.store, &shown, ASK, false)
    };
    assert_eq!(shown(SPACING_MS - 1, 2), Err(NotKept::TooSoon));
    shown(1, 2).unwrap();
    let mut kept = 2;
    let refused = loop {
        match shown(SPACING_MS, 3 + kept % 2) {
            Ok(()) => kept += 1,
            Err(why) => break why,
        }
    };
    assert_eq!((refused, usize::from(kept)), (NotKept::HourFull, 120));
    assert_eq!(pictures(&app), 120);
}

#[test]
fn a_full_meeting_keeps_text_and_every_earlier_picture() {
    let app = with_pictures(1);
    {
        // As if it had been shown the others over some hours.
        let mut runtime = app.state.0.lock().unwrap();
        let first = runtime.engine.session_screens().screens.remove(0);
        for n in 1..MAX_PICTURES {
            let id = format!("{n:032x}");
            runtime.engine.push_screen_for_test(Screen {
                id,
                at_ms: 0,
                ..first.clone()
            });
        }
        runtime.engine.advance(3_700_000);
    }
    let words = "the fictional café reopens on the fourteenth of March at noon after works";
    assert_eq!(seen(&app, 2, "", ASK), Err(NotKept::TooFewWords));
    seen(&app, 2, words, ASK).unwrap();
    let held = app.state.0.lock().unwrap().engine.session_screens().screens;
    assert_eq!(held.len(), MAX_PICTURES + 1);
    let with = held.iter().filter(|s| s.picture.is_some()).count();
    assert_eq!(with, MAX_PICTURES);
    assert_eq!(pictures(&app), 1);
}

#[test]
fn a_disk_that_refuses_the_picture_still_keeps_the_text() {
    let app = with_pictures(0);
    fs::write(app.root().join(".screens"), "in the way").unwrap();
    let words = "the fictional café reopens on the fourteenth of March at noon after works";
    seen(&app, 1, words, ASK).unwrap();
    app.stop_as_app(AfterSessionKeep::Auto, false);
    let content = app.store.open_meeting(&only_meeting(&app)).unwrap().content;
    assert_eq!((content.screens.len(), named(&content).len()), (1, 0));
}

#[test]
fn a_lab_run_and_a_session_that_ended_keep_no_picture() {
    let app = with_pictures(0);
    let shown = |session: String| Shown {
        reading: Reading {
            session,
            at_ms: 60_000,
            pieces: vec![piece(
                "the fictional café reopens on the fourteenth of March",
            )],
        },
        jpeg: jpeg(SEEN),
        sample: sample(1),
    };
    let own = app.state.0.lock().unwrap().engine.state.session.clone();
    let none = Err(NotKept::NoSession);
    assert_eq!(
        keep(&app.state, &app.store, &shown(own.clone()), ASK, true),
        none
    );
    assert_eq!(
        keep(&app.state, &app.store, &shown("other".into()), ASK, false),
        none
    );
    app.stop(ASK, false);
    assert_eq!(keep(&app.state, &app.store, &shown(own), ASK, false), none);
    assert_eq!(pictures(&app), 0);
}

/// The next launch of another copy of the app, while this one runs.
#[test]
fn a_launch_leaves_the_pictures_of_another_running_copy_of_the_app() {
    let app = with_pictures(1);
    // No recovery copy yet, so nothing on the disk names it.
    let other = Store::open(Some(app.root()), false);
    recording_lifecycle::clean_at_launch(&other, None);
    assert_eq!(pictures(&app), 1);
    // Nor its next one, after a clean launch took the folder.
    app.stop_as_app(AfterSessionKeep::Auto, false);
    assert_eq!(joined(&app, &only_meeting(&app)).len(), 1);
}

#[test]
fn a_launch_deletes_nothing_while_something_cannot_be_read() {
    let orphan = |app: &App| {
        let dir = app.root().join(".screens");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join(format!("{}.jpg", "c".repeat(32)));
        fs::write(&path, jpeg(SEEN).bytes()).unwrap();
        path
    };
    for damaged in ["copy", "queued copy", "meeting", "nothing"] {
        let app = with_pictures(0);
        app.stop_as_app(AfterSessionKeep::Auto, false);
        let id = only_meeting(&app);
        let orphan = orphan(&app);
        let path = match damaged {
            "copy" => app.root().join("recovery.json"),
            "queued copy" => app.root().join("undecided").join("d".repeat(32)),
            "meeting" => app.root().join(&id).join("meeting.json"),
            _ => app.root().join("fictional"),
        };
        let before = fs::read(&path).ok();
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "{ damaged").unwrap();
        app.store.clean_pictures();
        assert_eq!(orphan.exists(), damaged != "nothing", "{damaged}");
        match before {
            Some(bytes) => fs::write(&path, bytes).unwrap(),
            None => fs::remove_file(&path).unwrap(),
        }
        app.store.clean_pictures();
        assert!(!orphan.exists(), "{damaged}");
    }
}

/// What a build with screens, and without pictures, leaves of a meeting it
/// changed: every entry with its text, and not the numbers.
#[test]
fn a_meeting_that_an_older_build_changed_finds_its_pictures_again() {
    let app = with_pictures(2);
    app.stop_as_app(AfterSessionKeep::Auto, false);
    let id = only_meeting(&app);
    let path = app.root().join(&id).join("meeting.json");
    let before = app.store.open_meeting(&id).unwrap().content;
    let mut file: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    for screen in file["screens"].as_array_mut().unwrap() {
        screen.as_object_mut().unwrap().remove("picture").unwrap();
    }
    fs::write(&path, serde_json::to_vec(&file).unwrap()).unwrap();
    let app = relaunched(app, ASK);
    assert_eq!(app.store.open_meeting(&id).unwrap().content, before);
    assert_whole(&app, "found again");
    // One from before screens drops the entries. Then the pictures go too.
    file.as_object_mut().unwrap().remove("screens");
    fs::write(&path, serde_json::to_vec(&file).unwrap()).unwrap();
    let app = relaunched(app, ASK);
    assert_eq!(pictures(&app), 0);
    assert_eq!(said(&app, &id), [SIBLING]);
}

#[test]
fn a_copy_kept_as_a_separate_meeting_has_its_own_pictures() {
    let app = with_pictures(1);
    app.stop_as_app(AfterSessionKeep::Auto, false);
    let id = only_meeting(&app);
    app.start(Some(RECOVERED), true, true);
    look(&app, 2);
    app.checkpoint();
    // The saved meeting's file is lost, so its update cannot join it.
    let path = app.root().join(&id).join("meeting.json");
    fs::write(&path, "{ damaged").unwrap();
    let app = relaunched(app, ASK);
    let kept = answer(&app, true).unwrap().unwrap();
    assert_ne!(kept.id, id);
    let content = app.store.open_meeting(&kept.id).unwrap().content;
    assert_eq!(named(&content).len(), 2);
    assert_eq!(joined(&app, &kept.id), named(&content));
    // The damaged meeting's own picture is not touched.
    assert_eq!(joined(&app, &id).len(), 1);
}

#[test]
fn a_page_can_read_only_a_picture_in_that_meetings_folder() {
    let app = with_pictures(1);
    app.stop_as_app(AfterSessionKeep::Auto, false);
    let id = only_meeting(&app);
    let one = joined(&app, &id).pop_first().unwrap();
    let read = |id: &str, screen: &str| app.store.screen_picture(id, screen);
    assert_eq!(
        read(&id, &one).unwrap().bytes(),
        jpeg(&format!("{SEEN} 1")).bytes()
    );
    let other = "e".repeat(32);
    let secret = app.root().join("secret.jpg");
    fs::write(&secret, jpeg(SEEN).bytes()).unwrap();
    for (meeting, screen) in [
        (id.as_str(), "../../secret"),
        (id.as_str(), "../secret"),
        (id.as_str(), secret.to_str().unwrap()),
        (id.as_str(), ""),
        ("..", &one),
        (".", &one),
        ("", &one),
        (&format!("{id}/screens"), &one),
        (&id.to_uppercase(), &one),
    ] {
        assert_eq!(
            read(meeting, screen).err(),
            Some(Error::Missing),
            "{screen}"
        );
    }
    assert_eq!(read(&other, &one).err(), Some(Error::PictureMissing));
    assert_eq!(read(&id, &other).err(), Some(Error::PictureMissing));
    // Nor anything that is no picture, or too large to be one.
    let place = app
        .root()
        .join(&id)
        .join("screens")
        .join(format!("{other}.jpg"));
    for bytes in [
        b"fictional notes".to_vec(),
        jpeg_bytes(1_600, 900, "", 500_001),
        jpeg_bytes(4_000, 900, "", 0),
    ] {
        fs::write(&place, bytes).unwrap();
        assert!(read(&id, &other).is_err());
    }
    fs::remove_file(&place).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        symlink(&secret, &place).unwrap();
        assert!(read(&id, &other).is_err(), "a link to a file");
        let elsewhere = app.data.0.join("elsewhere");
        fs::create_dir_all(elsewhere.join("screens")).unwrap();
        let outside = elsewhere.join("screens").join(format!("{one}.jpg"));
        fs::write(&outside, jpeg(SEEN).bytes()).unwrap();
        symlink(&elsewhere, app.root().join(&other)).unwrap();
        assert!(read(&other, &one).is_err(), "a link to a folder");
        // A launch deletes nothing through one either.
        app.store.clean_pictures();
        assert!(outside.exists());
    }
}

/// The picture itself, its size and the notes that stand for text are in none
/// of what the app sends, exports, hands to another meeting or publishes.
#[test]
fn nothing_the_app_sends_exports_or_shows_live_has_a_picture() {
    let app = with_pictures(1);
    seen(&app, 2, "", ASK).unwrap();
    let live = {
        let runtime = app.state.0.lock().unwrap();
        [
            serde_json::to_string(&runtime.engine.state).unwrap(),
            serde_json::to_string(&runtime.cue_snapshot()).unwrap(),
        ]
    };
    app.stop_as_app(AfterSessionKeep::Auto, false);
    let id = only_meeting(&app);
    let meeting = app.store.open_meeting(&id).unwrap();
    assert_eq!(named(&meeting.content).len(), 2);
    let context = meeting.context_item();
    // Requests to a model: `meeting_qa/screens_tests.rs` and
    // `saved_meeting_notes/lifecycle.rs`.
    let mut out = vec![meeting.markdown(), format!("{context:?}")];
    out.extend(live);
    for text in out {
        for never in [SEEN, NO_TEXT, "picture", "1600", ".jpg", "jpeg"] {
            assert!(!text.contains(never), "{never} in {text}");
        }
    }
}

#[test]
fn a_saved_picture_is_the_file_and_a_refused_place_gets_nothing() {
    let app = App::new();
    fs::create_dir_all(app.root()).unwrap();
    let made: Jpeg = jpeg(SEEN);
    let path = app.root().join("talkqte-screen.jpg");
    save_picture(&path, &made).unwrap();
    assert_eq!(fs::read(&path).unwrap(), made.bytes());
    let nowhere = app.root().join("no folder").join("talkqte-screen.jpg");
    assert!(save_picture(&nowhere, &made).is_err());
    assert!(!nowhere.exists());
}

/// A saved meeting with one picture, and the offer of a resumed part of it
/// with another, which waits in the queue behind a later meeting.
fn queued_part() -> (App, String, String) {
    let app = with_pictures(1);
    app.stop_as_app(AfterSessionKeep::Auto, false);
    let id = only_meeting(&app);
    app.start(Some(RECOVERED), true, true);
    let second = look(&app, 2);
    app.checkpoint();
    let app = relaunched(app, ASK);
    app.start(Some("Marlgate"), true, false);
    app.checkpoint();
    app.stop_as_app(AfterSessionKeep::Off, false);
    assert_eq!(waiting(&app), BTreeSet::from([second.clone()]));
    assert_eq!(files(&app.root().join("undecided")).len(), 1);
    (app, id, second)
}

#[test]
fn deleting_a_meeting_takes_the_pictures_of_its_queued_copy() {
    let (app, id, _) = queued_part();
    delete_meeting_in(&app.store, &app.state, &id).unwrap();
    assert_eq!(pictures(&app), 0);
    assert_whole(&app, "deleted");
}

/// Two copies of the deleted meeting name the picture, or another meeting's
/// copy does. Only the last one takes it.
#[test]
fn a_deletion_leaves_a_picture_that_another_copy_names() {
    for deleted_too in [false, true] {
        let (app, id, second) = queued_part();
        let queue = app.root().join("undecided");
        let copy = files(&queue).into_keys().next().unwrap();
        let mut other: serde_json::Value =
            serde_json::from_slice(&fs::read(copy).unwrap()).unwrap();
        if !deleted_too {
            other["keptId"] = serde_json::Value::Null;
            other["content"]["recordingIds"] = serde_json::json!(["e".repeat(32)]);
        }
        let other_path = queue.join("e".repeat(32));
        fs::write(&other_path, serde_json::to_vec(&other).unwrap()).unwrap();
        delete_meeting_in(&app.store, &app.state, &id).unwrap();
        assert_eq!(other_path.exists(), !deleted_too);
        assert_eq!(waiting(&app).contains(&second), !deleted_too);
        assert_whole(&app, "another copy");
    }
}

/// The copy cannot be set aside first, so it is discarded where it is.
#[cfg(unix)]
#[test]
fn a_discard_takes_the_pictures_when_its_copy_cannot_be_set_aside() {
    let app = with_pictures(2);
    app.checkpoint();
    app.stop(ASK, false);
    let queue = app.root().join("undecided");
    std::os::unix::fs::symlink(app.root().join("nowhere"), &queue).unwrap();
    // As after a restart: only the copy still knows them.
    let ids = {
        let runtime = app.state.0.lock().unwrap();
        runtime
            .engine
            .keepable_meeting(false)
            .unwrap()
            .recording_ids
    };
    let store = Store::open(Some(app.root()), false);
    store.discard_copies(&ids).unwrap();
    fs::remove_file(queue).unwrap();
    assert!(!app.root().join("recovery.json").exists());
    assert_eq!(pictures(&app), 0);
}

#[cfg(unix)]
#[test]
fn a_copy_or_meeting_that_cannot_be_opened_may_still_name_a_picture() {
    use std::os::unix::fs::PermissionsExt;
    let allow = |path: &Path, mode| {
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
    };
    for what in ["copy", "meeting"] {
        let (app, id, second) = queued_part();
        let path = if what == "copy" {
            app.root().join("undecided").join("e".repeat(32))
        } else {
            let dir = app.root().join("e".repeat(32));
            fs::create_dir(&dir).unwrap();
            dir.join("meeting.json")
        };
        fs::write(&path, format!("{{\"id\":\"{second}\"}}")).unwrap();
        allow(&path, 0o000);
        delete_meeting_in(&app.store, &app.state, &id).unwrap();
        allow(&path, 0o600);
        assert!(waiting(&app).contains(&second), "{what}");
    }
}

/// A process that ended while it changed something never finishes that write.
/// One that runs may.
#[cfg(unix)]
#[test]
fn a_file_that_an_ended_process_left_does_not_stop_the_launch_cleanup() {
    let running = std::os::unix::process::parent_id();
    let (orphan, held) = ("c".repeat(32), "d".repeat(32));
    for (what, process) in [
        ("meeting", ENDED),
        ("meeting", running),
        ("lost meeting", ENDED),
        ("lost meeting", running),
        ("copy", ENDED),
        ("copy", running),
    ] {
        let tag = format!("{what} {process}");
        let app = with_pictures(0);
        app.stop_as_app(AfterSessionKeep::Auto, false);
        let dir = app.root().join(only_meeting(&app));
        let left = match what {
            "copy" => app.root().join(format!(".recovery.json.{process}.tmp")),
            _ => dir.join(format!(".meeting.json.{process}.tmp")),
        };
        if what == "lost meeting" {
            fs::remove_file(dir.join("meeting.json")).unwrap();
        }
        fs::write(&left, format!("{{\"id\":\"{held}\"}}")).unwrap();
        let waits = app.root().join(".screens");
        fs::create_dir_all(&waits).unwrap();
        for id in [&orphan, &held] {
            fs::write(waits.join(format!("{id}.jpg")), jpeg(SEEN).bytes()).unwrap();
        }
        app.store.clean_pictures();
        let ended = process == ENDED;
        assert_eq!(waiting(&app).contains(&orphan), !ended, "{tag}");
        // What it holds is out of date once the meeting's file is in place.
        // Otherwise it may be all that names the picture.
        let stays = !ended || what != "meeting";
        assert_eq!(waiting(&app).contains(&held), stays, "{tag}");
        assert_eq!(left.exists(), stays, "{tag}");
    }
}

/// A folder in the way of a picture's file cannot be deleted as one.
#[test]
fn a_removal_that_is_refused_after_some_pictures_went_says_so() {
    for saved in [false, true] {
        for refused_first in [false, true] {
            let app = with_pictures(3);
            let (dir, id) = if saved {
                app.stop_as_app(AfterSessionKeep::Auto, false);
                let id = only_meeting(&app);
                (app.root().join(&id).join("screens"), id)
            } else {
                (app.root().join(".screens"), String::new())
            };
            let screens = {
                let runtime = app.state.0.lock().unwrap();
                runtime.engine.session_screens().screens
            };
            let at = if refused_first { 0 } else { 1 };
            let blocked = dir.join(format!("{}.jpg", screens[at].id));
            fs::remove_file(&blocked).unwrap();
            fs::create_dir(&blocked).unwrap();
            let remove = || {
                if saved {
                    remove_kept(&app, &id, None).map(|_| ())
                } else {
                    remove_live(&app, None).map(|_| ())
                }
            };
            let expected = if refused_first {
                Error::Write
            } else {
                Error::PicturesGone
            };
            assert_eq!(remove(), Err(expected), "{saved} {refused_first}");
            fs::remove_dir(&blocked).unwrap();
            remove().unwrap();
            assert_eq!(pictures(&app), 0);
            assert_whole(&app, "removed at last");
        }
    }
}

/// The disk refuses the move into the meeting's folder.
#[test]
fn a_picture_whose_move_was_refused_joins_later_or_goes_with_its_meeting() {
    for way in ["looked at", "launch", "removed", "deleted"] {
        let app = with_pictures(1);
        let one = waiting(&app).pop_first().unwrap();
        let root = app.root();
        let blocked = std::rc::Rc::new(std::cell::RefCell::new(PathBuf::new()));
        let block = blocked.clone();
        app.store
            .during_for_test("before a picture joins its meeting", move || {
                let folders = fs::read_dir(&root).unwrap().flatten();
                let mut folders = folders.filter(|e| e.path().join("meeting.json").exists());
                let path = folders.next().unwrap().path().join("screens");
                fs::write(&path, "in the way").unwrap();
                *block.borrow_mut() = path;
            });
        app.stop_as_app(AfterSessionKeep::Auto, false);
        let id = only_meeting(&app);
        assert_eq!(waiting(&app), BTreeSet::from([one.clone()]), "{way}");
        let missing = app.store.screen_picture(&id, &one).err();
        assert_eq!(missing, Some(Error::PictureMissing), "{way}");
        // Another session does not take it for its own.
        app.start(Some("Marlgate"), true, false);
        app.stop_as_app(AfterSessionKeep::Off, false);
        assert_eq!(waiting(&app).len(), 1, "{way}");
        match way {
            "removed" => {
                remove_kept(&app, &id, Some(&one)).unwrap();
                assert_eq!(pictures(&app), 0);
                continue;
            }
            "deleted" => {
                delete_meeting_in(&app.store, &app.state, &id).unwrap();
                assert_eq!(pictures(&app), 0);
                continue;
            }
            _ => fs::remove_file(blocked.borrow().as_path()).unwrap(),
        }
        let app = if way == "launch" {
            relaunched(app, ASK)
        } else {
            app.store.screen_picture(&id, &one).unwrap();
            app
        };
        assert_eq!(joined(&app, &id), BTreeSet::from([one]), "{way}");
        assert_whole(&app, way);
    }
}

/// The new meeting cannot be read again right after it was saved.
#[test]
fn a_picture_belongs_to_its_new_meeting_even_if_that_cannot_be_read_yet() {
    let app = with_pictures(1);
    let (index, aside) = (app.root().join("index.json"), app.root().join("aside"));
    let paths = (index.clone(), aside.clone());
    app.store
        .during_for_test("before new pictures join their meeting", move || {
            fs::rename(&paths.0, &paths.1).unwrap();
            fs::write(&paths.0, "{ damaged").unwrap();
        });
    app.stop_as_app(AfterSessionKeep::Auto, false);
    assert_eq!(waiting(&app).len(), 1);
    fs::rename(aside, index).unwrap();
    app.start(Some("Marlgate"), true, false);
    app.stop_as_app(AfterSessionKeep::Off, false);
    assert_eq!(pictures(&app), 1);
    let app = relaunched(app, ASK);
    assert_eq!(joined(&app, &only_meeting(&app)).len(), 1);
    assert_whole(&app, "read later");
}

/// An older build dropped the sizes and filled the room they took.
#[test]
fn a_full_meeting_that_an_older_build_changed_can_still_be_changed() {
    let app = with_pictures(3);
    app.stop_as_app(AfterSessionKeep::Auto, false);
    let id = only_meeting(&app);
    let path = app.root().join(&id).join("meeting.json");
    let mut file: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let held = file["screens"].as_array_mut().unwrap();
    for screen in held.iter_mut() {
        screen.as_object_mut().unwrap().remove("picture").unwrap();
    }
    let last = held.last().unwrap()["atMs"].as_u64().unwrap();
    let size = |held: &[serde_json::Value]| -> usize {
        let bytes = |s: &serde_json::Value| serde_json::to_vec(s).unwrap().len() + 1;
        held.iter().map(bytes).sum()
    };
    let max = crate::screen_text::MAX_BYTES;
    for n in 0.. {
        let mut text = "Fictional budget line ".repeat(90);
        let empty = serde_json::json!({"id": format!("{n:032x}"), "atMs": last, "text": ""});
        let room = max - size(held) - size(std::slice::from_ref(&empty));
        text.truncate(room.min(text.len()));
        let mut screen = empty;
        screen["text"] = text.trim_end().into();
        held.push(screen);
        if max - size(held) < 150 {
            break;
        }
    }
    assert!(size(held) <= max);
    fs::write(&path, serde_json::to_vec(&file).unwrap()).unwrap();
    let meeting = app.store.open_meeting(&id).unwrap();
    assert_eq!(named(&meeting.content).len(), 3);
    app.store.rename(&id, "Fictional review").unwrap();
    let one = joined(&app, &id).pop_first().unwrap();
    remove_kept(&app, &id, Some(&one)).unwrap();
    assert_eq!(pictures(&app), 2);
    assert_whole(&app, "full");
}
