//! Marks through the app's own Stop, Keep, Resume, launch and offer. What
//! Meetings removed must not come back from an older copy. Fictional speech.
use super::*;

fn mark(app: &App, word: &str) {
    let engine = &mut app.state.0.lock().unwrap().engine;
    let session = engine.state.session.clone();
    engine
        .mark_transcript_line(&session, &format!("fictional-{word}"), true)
        .unwrap();
}

/// A running, recorded session whose one line is marked.
fn marked(word: &str) -> App {
    let app = App::new();
    app.start(Some(word), true, false);
    mark(&app, word);
    app
}

/// Each saved line's word, and whether it is marked.
fn saved(app: &App, id: &str) -> Vec<(String, bool)> {
    let content = app.store.open_meeting(id).unwrap().content;
    let word = |text: &str| text.split(' ').nth(1).unwrap().to_owned();
    let lines = content.transcript.iter();
    lines.map(|line| (word(&line.text), line.marked)).collect()
}

fn expect(lines: &[(&str, bool)]) -> Vec<(String, bool)> {
    lines.iter().map(|(w, m)| ((*w).to_owned(), *m)).collect()
}

fn only_meeting(app: &App) -> String {
    let meetings = app.store.list(None).meetings;
    assert_eq!(meetings.len(), 1);
    meetings[0].id.clone()
}

/// As another copy of the app would: a save that crashed here keeps its lock.
fn remove(app: &App, id: &str, index: usize) {
    let store = Store::open(Some(app.root()), false);
    let revision = store.open_meeting(id).unwrap().revision;
    store.set_line_mark(id, revision, index, false).unwrap();
}

/// **Update saved meeting**, for notes changed after the save.
fn update_saved(app: &App, id: &str, notes: &str) {
    note(app, notes);
    let mut keeping = app.keeping.0.lock().unwrap();
    let kept = keeping.kept.as_mut().unwrap();
    assert_eq!(kept.id, id);
    let runtime = app.state.0.lock().unwrap();
    let content = runtime.engine.keepable_meeting(false).unwrap();
    app.store
        .update_unless_changed(id, &own_text(&kept.content), content.clone())
        .unwrap();
    kept.content = content;
}

#[test]
fn a_mark_is_there_however_the_meeting_is_saved() {
    for way in [
        "at stop",
        "stop and save",
        "asked, then kept",
        "asked, quit, then kept",
        "crashed, then kept",
        "save refused, then kept",
    ] {
        let mut app = marked(SIBLING);
        match way {
            "at stop" => {
                app.stop_as_app(AfterSessionKeep::Auto, false);
            }
            "stop and save" => {
                app.stop_as_app(AfterSessionKeep::Off, true);
            }
            "asked, then kept" => {
                app.stop(AfterSessionKeep::Ask, false);
                app.keep();
            }
            "save refused, then kept" => {
                failed_save(&app, AfterSessionKeep::Auto);
                app.keep();
            }
            _ => {
                app.checkpoint();
                if way.contains("quit") {
                    app.stop(AfterSessionKeep::Ask, false);
                }
                app = relaunched(app, AfterSessionKeep::Ask);
                answer(&app, true).unwrap().unwrap();
            }
        }
        let id = only_meeting(&app);
        assert_eq!(saved(&app, &id), expect(&[(SIBLING, true)]), "{way}");
    }
}

#[test]
fn an_interrupted_first_save_keeps_its_marks() {
    for mode in MODES {
        for point in [PREPARED, WRITTEN, LISTED] {
            let app = marked(SIBLING);
            crash(&app, point, || {
                app.stop_as_app(mode, mode != AfterSessionKeep::Auto)
            });
            let app = relaunched(app, mode);
            let id = only_meeting(&app);
            assert_eq!(saved(&app, &id), expect(&[(SIBLING, true)]), "{point}");
        }
    }
}

#[test]
fn an_unsaved_meetings_marks_go_with_it_and_never_reach_the_next_session() {
    let app = marked(SIBLING);
    app.stop_as_app(AfterSessionKeep::Off, false);
    assert_eq!(holding(&app.root(), "\"marked\""), Vec::<PathBuf>::new());
    // The next session's line has the same ID.
    app.start(Some(SIBLING), false, false);
    app.stop_as_app(AfterSessionKeep::Auto, false);
    let id = only_meeting(&app);
    assert_eq!(saved(&app, &id), expect(&[(SIBLING, false)]));
}

#[test]
fn a_meeting_resumed_before_it_was_saved_keeps_the_marks_of_every_part() {
    let app = marked(RECOVERED);
    app.stop(AfterSessionKeep::Ask, false);
    app.start(Some(SIBLING), true, true);
    app.stop(AfterSessionKeep::Ask, false);
    app.start(Some("Marlgate"), true, true);
    mark(&app, "Marlgate");
    app.stop(AfterSessionKeep::Ask, false);
    let (id, _) = app.keep();
    let expected = [(RECOVERED, true), (SIBLING, false), ("Marlgate", true)];
    assert_eq!(saved(&app, &id), expect(&expected));
}

/// Two marked parts, saved. The first mark is then removed in Meetings.
fn one_removed() -> (App, String) {
    let app = marked(RECOVERED);
    app.stop(AfterSessionKeep::Ask, false);
    app.start(Some("Marlgate"), true, true);
    mark(&app, "Marlgate");
    app.stop(AfterSessionKeep::Ask, false);
    let (id, _) = app.keep();
    remove(&app, &id, 0);
    (app, id)
}

const AFTER_REMOVAL: [(&str, bool); 2] = [(RECOVERED, false), ("Marlgate", true)];

#[test]
fn update_saved_meeting_does_not_bring_a_removed_mark_back() {
    let (app, id) = one_removed();
    for notes in ["Fictional pallets.", "Fictional pallets and twine."] {
        update_saved(&app, &id, notes);
        let now = app.store.open_meeting(&id).unwrap().content;
        assert_eq!(now.notes, notes);
        assert_eq!(saved(&app, &id), expect(&AFTER_REMOVAL));
    }
}

#[test]
fn a_resume_does_not_bring_back_a_mark_removed_before_or_during_it() {
    for during in [false, true] {
        for mode in MODES {
            let (app, id) = one_removed();
            app.start(Some(SIBLING), true, true);
            mark(&app, SIBLING);
            let mut expected = AFTER_REMOVAL.to_vec();
            if during {
                remove(&app, &id, 1);
                expected[1].1 = false;
            }
            if mode != AfterSessionKeep::Off {
                app.checkpoint();
            }
            assert_eq!(app.stop_as_app(mode, false), StopOutcome::Kept);
            expected.push((SIBLING, true));
            assert_eq!(saved(&app, &id), expect(&expected), "{mode:?}, {during}");
            // This part's own mark, removed while its session is on screen.
            remove(&app, &id, 2);
            expected[2].1 = false;
            update_saved(&app, &id, "Fictional pallets.");
            assert_eq!(saved(&app, &id), expect(&expected), "{mode:?}, {during}");
        }
    }
}

/// The recovery copy still holds the mark, whatever crashed around it.
#[test]
fn a_recovery_does_not_bring_a_removed_mark_back() {
    let points = [
        None,
        Some("before attachment"),
        Some("after attachment"),
        Some("after publication"),
        Some("after promotion"),
    ];
    for point in points {
        for late in [false, true] {
            let (app, id) = one_removed();
            app.start(Some(SIBLING), true, true);
            mark(&app, SIBLING);
            app.checkpoint();
            let mut app = relaunched(app, AfterSessionKeep::Ask);
            let mut expected = AFTER_REMOVAL.to_vec();
            if !late {
                remove(&app, &id, 1);
                expected[1].1 = false;
            }
            if let Some(point) = point {
                crash(&app, point, || answer(&app, true));
                if late {
                    // Between the crash and the next launch's repair.
                    remove(&app, &id, 1);
                    expected[1].1 = false;
                }
                app = relaunched(app, AfterSessionKeep::Ask);
            }
            if offered(&app).is_some() {
                answer(&app, true).unwrap();
            }
            expected.push((SIBLING, true));
            let tag = format!("{point:?}, {late}");
            assert_eq!(saved(&app, &id), expect(&expected), "{tag}");
        }
    }
}

/// The part's update was refused, so the open meeting and the copy on disk
/// still hold the marks as they were before the removal.
#[test]
fn a_refused_update_does_not_bring_a_removed_mark_back_later() {
    for way in ["resumed", "quit, then kept", "discarded"] {
        let (app, id) = one_removed();
        app.start(Some(SIBLING), true, true);
        mark(&app, SIBLING);
        app.store.fail_next_index_commit_for_test();
        let outcome = app.stop_as_app(AfterSessionKeep::Ask, false);
        assert_eq!(outcome, StopOutcome::ResumedFailed);
        assert_eq!(saved(&app, &id), expect(&AFTER_REMOVAL), "{way}");
        remove(&app, &id, 1);
        let mut expected = vec![(RECOVERED, false), ("Marlgate", false), (SIBLING, true)];
        let app = match way {
            "resumed" => {
                app.start(Some("Fernhollow"), true, true);
                // Not in the new session's recovery copy either.
                app.checkpoint();
                let copy = app.store.read_recovery().unwrap().content;
                let marks: Vec<_> = copy.transcript.iter().map(|l| l.marked).collect();
                assert_eq!(marks, [false, false, true, false]);
                let outcome = app.stop_as_app(AfterSessionKeep::Ask, false);
                assert_eq!(outcome, StopOutcome::Kept);
                expected.push(("Fernhollow", false));
                app
            }
            "discarded" => {
                go_home(&app, true).unwrap();
                expected.pop();
                app
            }
            _ => {
                let app = relaunched(app, AfterSessionKeep::Ask);
                answer(&app, true).unwrap().unwrap();
                app
            }
        };
        assert_eq!(saved(&app, &id), expect(&expected), "{way}");
    }
}

/// The deletion record is damaged, so the person is warned that the copy may
/// be of a deleted meeting. Kept all the same, it becomes a second meeting.
#[test]
fn a_copy_kept_as_a_second_meeting_does_not_bring_a_removed_mark_back() {
    let (app, id) = one_removed();
    app.start(Some(SIBLING), true, true);
    mark(&app, SIBLING);
    app.checkpoint();
    remove(&app, &id, 1);
    let journal = app.data.0.join("meetings.deletions");
    fs::create_dir_all(&journal).unwrap();
    fs::write(journal.join("ids.json"), b"{").unwrap();
    let app = relaunched(app, AfterSessionKeep::Ask);
    let (offer_id, copy) = {
        let mut keeping = app.keeping.0.lock().unwrap();
        let id = keeping.offer_id;
        (id, keeping.take_offer(id).unwrap())
    };
    let kept = decide_recovery_in(
        &app.store,
        &app.state,
        &app.keeping,
        offer_id,
        &copy,
        true,
        true,
    );
    let second = kept.unwrap().unwrap().id;
    assert_ne!(second, id);
    let first = [(RECOVERED, false), ("Marlgate", false)];
    assert_eq!(saved(&app, &id), expect(&first));
    let with_new = [first[0], first[1], (SIBLING, true)];
    assert_eq!(saved(&app, &second), expect(&with_new));
}

#[path = "kill_recovery_tests.rs"]
mod kill_recovery_tests;

#[path = "kept_screens_tests.rs"]
mod kept_screens_tests;
