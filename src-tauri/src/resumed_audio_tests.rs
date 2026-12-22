//! The audio of a meeting resumed before it was saved: every part stays
//! until the person decides, then all are kept or all are deleted. Steps
//! follow the app's own order through the same functions, with fictional
//! speech and a synthetic encoder.
use super::*;

struct App {
    data: DataFolder,
    store: Store,
    recordings: Mutex<recording_lifecycle::State>,
    keeping: Keeping,
    notes: crate::saved_meeting_notes::SavedNotes,
    state: AppState,
}

impl App {
    fn new() -> Self {
        let data = DataFolder::new("resumed-audio");
        Self {
            store: Store::open(Some(data.meetings()), false),
            data,
            recordings: Mutex::default(),
            keeping: Keeping::default(),
            notes: Default::default(),
            state: state_with(Runtime::default()),
        }
    }

    fn root(&self) -> PathBuf {
        self.data.meetings()
    }

    /// Starts a session, continuing the ended meeting with `resume`. Returns
    /// where it starts in its meeting.
    fn start(&self, line: Option<&str>, record: bool, resume: bool) -> u64 {
        self.start_from(line, record, resume, None)
    }

    fn start_from(
        &self,
        line: Option<&str>,
        record: bool,
        resume: bool,
        kept: Option<(String, Content)>,
    ) -> u64 {
        let mut runtime = self.state.0.lock().unwrap();
        let mut engine = crate::carry_over(&runtime.engine, Engine::live());
        let point = resume.then(|| runtime.engine.resume_point(kept, false).unwrap());
        engine.set_record_audio(record);
        engine.start().unwrap();
        engine.set_sources(SessionSources::system_audio());
        if let Some(point) = point {
            engine.continue_meeting(point);
        }
        self.store.begin_capture(&engine);
        let (session, offset) = (engine.session(), engine.meeting_offset_ms());
        if resume {
            recording_lifecycle::carry_in(&self.recordings, session, offset);
        }
        let started = recording_lifecycle::start_in(
            &self.recordings,
            &self.store,
            session,
            record,
            false,
            Some(synthetic_encoder()),
            |_| {},
        );
        match started {
            StartOutcome::Started(tee) => tee.send(Track::Microphone, 0, &[0.1_f32; 160]),
            StartOutcome::Off => assert!(!record),
            StartOutcome::Failed => panic!("a fictional recording should start"),
        }
        engine.advance(2_000);
        if let Some(line) = line {
            let segment = Segment {
                end_ms: None,
                id: format!("fictional-{line}"),
                at_ms: 1_000,
                speaker: "You".into(),
                speaker_id: None,
                text: format!("The {line} crates ship on Friday."),
            };
            engine
                .ingest_from(session, LineOrigin::Microphone, segment)
                .unwrap();
        }
        runtime.engine = engine;
        offset
    }

    fn stop(&self, mode: AfterSessionKeep, force_save: bool) -> StopOutcome {
        let session = {
            let mut runtime = self.state.0.lock().unwrap();
            let engine = &mut runtime.engine;
            recording_lifecycle::finish_in(
                &self.recordings,
                engine.session(),
                engine.meeting_offset_ms(),
            );
            engine.end();
            engine.return_to_ready_if_empty();
            engine.session()
        };
        let outcome = handle_live_session_ended(
            &self.store,
            mode,
            &self.state,
            &self.keeping,
            &self.notes,
            &self.recordings,
            session,
            force_save,
        );
        if outcome == StopOutcome::Publish {
            self.checkpoint();
        }
        outcome
    }

    /// The recovery file as the app writes it, from this test's recording.
    fn checkpoint(&self) {
        let runtime = self.state.0.lock().unwrap();
        let engine = &runtime.engine;
        let mut copy = recovery_of(engine).unwrap();
        copy.recording = recording_lifecycle::recovered_audio_in(
            &self.recordings,
            engine.session(),
            engine.meeting_offset_ms(),
        );
        self.store.write_recovery(&copy).unwrap();
    }

    /// Keep meeting, as the dock and the notebook ask for it.
    fn keep(&self) -> (String, Option<&'static str>) {
        let mut runtime = self.state.0.lock().unwrap();
        let session = runtime.engine.history_session();
        let (content, allowance) = runtime.engine.keepable_with_allowance(false).unwrap();
        let (saved, error) = publish_session(
            &mut runtime,
            &self.keeping,
            &self.store,
            &self.notes,
            session,
            "Fictional planning",
            false,
            content,
            allowance,
            |id| recording_lifecycle::attach_in(&self.recordings, &self.store, session, id),
        )
        .unwrap();
        (saved.id, error)
    }

    /// The first part, stopped under Ask and not saved.
    fn unsaved_first_part() -> Self {
        let app = Self::new();
        app.start(Some(RECOVERED), true, false);
        assert_eq!(app.stop(AfterSessionKeep::Ask, false), StopOutcome::Publish);
        app
    }

    /// Quits or crashes now; the next launch finds what is on disk.
    fn relaunch(self, mode: AfterSessionKeep) -> (DataFolder, Store, Option<Recovery>) {
        // A crash runs no cleanup; ending the recorder only frees its thread.
        drop(self.recordings);
        drop(self.store);
        let store = Store::open(Some(self.data.meetings()), false);
        let recovery = store.read_recovery();
        clean_recordings_at_launch(&store, recovery.as_ref(), mode);
        (self.data, store, recovery)
    }
}

/// Playable and missing offsets, as a later launch reads them.
fn audio(root: &Path, id: &str) -> (Vec<u64>, Vec<u64>) {
    let store = Store::open(Some(root.into()), false);
    let parts = store.audio_parts(id);
    for (dir, manifest) in &parts {
        assert!(dir.join("microphone.aac").is_file());
        assert!(!manifest.tracks.is_empty());
    }
    let playable = parts.iter().map(|(_, part)| part.offset_ms).collect();
    (playable, store.missing_audio(id))
}

fn audio_files(root: &Path) -> usize {
    files(root)
        .keys()
        .filter(|path| path.extension().is_some_and(|e| e == "aac"))
        .count()
}

/// The folder of the part that is not the first one.
fn later_part(root: &Path) -> PathBuf {
    fs::read_dir(live_recordings(root).pop().unwrap())
        .unwrap()
        .flatten()
        .map(|entry| entry.path())
        .find(|path| path.is_dir())
        .unwrap()
}

#[test]
fn every_part_of_a_meeting_resumed_before_it_was_saved_plays_in_order_once_kept() {
    let app = App::unsaved_first_part();
    let second = app.start(Some(SIBLING), true, true);
    assert_eq!(app.stop(AfterSessionKeep::Ask, false), StopOutcome::Publish);
    // A part with recording off is neither audio nor a loss.
    app.start(Some("Fernhollow"), false, true);
    app.stop(AfterSessionKeep::Ask, false);
    let fourth = app.start(Some("Marlgate"), true, true);
    app.stop(AfterSessionKeep::Ask, false);
    assert!(0 < second && second < fourth);
    assert_eq!(live_recordings(&app.root()).len(), 1);
    assert_eq!(audio_files(&app.root()), 3);

    let (id, error) = app.keep();
    assert_eq!(error, None);
    assert_eq!(audio(&app.root(), &id), (vec![0, second, fourth], vec![]));
    assert!(live_recordings(&app.root()).is_empty());
    assert!(app.store.read_recovery().is_none());
    assert_eq!(
        app.store
            .open_meeting(&id)
            .unwrap()
            .content
            .transcript
            .len(),
        4
    );
    app.store.delete(&id).unwrap();
    assert_eq!(audio_files(&app.data.0), 0);
}

#[test]
fn recording_turned_on_for_the_second_part_only_keeps_that_part() {
    let app = App::new();
    app.start(Some(RECOVERED), false, false);
    app.stop(AfterSessionKeep::Ask, false);
    let second = app.start(Some(SIBLING), true, true);
    app.stop(AfterSessionKeep::Ask, false);
    let third = app.start(Some("Marlgate"), true, true);
    app.stop(AfterSessionKeep::Ask, false);
    let (id, _) = app.keep();
    assert_eq!(audio(&app.root(), &id), (vec![second, third], vec![]));
}

#[test]
fn saving_automatically_or_with_end_and_save_keeps_every_part() {
    for (mode, force) in [
        (AfterSessionKeep::Auto, false),
        (AfterSessionKeep::Off, true),
    ] {
        let app = App::unsaved_first_part();
        let second = app.start(Some(SIBLING), true, true);
        assert_eq!(app.stop(mode, force), StopOutcome::Kept);
        let id = app.store.list(None).meetings[0].id.clone();
        assert_eq!(audio(&app.root(), &id), (vec![0, second], vec![]));
        // The first part's checkpoint is not offered again beside it.
        assert!(app.store.read_recovery().is_none());
    }
}

#[test]
fn a_refused_resume_deletes_nothing() {
    let app = App::unsaved_first_part();
    let before = files(&app.root());
    let mut runtime = app.state.0.lock().unwrap();
    let origin_session = runtime.engine.history_session();
    let request = |origin_session| {
        Some(crate::live_control::ResumeRequest {
            origin_session,
            kept: None,
            include_application: false,
        })
    };
    // Another meeting has since ended.
    let (ticket, ()) = runtime.begin_live_start().unwrap().load(|| Ok(())).unwrap();
    let ticket = ticket.with_resume(request(origin_session + 1));
    assert!(runtime.install_live_start(&ticket).is_err());
    drop(ticket);
    // The keys could not be read.
    let ticket = runtime.begin_live_start().unwrap();
    assert!(ticket.load(|| Err::<(), _>("No key.".to_string())).is_err());
    // The person cancelled while it was starting.
    let (ticket, ()) = runtime.begin_live_start().unwrap().load(|| Ok(())).unwrap();
    let ticket = ticket.with_resume(request(origin_session));
    runtime.live_start.cancel();
    assert!(runtime.install_live_start(&ticket).is_err());
    drop((ticket, runtime));
    assert_eq!(files(&app.root()), before);
    let (id, _) = app.keep();
    assert_eq!(audio(&app.root(), &id), (vec![0], vec![]));
}

#[test]
fn a_resumed_part_with_nothing_heard_leaves_the_meeting_to_decide_on() {
    let app = App::unsaved_first_part();
    let second = app.start(None, true, true);
    assert_eq!(app.stop(AfterSessionKeep::Ask, false), StopOutcome::Publish);
    let (id, _) = app.keep();
    assert_eq!(audio(&app.root(), &id), (vec![0, second], vec![]));

    // Without an earlier part there is no meeting, so its audio goes at Stop.
    for mode in [
        AfterSessionKeep::Ask,
        AfterSessionKeep::Auto,
        AfterSessionKeep::Off,
    ] {
        let app = App::new();
        app.start(None, true, false);
        assert_eq!(app.stop(mode, false), StopOutcome::None);
        assert_eq!(audio_files(&app.root()), 0);
    }
}

#[test]
fn leaving_the_meeting_deletes_every_part() {
    for home in [false, true] {
        let app = App::unsaved_first_part();
        app.start(Some(SIBLING), true, true);
        // During the part, returning home and deleting are refused.
        {
            let mut runtime = Runtime::default();
            let (ticket, ()) = runtime.begin_live_start().unwrap().load(|| Ok(())).unwrap();
            runtime.install_live_start(&ticket).unwrap();
            assert!(runtime.reset_to_notebook_home().is_err());
            let live = state_with(runtime);
            assert!(delete_all_in(&app.store, &live, &app.keeping, None).is_err());
        }
        assert_eq!(audio_files(&app.root()), 2);
        app.stop(AfterSessionKeep::Ask, false);
        if home {
            app.state
                .0
                .lock()
                .unwrap()
                .reset_to_notebook_home()
                .unwrap();
            recording_lifecycle::discard_ended_in(&app.recordings, &app.store);
            assert_eq!(audio_files(&app.root()), 0);
        } else {
            app.start(Some("Marlgate"), true, false);
            assert_eq!(audio_files(&app.root()), 1);
            app.stop(AfterSessionKeep::Ask, false);
            let (id, _) = app.keep();
            assert_eq!(audio(&app.root(), &id), (vec![0], vec![]));
        }
        assert!(live_recordings(&app.root()).is_empty());
    }
}

#[test]
fn delete_all_takes_every_unsaved_part() {
    let app = App::unsaved_first_part();
    app.start(Some(SIBLING), true, true);
    app.stop(AfterSessionKeep::Ask, false);
    delete_all_in(&app.store, &app.state, &app.keeping, None).unwrap();
    assert_eq!(audio_files(&app.data.0), 0);
    assert!(holding(&app.data.0, RECOVERED).is_empty());
    // A new meeting starts clean, in a folder of its own.
    app.start(Some("Marlgate"), true, false);
    app.stop(AfterSessionKeep::Ask, false);
    let (id, _) = app.keep();
    assert_eq!(audio(&app.root(), &id), (vec![0], vec![]));
}

#[test]
fn a_resumed_part_records_even_if_the_first_parts_folder_is_gone() {
    let app = App::unsaved_first_part();
    fs::remove_dir_all(live_recordings(&app.root()).pop().unwrap()).unwrap();
    let second = app.start(Some(SIBLING), true, true);
    app.stop(AfterSessionKeep::Ask, false);
    let (id, error) = app.keep();
    assert_eq!(error, None);
    assert_eq!(audio(&app.root(), &id), (vec![second], vec![0]));
}

/// A meeting saved between its parts, whose saved copy is then deleted: Keep
/// new transcript only brings no audio, and none is left.
#[test]
fn keep_new_transcript_only_leaves_no_audio_of_either_part() {
    let app = App::unsaved_first_part();
    app.start(Some(SIBLING), true, true);
    app.stop(AfterSessionKeep::Ask, false);
    let (id, _) = app.keep();
    let copy = app.store.open_meeting(&id).unwrap().content;
    let third = app.start_from(Some("Marlgate"), true, true, Some((id.clone(), copy)));
    assert!(third > 0);
    assert_eq!(audio_files(&app.data.0), 3);
    app.store.delete(&id).unwrap();
    assert_eq!(
        app.stop(AfterSessionKeep::Ask, false),
        StopOutcome::ResumedFailed
    );
    assert_eq!(audio_files(&app.data.0), 0);
    let new = app
        .state
        .0
        .lock()
        .unwrap()
        .engine
        .new_transcript_only()
        .unwrap();
    let saved = app.store.keep("New session", new).unwrap();
    assert_eq!(audio(&app.root(), &saved.id), (vec![], vec![]));
}

#[test]
fn dont_save_deletes_every_part_when_the_resumed_meeting_stops() {
    let app = App::unsaved_first_part();
    // The choice changed after the first part stopped, or during this one.
    let second = app.start(Some(SIBLING), true, true);
    assert_eq!(app.stop(AfterSessionKeep::Off, false), StopOutcome::None);
    assert!(live_recordings(&app.root()).is_empty());
    assert!(app.store.read_recovery().is_none());
    assert!(holding(&app.root(), RECOVERED).is_empty());
    // Keeping the text anyway names both parts.
    let (id, _) = app.keep();
    assert_eq!(audio(&app.root(), &id), (vec![], vec![0, second]));

    // With Don't save chosen throughout, the first part went at its Stop.
    let app = App::new();
    app.start(Some(RECOVERED), true, false);
    app.stop(AfterSessionKeep::Off, false);
    assert_eq!(audio_files(&app.root()), 0);
    let second = app.start(Some(SIBLING), true, true);
    app.stop(AfterSessionKeep::Ask, false);
    let (id, _) = app.keep();
    assert_eq!(audio(&app.root(), &id), (vec![second], vec![0]));
}

#[test]
fn a_crash_under_dont_save_leaves_only_what_was_already_waiting() {
    let app = App::unsaved_first_part();
    app.start(Some(SIBLING), true, true);
    let (data, store, offer) = app.relaunch(AfterSessionKeep::Off);
    assert_eq!(audio_files(&data.0), 1);
    let offer = offer.unwrap();
    let saved = save_recovery(&store, offer.clone()).unwrap();
    finish_recovery_offer(&store, &offer, Some(&saved.id));
    assert_eq!(audio(&data.meetings(), &saved.id), (vec![0], vec![]));
}

#[test]
fn a_crash_in_either_part_recovers_every_part_or_discards_every_part() {
    for resumed in [false, true] {
        for checkpointed in [false, true] {
            for keep in [false, true] {
                let mut offsets = vec![0];
                let app = if resumed {
                    let app = App::unsaved_first_part();
                    offsets.push(app.start(Some(SIBLING), true, true));
                    app
                } else {
                    let app = App::new();
                    app.start(Some(RECOVERED), true, false);
                    app
                };
                if checkpointed {
                    app.checkpoint();
                } else if !resumed {
                    continue;
                }
                let (data, store, offer) = app.relaunch(AfterSessionKeep::Ask);
                let offer = offer.unwrap();
                assert_eq!(audio_files(&data.0), offsets.len());
                assert_eq!(live_recordings(&data.meetings()).len(), 1);
                if keep {
                    let saved = save_recovery(&store, offer.clone()).unwrap();
                    finish_recovery_offer(&store, &offer, Some(&saved.id));
                    assert_eq!(audio(&data.meetings(), &saved.id), (offsets, vec![]));
                } else {
                    finish_recovery_offer(&store, &offer, None);
                    assert_eq!(audio_files(&data.0), 0);
                }
                assert!(live_recordings(&data.meetings()).is_empty());
                assert!(store.read_recovery().is_none());
            }
        }
    }
}

#[test]
fn a_recovered_part_that_cannot_play_is_named_and_the_others_still_play() {
    for first in [false, true] {
        let app = App::unsaved_first_part();
        let second = app.start(Some(SIBLING), true, true);
        app.checkpoint();
        let (data, store, offer) = app.relaunch(AfterSessionKeep::Ask);
        let root = data.meetings();
        let damaged = if first {
            live_recordings(&root).pop().unwrap()
        } else {
            later_part(&root)
        };
        fs::remove_file(damaged.join("audio.json")).unwrap();
        let offer = offer.unwrap();
        let saved = save_recovery(&store, offer.clone()).unwrap();
        finish_recovery_offer(&store, &offer, Some(&saved.id));
        let (plays, lost) = if first { (second, 0) } else { (0, second) };
        assert_eq!(audio(&root, &saved.id), (vec![plays], vec![lost]));
        // Audio that can never play is not kept.
        assert_eq!(audio_files(&root), 1);
        assert!(live_recordings(&root).is_empty());
    }
}

/// A recovery queued behind another decision goes through its own Keep and
/// Discard, with a crash possible after either is published.
#[test]
fn a_queued_recovery_keeps_or_discards_every_part_across_a_crash() {
    for (keep, crash) in [(true, false), (true, true), (false, false), (false, true)] {
        let app = App::new();
        // An interrupted Keep is only finished against an existing list.
        let other = keep_meeting(&app.store, DELETED, false);
        app.start(Some(RECOVERED), true, false);
        app.stop(AfterSessionKeep::Ask, false);
        let second = app.start(Some(SIBLING), true, true);
        app.checkpoint();
        let (data, store, offer) = app.relaunch(AfterSessionKeep::Ask);
        let root = data.meetings();
        fs::create_dir_all(root.join("undecided")).unwrap();
        let queued = root.join("undecided").join("ab".repeat(16));
        fs::rename(root.join("recovery.json"), &queued).unwrap();
        let offer = offer.unwrap();
        if crash {
            store.interrupt_linked_for_test(if keep {
                "before standalone index commit"
            } else {
                "after discard"
            });
            let decide = std::panic::AssertUnwindSafe(|| store.decide_copy(&offer, keep));
            assert!(std::panic::catch_unwind(decide).is_err());
        } else {
            store.decide_copy(&offer, keep).unwrap();
        }
        drop(store);
        let store = Store::open(Some(root.clone()), false);
        assert!(store.read_recovery().is_none());
        recording_lifecycle::clean_at_launch(&store, None);
        assert!(live_recordings(&root).is_empty());
        let mut saved = store.list(None).meetings;
        saved.retain(|meeting| meeting.id != other);
        assert_eq!(saved.len(), usize::from(keep));
        if keep {
            assert_eq!(audio(&root, &saved[0].id), (vec![0, second], vec![]));
        } else {
            assert_eq!(audio_files(&root), 0);
        }
    }
}

/// An older undecided recovery makes later checkpoints queue behind it. The
/// first part's must not, or discarding it would delete the whole recording.
#[test]
fn an_older_undecided_recovery_never_gives_the_recording_a_second_owner() {
    for mode in [AfterSessionKeep::Ask, AfterSessionKeep::Off] {
        let data = DataFolder::new("resumed-behind-offer");
        let (store, older_id, older) = linked_fixture(&data);
        let app = App {
            store,
            data,
            ..App::new()
        };
        app.start(Some(DELETED), true, false);
        app.stop(AfterSessionKeep::Ask, false);
        let second = app.start(Some("Marlgate"), true, true);
        if mode == AfterSessionKeep::Ask {
            app.checkpoint();
        }
        let queued = || fs::read_dir(app.root().join("undecided")).map_or(0, |d| d.count());
        assert_eq!(queued(), 1);
        // The older one is answered while the meeting is still running.
        app.store.decide_copy(&older, false).unwrap();
        assert_eq!(queued(), 0);
        assert_eq!(audio_files(&app.root()), 2);
        app.stop(mode, false);
        if mode == AfterSessionKeep::Off {
            assert_eq!(audio_files(&app.root()), 0);
            assert!(!app.root().join("recovery.json").exists());
            continue;
        }
        let (id, _) = app.keep();
        assert_eq!(audio(&app.root(), &id), (vec![0, second], vec![]));
        assert!(app.store.read_recovery().is_none());
        assert!(app.store.audio_parts(&older_id).is_empty());
    }
}

#[test]
fn discarding_one_of_two_copies_leaves_the_recording_to_the_other() {
    let app = App::unsaved_first_part();
    let root = app.root();
    let earlier = root.join("undecided").join("ab".repeat(16));
    let first = app.store.read_recovery().unwrap();
    let checkpoint = fs::read(root.join("recovery.json")).unwrap();
    app.start(Some(SIBLING), true, true);
    app.checkpoint();
    fs::create_dir_all(root.join("undecided")).unwrap();
    fs::write(&earlier, checkpoint).unwrap();
    app.store.decide_copy(&first, false).unwrap();
    assert!(!earlier.exists());
    assert_eq!(audio_files(&root), 2);
}

#[test]
fn a_recovery_file_from_the_earlier_version_still_loads_with_its_audio() {
    let app = App::new();
    app.start(Some(RECOVERED), true, false);
    app.checkpoint();
    let path = app.root().join("recovery.json");
    let written: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    // The format is unchanged: one folder and where it starts, no more.
    let recording = written["recording"].as_object().unwrap();
    assert_eq!(recording.keys().collect::<Vec<_>>(), ["folder", "offsetMs"]);
    let folder = recording["folder"].as_str().unwrap().to_owned();
    fs::write(
        &path,
        serde_json::to_vec(&serde_json::json!({
            "version": 1,
            "title": "Fictional planning",
            "content": {
                "startedAtMs": 1_790_000_000_000_u64,
                "durationMs": 2_000,
                "sources": "both",
                "transcript": [{"atMs": 1_000, "label": "you", "text": "The crates ship."}],
                "notes": "",
                "cues": [],
            },
            "recording": {"folder": folder, "offsetMs": 0},
        }))
        .unwrap(),
    )
    .unwrap();
    let (data, store, offer) = app.relaunch(AfterSessionKeep::Ask);
    let offer = offer.expect("the earlier version's recovery file loads");
    let saved = save_recovery(&store, offer.clone()).unwrap();
    finish_recovery_offer(&store, &offer, Some(&saved.id));
    assert_eq!(audio(&data.meetings(), &saved.id), (vec![0], vec![]));
}

/// A disk that refuses one part's timing file, as a full one does.
#[test]
fn a_full_disk_costs_only_the_part_it_refused_and_a_later_part_can_wait() {
    for first in [false, true] {
        let app = App::unsaved_first_part();
        let second = app.start(Some(SIBLING), true, true);
        app.stop(AfterSessionKeep::Ask, false);
        let root = app.root();
        let blocked = if first {
            live_recordings(&root).pop().unwrap()
        } else {
            later_part(&root)
        };
        fs::create_dir(blocked.join("audio.tmp")).unwrap();
        let (id, error) = app.keep();
        assert_eq!(error, Some("This session’s audio wasn’t saved."));
        assert!(live_recordings(&root).is_empty());
        if first {
            assert_eq!(audio(&root, &id), (vec![second], vec![0]));
            assert_eq!(audio_files(&root), 1);
            continue;
        }
        // The later part stays inside the meeting, and is named until the
        // disk lets it be numbered.
        assert_eq!(audio(&root, &id), (vec![0], vec![second]));
        assert_eq!(audio_files(&root), 2);
        let waiting = root
            .join(&id)
            .join("audio/0")
            .join(format!("part-{second}"));
        fs::remove_dir(waiting.join("audio.tmp")).unwrap();
        assert_eq!(audio(&root, &id), (vec![0, second], vec![]));
        app.store.delete(&id).unwrap();
        assert_eq!(audio_files(&app.data.0), 0);
    }
}

#[cfg(unix)]
#[test]
fn a_failed_delete_is_finished_later_and_nothing_can_keep_it_meanwhile() {
    use std::os::unix::fs::PermissionsExt;
    let app = App::unsaved_first_part();
    app.start(Some(SIBLING), true, true);
    app.stop(AfterSessionKeep::Ask, false);
    let root = app.root();
    let part = later_part(&root);
    fs::set_permissions(&part, fs::Permissions::from_mode(0o500)).unwrap();
    recording_lifecycle::discard_ended_in(&app.recordings, &app.store);
    // The files could not be removed, but no recovery can find them.
    let left = live_recordings(&root).pop().unwrap();
    assert!(left
        .file_name()
        .unwrap()
        .to_str()
        .unwrap()
        .starts_with("deleted-"));
    let offer = app.store.read_recovery().unwrap();
    let audio = offer.recording.clone().unwrap();
    assert!(!app.store.recording_dir(&audio.folder).unwrap().exists());

    let part = left.join(part.file_name().unwrap());
    fs::set_permissions(&part, fs::Permissions::from_mode(0o700)).unwrap();
    app.start(Some("Marlgate"), false, false);
    // Even an undecided recovery, which holds back other cleanup, does not
    // hold this back.
    fs::create_dir_all(root.join("undecided")).unwrap();
    fs::write(root.join("undecided").join("ab".repeat(16)), b"{").unwrap();
    recording_lifecycle::clean_at_launch(&app.store, None);
    assert!(live_recordings(&root).is_empty());
}
