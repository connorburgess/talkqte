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

/// The word of each line the meeting holds.
fn said(app: &App, id: &str) -> Vec<String> {
    let lines = app.store.open_meeting(id).unwrap().content.transcript;
    let word = |text: &str| text.split(' ').nth(1).unwrap().to_owned();
    lines.iter().map(|line| word(&line.text)).collect()
}

fn remove_live(app: &App, screen: Option<&str>) -> Result<bool, Error> {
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

/// A saved meeting with a screen, and the offer of a resumed part of it that
/// crashed. The offer's copy repeats the screen.
fn offered_part(queued: bool) -> (App, String, String) {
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
    (app, id, one)
}

#[test]
fn an_offer_can_be_answered_after_a_removal_that_the_disk_refused() {
    for keep in [false, true] {
        for queued in [false, true] {
            let (app, id, one) = offered_part(queued);
            app.store.fail_next_summary_commit_for_test(&id);
            let refused = remove_kept(&app, &id, Some(&one));
            assert_eq!(refused.unwrap_err(), Error::Write);
            // The copy has lost it, and the meeting still shows it.
            assert_eq!(saved(&app, &id), [ONE]);
            assert_eq!(holding(&app.root(), ONE).len(), 1);
            assert_eq!(on_screen(&app), showing(RECOVERED, 0));
            answer(&app, keep).unwrap();
            assert_eq!(on_screen(&app), NOTHING, "{keep}, {queued}");
            let lines: &[&str] = if keep {
                &[RECOVERED, SIBLING]
            } else {
                &[RECOVERED]
            };
            assert_eq!(said(&app, &id), lines);
            remove_kept(&app, &id, Some(&one)).unwrap();
            nowhere(&app, ONE);
        }
    }
}

#[test]
fn a_removal_while_an_offer_is_being_answered_does_not_stop_the_answer() {
    for keep in [false, true] {
        for queued in [false, true] {
            let (app, id, one) = offered_part(queued);
            // `answer`, with the removal once the offer has been taken.
            let (offer_id, copy) = {
                let mut keeping = app.keeping.0.lock().unwrap();
                let id = keeping.offer_id;
                (id, keeping.take_offer(id).unwrap())
            };
            remove_kept(&app, &id, Some(&one)).unwrap();
            decide_recovery_in(
                &app.store,
                &app.state,
                &app.keeping,
                offer_id,
                &copy,
                keep,
                false,
            )
            .unwrap();
            let mut keeping = app.keeping.0.lock().unwrap();
            keeping.finish_decision(&app.store, offer_id, copy, false);
            drop(keeping);
            assert_eq!(on_screen(&app), NOTHING, "{keep}, {queued}");
            let lines: &[&str] = if keep {
                &[RECOVERED, SIBLING]
            } else {
                &[RECOVERED]
            };
            assert_eq!(said(&app, &id), lines);
            nowhere(&app, ONE);
        }
    }
}

/// Keep, Keep on the dock's card and the save at Stop copy the meeting, let
/// go of the session, and then all call `keep_session` with the copy.
#[test]
fn a_screen_removed_between_the_copy_and_the_save_is_not_saved() {
    let (app, one) = shared(SIBLING, ONE);
    app.stop(AfterSessionKeep::Ask, false);
    let (session, (content, allowance)) = {
        let runtime = app.state.0.lock().unwrap();
        let engine = &runtime.engine;
        let copied = engine.keepable_with_allowance(false).unwrap();
        (engine.history_session(), copied)
    };
    assert_eq!(words(&content), [ONE]);
    remove_live(&app, Some(&one)).unwrap();
    let mut runtime = app.state.0.lock().unwrap();
    let (kept, _) = keep_session(
        &mut runtime,
        &app.keeping,
        &app.store,
        &app.notes,
        &app.recordings,
        session,
        "Fictional planning",
        false,
        content,
        allowance,
    )
    .unwrap();
    // Nor does the page offer to update the meeting for it.
    let now = runtime.engine.keepable_meeting(false).unwrap();
    assert!(now == app.keeping.0.lock().unwrap().kept.as_ref().unwrap().content);
    drop(runtime);
    assert_eq!(said(&app, &kept.id), [SIBLING]);
    assert!(saved(&app, &kept.id).is_empty());
    nowhere(&app, ONE);
}

#[test]
fn a_screen_removed_between_the_copy_and_an_update_stays_removed() {
    let (app, one) = shared(SIBLING, ONE);
    app.stop_as_app(AfterSessionKeep::Auto, false);
    let id = only_meeting(&app);
    note(&app, "Fictional pallets.");
    let copy = || {
        let runtime = app.state.0.lock().unwrap();
        let content = runtime.engine.keepable_meeting(false).unwrap();
        (runtime.engine.history_session(), content)
    };
    let before = own_text(&app.store.open_meeting(&id).unwrap().content);
    let (session, content) = copy();
    assert_eq!(words(&content), [ONE]);
    remove_kept(&app, &id, Some(&one)).unwrap();
    let stored = content.clone();
    let updated = app.store.update_unless_changed(&id, &before, stored);
    let updated = updated.unwrap();
    update_held(
        &app.state,
        &app.keeping,
        session,
        &id,
        content,
        Some(&updated),
    );
    nowhere(&app, ONE);
    assert!(copy().1 == app.keeping.0.lock().unwrap().kept.as_ref().unwrap().content);
}

#[test]
fn a_screen_removed_between_the_copy_and_a_resume_is_not_in_the_session() {
    let (app, one) = shared(RECOVERED, ONE);
    app.stop_as_app(AfterSessionKeep::Auto, false);
    let id = only_meeting(&app);
    let read = app.store.open_meeting(&id).unwrap().content;
    remove_kept(&app, &id, Some(&one)).unwrap();
    app.start_from(Some(SIBLING), true, true, Some((id.clone(), read)));
    let held = app.state.0.lock().unwrap().engine.session_screens();
    assert_eq!(held, Default::default());
    app.checkpoint();
    app.stop_as_app(AfterSessionKeep::Auto, false);
    assert_eq!(said(&app, &id), [RECOVERED, SIBLING]);
    nowhere(&app, ONE);
}

/// As another running copy of the app does: this one's session is not told.
fn removed_elsewhere(app: &App, id: &str) {
    let store = Store::open(Some(app.root()), false);
    let revision = store.open_meeting(id).unwrap().revision;
    store.remove_screens(id, revision, None).unwrap();
}

#[test]
fn a_refused_update_does_not_show_a_removed_screen_after_a_resume() {
    let (app, _) = shared(RECOVERED, ONE);
    app.stop_as_app(AfterSessionKeep::Auto, false);
    let id = only_meeting(&app);
    app.start(Some(SIBLING), true, true);
    show(&app, TWO);
    app.store.fail_next_index_commit_for_test();
    let outcome = app.stop_as_app(AfterSessionKeep::Ask, false);
    assert_eq!(outcome, StopOutcome::ResumedFailed);
    removed_elsewhere(&app, &id);
    app.start(Some("Marlgate"), true, true);
    let held = app.state.0.lock().unwrap().engine.session_screens();
    let earlier: Vec<_> = held.earlier.iter().map(|s| s.text.contains(TWO)).collect();
    assert_eq!(earlier, [true], "only the part that is not saved yet");
}

/// The deletion record is damaged, so the copy is kept as a second meeting. It
/// is the copy as it was before the removal, as a late write by another
/// running copy of the app would leave it.
#[test]
fn a_copy_kept_as_a_second_meeting_does_not_bring_a_removed_screen_back() {
    let (app, _) = shared(RECOVERED, ONE);
    app.stop_as_app(AfterSessionKeep::Auto, false);
    let id = only_meeting(&app);
    app.start(Some(SIBLING), true, true);
    show(&app, TWO);
    app.checkpoint();
    let copy = fs::read(app.root().join("recovery.json")).unwrap();
    removed_elsewhere(&app, &id);
    fs::write(app.root().join("recovery.json"), copy).unwrap();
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
    assert_eq!(saved(&app, &second), [TWO]);
    assert_eq!(said(&app, &second), [RECOVERED, SIBLING]);
    nowhere(&app, ONE);
}

/// Adds an entry that no reader shows to the `screens` of a JSON file.
fn damage(path: &Path, at: &str) {
    let mut file: serde_json::Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    let holder = file.pointer_mut(at).unwrap();
    if holder.get("screens").is_none() {
        holder["screens"] = serde_json::json!([]);
    }
    let skipped = serde_json::json!({"id":"damaged","atMs":1,"text":THREE});
    let screens = holder["screens"].as_array_mut().unwrap();
    screens.push(skipped);
    fs::write(path, serde_json::to_vec(&file).unwrap()).unwrap();
}

#[test]
fn removing_all_from_a_saved_meeting_clears_what_was_skipped_in_its_copies() {
    for left in [false, true] {
        let (app, id, one) = offered_part(false);
        if !left {
            remove_kept(&app, &id, Some(&one)).unwrap();
        }
        damage(&app.root().join("recovery.json"), "/content");
        damage(&app.root().join(&id).join("meeting.json"), "");
        remove_kept(&app, &id, None).unwrap();
        nowhere(&app, ONE);
        nowhere(&app, THREE);
        answer(&app, true).unwrap();
        assert_eq!(said(&app, &id), [RECOVERED, SIBLING]);
        // Only the copy has one, and it is of another meeting: left alone.
        let (app, id, _) = offered_part(false);
        remove_kept(&app, &id, None).unwrap();
        let path = app.root().join("recovery.json");
        let text = fs::read_to_string(&path).unwrap();
        let other = text.replace(&id, &"a".repeat(32));
        fs::write(&path, other).unwrap();
        let mut file: serde_json::Value =
            serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        file["content"]["recordingIds"] = serde_json::json!(["b".repeat(32)]);
        fs::write(&path, serde_json::to_vec(&file).unwrap()).unwrap();
        damage(&path, "/content");
        remove_kept(&app, &id, None).unwrap();
        assert_eq!(holding(&app.root(), THREE).len(), 1);
    }
}

/// What this build skips there, that build may read.
#[test]
fn a_copy_of_another_version_loses_only_the_screens_that_are_named() {
    for version in [0, 2] {
        for from_session in [false, true] {
            let (app, _) = shared(RECOVERED, ONE);
            app.stop_as_app(AfterSessionKeep::Auto, false);
            let id = only_meeting(&app);
            app.start(Some(SIBLING), true, true);
            app.checkpoint();
            let path = app.root().join("recovery.json");
            let read = || -> serde_json::Value {
                serde_json::from_slice(&fs::read(&path).unwrap()).unwrap()
            };
            let mut copy = read();
            copy["version"] = version.into();
            copy["later"] = "kept".into();
            copy["content"]["screens"][0]["later"] = "gone".into();
            fs::write(&path, serde_json::to_vec(&copy).unwrap()).unwrap();
            damage(&path, "/content");
            let mut expected = read();
            let screens = expected["content"]["screens"].as_array_mut().unwrap();
            screens.remove(0);
            screens.push(serde_json::json!({"id":7,"picture":{"later":true}}));
            let mut copy = read();
            copy["content"]["screens"]
                .as_array_mut()
                .unwrap()
                .push(screens[1].clone());
            fs::write(&path, serde_json::to_vec(&copy).unwrap()).unwrap();
            if from_session {
                remove_live(&app, None).unwrap();
            } else {
                remove_kept(&app, &id, None).unwrap();
            }
            assert_eq!(read(), expected, "{version}, {from_session}");
            nowhere(&app, ONE);
        }
    }
}

/// A newer build's meeting is not opened, so nothing in it can be removed.
#[test]
fn a_meeting_of_a_newer_version_is_left_as_it_is() {
    let (app, _) = shared(SIBLING, ONE);
    app.stop_as_app(AfterSessionKeep::Auto, false);
    let id = only_meeting(&app);
    let path = app.root().join(&id).join("meeting.json");
    let revision = app.store.open_meeting(&id).unwrap().revision;
    let mut file: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    file["version"] = 2.into();
    let bytes = serde_json::to_vec(&file).unwrap();
    fs::write(&path, &bytes).unwrap();
    let refused = app.store.remove_screens(&id, revision, None);
    assert_eq!(refused.unwrap_err(), Error::Newer);
    assert_eq!(remove_live(&app, None), Err(Error::Newer));
    assert_eq!(fs::read(&path).unwrap(), bytes);
}

#[test]
fn removing_all_from_a_session_clears_what_was_skipped() {
    // Of a meeting that is not saved, and of the one it continues.
    for was_saved in [false, true] {
        let app = App::new();
        app.start(Some(RECOVERED), true, false);
        if was_saved {
            app.stop_as_app(AfterSessionKeep::Auto, false);
            let id = only_meeting(&app);
            damage(&app.root().join(id).join("meeting.json"), "");
            app.start(Some(SIBLING), true, true);
        }
        app.checkpoint();
        damage(&app.root().join("recovery.json"), "/content");
        remove_live(&app, None).unwrap();
        nowhere(&app, THREE);
        assert!(!holding(&app.root(), RECOVERED).is_empty());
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
        // Two parts, so that more than the offer's first line is there to lose.
        let app = App::unsaved_first_part();
        app.start(Some(SIBLING), true, true);
        show(&app, ONE);
        app.checkpoint();
        crash(&app, point, || {
            // The rewrite does not pass the recovery writer's own first point.
            remove_live(&app, None)
        });
        let app = relaunched(app, AfterSessionKeep::Ask);
        assert_eq!(offered(&app).as_deref(), Some(RECOVERED), "{point}");
        let id = answer(&app, true).unwrap().unwrap().id;
        assert_eq!(said(&app, &id), [RECOVERED, SIBLING], "{point}");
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
    assert_eq!(remove_live(&app, None), Ok(false), "nothing was out");
    assert!(begin(&scope.ticket).is_err(), "it would have sent it");
    let sent = begin(&ask().ticket).unwrap();
    assert!(!sent.body().to_string().contains(ONE));

    // One that is out and holds the screen: the page is told.
    let (app, _) = shared(SIBLING, ONE);
    let mut runtime = app.state.0.lock().unwrap();
    let scope = runtime.engine.question_scope().unwrap();
    let out = runtime
        .engine
        .begin_question(&scope.ticket, "When?", &target);
    drop(runtime);
    assert_eq!(remove_live(&app, None), Ok(true));
    assert!(out.unwrap().cancelled());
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

/// The meeting is stopped, kept and deleted while macOS still holds up a
/// recognition. What it gives after that is nobody's.
#[test]
fn a_meeting_deleted_during_a_recognition_gets_nothing_from_it() {
    use crate::screen_reader::tests::{in_a_call, Desk, QUICK};
    use std::time::{Duration, Instant};

    let app = App::new();
    app.start(Some(SIBLING), false, false);
    let desk = Desk::meeting();
    let go = desk.hang_recognition();
    {
        let mut runtime = app.state.0.lock().unwrap();
        let (session, theirs) = (runtime.engine.session(), desk.clone());
        in_a_call(&mut runtime);
        runtime.begin_screen_reading(session, true, true, QUICK, move |_| theirs);
    }
    let tick = || {
        let mut runtime = app.state.0.lock().unwrap();
        runtime.engine.advance(500);
        runtime.tend_screen_reader();
        drop(runtime);
        std::thread::sleep(Duration::from_millis(1));
    };
    let started = Instant::now();
    while !desk.recognising() {
        assert!(started.elapsed() < Duration::from_secs(20));
        tick();
    }
    assert_eq!(desk.pictures(), 1);
    {
        // The app's Stop, which these tests otherwise begin at its second half.
        let mut runtime = app.state.0.lock().unwrap();
        runtime.take_live_for_stop();
        assert!(
            runtime.screen_reader.ended(),
            "by Stop, not by a later tick"
        );
    }
    app.stop(AfterSessionKeep::Ask, false);
    let (id, _) = app.keep();
    delete_meeting_in(&app.store, &app.state, &id).unwrap();
    drop(go);
    while desk.pictures() > 0 {
        assert!(started.elapsed() < Duration::from_secs(20));
        tick();
    }
    for _ in 0..20 {
        tick();
    }
    let runtime = app.state.0.lock().unwrap();
    assert_eq!(runtime.engine.session_screens(), Default::default());
    assert!(runtime.engine.state.screen_reading.is_none());
    drop(runtime);
    for file in walk(&app.root()) {
        let held = fs::read(&file).unwrap_or_default();
        let held = String::from_utf8_lossy(&held);
        assert!(!held.contains("café"), "{file:?}");
    }
}

fn walk(folder: &Path) -> Vec<PathBuf> {
    let entries = fs::read_dir(folder).unwrap().flatten();
    let paths = entries.map(|entry| entry.path());
    paths
        .flat_map(|path| {
            if path.is_dir() {
                walk(&path)
            } else {
                vec![path]
            }
        })
        .collect()
}

/// Text removed from an earlier part, in the session that continues it, does
/// not come back in that session. Removed before it, it can.
#[test]
fn a_removed_slide_stays_away_only_in_the_session_it_was_removed_in() {
    let app = App::new();
    app.start(Some(SIBLING), false, false);
    let show = |word: &str| {
        let mut runtime = app.state.0.lock().unwrap();
        let engine = &mut runtime.engine;
        engine.advance(20_000);
        let reading = Reading {
            session: engine.state.session.clone(),
            at_ms: engine.state.elapsed_ms,
            pieces: vec![Piece {
                text: format!(
                    "{word} slide: the fictional library opens on the ninth of May at noon"
                ),
                x: 0.1,
                y: 0.1,
                w: 0.5,
                h: 0.04,
            }],
        };
        engine.keep_screen(&reading, &[], false)
    };
    let remove = || {
        let mut runtime = app.state.0.lock().unwrap();
        let held = runtime.engine.session_screens();
        let held = held.screens.into_iter().chain(held.earlier);
        let ids: Vec<_> = held.map(|screen| screen.id).collect();
        runtime.engine.forget_screens(&ids);
    };
    show("Harbour").unwrap();
    app.stop(AfterSessionKeep::Ask, false);
    app.keep();
    app.start(Some("Marlgate"), false, true);
    assert_eq!(
        app.state
            .0
            .lock()
            .unwrap()
            .engine
            .session_screens()
            .earlier
            .len(),
        1
    );
    remove();
    assert_eq!(show("Harbour"), Err(NotKept::Removed));
    show("Garden").unwrap();
    // The next session starts without that memory.
    app.stop(AfterSessionKeep::Ask, false);
    app.start(Some(SIBLING), false, false);
    show("Harbour").unwrap();
    remove();
    assert_eq!(show("Harbour"), Err(NotKept::Removed));
    {
        // Also if the same engine runs the next one.
        let mut runtime = app.state.0.lock().unwrap();
        runtime.engine.end();
        runtime.engine.start().unwrap();
        runtime.engine.state.live = true;
    }
    show("Harbour").unwrap();
}

#[path = "kept_pictures_tests.rs"]
mod kept_pictures_tests;
