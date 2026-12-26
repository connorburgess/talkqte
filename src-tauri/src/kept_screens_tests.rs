//! Screens through the app's own Stop, Keep, Resume, launch, offer, removal
//! and deletion. Fictional speech, made-up pieces of text, no capture.
use super::*;
use crate::screen_text::{pieces::Piece, reader::Reading, NotKept};

/// Shows a screen with `word` in the session, 2 seconds in (`App::start`).
fn show(app: &App, word: &str) -> String {
    let mut runtime = app.state.0.lock().unwrap();
    show_in(&mut runtime.engine, word, 2_000).unwrap();
    let screens = runtime.engine.session_screens().screens;
    screens.last().unwrap().id.clone()
}

fn show_in(engine: &mut Engine, word: &str, at_ms: u64) -> Result<(), NotKept> {
    let reading = Reading {
        session: engine.state.session.clone(),
        at_ms,
        pieces: vec![Piece {
            text: format!(
                "{word} slide: the fictional café reopens on the fourteenth of March at noon"
            ),
            x: 0.1,
            y: 0.1,
            w: 0.5,
            h: 0.04,
        }],
    };
    engine.keep_screen(&reading, &[], false)
}

/// A running, recorded session about `word`, in which `shown` was on screen.
fn shared(word: &str, shown: &str) -> (App, String) {
    let app = App::new();
    app.start(Some(word), true, false);
    let id = show(&app, shown);
    (app, id)
}

/// The first word of each screen in `content`.
fn words(content: &Content) -> Vec<String> {
    let first = |text: &str| text.split(' ').next().unwrap().to_owned();
    content.screens.iter().map(|s| first(&s.text)).collect()
}

fn saved(app: &App, id: &str) -> Vec<String> {
    words(&app.store.open_meeting(id).unwrap().content)
}

fn remove_live(app: &App, screen: Option<&str>) -> Result<(), Error> {
    let session = app.state.0.lock().unwrap().engine.state.session.clone();
    remove_session_screens_in(&app.store, &app.state, &app.keeping, &session, screen)
}

fn remove_kept(app: &App, id: &str, screen: Option<&str>) -> Result<Meeting, Error> {
    let revision = app.store.open_meeting(id).unwrap().revision;
    remove_kept_screens_in(&app.store, &app.state, &app.keeping, id, revision, screen)
}

fn nowhere(app: &App, word: &str) {
    assert_eq!(holding(&app.data.0, word), Vec::<PathBuf>::new(), "{word}");
}

const ONE: &str = "Quillhaven";
const TWO: &str = "Ambermoor";
const THREE: &str = "Teasdale";

#[test]
fn a_screen_is_there_however_the_meeting_is_saved() {
    for way in [
        "at stop",
        "stop and save",
        "kept",
        "quit, kept",
        "crash, kept",
        "refused, kept",
    ] {
        let (mut app, _) = shared(SIBLING, ONE);
        match way {
            "at stop" => {
                app.stop_as_app(AfterSessionKeep::Auto, false);
            }
            "stop and save" => {
                app.stop_as_app(AfterSessionKeep::Off, true);
            }
            "kept" => {
                app.stop(AfterSessionKeep::Ask, false);
                app.keep();
            }
            "refused, kept" => {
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
        assert_eq!(saved(&app, &only_meeting(&app)), [ONE], "{way}");
    }
}

#[test]
fn nothing_of_a_screen_is_written_under_dont_save() {
    let (app, _) = shared(SIBLING, ONE);
    let mut writer = RecoveryCheckpoints::default();
    let off = AfterSessionKeep::Off;
    checkpoint_live_session(&app.store, &app.state, &app.keeping, off, &mut writer);
    nowhere(&app, ONE);
    app.stop_as_app(off, false);
    nowhere(&app, ONE);
    // Nor does the next session have it.
    app.start(Some(SIBLING), false, false);
    app.stop_as_app(AfterSessionKeep::Auto, false);
    assert!(saved(&app, &only_meeting(&app)).is_empty());
    nowhere(&app, ONE);
}

#[test]
fn a_screen_kept_or_removed_in_silence_reaches_the_recovery_copy() {
    let app = App::new();
    app.start(Some(SIBLING), true, false);
    let mut writer = RecoveryCheckpoints::default();
    let mut tick = || {
        let ask = AfterSessionKeep::Ask;
        checkpoint_live_session(&app.store, &app.state, &app.keeping, ask, &mut writer);
        holding(&app.root(), ONE).len()
    };
    assert_eq!(tick(), 0);
    let id = show(&app, ONE);
    assert_eq!(tick(), 1);
    // Gone at once, and the writer does not bring it back.
    remove_live(&app, Some(&id)).unwrap();
    nowhere(&app, ONE);
    assert_eq!(tick(), 0);
    assert!(!holding(&app.root(), SIBLING).is_empty());
}

#[test]
fn discard_delete_and_delete_all_take_the_screens() {
    for mode in [AfterSessionKeep::Ask, AfterSessionKeep::Auto] {
        // Discarded on the way home, and as an offer after a crash.
        let (app, _) = shared(SIBLING, ONE);
        app.checkpoint();
        app.stop(AfterSessionKeep::Ask, false);
        assert!(!holding(&app.root(), ONE).is_empty());
        go_home(&app, true).unwrap();
        nowhere(&app, ONE);
        let (app, _) = shared(SIBLING, ONE);
        app.checkpoint();
        let app = relaunched(app, mode);
        answer(&app, false).unwrap();
        nowhere(&app, ONE);
        // Deleted, alone or with everything.
        for all in [false, true] {
            let (app, _) = shared(SIBLING, ONE);
            app.stop_as_app(AfterSessionKeep::Auto, false);
            let id = only_meeting(&app);
            if all {
                delete_all_in(&app.store, &app.state, &app.keeping, None).unwrap();
            } else {
                delete_meeting_in(&app.store, &app.state, &id).unwrap();
            }
            nowhere(&app, ONE);
        }
    }
}

#[test]
fn each_part_of_a_resumed_meeting_keeps_its_screens_in_order() {
    for was_saved in [false, true] {
        let (app, _) = shared(RECOVERED, ONE);
        app.stop(AfterSessionKeep::Ask, false);
        if was_saved {
            app.keep();
        }
        let offset = app.start(Some(SIBLING), true, true);
        show(&app, TWO);
        {
            let runtime = app.state.0.lock().unwrap();
            let held = runtime.engine.session_screens();
            assert_eq!((held.screens.len(), held.earlier.len()), (1, 1));
            assert_eq!(runtime.engine.state.screens.unwrap().kept, 2);
        }
        app.checkpoint();
        assert_eq!(
            words(&app.store.read_recovery().unwrap().content),
            [ONE, TWO]
        );
        app.stop_as_app(AfterSessionKeep::Auto, false);
        let id = only_meeting(&app);
        assert_eq!(saved(&app, &id), [ONE, TWO]);
        let screens = app.store.open_meeting(&id).unwrap().content.screens;
        // Each inside its own part.
        assert!(screens[0].at_ms < offset && screens[1].at_ms >= offset);
    }
}

/// Two parts with a screen each, saved; the first is then removed.
fn first_removed() -> (App, String) {
    let (app, one) = shared(RECOVERED, ONE);
    app.stop(AfterSessionKeep::Ask, false);
    app.start(Some("Marlgate"), true, true);
    show(&app, TWO);
    app.stop(AfterSessionKeep::Ask, false);
    let (id, _) = app.keep();
    let meeting = remove_kept(&app, &id, Some(&one)).unwrap();
    assert_eq!(words(&meeting.content), [TWO]);
    nowhere(&app, ONE);
    (app, id)
}

#[test]
fn a_removed_screen_does_not_come_back_with_an_update_or_a_resume() {
    for mode in MODES {
        let (app, id) = first_removed();
        update_saved(&app, &id, "Fictional pallets.");
        assert_eq!(saved(&app, &id), [TWO]);
        app.start(Some(SIBLING), true, true);
        show(&app, THREE);
        if mode != AfterSessionKeep::Off {
            app.checkpoint();
        }
        // While the resumed part runs, as another copy of the app would.
        let store = Store::open(Some(app.root()), false);
        let now = store.open_meeting(&id).unwrap();
        store.remove_screens(&id, now.revision, None).unwrap();
        nowhere(&app, TWO);
        if mode != AfterSessionKeep::Off {
            // This session still has it in memory. Its copy does not.
            app.checkpoint();
            nowhere(&app, TWO);
        }
        assert_eq!(app.stop_as_app(mode, false), StopOutcome::Kept);
        assert_eq!(saved(&app, &id), [THREE], "{mode:?}");
        nowhere(&app, TWO);
    }
}

#[test]
fn removing_from_the_session_reaches_the_saved_meeting_and_every_copy() {
    for all in [false, true] {
        // A resumed part of a saved meeting, with a copy on disk.
        let (app, one) = shared(RECOVERED, ONE);
        app.stop_as_app(AfterSessionKeep::Auto, false);
        let id = only_meeting(&app);
        app.start(Some(SIBLING), true, true);
        show(&app, TWO);
        app.checkpoint();
        remove_live(&app, (!all).then_some(one.as_str())).unwrap();
        nowhere(&app, ONE);
        assert!(saved(&app, &id).is_empty());
        assert_eq!(holding(&app.root(), TWO).len(), usize::from(!all));
        app.stop_as_app(AfterSessionKeep::Auto, false);
        let left: &[&str] = if all { &[] } else { &[TWO] };
        assert_eq!(saved(&app, &id), left);
        // After the save, from the page that still shows the session.
        remove_live(&app, None).unwrap();
        nowhere(&app, TWO);
        assert!(saved(&app, &id).is_empty());
        update_saved(&app, &id, "Fictional twine.");
        assert!(saved(&app, &id).is_empty());
    }
}

#[test]
fn removing_from_an_ended_session_whose_save_failed_leaves_nothing() {
    for refuse_undo in [false, true] {
        let (app, _) = shared(SIBLING, ONE);
        app.checkpoint();
        if refuse_undo {
            // The disk also keeps the file of the save that failed.
            app.store.refuse_undo_for_test();
        }
        failed_save(&app, AfterSessionKeep::Auto);
        assert!(!holding(&app.root(), ONE).is_empty());
        remove_live(&app, None).unwrap();
        nowhere(&app, ONE);
        let (id, _) = app.keep();
        assert!(saved(&app, &id).is_empty());
    }
}

#[test]
fn a_waiting_offer_loses_the_screen_and_can_still_be_answered() {
    for keep in [false, true] {
        for queued in [false, true] {
            // A resumed part whose session crashed. Its copy repeats the saved
            // meeting's screen.
            let (app, one) = shared(RECOVERED, ONE);
            app.stop_as_app(AfterSessionKeep::Auto, false);
            let id = only_meeting(&app);
            app.start(Some(SIBLING), true, true);
            show(&app, TWO);
            app.checkpoint();
            let app = relaunched(app, AfterSessionKeep::Ask);
            if queued {
                app.start(Some("Marlgate"), true, false);
                app.checkpoint();
                assert!(app.root().join("undecided").exists());
            }
            assert_eq!(holding(&app.root(), ONE).len(), 2);
            remove_kept(&app, &id, Some(&one)).unwrap();
            nowhere(&app, ONE);
            assert_eq!(offered(&app).as_deref(), Some(RECOVERED));
            answer(&app, keep).unwrap();
            assert!(offered(&app).is_none());
            let left: &[&str] = if keep { &[TWO] } else { &[] };
            assert_eq!(saved(&app, &id), left, "{keep}, {queued}");
            nowhere(&app, ONE);
        }
    }
}

const IN_PLACE: [&str; 4] = [
    "before a copy lost a screen",
    "after the copies lost a screen",
    "before a changed meeting is in place",
    "after a changed meeting is in place",
];

#[test]
fn a_crash_at_any_write_of_a_removal_never_hides_what_is_still_there() {
    for queued in [false, true] {
        for point in IN_PLACE {
            let (app, one) = shared(RECOVERED, ONE);
            app.stop_as_app(AfterSessionKeep::Auto, false);
            let id = only_meeting(&app);
            app.start(Some(SIBLING), true, true);
            app.checkpoint();
            let app = relaunched(app, AfterSessionKeep::Ask);
            if queued {
                app.start(Some("Marlgate"), true, false);
                app.checkpoint();
            }
            crash(&app, point, || remove_kept(&app, &id, Some(&one)));
            let app = relaunched(app, AfterSessionKeep::Ask);
            let still = !saved(&app, &id).is_empty();
            assert_eq!(still, point != IN_PLACE[3], "{point}");
            if still {
                // The meeting shows it, so the person removes it again.
                remove_kept(&app, &id, Some(&one)).unwrap();
            }
            nowhere(&app, ONE);
            assert_eq!(offered(&app).as_deref(), Some(RECOVERED), "{point}");
            answer(&app, true).unwrap();
            assert!(saved(&app, &id).is_empty());
            nowhere(&app, ONE);
            // No half-written copy of the transcript stays either.
            let temporary = |path: &PathBuf| path.to_string_lossy().ends_with(".tmp");
            assert!(!files(&app.root().join("undecided")).keys().any(temporary));
        }
    }
}

#[test]
fn a_crash_while_a_removal_rewrites_the_checkpoint_loses_no_text() {
    for point in [
        "partway through the recovery copy",
        "before the recovery copy is in place",
    ] {
        let (app, _) = shared(SIBLING, ONE);
        app.checkpoint();
        crash(&app, point, || {
            // The rewrite does not pass the recovery writer's own first point.
            remove_live(&app, None)
        });
        let app = relaunched(app, AfterSessionKeep::Ask);
        assert_eq!(offered(&app).as_deref(), Some(SIBLING), "{point}");
        let id = answer(&app, true).unwrap().unwrap().id;
        remove_kept(&app, &id, None).unwrap();
        nowhere(&app, ONE);
    }
}

#[test]
fn a_crash_at_any_write_of_a_save_keeps_the_screens_once() {
    for point in [PREPARED, WRITTEN, LISTED] {
        let (app, _) = shared(SIBLING, ONE);
        crash(&app, point, || {
            app.stop_as_app(AfterSessionKeep::Auto, false)
        });
        let app = relaunched(app, AfterSessionKeep::Ask);
        let id = only_meeting(&app);
        assert_eq!(saved(&app, &id), [ONE], "{point}");
        remove_kept(&app, &id, None).unwrap();
        nowhere(&app, ONE);
    }
}

#[test]
fn a_refused_rewrite_is_said_and_the_screen_is_still_shown() {
    let (app, _) = shared(SIBLING, ONE);
    app.checkpoint();
    let refused = app
        .root()
        .join(format!(".recovery.json.{}.tmp", std::process::id()));
    fs::create_dir(&refused).unwrap();
    assert_eq!(remove_live(&app, None), Err(Error::Write));
    let held = || app.state.0.lock().unwrap().engine.session_screens();
    assert_eq!(held().screens.len(), 1);
    fs::remove_dir(&refused).unwrap();
    remove_live(&app, None).unwrap();
    assert_eq!(held(), Default::default());
    nowhere(&app, ONE);
}

#[test]
fn an_unplaced_checkpoint_of_this_run_loses_the_screen_too() {
    let (app, _) = shared(SIBLING, ONE);
    let own = format!(".recovery.json.{}.tmp", std::process::id());
    app.checkpoint();
    // With a copy in its place, rewriting that would take this file's too.
    fs::rename(app.root().join("recovery.json"), app.root().join(own)).unwrap();
    remove_live(&app, None).unwrap();
    nowhere(&app, ONE);
}

#[test]
fn keep_new_transcript_only_keeps_no_screen_of_either_part() {
    let (app, _) = shared(RECOVERED, ONE);
    app.stop_as_app(AfterSessionKeep::Auto, false);
    let id = only_meeting(&app);
    app.start(Some(SIBLING), true, true);
    show(&app, TWO);
    let mut runtime = app.state.0.lock().unwrap();
    runtime.engine.retire_continuation(Some(&id));
    runtime.engine.end();
    let only = runtime.engine.new_transcript_only().unwrap();
    assert_eq!((only.transcript.len(), only.screens.len()), (1, 0));
}

#[test]
fn a_live_question_sends_this_sessions_screens_until_they_are_removed() {
    let (app, _) = shared(SIBLING, ONE);
    let ask = || app.state.0.lock().unwrap().engine.question_scope().unwrap();
    let scope = ask();
    assert_eq!((scope.screens.len(), scope.screens[0].at_ms), (1, 2_000));
    let target = crate::llm_provider::resolved_cue_model();
    let begin = |ticket: &str| {
        let mut runtime = app.state.0.lock().unwrap();
        runtime.engine.begin_question(ticket, "When?", &target)
    };
    remove_live(&app, None).unwrap();
    assert!(begin(&scope.ticket).is_err(), "it would have sent it");
    let sent = begin(&ask().ticket).unwrap();
    assert!(!sent.body().to_string().contains(ONE));
}

#[test]
fn only_a_running_session_outside_a_lab_run_keeps_a_screen() {
    let app = App::new();
    app.start(Some(SIBLING), false, false);
    let mut runtime = app.state.0.lock().unwrap();
    let engine = &mut runtime.engine;
    let reading = |session: &str, text: &str| Reading {
        session: session.into(),
        at_ms: 2_000,
        pieces: vec![Piece {
            text: text.into(),
            x: 0.1,
            y: 0.1,
            w: 0.5,
            h: 0.04,
        }],
    };
    let text = "one two three four five six seven eight nine ten eleven twelve";
    let session = engine.state.session.clone();
    let mut keep =
        |session: &str, text: &str, lab| engine.keep_screen(&reading(session, text), &[], lab);
    assert_eq!(keep(&session, text, true), Err(NotKept::NoSession));
    assert_eq!(keep("another", text, false), Err(NotKept::NoSession));
    assert_eq!(keep(&session, "Mute", false), Err(NotKept::TooFewWords));
    assert_eq!(keep(&session, text, false), Ok(()));
    assert_eq!(keep(&session, text, false), Err(NotKept::TooSoon));
    engine.end();
    let ended = engine.keep_screen(&reading(&session, "x"), &[], false);
    assert_eq!(ended, Err(NotKept::NoSession));
}

#[test]
fn a_session_without_screens_is_published_as_before_and_no_other_view_has_their_text() {
    let app = App::new();
    app.start(Some(SIBLING), false, false);
    let published = || {
        let runtime = app.state.0.lock().unwrap();
        let engine = &runtime.engine;
        let page = serde_json::to_value(&engine.state).unwrap();
        let mut companion = serde_json::to_value(engine.cue_snapshot()).unwrap();
        // It counts every change of the session.
        companion["revision"] = 0.into();
        (page, companion, engine.markdown())
    };
    app.state.0.lock().unwrap().engine.state.keep_meeting = true;
    let (page, companion, export) = published();
    assert!(page.get("screens").is_none());
    show(&app, ONE);
    let (now, same, exported) = published();
    assert_eq!(
        now["screens"],
        serde_json::json!({"kept":1,"dropped":0,"changes":1})
    );
    assert!(!now.to_string().contains(ONE));
    assert_eq!((same, exported), (companion, export));
}
