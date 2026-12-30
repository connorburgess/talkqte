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
        let kept = resume
            .then(|| {
                let runtime = self.state.0.lock().unwrap();
                kept_to_resume(&runtime.engine, &self.keeping)
            })
            .flatten()
            .and_then(|(id, _)| Some((id.clone(), self.store.open_meeting(&id).ok()?.content)));
        self.start_from(line, record, resume, kept)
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
            recording_lifecycle::carry_in(&self.recordings, &self.store, session, offset);
        }
        let earlier = files(&self.root());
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
            StartOutcome::Started(tee) => {
                tee.send(Track::Microphone, 0, &[0.1_f32; 160]);
                wait_for_new_audio(&self.root(), &earlier);
            }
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

    /// A session, still running, in which these remote speakers are heard.
    fn hear(&self, lines: &[(u32, &str)], resume: bool, kept: Option<(String, Content)>) {
        self.start_from(None, false, resume, kept);
        let mut runtime = self.state.0.lock().unwrap();
        let session = runtime.engine.session();
        for (speaker, word) in lines {
            let segment = Segment {
                end_ms: None,
                id: format!("fictional-{word}"),
                at_ms: 1_000,
                speaker: "Speaker".into(),
                speaker_id: Some(*speaker),
                text: format!("The {word} crates ship on Friday."),
            };
            runtime
                .engine
                .ingest_from(session, LineOrigin::Application, segment)
                .unwrap();
        }
    }

    fn name(&self, speaker: u32, name: &str) {
        let mut runtime = self.state.0.lock().unwrap();
        runtime.engine.rename_speaker(speaker, name).unwrap();
    }

    /// Stops while kept meeting `id` was last written by a newer version.
    fn fail_update(&self, id: &str, mode: AfterSessionKeep) {
        let kept = self.root().join(id).join("meeting.json");
        let good = fs::read_to_string(&kept).unwrap();
        let newer = good.replacen("\"version\": 1", "\"version\": 99", 1);
        assert_ne!(newer, good);
        fs::write(&kept, newer).unwrap();
        assert_eq!(self.stop(mode, false), StopOutcome::ResumedFailed);
        fs::write(&kept, good).unwrap();
        self.checkpoint();
    }

    fn stop(&self, mode: AfterSessionKeep, force_save: bool) -> StopOutcome {
        let outcome = self.stop_as_app(mode, force_save);
        if outcome == StopOutcome::Publish {
            self.checkpoint();
        }
        outcome
    }

    /// Stops, leaving on disk only what the app itself writes.
    fn stop_as_app(&self, mode: AfterSessionKeep, force_save: bool) -> StopOutcome {
        let session = self.finish_recording();
        self.end(session, mode, force_save)
    }

    /// The first half of a Stop: capture is over and the audio files closed.
    fn finish_recording(&self) -> u64 {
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
    }

    /// The second half: the session is saved, asked about or dropped.
    fn end(&self, session: u64, mode: AfterSessionKeep, force_save: bool) -> StopOutcome {
        handle_live_session_ended(
            &self.store,
            mode,
            &self.state,
            &self.keeping,
            &self.notes,
            &self.recordings,
            session,
            force_save,
        )
    }

    /// The recovery file as the app writes it, from this test's recording.
    fn checkpoint(&self) {
        self.try_checkpoint().unwrap();
    }

    fn try_checkpoint(&self) -> Result<(), Error> {
        let runtime = self.state.0.lock().unwrap();
        let engine = &runtime.engine;
        let mut copy = recovery_of(engine).unwrap();
        copy.recording = recording_lifecycle::recovered_audio_in(
            &self.recordings,
            engine.session(),
            engine.meeting_offset_ms(),
        );
        self.store.write_recovery(&copy).map(|_| ())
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
            |id, content| {
                recording_lifecycle::attach_in(&self.recordings, &self.store, session, id, content)
            },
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
        let recovery = recovery_at_launch(&store, mode);
        (self.data, store, recovery)
    }
}

/// Launches again, leaving any offer unanswered.
fn launch(root: &Path, mode: AfterSessionKeep) -> (Store, Option<Recovery>) {
    let store = Store::open(Some(root.into()), false);
    let recovery = recovery_at_launch(&store, mode);
    (store, recovery)
}

const MODES: [AfterSessionKeep; 3] = [
    AfterSessionKeep::Ask,
    AfterSessionKeep::Auto,
    AfterSessionKeep::Off,
];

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

/// Where the parts start that wait, as a later launch reads them.
fn waiting(root: &Path, id: &str) -> Vec<u64> {
    Store::open(Some(root.into()), false).waiting_audio(id)
}

/// The recorder creates a part's file on its own thread, so a test that
/// counts files, or removes folders, must not run ahead of it.
fn wait_for_new_audio(root: &Path, earlier: &BTreeMap<PathBuf, Vec<u8>>) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    let is_new = |path: &PathBuf| {
        path.extension().is_some_and(|e| e == "aac") && !earlier.contains_key(path)
    };
    while !audio_paths(root).iter().any(is_new) {
        assert!(
            std::time::Instant::now() < deadline,
            "the recorder never created its file"
        );
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

/// Tolerates files the recorder renames meanwhile.
fn audio_paths(root: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in fs::read_dir(root).into_iter().flatten().flatten() {
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            found.extend(audio_paths(&entry.path()));
        } else {
            found.push(entry.path());
        }
    }
    found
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
                let app = App {
                    store,
                    data,
                    ..App::new()
                };
                app.keeping.0.lock().unwrap().recovery = Some(offer);
                let saved = answer(&app, keep).unwrap();
                let (data, store) = (app.data, app.store);
                assert_eq!(saved.is_some(), keep);
                if let Some(saved) = saved {
                    assert_eq!(audio(&data.meetings(), &saved.id), (offsets, vec![]));
                } else {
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
fn a_full_disk_costs_no_part_of_a_resumed_meeting() {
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
        assert_eq!(error, Some(recording_lifecycle::AUDIO_WAITS));
        assert!(live_recordings(&root).is_empty());
        // The refused part, and any after it, stay inside the meeting and
        // wait there until the disk lets them be numbered.
        let (plays, waits, refused) = if first {
            (vec![], vec![0, second], 0)
        } else {
            (vec![0], vec![second], second)
        };
        assert_eq!(audio(&root, &id), (plays, vec![]));
        assert_eq!(waiting(&root, &id), waits);
        assert_eq!(audio_files(&root), 2);
        let waiting = root
            .join(&id)
            .join("audio/0")
            .join(format!("part-{refused}"));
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

/// A kept first part, and a second whose update of it failed at Stop.
/// Returns the kept meeting and where the second part starts.
fn failed_update(mode: AfterSessionKeep) -> (App, String, u64) {
    let app = App::unsaved_first_part();
    let (id, _) = app.keep();
    let copy = app.store.open_meeting(&id).unwrap().content;
    let second = app.start_from(Some(SIBLING), true, true, Some((id.clone(), copy)));
    app.fail_update(&id, mode);
    (app, id, second)
}

#[test]
fn resuming_after_a_failed_update_still_updates_the_kept_meeting() {
    for mode in MODES {
        for line in [Some("Marlgate"), None] {
            let (app, id, second) = failed_update(mode);
            let third = app.start(line, true, true);
            if mode != AfterSessionKeep::Off {
                app.checkpoint();
            }
            assert_eq!(app.stop(mode, false), StopOutcome::Kept);
            let root = app.root();
            let (data, ..) = app.relaunch(mode);
            let (store, offer) = launch(&root, mode);
            assert!(offer.is_none());
            assert_eq!(store.list(None).meetings.len(), 1);
            let lines = store.open_meeting(&id).unwrap().content.transcript.len();
            assert_eq!(lines, 2 + usize::from(line.is_some()));
            assert_eq!(audio(&root, &id), (vec![0, second, third], vec![]));
            assert!(live_recordings(&root).is_empty());
            drop(data);
        }
    }
}

#[test]
fn a_failed_update_waits_across_launches_and_a_crash_in_the_next_part() {
    for mode in MODES {
        for resumed in [false, true] {
            for keep in [false, true] {
                let (app, id, second) = failed_update(mode);
                let mut offsets = vec![0, second];
                if resumed {
                    let third = app.start(Some("Marlgate"), true, true);
                    if mode != AfterSessionKeep::Off {
                        app.checkpoint();
                        offsets.push(third);
                    }
                }
                let root = app.root();
                let (data, ..) = app.relaunch(mode);
                let (store, offer) = launch(&root, mode);
                let offer = offer.unwrap();
                assert_eq!(offer.kept_id.as_deref(), Some(id.as_str()));
                store.decide_copy(&offer, keep).unwrap();
                offsets.truncate(if keep { offsets.len() } else { 1 });
                assert_eq!(audio(&root, &id), (offsets.clone(), vec![]));
                let (store, offer) = launch(&root, mode);
                assert!(offer.is_none());
                let lines = store.open_meeting(&id).unwrap().content.transcript.len();
                assert_eq!(lines, offsets.len());
                assert!(live_recordings(&root).is_empty());
                drop(data);
            }
        }
    }
}

#[test]
fn a_session_without_a_kept_meeting_never_takes_over_a_recovery_that_names_one() {
    for mode in MODES {
        let (app, id, _) = failed_update(mode);
        {
            let mut runtime = app.state.0.lock().unwrap();
            let mut point = runtime.engine.resume_point(None, false).unwrap();
            point.kept_id = None;
            let mut engine = crate::carry_over(&runtime.engine, Engine::live());
            engine.start().unwrap();
            engine.continue_meeting(point);
            app.store.begin_capture(&engine);
            runtime.engine = engine;
        }
        app.checkpoint();
        app.store.clear_recovery();
        let root = app.root();
        let (data, _, offer) = app.relaunch(mode);
        let offer = offer.expect("the kept meeting's update still waits");
        assert_eq!(offer.kept_id, Some(id));
        assert!(!holding(&root, SIBLING).is_empty());
        drop(data);
    }
}

#[test]
fn a_crash_between_saving_the_text_and_moving_the_audio_is_finished_at_launch() {
    for mode in MODES {
        for update in [false, true] {
            // Saved, but neither its audio moved nor its checkpoint cleared.
            let (app, id, offsets) = if update {
                let (app, id, second) = failed_update(mode);
                let content = app.state.0.lock().unwrap().engine.keepable_meeting(false);
                app.store.update(&id, content.unwrap()).unwrap();
                (app, id, vec![0, second])
            } else {
                let app = App::unsaved_first_part();
                let second = app.start(Some(SIBLING), true, true);
                app.stop(AfterSessionKeep::Ask, false);
                let content = app.state.0.lock().unwrap().engine.keepable_meeting(false);
                let id = app.store.keep("Fictional", content.unwrap()).unwrap().id;
                (app, id, vec![0, second])
            };
            let root = app.root();
            let (data, store, offer) = app.relaunch(mode);
            // Nothing is left to discard, or to keep a second time.
            assert!(offer.is_none());
            assert_eq!(store.list(None).meetings.len(), 1);
            assert_eq!(audio(&root, &id), (offsets.clone(), vec![]));
            let (_, offer) = launch(&root, mode);
            assert!(offer.is_none());
            assert_eq!(audio(&root, &id), (offsets, vec![]));
            assert!(live_recordings(&root).is_empty());
            drop(data);
        }
    }
}

/// The same crash, with the copy queued behind an older offer since.
#[test]
fn a_queued_copy_of_a_saved_meeting_is_finished_too_and_an_unsaved_one_still_waits() {
    for saved in [false, true] {
        let app = App::unsaved_first_part();
        let second = app.start(Some(SIBLING), true, true);
        app.stop(AfterSessionKeep::Ask, false);
        let content = app.state.0.lock().unwrap().engine.keepable_meeting(false);
        let mut content = content.unwrap();
        if !saved {
            // A saved meeting that holds only part of what the copy holds.
            content.recording_ids.truncate(1);
        }
        let root = app.root();
        app.store.begin_capture(&Engine::live());
        let id = app.store.keep("Fictional", content).unwrap().id;
        fs::create_dir_all(root.join("undecided")).unwrap();
        let queued = root.join("undecided").join("ab".repeat(16));
        fs::rename(root.join("recovery.json"), &queued).unwrap();
        let (data, _, offer) = app.relaunch(AfterSessionKeep::Ask);
        assert_eq!(offer.is_none(), saved);
        assert_eq!(queued.exists(), !saved);
        let expected = if saved { vec![0, second] } else { vec![] };
        assert_eq!(audio(&root, &id), (expected, vec![]));
        assert_eq!(audio_files(&root), 2);
        drop(data);
    }
}

#[test]
fn a_queued_recovery_with_a_damaged_first_part_keeps_the_text_and_the_other_parts() {
    for linked in [false, true] {
        for resumed in [false, true] {
            for (damage, crash) in [
                (0, None),
                (1, None),
                (2, None),
                (0, Some(())),
                (2, Some(())),
            ] {
                let (app, first, before) = if linked {
                    let (app, _, second) = failed_update(AfterSessionKeep::Ask);
                    (app, second, vec![0])
                } else {
                    let app = App::new();
                    keep_meeting(&app.store, DELETED, false);
                    app.start(Some(RECOVERED), true, false);
                    app.stop(AfterSessionKeep::Ask, false);
                    (app, 0, vec![])
                };
                let mut plays = before;
                if resumed {
                    plays.push(app.start(Some("Marlgate"), true, true));
                    app.checkpoint();
                }
                let root = app.root();
                let (data, store, offer) = app.relaunch(AfterSessionKeep::Ask);
                let offer = offer.unwrap();
                if !linked {
                    fs::create_dir_all(root.join("undecided")).unwrap();
                    let queued = root.join("undecided").join("ab".repeat(16));
                    fs::rename(root.join("recovery.json"), queued).unwrap();
                }
                let dir = live_recordings(&root).pop().unwrap();
                match damage {
                    0 => fs::remove_file(dir.join("audio.json")).unwrap(),
                    1 => fs::write(dir.join("audio.json"), b"{\"version\":1,").unwrap(),
                    // The whole recording is gone.
                    _ => fs::remove_dir_all(&dir).unwrap(),
                }
                if damage == 2 {
                    plays.truncate(usize::from(linked));
                }
                let before = store.list(None).meetings.len();
                if crash.is_some() {
                    store.interrupt_linked_for_test(if linked {
                        "after attachment"
                    } else {
                        "before standalone index commit"
                    });
                    let decide = std::panic::AssertUnwindSafe(|| store.decide_copy(&offer, true));
                    assert!(std::panic::catch_unwind(decide).is_err());
                    let (store, offer) = launch(&root, AfterSessionKeep::Ask);
                    if let Some(offer) = offer {
                        store.decide_copy(&offer, true).unwrap();
                    }
                } else {
                    store.decide_copy(&offer, true).unwrap();
                }
                let (store, offer) = launch(&root, AfterSessionKeep::Ask);
                assert!(offer.is_none());
                assert_eq!(
                    store.list(None).meetings.len(),
                    before + usize::from(!linked)
                );
                let saved = store.list(None).meetings.into_iter().find(|meeting| {
                    let content = store.open_meeting(&meeting.id).unwrap().content;
                    content.recording_ids.len() == offer_ids(linked, resumed)
                        && content.transcript[0].text.contains(RECOVERED)
                });
                let saved = saved.expect("the text is saved");
                let (playable, missing) = audio(&root, &saved.id);
                assert_eq!(playable, plays, "{linked} {resumed} {damage} {crash:?}");
                assert_eq!(
                    missing,
                    vec![first],
                    "{linked} {resumed} {damage} {crash:?}"
                );
                assert_eq!(audio_files(&root), plays.len());
                assert!(live_recordings(&root).is_empty());
                drop(data);
            }
        }
    }
}

fn offer_ids(linked: bool, resumed: bool) -> usize {
    1 + usize::from(linked) + usize::from(resumed)
}

#[cfg(unix)]
#[test]
fn a_link_in_place_of_a_recording_or_a_part_is_never_followed() {
    use std::os::unix::fs::symlink;
    for place in ["recording", "part", "recordings", "audio", "kept part"] {
        for decision in ["keep", "keep queued", "discard", "discard queued", "delete"] {
            let app = App::unsaved_first_part();
            let second = app.start(Some(SIBLING), true, true);
            app.stop(AfterSessionKeep::Ask, false);
            let root = app.root();
            let outside = app.data.0.join("fictional-documents");
            fs::create_dir_all(outside.join("part-7")).unwrap();
            fs::create_dir_all(outside.join("photos")).unwrap();
            fs::write(outside.join("letter.txt"), b"fictional").unwrap();
            fs::write(outside.join("part-7/audio.json"), b"fictional").unwrap();
            let dir = live_recordings(&root).pop().unwrap();
            let mut kept = None;
            let link = match place {
                "recording" => dir,
                "part" => dir.join(format!("part-{second}")),
                "recordings" => {
                    fs::create_dir(outside.join(dir.file_name().unwrap())).unwrap();
                    root.join(".recording")
                }
                _ => {
                    let id = app.keep().0;
                    let audio = root.join(&id).join("audio");
                    fs::rename(&audio, app.data.0.join("moved")).unwrap();
                    kept = Some(id);
                    if place == "audio" {
                        fs::create_dir(outside.join("0")).unwrap();
                        fs::rename(outside.join("part-7"), outside.join("0/part-7")).unwrap();
                        audio
                    } else {
                        fs::create_dir(&audio).unwrap();
                        audio.join("0")
                    }
                }
            };
            let _ = fs::remove_dir_all(&link);
            symlink(&outside, &link).unwrap();
            let before = files(&outside);
            let folders = fs::read_dir(&outside).unwrap().count();
            let (data, store, offer) = app.relaunch(AfterSessionKeep::Ask);
            if let Some(id) = kept {
                assert!(store.audio_parts(&id).is_empty());
                store.missing_audio(&id);
                if decision == "delete" {
                    store.delete(&id).unwrap();
                } else {
                    attach_part(&store, &root, &id, 9_000, false);
                }
            } else {
                let offer = offer.unwrap();
                if decision.ends_with("queued") {
                    fs::create_dir_all(root.join("undecided")).unwrap();
                    let queued = root.join("undecided").join("ab".repeat(16));
                    fs::rename(root.join("recovery.json"), queued).unwrap();
                    store
                        .decide_copy(&offer, decision == "keep queued")
                        .unwrap();
                } else if decision == "keep" {
                    let saved = save_recovery(&store, offer.clone()).unwrap();
                    finish_recovery_offer(&store, &offer, Some(&saved.id));
                    store.audio_parts(&saved.id);
                } else if decision == "discard" {
                    finish_recovery_offer(&store, &offer, None);
                } else {
                    store.delete_all().unwrap();
                }
            }
            launch(&root, AfterSessionKeep::Off);
            launch(&root, AfterSessionKeep::Ask);
            assert_eq!(files(&outside), before, "{place}, {decision}");
            assert_eq!(fs::read_dir(&outside).unwrap().count(), folders);
            drop(data);
        }
    }
}

/// Resume lands between the Don't save Stop's check and its deletion.
#[test]
fn a_delayed_dont_save_stop_leaves_the_part_that_has_since_resumed() {
    let app = App::unsaved_first_part();
    let ended = app.state.0.lock().unwrap().engine.session();
    let second = app.start(Some(SIBLING), true, true);
    drop_unsaved_session(&app.store, &app.state, &app.recordings, ended);
    assert_eq!(audio_files(&app.root()), 2);
    app.stop(AfterSessionKeep::Ask, false);
    let (id, _) = app.keep();
    assert_eq!(audio(&app.root(), &id), (vec![0, second], vec![]));
}

/// A first part that is refused at Keep, with a crash at each step after.
#[test]
fn a_crash_while_the_first_part_is_refused_leaves_nothing_unnamed() {
    for damaged in [false, true] {
        let app = App::unsaved_first_part();
        let second = app.start(Some(SIBLING), true, true);
        app.stop(AfterSessionKeep::Ask, false);
        let root = app.root();
        let dir = live_recordings(&root).pop().unwrap();
        if damaged {
            fs::write(dir.join("audio.json"), b"{").unwrap();
        } else {
            fs::create_dir(dir.join("audio.tmp")).unwrap();
        }
        app.store.interrupt_linked_for_test("first part set aside");
        let keep = std::panic::AssertUnwindSafe(|| app.keep());
        assert!(std::panic::catch_unwind(keep).is_err());
        let (data, ..) = app.relaunch(AfterSessionKeep::Ask);
        let (store, offer) = launch(&root, AfterSessionKeep::Ask);
        assert!(offer.is_none());
        let id = store.list(None).meetings[0].id.clone();
        let (playable, missing) = audio(&root, &id);
        let mut all = [playable, missing, waiting(&root, &id)].concat();
        all.sort_unstable();
        assert_eq!(all, [0, second]);
        // Whatever stays on disk plays, waits or is named.
        assert!(damaged == (audio_files(&root) == 1));
        assert!(live_recordings(&root).is_empty());
        drop(data);
    }
}

/// Answers the offer on screen, as the notebook does. Returns what it says.
fn answer(app: &App, keep: bool) -> Result<Option<Summary>, Error> {
    let (offer_id, copy) = {
        let mut keeping = app.keeping.0.lock().unwrap();
        let id = keeping.offer_id;
        (id, keeping.take_offer(id).unwrap())
    };
    let decision = decide_recovery_in(
        &app.store,
        &app.state,
        &app.keeping,
        offer_id,
        &copy,
        keep,
        false,
    );
    let mut keeping = app.keeping.0.lock().unwrap();
    keeping.finish_decision(&app.store, offer_id, copy, decision.is_err());
    decision
}

#[test]
fn a_recovery_of_the_current_meeting_is_never_offered_and_an_answer_to_it_is_refused() {
    for mode in MODES {
        for linked in [false, true] {
            for checkpointed in [false, true] {
                for stopped in [false, true] {
                    // Don't save writes no checkpoint, and an unlinked meeting
                    // is over at its Stop.
                    if mode == AfterSessionKeep::Off && (checkpointed || (stopped && !linked))
                        || mode == AfterSessionKeep::Auto && stopped
                    {
                        continue;
                    }
                    for keep in [false, true] {
                        let app = if linked {
                            failed_update(mode).0
                        } else {
                            App::unsaved_first_part()
                        };
                        let on_screen = app.store.read_recovery();
                        app.start(Some("Marlgate"), true, true);
                        if checkpointed {
                            app.checkpoint();
                        }
                        if stopped && !linked {
                            app.stop(mode, false);
                        }
                        let (root, audio_before) = (app.root(), audio_files(&app.root()));
                        assert_eq!(audio_before, if linked { 3 } else { 2 });
                        assert!(app.store.next_offer().is_none());
                        app.keeping.0.lock().unwrap().recovery = on_screen;
                        let keeping = app.keeping.0.lock().unwrap();
                        assert!(keeping.recovery_offer(&app.store).is_none());
                        drop(keeping);

                        let recovery = fs::read(root.join("recovery.json")).unwrap();
                        let refused = answer(&app, keep).unwrap_err();
                        assert_eq!(refused, Error::CurrentMeeting);
                        assert_eq!(audio_files(&root), audio_before);
                        assert_eq!(fs::read(root.join("recovery.json")).unwrap(), recovery);
                        assert!(!root.join("undecided").exists());
                        assert_eq!(app.store.list(None).meetings.len(), usize::from(linked));
                        assert!(app.keeping.0.lock().unwrap().recovery.is_none());

                        // It is still saved whole, with its own answer.
                        if !stopped || linked {
                            app.stop(mode, true);
                        }
                        if !linked && mode == AfterSessionKeep::Ask && stopped {
                            app.keep();
                        }
                        let meetings = app.store.list(None).meetings;
                        assert_eq!(meetings.len(), 1);
                        let (plays, missing) = audio(&root, &meetings[0].id);
                        assert_eq!((plays.len(), missing), (audio_before, vec![]));
                    }
                }
            }
        }
    }
}

#[test]
fn an_older_offer_is_still_answered_while_a_later_meeting_is_resumed() {
    for keep in [false, true] {
        let app = App::unsaved_first_part();
        let (data, store, offer) = app.relaunch(AfterSessionKeep::Ask);
        let app = App {
            store,
            data,
            ..App::new()
        };
        app.keeping.0.lock().unwrap().recovery = offer;
        app.start(Some("Fernhollow"), true, false);
        app.stop(AfterSessionKeep::Ask, false);
        app.start(Some("Marlgate"), true, true);
        assert_eq!(answer(&app, keep).unwrap().is_some(), keep);
        // Nothing of the running meeting follows it.
        assert!(app.store.next_offer().is_none());
        app.stop(AfterSessionKeep::Ask, false);
        let (id, error) = app.keep();
        assert_eq!(error, None);
        assert_eq!(audio(&app.root(), &id).0.len(), 2);
        let meetings = app.store.list(None).meetings.len();
        assert_eq!(meetings, 1 + usize::from(keep));
        assert_eq!(audio_files(&app.root()), 2 + usize::from(keep));
    }
}

/// Saved, then a crash before its audio moved. Returns the meeting and where
/// its parts start.
fn crashed_after_text(resumed: bool) -> (App, String, Vec<u64>) {
    let app = App::unsaved_first_part();
    let mut at = vec![0];
    if resumed {
        at.push(app.start(Some(SIBLING), true, true));
        app.stop(AfterSessionKeep::Ask, false);
    }
    let content = app.state.0.lock().unwrap().engine.keepable_meeting(false);
    let id = app.store.keep("Fictional", content.unwrap()).unwrap().id;
    (app, id, at)
}

/// The folder a full disk refuses to write to: `audio.tmp` in the way.
fn blocked(dir: &Path) -> Option<PathBuf> {
    fs::read_dir(dir).unwrap().flatten().find_map(|entry| {
        let path = entry.path();
        if !path.is_dir() {
            return None;
        }
        if path.file_name().is_some_and(|name| name == "audio.tmp") {
            return Some(path);
        }
        blocked(&path)
    })
}

#[test]
fn a_disk_that_refuses_the_move_at_launch_costs_no_audio() {
    for mode in MODES {
        for resumed in [false, true] {
            for (another, delete) in [(false, false), (true, false), (true, true), (false, true)] {
                let (app, id, at) = crashed_after_text(resumed);
                let root = app.root();
                let dir = live_recordings(&root).pop().unwrap();
                fs::create_dir(dir.join("audio.tmp")).unwrap();
                let (data, store, offer) = app.relaunch(mode);
                // Not offered: it is saved, and an answer could only harm it.
                assert!(offer.is_none());
                assert_eq!(audio_files(&root), at.len());
                let app = App {
                    store,
                    data,
                    ..App::new()
                };
                if let Some(copy) = app.store.read_recovery() {
                    for keep in [false, true] {
                        app.keeping.0.lock().unwrap().recovery = Some(copy.clone());
                        assert_eq!(answer(&app, keep).unwrap_err(), Error::AlreadySaved);
                    }
                    assert_eq!(audio_files(&root), at.len());
                }
                if another {
                    // Its checkpoint, or its Stop under Don't save, does not
                    // cost the saved meeting its waiting audio either.
                    app.start(Some("Fernhollow"), false, false);
                    if mode != AfterSessionKeep::Off {
                        app.checkpoint();
                    }
                    app.stop(mode, false);
                    if mode == AfterSessionKeep::Ask {
                        app.keep();
                    }
                }
                if delete {
                    app.store.delete(&id).unwrap();
                    assert_eq!(audio_files(&app.data.0), 0);
                    continue;
                }
                let (data, _, offer) = app.relaunch(mode);
                assert!(offer.is_none());
                assert_eq!(audio_files(&root), at.len());
                fs::remove_dir(blocked(&root).unwrap()).unwrap();
                for _ in 0..2 {
                    let (_, offer) = launch(&root, mode);
                    assert!(offer.is_none());
                    assert_eq!(audio(&root, &id), (at.clone(), vec![]));
                }
                assert!(live_recordings(&root).is_empty());
                assert!(!root.join("recovery.json").exists());
                assert!(!root.join("undecided").exists());
                drop(data);
            }
        }
    }
}

#[test]
fn audio_known_to_be_unusable_at_launch_is_dropped_and_named() {
    for gone in [false, true] {
        let (app, id, _) = crashed_after_text(false);
        let root = app.root();
        let dir = live_recordings(&root).pop().unwrap();
        if gone {
            fs::remove_dir_all(&dir).unwrap();
        } else {
            fs::write(dir.join("audio.json"), b"{").unwrap();
        }
        let (data, _, offer) = app.relaunch(AfterSessionKeep::Ask);
        assert!(offer.is_none());
        assert_eq!(audio(&root, &id), (vec![], vec![0]));
        assert_eq!(audio_files(&root), 0);
        assert!(!root.join("recovery.json").exists());
        drop(data);
    }
}

#[test]
fn the_audio_of_a_deleted_meeting_never_joins_a_duplicate_at_launch() {
    let (app, id, _) = crashed_after_text(true);
    let root = app.root();
    let content = app.store.open_meeting(&id).unwrap().content;
    let duplicate = app.store.keep("Fictional copy", content).unwrap().id;
    let copy = fs::read(root.join("recovery.json")).unwrap();
    let folder = live_recordings(&root).pop().unwrap();
    let saved = files(&folder);
    app.store.delete(&id).unwrap();
    // As if the crash came before the copy and its audio were removed.
    for (path, bytes) in saved {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }
    fs::write(root.join("recovery.json"), copy).unwrap();
    assert_eq!(audio_files(&root), 2);
    let (data, _, offer) = app.relaunch(AfterSessionKeep::Ask);
    assert!(offer.is_none());
    let (_, offer) = launch(&root, AfterSessionKeep::Ask);
    assert!(offer.is_none());
    assert_eq!(audio(&root, &duplicate), (vec![], vec![]));
    assert_eq!(audio_files(&root), 0);
    drop(data);
}

#[test]
fn speakers_named_in_meetings_after_a_failed_update_keep_their_names() {
    for mode in MODES {
        // The saved copy may be unreadable for a moment when Resume looks.
        for readable in [true, false] {
            let app = App::new();
            app.hear(&[(0, RECOVERED), (1, "Wexford")], false, None);
            app.name(0, "Old name");
            app.stop(AfterSessionKeep::Ask, false);
            let (id, _) = app.keep();
            let kept = app.store.open_meeting(&id).unwrap().content;
            app.hear(&[(0, SIBLING)], true, Some((id.clone(), kept)));
            app.name(0, "Fictional Bo");
            app.fail_update(&id, mode);

            app.store.rename_speaker(&id, 0, "Fictional Ada").unwrap();
            app.store.merge_speaker(&id, 1, 0).unwrap();
            let edited = app.store.open_meeting(&id).unwrap().content;
            if readable {
                app.start(Some("Marlgate"), true, true);
                let runtime = app.state.0.lock().unwrap();
                let so_far = runtime.engine.meeting_so_far(false).unwrap();
                assert_eq!(so_far.speaker_names[&0], "Fictional Ada");
            } else {
                app.start_from(Some("Marlgate"), true, true, None);
            }
            // Also while the resumed part runs.
            app.store
                .rename_speaker(&id, 0, "Fictional Ada B.")
                .unwrap();
            assert_eq!(app.stop(mode, false), StopOutcome::Kept);
            let saved = app.store.open_meeting(&id).unwrap().content;
            assert_eq!(saved.speaker_names[&0], "Fictional Ada B.");
            assert_eq!(saved.speaker_names[&2], "Fictional Bo");
            assert_eq!(saved.speaker_merges, edited.speaker_merges);
            assert_eq!(saved.transcript.len(), 4);
        }
    }
}

#[path = "waiting_offers_tests.rs"]
mod waiting_offers_tests;

#[path = "refused_move_tests.rs"]
mod refused_move_tests;
