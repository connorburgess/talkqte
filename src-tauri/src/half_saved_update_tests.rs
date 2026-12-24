//! A resumed part whose text reached its saved meeting's file, while the list
//! of meetings could not be written after it. The Stop says that the part was
//! not saved, so Discard must be able to take all of it back. Fictional speech
//! and a synthetic encoder, through the app's own functions.
use super::*;
use crate::meeting_history::{CommitmentCorrection, CommitmentSourceRef, ConfirmCommitmentInput};

const PART_NOTES: &str = "Fictional pallets.";

fn body(app: &App, id: &str) -> Vec<u8> {
    fs::read(app.root().join(id).join("meeting.json")).unwrap()
}

/// A kept, recorded first part.
fn kept() -> (App, String) {
    let app = App::unsaved_first_part();
    let (id, _) = app.keep();
    (app, id)
}

/// Resumes the kept meeting and stops. The disk refuses the list.
fn refused_update(app: &App, record: bool, mode: AfterSessionKeep) -> u64 {
    let offset = app.start(Some(SIBLING), record, true);
    {
        let engine = &mut app.state.0.lock().unwrap().engine;
        engine
            .edit_notes(engine.state.text, PART_NOTES.into())
            .unwrap();
    }
    app.store.fail_next_index_commit_for_test();
    let outcome = app.stop_as_app(mode, false);
    assert_eq!(outcome, StopOutcome::ResumedFailed, "{mode:?}");
    assert!(said(app).contains(WAITS), "{}", said(app));
    offset
}

/// Nothing of the discarded part is on disk, and nothing says it was there.
fn assert_part_gone(root: &Path, id: &str, tag: &str) {
    for text in [SIBLING, PART_NOTES] {
        assert_eq!(holding(root, text), Vec::<PathBuf>::new(), "{tag}");
    }
    assert_eq!(audio(root, id), (vec![0], vec![]), "{tag}");
    assert!(live_recordings(root).is_empty(), "{tag}");
}

fn lines(app: &App, id: &str) -> Vec<String> {
    let saved = app.store.open_meeting(id).unwrap().content;
    let words = saved.transcript.iter().map(|line| line.text.split(' '));
    words
        .filter_map(|mut words| words.nth(1).map(str::to_owned))
        .collect()
}

#[test]
fn a_discarded_part_leaves_its_saved_meeting_as_it_was_before_it() {
    for mode in MODES {
        for recorded in [false, true] {
            for way in ["at once", "after a look", "after a quit", "after another"] {
                let tag = format!("{mode:?}, recorded: {recorded}, {way}");
                let (app, id) = kept();
                let before = body(&app, &id);
                refused_update(&app, recorded, mode);
                let app = match way {
                    "after a quit" | "after another" => {
                        if way == "after another" {
                            // The notes on screen carry over into the next one.
                            let mut runtime = app.state.0.lock().unwrap();
                            let text = runtime.engine.state.text;
                            runtime.engine.edit_notes(text, String::new()).unwrap();
                            drop(runtime);
                            meet(&app, "Marlgate", mode);
                            go_home(&app, true).unwrap();
                        }
                        let app = relaunched(app, mode);
                        assert_eq!(on_screen(&app), showing(RECOVERED, 0), "{tag}");
                        answer(&app, false).unwrap();
                        app
                    }
                    _ => {
                        if way == "after a look" {
                            app.store.audio_parts(&id);
                            assert_eq!(lines(&app, &id), [RECOVERED], "{tag}");
                        }
                        go_home(&app, true).unwrap();
                        app
                    }
                };
                assert_eq!(body(&app, &id), before, "{tag}");
                assert_part_gone(&app.root(), &id, &tag);
                let app = relaunched(app, mode);
                assert_eq!(on_screen(&app), NOTHING, "{tag}");
                assert_eq!(body(&app, &id), before, "{tag}");
            }
        }
    }
}

#[test]
fn a_crash_around_the_undo_loses_nothing_and_offers_only_what_is_not_saved() {
    for (point, saved) in [
        ("before undoing an update", true),
        ("after undoing an update", false),
    ] {
        for keep in [false, true] {
            let tag = format!("{point}, keep: {keep}");
            let (app, id) = kept();
            let before = body(&app, &id);
            let second = app.start(Some(SIBLING), true, true);
            app.store.fail_next_index_commit_for_test();
            app.store.interrupt_linked_for_test(point);
            let stop =
                std::panic::AssertUnwindSafe(|| app.stop_as_app(AfterSessionKeep::Ask, false));
            assert!(std::panic::catch_unwind(stop).is_err(), "{tag}");
            let app = relaunched(app, AfterSessionKeep::Ask);
            if saved {
                // The next launch finishes the save the person asked for.
                assert_eq!(on_screen(&app), NOTHING, "{tag}");
            } else {
                assert_eq!(on_screen(&app), showing(RECOVERED, 0), "{tag}");
                answer(&app, keep).unwrap();
            }
            if saved || keep {
                assert_eq!(lines(&app, &id), [RECOVERED, SIBLING], "{tag}");
                let found = audio(&app.root(), &id);
                assert_eq!(found, (vec![0, second], vec![]), "{tag}");
            } else {
                assert_eq!(body(&app, &id), before, "{tag}");
                assert_part_gone(&app.root(), &id, &tag);
            }
        }
    }
}

/// Then the part is in the saved meeting, and that is what the person is told.
#[test]
fn a_part_that_cannot_be_taken_back_or_is_nowhere_else_is_reported_saved() {
    for mode in MODES {
        for recorded in [false, true] {
            for why in ["the undo is refused", "no copy could be written"] {
                let tag = format!("{mode:?}, recorded: {recorded}, {why}");
                let (app, id) = kept();
                let second = app.start(Some(SIBLING), recorded, true);
                let copy = format!(".recovery.json.{}.tmp", std::process::id());
                let copy = app.root().join(copy);
                if why == "the undo is refused" {
                    app.store.refuse_undo_for_test();
                } else {
                    fs::create_dir(&copy).unwrap();
                }
                app.store.fail_next_index_commit_for_test();
                let outcome = app.stop_as_app(mode, false);
                assert_eq!(outcome, StopOutcome::Kept, "{tag}");
                assert_eq!(said(&app), "", "{tag}");
                let _ = fs::remove_dir(&copy);
                assert_eq!(app.store.list(None).meetings[0].id, id, "{tag}");
                go_home(&app, false).unwrap();
                let app = relaunched(app, mode);
                assert_eq!(on_screen(&app), NOTHING, "{tag}");
                assert_eq!(lines(&app, &id), [RECOVERED, SIBLING], "{tag}");
                let mut parts = vec![0];
                parts.extend(recorded.then_some(second));
                assert_eq!(audio(&app.root(), &id), (parts, vec![]), "{tag}");
                assert!(live_recordings(&app.root()).is_empty(), "{tag}");
            }
        }
    }
}

#[test]
fn a_later_save_holds_every_part_once_and_a_later_discard_none_of_them() {
    for mode in MODES {
        for way in ["resume", "refused again, then discard", "keep the offer"] {
            let tag = format!("{mode:?}, {way}");
            let (app, id) = kept();
            let before = body(&app, &id);
            let second = refused_update(&app, true, mode);
            let mut expected = (vec![RECOVERED, SIBLING], vec![0, second]);
            let app = if way == "keep the offer" {
                let app = relaunched(app, mode);
                answer(&app, true).unwrap().unwrap();
                app
            } else {
                let third = app.start(Some("Marlgate"), true, true);
                if way == "resume" {
                    assert_eq!(app.stop_as_app(mode, false), StopOutcome::Kept, "{tag}");
                    expected.0.push("Marlgate");
                    expected.1.push(third);
                } else {
                    app.store.fail_next_index_commit_for_test();
                    let outcome = app.stop_as_app(mode, false);
                    assert_eq!(outcome, StopOutcome::ResumedFailed, "{tag}");
                    go_home(&app, true).unwrap();
                    assert_eq!(body(&app, &id), before, "{tag}");
                    assert!(holding(&app.root(), "Marlgate").is_empty(), "{tag}");
                    assert_part_gone(&app.root(), &id, &tag);
                    continue;
                }
                app
            };
            let app = relaunched(app, mode);
            assert_eq!(on_screen(&app), NOTHING, "{tag}");
            assert_eq!(app.store.list(None).meetings.len(), 1, "{tag}");
            assert_eq!(lines(&app, &id), expected.0, "{tag}");
            let found = audio(&app.root(), &id);
            assert_eq!(found, (expected.1, vec![]), "{tag}");
        }
    }
}

/// Renames, moves and corrects the saved meeting, edits its notes and confirms
/// a commitment, as Meetings does.
fn work_on(store: &Store, id: &str) {
    store.rename(id, "Harbor review").unwrap();
    store.create_folder("Harbor").unwrap();
    store.set_folder(id, Some("Harbor")).unwrap();
    store.rename_speaker(id, 0, "Rowan").unwrap();
    let revision = store.open_meeting(id).unwrap().revision;
    let notes = "## Action items\n\n- Send the timber quote.\n";
    let edited = store.edit_meeting_notes(id, revision, Some(notes.into()));
    let edited = edited.unwrap();
    store
        .confirm_commitment(ConfirmCommitmentInput {
            meeting_id: id.into(),
            meeting_revision: edited.revision,
            notes_revision: edited.content.effective_notes_revision(),
            sources: vec![CommitmentSourceRef::Note {
                line_number: 3,
                section_heading: "Action items".into(),
                line_text: "- Send the timber quote.".into(),
            }],
            quoted_text: "Send the timber quote.".into(),
            correction: CommitmentCorrection::default(),
        })
        .unwrap();
}

#[test]
fn work_on_the_saved_meeting_in_between_outlasts_a_discard_and_a_keep() {
    for way in ["discard", "quit, then discard", "quit, then keep"] {
        let app = App::new();
        app.hear(&[(0, RECOVERED)], false, None);
        app.stop(AfterSessionKeep::Ask, false);
        let (id, _) = app.keep();
        let mut content = app.store.open_meeting(&id).unwrap().content;
        content.meeting_notes = Some("Fictional summary.".into());
        app.store.update(&id, content).unwrap();
        let second = refused_update(&app, true, AfterSessionKeep::Ask);
        work_on(&app.store, &id);
        let worked = app.store.open_meeting(&id).unwrap();
        assert_eq!(worked.content.commitments.len(), 1);
        let app = if way == "discard" {
            go_home(&app, true).unwrap();
            app
        } else {
            let app = relaunched(app, AfterSessionKeep::Ask);
            answer(&app, way == "quit, then keep").unwrap();
            app
        };
        let mut now = app.store.open_meeting(&id).unwrap();
        if way == "quit, then keep" {
            assert_eq!(lines(&app, &id), [RECOVERED, SIBLING], "{way}");
            assert_eq!(audio(&app.root(), &id), (vec![second], vec![]), "{way}");
            // Everything else is as the person left it.
            assert_eq!(now.title, worked.title);
            assert_eq!(now.folder, worked.folder);
            let content = &mut now.content;
            assert_eq!(content.speaker_names, worked.content.speaker_names);
            assert_eq!(
                content.meeting_notes_edit,
                worked.content.meeting_notes_edit
            );
            assert_eq!(content.commitments, worked.content.commitments);
        } else {
            assert_eq!(now, worked, "{way}");
            assert!(holding(&app.root(), SIBLING).is_empty(), "{way}");
            assert_eq!(audio_files(&app.root()), 0, "{way}");
            assert_eq!(audio(&app.root(), &id), (vec![], vec![]), "{way}");
        }
    }
}

/// **Update saved meeting**, for changes made after the save. Discard changes
/// then promises that the saved meeting stays as it is.
#[test]
fn a_refused_update_of_later_changes_leaves_the_saved_meeting_as_it_was() {
    let (app, id) = kept();
    let before = body(&app, &id);
    let mut content = app.store.open_meeting(&id).unwrap().content;
    let stored = own_text(&content);
    content.notes = PART_NOTES.into();
    for undo_refused in [false, true] {
        app.store.fail_next_index_commit_for_test();
        if undo_refused {
            app.store.refuse_undo_for_test();
        }
        let result = app
            .store
            .update_unless_changed(&id, &stored, content.clone());
        assert_eq!(result.is_ok(), undo_refused);
        assert_eq!(body(&app, &id) == before, !undo_refused);
    }
}

/// The file of a first save is removed before the person is told that the list
/// was refused. A crash before that is in `first_save_tests.rs`.
#[test]
fn a_first_save_whose_list_is_refused_leaves_nothing_once_discarded() {
    for mode in MODES {
        for relaunch in [false, true] {
            let app = App::new();
            app.start(Some(SIBLING), true, false);
            failed_save(&app, mode);
            let app = if relaunch {
                let app = relaunched(app, mode);
                answer(&app, false).unwrap();
                app
            } else {
                go_home(&app, true).unwrap();
                app
            };
            assert!(holding(&app.root(), SIBLING).is_empty(), "{mode:?}");
            assert_eq!(audio_files(&app.root()), 0, "{mode:?}");
            assert!(app.store.list(None).meetings.is_empty(), "{mode:?}");
        }
    }
}
