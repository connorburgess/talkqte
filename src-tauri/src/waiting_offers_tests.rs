//! An unanswered **Unsaved meeting found** offer waits, with its text and
//! audio, until the person answers it or deletes everything. Fictional
//! speech and a synthetic encoder, through the app's own functions.
use super::*;

/// Quits or crashes now, and launches again with the offer on screen.
fn relaunched(app: App, mode: AfterSessionKeep) -> App {
    // The process ended: its open audio files close, and its locks go. Windows
    // moves no folder that holds an open file.
    let App {
        data,
        store,
        recordings,
        ..
    } = app;
    drop(recordings);
    drop(store);
    let store = Store::open(Some(data.meetings()), false);
    App {
        keeping: keeping_at_launch(&store, mode),
        store,
        data,
        ..App::new()
    }
}

/// A crash in a recorded meeting, found at the next launch.
fn crashed(mode: AfterSessionKeep) -> App {
    let app = App::new();
    app.start(Some(RECOVERED), true, false);
    app.checkpoint();
    relaunched(app, mode)
}

/// Holds another recorded meeting under `mode`, without answering the offer.
fn meet(app: &App, word: &str, mode: AfterSessionKeep) {
    app.start(Some(word), true, false);
    if mode != AfterSessionKeep::Off {
        app.checkpoint();
    }
    app.stop(mode, false);
}

/// The word the offer on screen holds.
fn offered(app: &App) -> Option<String> {
    let keeping = app.keeping.0.lock().unwrap();
    let copy = keeping.recovery.as_ref()?;
    let text = &copy.content.transcript.first()?.text;
    text.split(' ').nth(1).map(str::to_owned)
}

/// What is on screen: the offer's word, and how many more wait.
fn on_screen(app: &App) -> (Option<String>, usize) {
    (offered(app), app.keeping.0.lock().unwrap().waiting)
}

fn showing(word: &str, waiting: usize) -> (Option<String>, usize) {
    (Some(word.into()), waiting)
}

const NOTHING: (Option<String>, usize) = (None, 0);

#[test]
fn an_unanswered_offer_outlasts_another_meeting_and_two_relaunches() {
    for mode in MODES {
        for keep in [false, true] {
            let mut app = crashed(mode);
            for word in [SIBLING, "Marlgate"] {
                assert_eq!(offered(&app).as_deref(), Some(RECOVERED));
                meet(&app, word, mode);
                app = relaunched(app, mode);
            }
            assert_eq!(offered(&app).as_deref(), Some(RECOVERED), "{mode:?}");
            let root = app.root();
            let before = audio_files(&root);
            let saved = answer(&app, keep).unwrap();
            if let Some(saved) = saved {
                assert_eq!(audio(&root, &saved.id), (vec![0], vec![]));
                assert_eq!(audio_files(&root), before);
            } else {
                assert!(holding(&root, RECOVERED).is_empty());
                assert_eq!(audio_files(&root), before - 1);
            }
        }
    }
}

/// Three crashes, none answered. Each later meeting ended in a crash too.
fn three_waiting(mode: AfterSessionKeep) -> App {
    let mut app = crashed(mode);
    for word in [SIBLING, "Marlgate"] {
        app.start(Some(word), true, false);
        app.checkpoint();
        app = relaunched(app, mode);
    }
    app
}

#[test]
fn three_waiting_offers_are_counted_and_answered_one_at_a_time_while_a_session_runs() {
    for mode in MODES {
        for keep in [false, true] {
            let app = three_waiting(mode);
            assert_eq!(on_screen(&app), showing(RECOVERED, 2));
            assert_eq!(audio_files(&app.root()), 3);
            app.start(Some("Fernhollow"), true, false);
            if mode != AfterSessionKeep::Off {
                app.checkpoint();
            }
            assert_eq!(on_screen(&app), showing(RECOVERED, 2));

            let first = answer(&app, keep).unwrap();
            assert_eq!(on_screen(&app), showing(SIBLING, 1));
            let second = answer(&app, !keep).unwrap();
            assert_eq!(on_screen(&app), showing("Marlgate", 0));
            let third = answer(&app, keep).unwrap();
            assert_eq!(on_screen(&app), NOTHING);

            let root = app.root();
            for (word, saved) in [(RECOVERED, first), (SIBLING, second), ("Marlgate", third)] {
                match saved {
                    Some(saved) => assert_eq!(audio(&root, &saved.id), (vec![0], vec![])),
                    None => assert!(holding(&root, word).is_empty()),
                }
            }
            // The running session is untouched, and ends as its setting says.
            app.stop(mode, false);
            if mode == AfterSessionKeep::Ask {
                app.keep();
            }
            let kept = if keep { 2 } else { 1 };
            let own = usize::from(mode != AfterSessionKeep::Off);
            assert_eq!(app.store.list(None).meetings.len(), kept + own);
            assert_eq!(audio_files(&root), kept + own);
            if mode == AfterSessionKeep::Off {
                assert!(holding(&root, "Fernhollow").is_empty());
            }
            let app = relaunched(app, mode);
            assert_eq!(on_screen(&app), NOTHING);
            assert!(live_recordings(&root).is_empty());
            assert!(!root.join("undecided").exists());
        }
    }
}

#[test]
fn an_offer_found_with_two_others_survives_only_some_being_answered() {
    for mode in MODES {
        let app = three_waiting(mode);
        answer(&app, true).unwrap();
        let app = relaunched(app, mode);
        assert_eq!(on_screen(&app), showing(SIBLING, 1));
        answer(&app, false).unwrap();
        let app = relaunched(relaunched(app, mode), mode);
        assert_eq!(on_screen(&app), showing("Marlgate", 0));
        assert_eq!(audio_files(&app.root()), 2);
    }
}

#[test]
fn a_crash_while_an_offer_is_set_aside_leaves_it_whole() {
    for mode in [AfterSessionKeep::Ask, AfterSessionKeep::Auto] {
        let app = crashed(mode);
        app.start(Some(SIBLING), true, false);
        app.store.interrupt_linked_for_test("after queueing");
        let checkpoint = std::panic::AssertUnwindSafe(|| app.checkpoint());
        assert!(std::panic::catch_unwind(checkpoint).is_err());
        // Nothing named the new session's audio yet; the offer's own stays.
        let app = relaunched(relaunched(app, mode), mode);
        assert_eq!(on_screen(&app), showing(RECOVERED, 0));
        assert_eq!(audio_files(&app.root()), 1);
        let saved = answer(&app, true).unwrap().unwrap();
        assert_eq!(audio(&app.root(), &saved.id), (vec![0], vec![]));
    }
}

#[test]
fn a_full_disk_costs_the_new_checkpoint_never_the_offer() {
    // The disk refuses the queue's folder, or the new checkpoint after it.
    for queued in [false, true] {
        for mode in [AfterSessionKeep::Ask, AfterSessionKeep::Auto] {
            let app = crashed(mode);
            let root = app.root();
            let refused = if queued {
                root.join(format!(".recovery.json.{}.tmp", std::process::id()))
            } else {
                root.join("undecided")
            };
            app.start(Some(SIBLING), true, false);
            if queued {
                fs::create_dir(&refused).unwrap();
            } else {
                fs::write(&refused, b"").unwrap();
            }
            assert_eq!(app.try_checkpoint(), Err(Error::Write));
            assert!(!holding(&root, RECOVERED).is_empty());
            assert_eq!(on_screen(&app), showing(RECOVERED, 0));
            assert_eq!(audio_files(&root), 2);
            if queued {
                fs::remove_dir(&refused).unwrap();
            } else {
                fs::remove_file(&refused).unwrap();
            }
            app.checkpoint();
            let app = relaunched(app, mode);
            assert_eq!(on_screen(&app), showing(RECOVERED, 1));
            assert_eq!(audio_files(&root), 2);
        }
    }
}

#[test]
fn a_refused_keep_leaves_every_offer_waiting() {
    for mode in MODES {
        let app = three_waiting(mode);
        app.store.fail_next_index_commit_for_test();
        assert_eq!(answer(&app, true).unwrap_err(), Error::Write);
        assert_eq!(on_screen(&app), showing(RECOVERED, 2));
        assert_eq!(audio_files(&app.root()), 3);
        let app = relaunched(app, mode);
        assert_eq!(on_screen(&app), showing(RECOVERED, 2));
        let saved = answer(&app, true).unwrap().unwrap();
        assert_eq!(audio(&app.root(), &saved.id), (vec![0], vec![]));
    }
}

#[test]
fn delete_all_clears_every_waiting_offer_and_its_audio() {
    for mode in MODES {
        let app = three_waiting(mode);
        delete_all_in(&app.store, &app.state, &app.keeping, None).unwrap();
        assert!(app.keeping.0.lock().unwrap().recovery.is_none());
        for word in [RECOVERED, SIBLING, "Marlgate"] {
            assert!(holding(&app.data.0, word).is_empty());
        }
        assert_eq!(audio_files(&app.data.0), 0);
        let app = relaunched(app, mode);
        assert_eq!(on_screen(&app), NOTHING);
    }
}

#[test]
fn a_meeting_left_on_purpose_does_not_come_back_as_an_offer() {
    let app = crashed(AfterSessionKeep::Ask);
    meet(&app, SIBLING, AfterSessionKeep::Ask);
    // Starting another leaves it: its audio goes now, its text next.
    app.start(Some("Marlgate"), true, false);
    assert_eq!(on_screen(&app), showing(RECOVERED, 0));
    answer(&app, false).unwrap();
    assert_eq!(on_screen(&app), NOTHING);
    app.checkpoint();
    assert!(holding(&app.root(), SIBLING).is_empty());
    let app = relaunched(app, AfterSessionKeep::Ask);
    assert_eq!(on_screen(&app), showing("Marlgate", 0));
}

#[test]
fn leftover_recordings_go_at_launch_while_offers_and_a_saved_meetings_audio_wait() {
    for mode in MODES {
        // A saved meeting whose audio the disk refuses to move.
        let (app, id, at) = crashed_after_text(false);
        let root = app.root();
        let refused = live_recordings(&root).pop().unwrap().join("audio.tmp");
        fs::create_dir(&refused).unwrap();
        let app = relaunched(app, mode);
        app.start(Some("Marlgate"), true, false);
        app.checkpoint();
        let app = relaunched(app, mode);
        assert_eq!(on_screen(&app), showing("Marlgate", 0));
        // Then a crash that no checkpoint reached.
        app.start(Some("Fernhollow"), true, false);
        assert_eq!(audio_files(&root), 3);
        let app = relaunched(app, mode);
        assert_eq!(audio_files(&root), 2);
        assert_eq!(on_screen(&app), showing("Marlgate", 0));
        fs::remove_dir(&refused).unwrap();
        let app = relaunched(app, mode);
        assert_eq!(audio(&root, &id), (at, vec![]));
        answer(&app, false).unwrap();
        assert_eq!(audio_files(&root), 1);
    }
}

#[test]
fn a_copy_that_cannot_be_read_holds_back_the_cleanup() {
    let app = crashed(AfterSessionKeep::Auto);
    let root = app.root();
    fs::write(root.join("recovery.json"), b"{").unwrap();
    let app = relaunched(app, AfterSessionKeep::Auto);
    assert_eq!(on_screen(&app), NOTHING);
    assert_eq!(audio_files(&root), 1);
}

#[test]
fn a_part_offered_once_outlasts_a_later_launch_under_dont_save() {
    for first in [AfterSessionKeep::Ask, AfterSessionKeep::Auto] {
        let app = App::unsaved_first_part();
        let second = app.start(Some(SIBLING), true, true);
        let app = relaunched(relaunched(app, first), AfterSessionKeep::Off);
        assert_eq!(on_screen(&app), showing(RECOVERED, 0));
        let saved = answer(&app, true).unwrap().unwrap();
        assert_eq!(audio(&app.root(), &saved.id), (vec![0, second], vec![]));
    }
}

#[test]
fn deleting_the_meeting_an_offer_continues_brings_up_the_next_one() {
    let (app, id, _) = failed_update(AfterSessionKeep::Ask);
    let app = relaunched(app, AfterSessionKeep::Ask);
    app.start(Some("Marlgate"), true, false);
    app.checkpoint();
    let app = relaunched(app, AfterSessionKeep::Ask);
    assert_eq!(app.keeping.0.lock().unwrap().waiting, 1);
    delete_meeting_in(&app.store, &app.state, &id).unwrap();
    forget_deleted_meeting_in(&app.store, &app.keeping, &id);
    assert_eq!(on_screen(&app), showing("Marlgate", 0));
    assert_eq!(app.keeping.0.lock().unwrap().offer_id, 1);
    assert_eq!(audio_files(&app.data.0), 1);
}

#[test]
fn a_recovery_file_without_recording_ids_waits_too() {
    for mode in MODES {
        let app = App::new();
        app.start(Some(RECOVERED), true, false);
        app.checkpoint();
        let path = app.root().join("recovery.json");
        let mut file: serde_json::Value =
            serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        let content = file["content"].as_object_mut().unwrap();
        assert!(content.remove("recordingIds").is_some());
        fs::write(&path, serde_json::to_vec(&file).unwrap()).unwrap();
        let mut app = relaunched(app, mode);
        for word in [SIBLING, "Marlgate"] {
            meet(&app, word, mode);
            app = relaunched(app, mode);
        }
        assert_eq!(offered(&app).as_deref(), Some(RECOVERED));
        let saved = answer(&app, true).unwrap().unwrap();
        assert_eq!(audio(&app.root(), &saved.id), (vec![0], vec![]));
    }
}

/// Whether that meeting already took the update cannot be known meanwhile.
#[test]
fn a_queued_offer_whose_saved_meeting_cannot_be_read_returns_when_it_can() {
    for mode in MODES {
        let (app, id, second) = failed_update(mode);
        let app = relaunched(app, mode);
        app.start(Some("Marlgate"), true, false);
        app.checkpoint();
        let root = app.root();
        let body = root.join(&id).join("meeting.json");
        let good = fs::read(&body).unwrap();
        fs::write(&body, br#"{"version":99}"#).unwrap();
        let app = relaunched(app, mode);
        assert_eq!(on_screen(&app), showing("Marlgate", 0));
        assert_eq!(audio_files(&root), 3);
        fs::write(&body, good).unwrap();
        let app = relaunched(app, mode);
        assert_eq!(app.keeping.0.lock().unwrap().waiting, 1);
        assert_eq!(answer(&app, true).unwrap().unwrap().id, id);
        assert_eq!(audio(&root, &id), (vec![0, second], vec![]));
    }
}

/// The list a newer TalkQTE wrote may name the meeting a copy belongs to, so
/// the status holds no offer, at launch or once one is on screen.
#[test]
fn a_newer_history_sends_no_offer_and_keeps_the_copy_and_its_audio() {
    let sent = |app: &App| {
        let keeping = app.keeping.0.lock().unwrap();
        keeping.recovery_offer(&app.store).is_some()
    };
    let newer_list = br#"{"version":2,"meetings":[],"somethingNew":true}"#;
    let newer_series = br#"{"version":1,"meetings":[],"seriesVersion":99}"#;
    for newer in [&newer_list[..], newer_series] {
        for mode in MODES {
            for update in [false, true] {
                let app = if update {
                    relaunched(failed_update(mode).0, mode)
                } else {
                    crashed(mode)
                };
                assert!(sent(&app), "offered while the list can be read");
                let root = app.root();
                let index = root.join("index.json");
                let good = fs::read(&index).ok();
                fs::write(&index, newer).unwrap();
                let before = files(&root);
                assert!(audio_files(&root) > 0);

                // The list became newer while the offer was on screen.
                assert!(!sent(&app));
                for keep in [false, true] {
                    app.keeping.0.lock().unwrap().recovery = app.store.read_recovery();
                    assert_eq!(answer(&app, keep), Err(Error::Unreadable));
                    assert!(!sent(&app));
                    assert_eq!(files(&root), before);
                }

                let app = relaunched(relaunched(app, mode), mode);
                assert_eq!(app.store.availability(), Availability::Newer);
                assert!(!sent(&app));
                assert_eq!(files(&root), before);

                match good {
                    Some(good) => fs::write(&index, good).unwrap(),
                    None => fs::remove_file(&index).unwrap(),
                }
                let app = relaunched(app, mode);
                assert!(sent(&app), "offered again once the list can be read");
                assert!(answer(&app, true).unwrap().is_some());
            }
        }
    }
}

#[test]
fn a_crash_in_the_first_keep_ever_does_not_hide_the_meeting() {
    for point in [
        "before standalone attachment",
        "before standalone index commit",
    ] {
        let app = crashed(AfterSessionKeep::Ask);
        app.start(Some(SIBLING), true, false);
        app.checkpoint();
        assert!(!app.root().join("index.json").exists());
        app.store.interrupt_linked_for_test(point);
        let keep = std::panic::AssertUnwindSafe(|| answer(&app, true));
        assert!(std::panic::catch_unwind(keep).is_err());
        let app = relaunched(app, AfterSessionKeep::Ask);
        let list = app.store.list(None);
        assert_eq!((list.meetings.len(), list.unreadable), (1, 0), "{point}");
        let id = list.meetings[0].id.clone();
        assert_eq!(audio(&app.root(), &id), (vec![0], vec![]));
        assert_eq!(on_screen(&app), showing(SIBLING, 0));
    }
}

/// Stops with a save wanted, which the disk then refuses.
fn failed_save(app: &App, mode: AfterSessionKeep) {
    app.store.fail_next_index_commit_for_test();
    let force_save = mode != AfterSessionKeep::Auto;
    assert_eq!(app.stop_as_app(mode, force_save), StopOutcome::Publish);
    assert!(app.store.list(None).meetings.is_empty());
}

#[test]
fn a_save_that_was_wanted_and_failed_waits_with_its_audio() {
    for older in [false, true] {
        for mode in MODES {
            for checkpointed in [false, true] {
                let app = if older { crashed(mode) } else { App::new() };
                app.start(Some(SIBLING), true, false);
                if checkpointed && mode != AfterSessionKeep::Off {
                    app.checkpoint();
                }
                failed_save(&app, mode);
                meet(&app, "Marlgate", AfterSessionKeep::Auto);
                let mut app = relaunched(relaunched(app, mode), mode);
                if older {
                    assert_eq!(on_screen(&app), showing(RECOVERED, 1));
                    answer(&app, false).unwrap();
                    app = relaunched(app, mode);
                }
                assert_eq!(on_screen(&app), showing(SIBLING, 0), "{mode:?}");
                let saved = answer(&app, true).unwrap().unwrap();
                assert_eq!(audio(&app.root(), &saved.id), (vec![0], vec![]));
                assert_eq!(app.store.list(None).meetings.len(), 2);
            }
        }
    }
}

#[test]
fn a_failed_save_that_is_kept_later_leaves_nothing_to_offer() {
    let app = App::new();
    app.start(Some(RECOVERED), true, false);
    failed_save(&app, AfterSessionKeep::Auto);
    let (id, error) = app.keep();
    assert_eq!(error, None);
    assert_eq!(audio(&app.root(), &id), (vec![0], vec![]));
    let app = relaunched(app, AfterSessionKeep::Auto);
    assert_eq!(on_screen(&app), NOTHING);
}

#[test]
fn a_failed_update_waits_with_its_audio_when_another_meeting_starts() {
    for mode in MODES {
        let (app, id, second) = failed_update(mode);
        meet(&app, "Marlgate", mode);
        let app = relaunched(app, mode);
        let offer = app.keeping.0.lock().unwrap().recovery.clone().unwrap();
        assert_eq!(offer.kept_id.as_deref(), Some(id.as_str()));
        assert_eq!(answer(&app, true).unwrap().unwrap().id, id);
        assert_eq!(audio(&app.root(), &id), (vec![0, second], vec![]));
    }
}

/// The ended page's own button saves the resumed part, whatever the setting.
#[test]
fn a_failed_update_can_be_saved_from_the_ended_page() {
    let retry = |app: &App| {
        let session = app.state.0.lock().unwrap().engine.history_session();
        retry_resumed_update(
            &app.store,
            &app.state,
            &app.keeping,
            &app.recordings,
            session,
        )
    };
    for mode in MODES {
        let (app, id, second) = failed_update(mode);
        let lines = || {
            let saved = app.store.open_meeting(&id).unwrap().content;
            saved.transcript.len()
        };
        let before = (said(&app), lines());
        // Refused again: it still waits, and the companion's card is as it was.
        app.store.fail_next_summary_commit_for_test(&id);
        let told = retry(&app).unwrap_err();
        assert!(told.contains("It waits on"), "{told}");
        assert_eq!((said(&app), lines()), before, "{mode:?}");
        assert!(ended_unsaved(&app.store, &app.state.0.lock().unwrap().engine).0);

        assert_eq!(retry(&app).unwrap().id, id, "{mode:?}");
        assert_eq!(lines(), before.1 + 1, "{mode:?}");
        assert_eq!(audio(&app.root(), &id), (vec![0, second], vec![]));
        assert_eq!(app.store.list(None).meetings.len(), 1);
        let app = relaunched(app, mode);
        assert_eq!(on_screen(&app), NOTHING, "{mode:?}");
    }
}

/// Deleted meanwhile, it is not brought back by the button.
#[test]
fn a_failed_update_of_a_meeting_deleted_since_is_not_saved_into_a_new_one() {
    let (app, id, _) = failed_update(AfterSessionKeep::Off);
    let session = app.state.0.lock().unwrap().engine.history_session();
    app.store.delete(&id).unwrap();
    let told = retry_resumed_update(
        &app.store,
        &app.state,
        &app.keeping,
        &app.recordings,
        session,
    )
    .unwrap_err();
    assert_eq!(told, message(Error::Missing));
    assert!(app.store.list(None).meetings.is_empty());
    let engine = &app.state.0.lock().unwrap().engine;
    assert!(engine.deleted_continuation());
}

#[test]
fn an_unanswered_ask_is_left_whether_or_not_an_older_offer_waits() {
    for older in [false, true] {
        let app = if older {
            three_waiting(AfterSessionKeep::Ask)
        } else {
            App::new()
        };
        meet(&app, "Fernhollow", AfterSessionKeep::Ask);
        app.start(Some("Quarrystone"), true, false);
        app.checkpoint();
        assert!(holding(&app.root(), "Fernhollow").is_empty());
        let app = relaunched(app, AfterSessionKeep::Ask);
        let waiting = app.keeping.0.lock().unwrap().waiting;
        assert_eq!(waiting, if older { 3 } else { 0 });
        assert_eq!(audio_files(&app.root()), waiting + 1);
    }
}

/// An installed build beside a development run, on the same data.
#[test]
fn a_second_copy_of_the_app_leaves_a_recording_in_progress() {
    for mode in MODES {
        for (waiting, checkpointed) in [(false, false), (true, false), (true, true)] {
            let app = if waiting { crashed(mode) } else { App::new() };
            let root = app.root();
            app.start(Some(SIBLING), true, false);
            if checkpointed {
                app.checkpoint();
            }
            let before = audio_files(&root);
            let other = Store::open(Some(root.clone()), false);
            let keeping = keeping_at_launch(&other, mode);
            assert_eq!(audio_files(&root), before);
            // Nor does it offer the meeting still being recorded.
            assert_eq!(keeping.0.lock().unwrap().waiting, 0);
            assert_eq!(
                keeping.0.lock().unwrap().recovery.is_some(),
                waiting,
                "{mode:?}"
            );
            drop(other);
            app.stop(AfterSessionKeep::Auto, false);
            let id = app.store.list(None).meetings[0].id.clone();
            assert_eq!(audio(&root, &id), (vec![0], vec![]));
        }
    }
}

#[test]
fn a_second_copy_under_dont_save_leaves_a_resumed_part_in_progress() {
    let app = App::unsaved_first_part();
    let root = app.root();
    let second = app.start(Some(SIBLING), true, true);
    let _ = launch(&root, AfterSessionKeep::Off);
    assert_eq!(audio_files(&root), 2);
    app.stop(AfterSessionKeep::Ask, false);
    let (id, _) = app.keep();
    assert_eq!(audio(&root, &id), (vec![0, second], vec![]));
    assert_eq!(live_recordings(&root), Vec::<PathBuf>::new());
}

#[test]
fn a_crash_lets_go_of_its_recording() {
    let app = App::new();
    let root = app.root();
    app.start(Some(RECOVERED), true, false);
    let _ = launch(&root, AfterSessionKeep::Off);
    assert_eq!(audio_files(&root), 1);
    let app = relaunched(app, AfterSessionKeep::Off);
    assert_eq!(audio_files(&app.root()), 0);
    assert_eq!(live_recordings(&root), Vec::<PathBuf>::new());
}

/// A lock lasts while any process shares its open file, and a process the
/// app is starting shares every open file until its own program is loaded.
/// A store that is closed in that moment must not leave its recordings
/// looking as if another copy of the app still made them.
#[test]
fn a_closed_store_frees_its_recordings_though_a_process_being_started_shares_them() {
    for mode in MODES {
        let app = crashed(mode);
        app.start(Some(SIBLING), true, false);
        app.checkpoint();
        let shared = app.store.locks_as_a_starting_process_shares_them_for_test();
        assert_eq!(shared.len(), 1);
        let app = relaunched(app, mode);
        assert_eq!(on_screen(&app), showing(RECOVERED, 1), "{mode:?}");
        drop(shared);
    }
}

const WAITS: &str = "waits on this";

/// What the companion says after Stop.
fn said(app: &App) -> String {
    let runtime = app.state.0.lock().unwrap();
    let error = runtime.end_prompt.as_ref().and_then(|p| p.error.clone());
    error.unwrap_or_default()
}

/// Return to Notebook home, `discard` once the person has confirmed Discard.
fn go_home(app: &App, discard: bool) -> Result<(), String> {
    let mut runtime = app.state.0.lock().unwrap();
    go_home_in(&mut runtime, Some(&app.store), &app.recordings, discard).map(|_| ())
}

/// Keep meeting, refused by the disk. Returns what the person is told.
fn refused_keep(app: &App) -> String {
    app.store.fail_next_index_commit_for_test();
    let mut runtime = app.state.0.lock().unwrap();
    let session = runtime.engine.history_session();
    let (content, allowance) = runtime.engine.keepable_with_allowance(false).unwrap();
    keep_session(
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
    .unwrap_err()
}

fn keep_new_lines(app: &App) -> Result<Summary, String> {
    let session = app.state.0.lock().unwrap().engine.history_session();
    let expected = session.to_string();
    keep_new_transcript(&app.store, &app.state, &app.keeping, &app.notes, &expected)
}

fn queued(root: &Path) -> usize {
    fs::read_dir(root.join("undecided")).map_or(0, |entries| entries.count())
}

/// How the ended meeting stands before it is let go.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Ended {
    /// Ask each time, not answered.
    Asked,
    /// A save was wanted, and failed.
    SaveFailed,
    /// The same, with an earlier checkpoint in the queue as well.
    SaveFailedAndQueued,
    /// It continues a saved meeting, which could not be updated.
    UpdateFailed,
}

/// Every control and path that ends a meeting or leaves an ended one, and
/// what each says about a meeting that is not saved. See `ownership::LetGo`.
#[test]
fn only_an_answer_deletes_a_meeting_and_only_leaving_lets_go_of_an_unanswered_one() {
    use Ended::*;
    type Path = fn(&App, Option<&str>);
    // Text and audio of the meeting that survive a restart.
    const GONE: bool = false;
    const WAITS: bool = true;
    let discard: Path = |app, _| go_home(app, true).unwrap();
    let discard_and_start: Path = |app, _| {
        go_home(app, true).unwrap();
        meet(app, "Marlgate", AfterSessionKeep::Auto);
    };
    let start: Path = |app, _| meet(app, "Marlgate", AfterSessionKeep::Auto);
    let home: Path = |app, _| {
        go_home(app, false).unwrap();
        meet(app, "Marlgate", AfterSessionKeep::Auto);
    };
    let resume: Path = |app, _| {
        app.start(None, true, true);
    };
    let delete_another: Path = |app, _| {
        let id = keep_meeting(&app.store, "Fernhollow", false);
        delete_meeting_in(&app.store, &app.state, &id).unwrap();
        forget_deleted_meeting_in(&app.store, &app.keeping, &id);
    };
    let delete_parent: Path = |app, parent| {
        let id = parent.unwrap();
        delete_meeting_in(&app.store, &app.state, id).unwrap();
        forget_deleted_meeting_in(&app.store, &app.keeping, id);
    };
    let delete_all: Path = |app, _| {
        delete_all_in(&app.store, &app.state, &app.keeping, None).unwrap();
    };
    let reset: Path = |app, _| {
        let file = app.data.0.join("settings.json");
        let (settings, _) = crate::settings::Store::open(Some(file), false);
        crate::settings_commands::reset_stored(
            &settings,
            None,
            &mut app.state.0.lock().unwrap().engine,
        )
        .unwrap();
    };
    let quit: Path = |_, _| {};
    let table: [(&str, Path, &[Ended], bool); 13] = [
        // Answers.
        (
            "Discard & return home",
            discard,
            &[Asked, SaveFailed, SaveFailedAndQueued, UpdateFailed],
            GONE,
        ),
        (
            "Discard & start",
            discard_and_start,
            &[Asked, SaveFailed, SaveFailedAndQueued, UpdateFailed],
            GONE,
        ),
        (
            "Delete its saved meeting",
            delete_parent,
            &[UpdateFailed],
            GONE,
        ),
        (
            "Delete all",
            delete_all,
            &[Asked, SaveFailed, SaveFailedAndQueued, UpdateFailed],
            GONE,
        ),
        // Leaving: it goes unless a save was wanted.
        ("start another, asked", start, &[Asked], GONE),
        (
            "start another, save failed",
            start,
            &[SaveFailed, SaveFailedAndQueued, UpdateFailed],
            WAITS,
        ),
        ("home without a question, asked", home, &[Asked], GONE),
        (
            "home without a question, save failed",
            home,
            &[SaveFailed, SaveFailedAndQueued, UpdateFailed],
            WAITS,
        ),
        // Neither.
        (
            "Resume, then a crash",
            resume,
            &[Asked, SaveFailed, UpdateFailed],
            WAITS,
        ),
        (
            "Delete another meeting",
            delete_another,
            &[Asked, SaveFailed, UpdateFailed],
            WAITS,
        ),
        (
            "Reset settings",
            reset,
            &[Asked, SaveFailed, UpdateFailed],
            WAITS,
        ),
        ("quit", quit, &[Asked, SaveFailed, UpdateFailed], WAITS),
        ("quit, queued as well", quit, &[SaveFailedAndQueued], WAITS),
    ];
    for (name, path, states, expected) in table {
        for &state in states {
            let mode = AfterSessionKeep::Ask;
            let (app, parent) = if state == UpdateFailed {
                let (app, id, _) = failed_update(mode);
                (app, Some(id))
            } else {
                let app = App::new();
                app.start(Some(SIBLING), true, false);
                if state == SaveFailedAndQueued {
                    app.checkpoint();
                    let queue = app.root().join("undecided");
                    fs::create_dir_all(&queue).unwrap();
                    let copy = app.root().join("recovery.json");
                    fs::copy(copy, queue.join("ab".repeat(16))).unwrap();
                }
                if state == Asked {
                    app.stop(mode, false);
                } else {
                    failed_save(&app, mode);
                }
                (app, None)
            };
            let tag = format!("{name} · {state:?}");
            path(&app, parent.as_deref());
            let root = app.root();
            if expected == GONE && !name.contains("asked") {
                // An answer deletes at once.
                assert!(holding(&app.data.0, SIBLING).is_empty(), "{tag}");
            }
            let app = relaunched(app, mode);
            assert_eq!(offered(&app).is_some(), expected, "{tag}");
            assert_eq!(app.keeping.0.lock().unwrap().waiting, 0, "{tag}");
            assert_eq!(!holding(&root, SIBLING).is_empty(), expected, "{tag}");
            let waiting: usize = live_recordings(&root).iter().map(|d| audio_files(d)).sum();
            assert_eq!(waiting > 0, expected, "{tag}");
            // The audio a saved meeting already has is never touched.
            if let Some(id) = parent.filter(|_| !name.starts_with("Delete")) {
                assert_eq!(audio(&root, &id).0, [0], "{tag}");
            }
            if expected == WAITS {
                assert!(answer(&app, true).unwrap().is_some(), "{tag}");
                assert_eq!(live_recordings(&root), Vec::<PathBuf>::new(), "{tag}");
            }
        }
    }
}

/// The ended session says that an unsaved meeting *can* be lost at the next
/// start, on the way home or at a quit. This is what each really does.
#[test]
fn an_unsaved_meeting_can_be_lost_but_a_quit_under_ask_may_offer_it_again() {
    let (ask, off) = (AfterSessionKeep::Ask, AfterSessionKeep::Off);
    for recorded in [false, true] {
        for (mode, way, offered_again) in [
            (ask, "quit", true),
            (ask, "start, then quit at once", true),
            (ask, "start", false),
            (ask, "discard", false),
            (off, "quit", false),
            (off, "start, then quit at once", false),
            (off, "start", false),
            (off, "discard", false),
        ] {
            let tag = format!("{mode:?}, {way}, recorded: {recorded}");
            let app = App::new();
            app.start(Some(SIBLING), recorded, false);
            app.stop_as_app(mode, false);
            match way {
                "start, then quit at once" => drop(app.start(Some("Marlgate"), recorded, false)),
                "start" => {
                    meet(&app, "Marlgate", mode);
                    go_home(&app, true).unwrap();
                }
                "discard" => go_home(&app, true).unwrap(),
                _ => {}
            }
            let app = relaunched(app, mode);
            let expected = offered_again.then(|| SIBLING.to_owned());
            assert_eq!(on_screen(&app), (expected, 0), "{tag}");
            assert_eq!(
                !holding(&app.root(), SIBLING).is_empty(),
                offered_again,
                "{tag}"
            );
        }
    }
}

/// Keep new transcript only is an answer: the earlier lines are deleted and
/// the new ones saved. If that save fails, the new ones wait.
#[test]
fn keep_new_transcript_only_waits_when_it_fails_and_goes_when_discarded() {
    for end in ["quit", "keep", "discard"] {
        let app = App::unsaved_first_part();
        let (id, _) = app.keep();
        let copy = app.store.open_meeting(&id).unwrap().content;
        app.start_from(Some(SIBLING), true, true, Some((id.clone(), copy)));
        app.store.delete(&id).unwrap();
        assert_eq!(
            app.stop_as_app(AfterSessionKeep::Off, false),
            StopOutcome::ResumedFailed
        );
        app.store.fail_next_index_commit_for_test();
        assert!(keep_new_lines(&app).unwrap_err().contains(WAITS));
        match end {
            "keep" => assert!(keep_new_lines(&app).is_ok()),
            "discard" => go_home(&app, true).unwrap(),
            _ => {}
        }
        let app = relaunched(app, AfterSessionKeep::Off);
        assert!(holding(&app.data.0, RECOVERED).is_empty(), "{end}");
        let expected = (end == "quit").then(|| SIBLING.to_owned());
        assert_eq!(on_screen(&app), (expected, 0), "{end}");
        assert_eq!(
            app.store.list(None).meetings.len(),
            usize::from(end == "keep")
        );
        assert_eq!(audio_files(&app.root()), 0);
    }
}

#[test]
fn a_discard_the_disk_refuses_says_so_and_leaves_the_meeting_open() {
    let app = App::new();
    app.start(Some(SIBLING), true, false);
    failed_save(&app, AfterSessionKeep::Auto);
    let root = app.root();
    // The queue cannot be made, and the file cannot be removed.
    let copy = root.join("recovery.json");
    let text = fs::read(&copy).unwrap();
    app.store.refuse_discard_for_test();
    assert!(go_home(&app, true).unwrap_err().contains("discard"));
    assert_eq!(fs::read(&copy).unwrap(), text);
    assert_eq!(audio_files(&root), 1);
    go_home(&app, true).unwrap();
    assert!(holding(&app.data.0, SIBLING).is_empty());
    assert_eq!(audio_files(&root), 0);
}

/// The audio goes before the text that names it, so a Discard can stop between
/// the two. It says so each time, and a Keep then notes the audio as missing.
#[cfg(unix)]
#[test]
fn a_discard_refused_after_the_audio_went_says_that_it_is_gone() {
    use std::os::unix::fs::PermissionsExt;
    let app = App::new();
    app.start(Some(SIBLING), true, false);
    failed_save(&app, AfterSessionKeep::Ask);
    let root = app.root();
    let mode = |bits| fs::set_permissions(&root, fs::Permissions::from_mode(bits)).unwrap();
    mode(0o500);
    let tries = [(); 2].map(|_| go_home(&app, true));
    mode(0o700);
    for refused in tries {
        assert!(refused.unwrap_err().contains("audio was deleted"));
    }
    assert_eq!(audio_files(&root), 0);
    assert!(!holding(&root, SIBLING).is_empty());
    let (id, _) = app.keep();
    assert_eq!(audio(&root, &id), (vec![], vec![0]));
}

/// A queue that is no folder may hold nothing at all: that is said once, and
/// the meeting, already deleted, closes.
#[test]
fn a_queue_that_cannot_be_read_does_not_hold_a_discarded_meeting_open() {
    for failed in [false, true] {
        let app = App::new();
        app.start(Some(SIBLING), true, false);
        if failed {
            failed_save(&app, AfterSessionKeep::Ask);
        } else {
            app.stop(AfterSessionKeep::Ask, false);
        }
        let root = app.root();
        fs::write(root.join("undecided"), b"").unwrap();
        let mut runtime = app.state.0.lock().unwrap();
        let home = go_home_in(&mut runtime, Some(&app.store), &app.recordings, true).unwrap();
        assert!(home.notice.unwrap().contains("could not check"));
        drop(runtime);
        assert!(holding(&root, SIBLING).is_empty());
        assert_eq!(audio_files(&root), 0);
    }
}

/// A queue folder without permissions is opened again, not reported.
#[cfg(unix)]
#[test]
fn a_locked_queue_is_opened_for_a_discard() {
    use std::os::unix::fs::PermissionsExt;
    let app = App::new();
    app.start(Some(SIBLING), true, false);
    failed_save(&app, AfterSessionKeep::Ask);
    let root = app.root();
    let queue = root.join("undecided");
    fs::create_dir(&queue).unwrap();
    fs::copy(root.join("recovery.json"), queue.join("ab".repeat(16))).unwrap();
    fs::set_permissions(&queue, fs::Permissions::from_mode(0o000)).unwrap();
    let mut runtime = app.state.0.lock().unwrap();
    let home = go_home_in(&mut runtime, Some(&app.store), &app.recordings, true).unwrap();
    assert_eq!(home.notice, None);
    assert!(!queue.exists());
    assert!(holding(&root, SIBLING).is_empty());
}

/// Its copy names only the new recording, and its parent is deleted, but it
/// is still the session on screen.
#[test]
fn refused_new_lines_are_not_offered_while_their_meeting_is_open() {
    let app = crashed(AfterSessionKeep::Ask);
    app.start(Some("Fernhollow"), true, false);
    app.stop(AfterSessionKeep::Auto, false);
    let id = app.store.list(None).meetings[0].id.clone();
    let copy = app.store.open_meeting(&id).unwrap().content;
    app.start_from(Some(SIBLING), true, true, Some((id.clone(), copy)));
    app.store.delete(&id).unwrap();
    app.stop_as_app(AfterSessionKeep::Off, false);
    app.store.fail_next_index_commit_for_test();
    assert!(keep_new_lines(&app).unwrap_err().contains(WAITS));
    answer(&app, false).unwrap();
    assert_eq!(on_screen(&app), NOTHING);
    // Leaving it by starting another keeps it waiting.
    meet(&app, "Marlgate", AfterSessionKeep::Auto);
    let app = relaunched(app, AfterSessionKeep::Ask);
    assert_eq!(on_screen(&app), showing(SIBLING, 0));
}

/// The ended meeting's status line and Discard question follow these two.
#[test]
fn the_notebook_knows_what_waits_and_what_a_discard_leaves() {
    let standing = |app: &App| {
        let runtime = app.state.0.lock().unwrap();
        ended_unsaved(&app.store, &runtime.engine)
    };
    let app = App::new();
    app.start(Some(SIBLING), true, false);
    app.stop(AfterSessionKeep::Ask, false);
    assert_eq!(standing(&app), (false, false));
    refused_keep(&app);
    assert_eq!(standing(&app), (true, false));
    // Resumed, it is not over, and its next Stop decides.
    app.start(Some("Marlgate"), true, true);
    assert_eq!(standing(&app), (false, false));
    let (app, ..) = failed_update(AfterSessionKeep::Ask);
    assert_eq!(standing(&app), (true, true));
    // Nothing waits once the file is gone.
    fs::remove_file(app.root().join("recovery.json")).unwrap();
    assert_eq!(standing(&app), (false, true));
}

/// The lines of a part whose update failed are only in its recovery copy. A
/// silent resume after it, with the notes cleared, must not clean them up.
#[test]
fn a_silent_resume_after_a_failed_update_keeps_the_lines_only_the_copy_holds() {
    for mode in [AfterSessionKeep::Ask, AfterSessionKeep::Off] {
        for fails_again in [true, false] {
            let tag = format!("{mode:?}, fails again: {fails_again}");
            let (app, id, second) = failed_update(mode);
            let edit = |notes: &str| {
                let engine = &mut app.state.0.lock().unwrap().engine;
                engine.edit_notes(0, notes.into()).unwrap();
            };
            edit("Fictional crates.");
            let third = app.start(None, true, true);
            app.checkpoint();
            edit("");
            let root = app.root();
            let saved_lines = || {
                let saved = app.store.open_meeting(&id).unwrap().content;
                saved.transcript.len()
            };
            assert_eq!(saved_lines(), 1, "{tag}");
            if fails_again {
                app.store.fail_next_summary_commit_for_test(&id);
            }
            // Only what the app itself writes: no checkpoint by the test.
            let outcome = app.stop_as_app(mode, false);
            if fails_again {
                assert_eq!(outcome, StopOutcome::ResumedFailed, "{tag}");
                assert_eq!(saved_lines(), 1, "{tag}");
                assert!(!holding(&root, SIBLING).is_empty(), "{tag}");
                assert_eq!(audio_files(&root), 3, "{tag}");
            } else {
                assert_eq!(outcome, StopOutcome::Kept, "{tag}");
                assert_eq!(saved_lines(), 2, "{tag}");
            }
            let app = relaunched(app, mode);
            let copy = app.keeping.0.lock().unwrap().recovery.clone();
            assert_eq!(copy.is_some(), fails_again, "{tag}");
            if let Some(copy) = copy {
                assert_eq!(copy.kept_id.as_deref(), Some(&*id), "{tag}");
                assert_eq!(copy.content.transcript.len(), 2, "{tag}");
                assert_eq!(audio_files(&root), 3, "{tag}");
                assert!(answer(&app, true).unwrap().is_some(), "{tag}");
            }
            let meetings = app.store.list(None).meetings;
            assert_eq!(meetings.len(), 1, "{tag}");
            let saved = app.store.open_meeting(&id).unwrap().content;
            assert_eq!(saved.transcript.len(), 2, "{tag}");
            assert!(saved.transcript[1].text.contains(SIBLING), "{tag}");
            assert_eq!(saved.notes, "", "{tag}");
            assert_eq!(audio(&root, &id), (vec![0, second, third], vec![]), "{tag}");
            assert!(live_recordings(&root).is_empty(), "{tag}");
        }
    }
}

/// Notes and Focus of a meeting that waits are stored with it: a start that
/// opens the person's own notes says so, and calls only later edits unsaved.
/// An unanswered Ask waits for nobody, so its text is stored nowhere.
#[test]
fn a_start_calls_only_what_the_waiting_copy_lacks_unsaved() {
    const NOTES: &str = "Fictional crates.";
    for (failed, resumed) in [(false, false), (true, false), (true, true)] {
        let app = App::new();
        app.start(Some(SIBLING), true, false);
        let engine = |act: &dyn Fn(&mut Engine)| act(&mut app.state.0.lock().unwrap().engine);
        engine(&|engine| engine.edit_notes(0, NOTES.into()).unwrap());
        if failed {
            failed_save(&app, AfterSessionKeep::Ask);
        } else {
            app.stop(AfterSessionKeep::Ask, false);
        }
        if resumed {
            app.start(Some("Marlgate"), true, true);
        }
        // Reset settings clears preparations, not this copy.
        engine(&|engine| engine.forget_prepared_text());
        engine(&|engine| engine.edit_notes(0, "Added later.".into()).unwrap());
        let runtime = app.state.0.lock().unwrap();
        let free = crate::working_copy(&Engine::default());
        let mut next = crate::carry_over(&runtime.engine, Engine::live());
        next.open_text(&runtime.engine, free);
        let edits = next.take_last_edits().unwrap();
        assert!(!keep_last_edits_in(
            &app.store,
            &app.keeping,
            &mut next,
            edits
        ));
        let stored = next.state.replaced[0].notes.as_deref();
        assert_eq!(stored, failed.then_some(NOTES), "resumed: {resumed}");
        assert!(holding(&app.root(), "Added later.").is_empty());
    }
}

/// Discard takes the ended meeting's notes and copies, and brings back the
/// person's own notes, which are no part of it.
#[test]
fn a_discard_leaves_the_persons_own_waiting_notes() {
    for resumed in [false, true] {
        let (app, parent) = if resumed {
            let (app, id, _) = failed_update(AfterSessionKeep::Ask);
            (app, Some(id))
        } else {
            let app = App::new();
            app.start(Some(SIBLING), true, false);
            failed_save(&app, AfterSessionKeep::Ask);
            (app, None)
        };
        let mut own = crate::working_copy(&Engine::default());
        own.notes = "My own draft.".into();
        app.state.0.lock().unwrap().free_copy = Some(own.clone());
        app.store.refuse_discard_for_test();
        assert!(go_home(&app, true).is_err());
        assert_eq!(app.state.0.lock().unwrap().free_copy, Some(own.clone()));
        go_home(&app, true).unwrap();
        let runtime = app.state.0.lock().unwrap();
        assert_eq!(crate::working_copy(&runtime.engine), own);
        assert_eq!(runtime.free_copy, None);
        assert!(holding(&app.root(), SIBLING).is_empty());
        assert_eq!(app.store.list(None).meetings.len(), usize::from(resumed));
        if let Some(id) = parent {
            assert_eq!(audio(&app.root(), &id).0, [0]);
        }
    }
}

/// The wish to save stands until it succeeds or the person discards.
#[test]
fn a_meeting_resumed_after_a_failed_save_is_saved_at_its_next_stop() {
    for first in MODES {
        for second in MODES {
            for refused in [false, true] {
                let app = App::new();
                app.start(Some(RECOVERED), true, false);
                failed_save(&app, first);
                assert!(said(&app).contains(WAITS), "{}", said(&app));
                let later = app.start(Some(SIBLING), true, true);
                if refused {
                    app.store.fail_next_index_commit_for_test();
                }
                let outcome = app.stop_as_app(second, false);
                let root = app.root();
                let app = if refused {
                    assert_eq!(outcome, StopOutcome::Publish);
                    assert!(said(&app).contains(WAITS));
                    meet(&app, "Marlgate", AfterSessionKeep::Off);
                    let app = relaunched(app, second);
                    assert_eq!(on_screen(&app), showing(RECOVERED, 0));
                    answer(&app, true).unwrap();
                    app
                } else {
                    assert_eq!(outcome, StopOutcome::Kept, "{first:?} {second:?}");
                    let app = relaunched(app, second);
                    assert_eq!(on_screen(&app), NOTHING);
                    app
                };
                let id = app.store.list(None).meetings[0].id.clone();
                let saved = app.store.open_meeting(&id).unwrap().content;
                assert_eq!(saved.transcript.len(), 2);
                assert_eq!(audio(&root, &id), (vec![0, later], vec![]));
            }
        }
    }
    // Nobody wanted this one saved.
    let app = App::unsaved_first_part();
    app.start(Some(SIBLING), true, true);
    app.stop_as_app(AfterSessionKeep::Off, false);
    assert_eq!(audio_files(&app.root()), 0);
    assert!(holding(&app.data.0, RECOVERED).is_empty());
}

#[test]
fn a_refused_keep_waits_under_every_setting_and_says_so() {
    for mode in MODES {
        let app = App::new();
        app.start(Some(SIBLING), true, false);
        if mode == AfterSessionKeep::Auto {
            failed_save(&app, mode);
        } else {
            app.stop_as_app(mode, false);
        }
        assert!(refused_keep(&app).contains(WAITS), "{mode:?}");
        meet(&app, "Marlgate", AfterSessionKeep::Auto);
        let app = relaunched(app, mode);
        assert_eq!(on_screen(&app), showing(SIBLING, 0), "{mode:?}");
        // Don't save had already deleted the audio at Stop.
        let id = answer(&app, true).unwrap().unwrap().id;
        let kept = usize::from(mode != AfterSessionKeep::Off);
        assert_eq!(audio(&app.root(), &id).0.len(), kept);
    }
}

/// Nothing promises an offer that is not on disk.
#[test]
fn a_failed_save_whose_copy_is_refused_too_promises_nothing() {
    let app = App::new();
    app.start(Some(SIBLING), true, false);
    let temporary = format!(".recovery.json.{}.tmp", std::process::id());
    fs::create_dir_all(app.root().join(temporary)).unwrap();
    failed_save(&app, AfterSessionKeep::Auto);
    assert!(!said(&app).is_empty() && !said(&app).contains(WAITS));
}

#[cfg(unix)]
#[test]
fn an_unreadable_queue_keeps_the_audio_of_a_meeting_left() {
    use std::os::unix::fs::PermissionsExt;
    let app = App::new();
    app.start(Some(SIBLING), true, false);
    failed_save(&app, AfterSessionKeep::Auto);
    let queue = app.root().join("undecided");
    fs::create_dir_all(&queue).unwrap();
    fs::rename(
        app.root().join("recovery.json"),
        queue.join("ab".repeat(16)),
    )
    .unwrap();
    fs::set_permissions(&queue, fs::Permissions::from_mode(0o000)).unwrap();
    app.start(Some("Marlgate"), false, false);
    fs::set_permissions(&queue, fs::Permissions::from_mode(0o700)).unwrap();
    let app = relaunched(app, AfterSessionKeep::Off);
    let id = answer(&app, true).unwrap().unwrap().id;
    assert_eq!(audio(&app.root(), &id), (vec![0], vec![]));
}

/// An installed build and a development run, each in a session.
#[test]
fn two_running_copies_keep_one_queued_copy_of_each_recording() {
    for recorded in [false, true] {
        for end in ["off", "auto", "crash"] {
            let app = App::new();
            let root = app.root();
            app.start(Some(SIBLING), recorded, false);
            let other = App {
                store: Store::open(Some(root.clone()), false),
                data: DataFolder(app.data.0.clone()),
                ..App::new()
            };
            other.start(Some("Marlgate"), recorded, false);
            for _ in 0..6 {
                app.checkpoint();
                other.checkpoint();
                assert!(queued(&root) <= 1, "{}", queued(&root));
                if recorded {
                    // Neither can be asked about while it is recorded.
                    assert!(app.store.next_offer().is_none());
                    assert!(other.store.next_offer().is_none());
                }
            }
            let mode = AfterSessionKeep::Off;
            if end != "crash" {
                app.stop_as_app(mode, end == "auto");
                other.stop_as_app(mode, end == "auto");
            }
            if end == "off" {
                assert_eq!(queued(&root), 0);
                assert!(!root.join("recovery.json").exists());
                assert_eq!(audio_files(&root), 0);
            }
            let App {
                data,
                store,
                recordings,
                ..
            } = other;
            std::mem::forget(data); // Not its folder to remove.
            drop(recordings);
            drop(store);
            let app = relaunched(app, mode);
            let (left, saved) = match end {
                "crash" => (2, 0),
                "auto" => (0, 2),
                _ => (0, 0),
            };
            let mut offers = 0;
            while answer_if_offered(&app) {
                offers += 1;
            }
            assert_eq!(offers, left, "recorded={recorded} {end}");
            let kept = app.store.list(None).meetings;
            assert_eq!(kept.len(), left + saved);
            for meeting in kept {
                let own = audio_files(&root.join(&meeting.id));
                assert_eq!(own, usize::from(recorded));
            }
            assert_eq!(queued(&root), 0);
        }
    }
}

fn answer_if_offered(app: &App) -> bool {
    offered(app).is_some() && answer(app, true).unwrap().is_some()
}

/// A Keep that a crash interrupted finishes from its own queued copy, which
/// a later copy of the same recording must not replace.
#[test]
fn an_interrupted_keep_is_not_replaced_by_a_later_copy_of_it() {
    let app = App::new();
    let root = app.root();
    app.start(Some(SIBLING), false, false);
    app.checkpoint();
    let other = Store::open(Some(root.clone()), false);
    let offer = other.next_offer().unwrap();
    other.interrupt_linked_for_test("before standalone index commit");
    let keep = std::panic::AssertUnwindSafe(|| other.decide_copy(&offer, true));
    assert!(std::panic::catch_unwind(keep).is_err());
    let name = |entry: fs::DirEntry| entry.file_name();
    let names = || -> Vec<_> {
        let entries = fs::read_dir(root.join("undecided")).unwrap();
        entries.flatten().map(name).collect()
    };
    let before = names();
    assert_eq!(before.len(), 1);
    app.checkpoint();
    assert_eq!(names(), before);
}

#[path = "half_saved_update_tests.rs"]
mod half_saved_update_tests;

#[path = "first_save_tests.rs"]
mod first_save_tests;
