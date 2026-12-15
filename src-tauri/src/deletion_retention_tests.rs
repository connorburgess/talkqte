//! Deletion and retention completeness (ROADMAP P3): for each way a person
//! removes a meeting's data, nothing of that meeting is left anywhere in the
//! app's data folder or in the session's memory, and nothing outside it is
//! touched. Every test builds a fictional data folder in a temporary
//! directory, shaped like the app's own: `settings.json`,
//! `prepared-meetings.json`, an integration file, and `meetings/` with kept
//! meetings, their audio, the recovery file and live recording folders.
//! Each fictional meeting carries a unique marker word so a leftover copy
//! is found in any file, whatever its format.
use super::*;
use crate::{
    audio_recording::{Encoder, OpenEncoder, Track},
    context::{ContextItem, Provider},
    engine::{Engine, LineOrigin, Segment, SessionSources},
    meeting_history::RecoveredAudio,
    recording_lifecycle::{self, StartOutcome},
    Runtime,
};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
};

static COUNTER: AtomicU64 = AtomicU64::new(0);

/// Markers for the fictional meetings; each appears only in its own data.
const DELETED: &str = "Quillfeather";
const SIBLING: &str = "Basaltgrove";
const RECOVERED: &str = "Lanternmoss";

struct DataFolder(PathBuf);

impl DataFolder {
    fn new(name: &str) -> Self {
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "talkqte-fictional-deletion-{name}-{}-{n}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        // Files outside the meetings folder that no meeting deletion may
        // change: preferences and an integration's connection record.
        fs::write(
            path.join("settings.json"),
            br#"{"version":1,"userName":"Fictional Person","recordAudio":true}"#,
        )
        .unwrap();
        let integration = path.join("integrations").join("fireflies");
        fs::create_dir_all(&integration).unwrap();
        fs::write(
            integration.join("connection.json"),
            br#"{"version":1,"account":"fictional-account","keySaved":true}"#,
        )
        .unwrap();
        Self(path)
    }

    fn meetings(&self) -> PathBuf {
        self.0.join(crate::meeting_history::DIR)
    }

    fn prepared_path(&self) -> PathBuf {
        self.0.join("prepared-meetings.json")
    }
}

impl Drop for DataFolder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct SyntheticEncoder(File);

impl Encoder for SyntheticEncoder {
    fn write(&mut self, samples: &[f32]) -> Result<(), String> {
        self.0
            .write_all(&vec![0u8; samples.len() * 2])
            .map_err(|e| e.to_string())
    }

    fn finish(mut self: Box<Self>) -> Result<(), String> {
        self.0.flush().map_err(|e| e.to_string())
    }
}

fn synthetic_encoder() -> OpenEncoder {
    Arc::new(|path: &Path| {
        let file = File::create(path).map_err(|e| e.to_string())?;
        Ok(Box::new(SyntheticEncoder(file)) as Box<dyn Encoder>)
    })
}

/// An ended fictional live session whose title and line carry `marker`,
/// with a finished local recording in `recordings` when `record` is set.
fn ended_session(
    store: &Store,
    recordings: &Mutex<recording_lifecycle::State>,
    marker: &str,
    record: bool,
) -> (Engine, u64) {
    let mut engine = Engine::live();
    engine.set_record_audio(record);
    engine.start().unwrap();
    engine.set_sources(SessionSources::system_audio());
    engine.set_meeting_title(Some(format!("{marker} planning")));
    engine.advance(2_000);
    let session = engine.session();
    if record {
        let StartOutcome::Started(tee) = recording_lifecycle::start_in(
            recordings,
            store,
            session,
            true,
            false,
            Some(synthetic_encoder()),
            |_| {},
        ) else {
            panic!("a fictional recording should start");
        };
        tee.send(Track::Microphone, 0, &[0.1_f32; 160]);
    }
    engine
        .ingest_from(
            session,
            LineOrigin::Microphone,
            Segment {
                end_ms: None,
                id: format!("fictional-{marker}"),
                at_ms: 1_000,
                speaker: "You".into(),
                speaker_id: None,
                text: format!("The {marker} crates ship on Friday."),
            },
        )
        .unwrap();
    if record {
        assert!(recording_lifecycle::finish_in(recordings, session, 0));
    }
    engine.end();
    (engine, session)
}

/// Keeps a fictional meeting carrying `marker`, with its audio when
/// `record` is set. Returns its ID.
fn keep_meeting(store: &Store, marker: &str, record: bool) -> String {
    let recordings = Mutex::new(recording_lifecycle::State::default());
    let (engine, session) = ended_session(store, &recordings, marker, record);
    let content = engine.keepable_meeting(false).unwrap();
    let id = store
        .keep(&format!("{marker} planning"), content)
        .unwrap()
        .id;
    recording_lifecycle::attach_in(&recordings, store, session, &id);
    assert_eq!(store.audio_parts(&id).len(), usize::from(record));
    id
}

/// A recovery file left by a crash mid-session, with its recording folder,
/// carrying `marker`; `kept_id` when the crashed session continued a kept
/// meeting.
fn crashed_session(store: &Store, marker: &str, kept_id: Option<&str>) -> Recovery {
    let recordings = Mutex::new(recording_lifecycle::State::default());
    let (engine, _) = ended_session(store, &recordings, marker, true);
    let folder = recordings
        .lock()
        .unwrap()
        .ended_folder_for_test()
        .expect("the crashed session's recording folder");
    let recovery = Recovery {
        title: Some(format!("{marker} planning")),
        kept_id: kept_id.map(str::to_string),
        content: engine.keepable_meeting(false).unwrap(),
        recording: Some(RecoveredAudio {
            folder,
            offset_ms: 0,
        }),
    };
    store.write_recovery(&recovery).unwrap();
    recovery
}

fn item(provider: Provider, id: &str, marker: &str) -> ContextItem {
    ContextItem {
        provider,
        source_id: id.into(),
        title: format!("{marker} planning"),
        source_date: "2026-11-02".into(),
        excerpt: format!("Notes on the {marker} crates."),
        original_chars: None,
        revision: 1,
    }
}

/// Every file under `root`, with its bytes.
fn files(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut found = BTreeMap::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else {
                found.insert(path.clone(), fs::read(&path).unwrap());
            }
        }
    }
    found
}

/// Files under `root` holding `marker` in their bytes or path.
fn holding(root: &Path, marker: &str) -> Vec<PathBuf> {
    files(root)
        .into_iter()
        .filter(|(path, bytes)| {
            path.to_string_lossy().contains(marker)
                || bytes.windows(marker.len()).any(|w| w == marker.as_bytes())
        })
        .map(|(path, _)| path)
        .collect()
}

/// Directories under `root/.recording`, the live and unkept recordings.
fn live_recordings(meetings: &Path) -> Vec<PathBuf> {
    fs::read_dir(meetings.join(".recording"))
        .map(|entries| entries.flatten().map(|e| e.path()).collect())
        .unwrap_or_default()
}

fn state_with(runtime: Runtime) -> AppState {
    AppState(Mutex::new(runtime))
}

#[test]
fn deleting_a_kept_meeting_leaves_nothing_of_it_and_touches_nothing_else() {
    let data = DataFolder::new("delete-one");
    let store = Store::open(Some(data.meetings()), false);
    let prepared = crate::prepared_meetings::Store::open(Some(data.prepared_path()));
    prepared
        .put(
            "fictional-key",
            crate::prepared_meetings::Entry {
                notes: "Bring the fictional seed list.".into(),
                focus: vec!["Seed order".into()],
                session_mode: None,
                end_epoch_s: crate::prepared_meetings::now_s() + 3_600,
                description: None,
            },
            crate::prepared_meetings::now_s(),
        )
        .unwrap();
    let deleted = keep_meeting(&store, DELETED, true);
    let sibling = keep_meeting(&store, SIBLING, true);

    // The deleted meeting was chosen by hand as prior context (not
    // auto-selected), and the sibling was auto-selected.
    let mut runtime = Runtime::default();
    runtime.merge_imported_notes(
        Provider::History,
        std::slice::from_ref(&deleted),
        vec![item(Provider::History, &deleted, DELETED)],
    );
    runtime.apply_auto_prior_context(Some(vec![item(Provider::History, &sibling, SIBLING)]));
    let state = state_with(runtime);
    let keeping = Keeping::default();

    let own_folder = data.meetings().join(&deleted);
    let index = data.meetings().join("index.json");
    let outside: BTreeMap<_, _> = files(&data.0)
        .into_iter()
        .filter(|(path, _)| !path.starts_with(&own_folder) && path != &index)
        .collect();
    assert!(!holding(&data.0, DELETED).is_empty());

    store.delete(&deleted).unwrap();
    forget_deleted_meeting_in(&store, &keeping, &state, &deleted);
    let changed = state.0.lock().unwrap().forget_deleted_meeting(&deleted);
    assert!(
        changed.is_some(),
        "a chosen kept meeting leaves Prior context"
    );

    assert!(!own_folder.exists());
    assert_eq!(holding(&data.0, DELETED), Vec::<PathBuf>::new());
    assert!(!fs::read_to_string(&index).unwrap().contains(&deleted));
    let after = files(&data.0);
    for (path, bytes) in &outside {
        assert_eq!(after.get(path), Some(bytes), "{} changed", path.display());
    }
    assert_eq!(
        after.len(),
        outside.len() + 3,
        "only the index, deletion record and empty marker changed"
    );
    assert_eq!(
        fs::metadata(data.0.join("meetings.deletions/recorded"))
            .unwrap()
            .len(),
        0
    );
    assert!(store.open_meeting(&deleted).is_err());
    let listed: Vec<_> = store
        .list(None)
        .meetings
        .into_iter()
        .map(|m| m.id)
        .collect();
    assert_eq!(listed, vec![sibling.clone()]);
    assert_eq!(store.audio_parts(&sibling).len(), 1);

    let runtime = state.0.lock().unwrap();
    let context: Vec<_> = runtime
        .context
        .items()
        .iter()
        .map(|i| i.source_id.as_str())
        .collect();
    assert_eq!(context, vec![sibling.as_str()]);
    assert!(!runtime.auto_context_ids.contains(&deleted));
    assert!(!runtime.dismissed_auto_context_ids.contains(&deleted));
    assert!(runtime.auto_context_ids.contains(&sibling));
}

#[test]
fn deleting_a_meeting_drops_a_recovered_transcript_that_continues_it() {
    let data = DataFolder::new("delete-continued");
    let store = Store::open(Some(data.meetings()), false);
    let deleted = keep_meeting(&store, DELETED, false);
    let sibling = keep_meeting(&store, SIBLING, false);
    // A resumed session continuing the deleted meeting crashed: its
    // recovery file holds that meeting's transcript so far, offered at the
    // next launch exactly as manage() reads it.
    crashed_session(&store, DELETED, Some(&deleted));
    let keeping = Keeping::default();
    keeping.0.lock().unwrap().recovery = store.read_recovery();
    let state = state_with(Runtime::default());

    store.delete(&deleted).unwrap();
    forget_deleted_meeting_in(&store, &keeping, &state, &deleted);

    assert!(keeping.0.lock().unwrap().recovery.is_none());
    assert!(store.read_recovery().is_none());
    assert!(!data.meetings().join("recovery.json").exists());
    assert_eq!(live_recordings(&data.meetings()), Vec::<PathBuf>::new());
    assert_eq!(holding(&data.0, DELETED), Vec::<PathBuf>::new());
    assert_eq!(store.list(None).meetings.len(), 1);
    assert!(store.open_meeting(&sibling).is_ok());
}

#[test]
fn deleting_a_meeting_keeps_a_recovered_transcript_of_another_meeting() {
    let data = DataFolder::new("delete-other-offer");
    let store = Store::open(Some(data.meetings()), false);
    let deleted = keep_meeting(&store, DELETED, false);
    let sibling = keep_meeting(&store, SIBLING, false);
    for continues in [None, Some(sibling.as_str())] {
        crashed_session(&store, RECOVERED, continues);
        let keeping = Keeping::default();
        keeping.0.lock().unwrap().recovery = store.read_recovery();
        let before = files(&data.meetings().join(".recording"));
        let recovery_file = fs::read(data.meetings().join("recovery.json")).unwrap();

        forget_deleted_meeting_in(&store, &keeping, &state_with(Runtime::default()), &deleted);

        let offer = keeping.0.lock().unwrap().recovery.clone();
        assert_eq!(offer.unwrap().kept_id.as_deref(), continues);
        assert_eq!(
            fs::read(data.meetings().join("recovery.json")).unwrap(),
            recovery_file
        );
        assert_eq!(files(&data.meetings().join(".recording")), before);
    }
}

#[test]
fn a_live_sessions_recovery_file_survives_deleting_the_meeting_an_old_offer_continued() {
    let data = DataFolder::new("delete-while-live");
    let store = Store::open(Some(data.meetings()), false);
    let deleted = keep_meeting(&store, DELETED, false);
    let offer = crashed_session(&store, DELETED, Some(&deleted));
    let keeping = Keeping::default();
    keeping.0.lock().unwrap().recovery = Some(offer.clone());
    // A new live session has since started and writes its own recovery
    // file; deleting the old offer's meeting must not remove that file.
    let mut engine = Engine::live();
    engine.start().unwrap();
    let state = state_with(Runtime {
        engine,
        ..Runtime::default()
    });
    assert!(state.0.lock().unwrap().live_session_running());
    let live = Recovery {
        title: Some(format!("{RECOVERED} planning")),
        kept_id: None,
        content: offer.content.clone(),
        recording: None,
    };
    store.write_recovery(&live).unwrap();

    store.delete(&deleted).unwrap();
    forget_deleted_meeting_in(&store, &keeping, &state, &deleted);

    assert!(keeping.0.lock().unwrap().recovery.is_none());
    assert!(data.meetings().join("recovery.json").is_file());
    assert_eq!(live_recordings(&data.meetings()), Vec::<PathBuf>::new());
}

#[test]
fn delete_all_meetings_leaves_no_meeting_offer_preparation_or_prior_context_and_keeps_the_rest() {
    let data = DataFolder::new("delete-all");
    let store = Store::open(Some(data.meetings()), false);
    let prepared = crate::prepared_meetings::Store::open(Some(data.prepared_path()));
    prepared
        .put(
            "fictional-key",
            crate::prepared_meetings::Entry {
                notes: format!("Bring the {DELETED} seed list."),
                focus: vec![],
                session_mode: None,
                end_epoch_s: crate::prepared_meetings::now_s() + 3_600,
                description: None,
            },
            crate::prepared_meetings::now_s(),
        )
        .unwrap();
    let first = keep_meeting(&store, DELETED, true);
    let second = keep_meeting(&store, SIBLING, false);
    crashed_session(&store, RECOVERED, None);
    let keeping = Keeping::default();
    keeping.0.lock().unwrap().recovery = store.read_recovery();

    let mut runtime = Runtime::default();
    runtime.merge_imported_notes(
        Provider::History,
        std::slice::from_ref(&first),
        vec![item(Provider::History, &first, DELETED)],
    );
    runtime.apply_auto_prior_context(Some(vec![item(Provider::History, &second, SIBLING)]));
    runtime.merge_imported_notes(
        Provider::File,
        &["fictional-file".into()],
        vec![item(Provider::File, "fictional-file", "Imported")],
    );
    let settings = fs::read(data.0.join("settings.json")).unwrap();
    let integrations = files(&data.0.join("integrations"));

    assert_eq!(store.delete_all().unwrap(), 2);
    forget_all_meetings_in(&keeping, Some(&prepared));
    let changed = state_with(runtime);
    let mut runtime = changed.0.lock().unwrap();
    assert!(runtime.forget_all_kept_meetings().is_some());

    for marker in [DELETED, SIBLING, RECOVERED] {
        assert_eq!(holding(&data.0, marker), Vec::<PathBuf>::new(), "{marker}");
    }
    assert!(!data.meetings().exists());
    assert!(!data.prepared_path().exists());
    assert!(keeping.0.lock().unwrap().recovery.is_none());
    assert!(keeping.0.lock().unwrap().kept.is_none());
    assert_eq!(fs::read(data.0.join("settings.json")).unwrap(), settings);
    assert_eq!(files(&data.0.join("integrations")), integrations);
    let left: Vec<_> = runtime
        .context
        .items()
        .iter()
        .map(|i| (i.provider, i.source_id.as_str()))
        .collect();
    assert_eq!(left, vec![(Provider::File, "fictional-file")]);
    assert!(runtime.auto_context_ids.is_empty());
    assert!(runtime.dismissed_auto_context_ids.is_empty());
}

#[test]
fn deleting_meetings_waits_for_a_live_session_to_stop_and_leaves_its_recording() {
    let data = DataFolder::new("refuse-while-live");
    let store = Store::open(Some(data.meetings()), false);
    let kept = keep_meeting(&store, DELETED, true);
    let sibling = keep_meeting(&store, SIBLING, false);

    // A live session is running and recording beside the kept meetings.
    let mut runtime = Runtime::default();
    let ticket = runtime.begin_live_start().unwrap();
    let (ticket, ()) = ticket.load(|| Ok(())).unwrap();
    let session = runtime.install_live_start(&ticket).unwrap();
    drop(ticket);
    let recordings = Mutex::new(recording_lifecycle::State::default());
    let StartOutcome::Started(tee) = recording_lifecycle::start_in(
        &recordings,
        &store,
        session,
        true,
        false,
        Some(synthetic_encoder()),
        |_| {},
    ) else {
        panic!("a fictional live recording should start");
    };
    tee.send(Track::Microphone, 0, &[0.1_f32; 160]);
    let recording = live_recordings(&data.meetings());
    assert_eq!(recording.len(), 1, "the live session records");
    let state = state_with(runtime);
    let kept_files = files(&data.meetings().join(&kept));
    let index = fs::read(data.meetings().join("index.json")).unwrap();

    let refused = |state: &AppState| {
        assert_eq!(
            delete_meeting_in(&store, state, &kept).err().as_deref(),
            Some(DELETE_WHILE_LIVE)
        );
        assert_eq!(
            delete_all_in(&store, state).err().as_deref(),
            Some(DELETE_WHILE_LIVE)
        );
        assert_eq!(files(&data.meetings().join(&kept)), kept_files);
        assert_eq!(fs::read(data.meetings().join("index.json")).unwrap(), index);
        assert_eq!(live_recordings(&data.meetings()), recording);
        assert!(recording[0].is_dir());
    };
    refused(&state);

    // Stop has begun but the session is still finishing.
    let live = state.0.lock().unwrap().take_live_for_stop();
    assert!(state.0.lock().unwrap().live_session_open());
    refused(&state);

    assert!(recording_lifecycle::finish_in(&recordings, session, 0));
    assert!(state.0.lock().unwrap().engine.finish_live_stop(session));
    drop(live);
    assert!(!state.0.lock().unwrap().live_session_open());

    delete_meeting_in(&store, &state, &kept).unwrap();
    assert!(!data.meetings().join(&kept).exists());
    assert_eq!(holding(&data.0, DELETED).len(), 0);
    assert_eq!(delete_all_in(&store, &state).unwrap(), 1);
    assert!(store.open_meeting(&sibling).is_err());
}

#[test]
fn declining_a_crash_recovery_removes_it_and_its_recording_and_nothing_else() {
    let data = DataFolder::new("decline-recovery");
    let store = Store::open(Some(data.meetings()), false);
    let sibling = keep_meeting(&store, SIBLING, true);
    crashed_session(&store, RECOVERED, None);
    // An earlier run also left an unkept recording that no recovery file
    // names; launch cleanup takes it, as manage() does.
    let orphan = store.new_recording_dir().unwrap();
    fs::write(orphan.join("microphone.aac"), [0u8; 16]).unwrap();
    let recovery = store.read_recovery().unwrap();
    recording_lifecycle::clean_at_launch(
        &store,
        recovery.recording.as_ref().map(|a| a.folder.as_str()),
    );
    assert!(!orphan.exists());
    assert_eq!(live_recordings(&data.meetings()).len(), 1);
    let keeping = Keeping::default();
    keeping.0.lock().unwrap().recovery = Some(recovery);
    let outside: BTreeMap<_, _> = files(&data.0)
        .into_iter()
        .filter(|(path, _)| {
            !path.starts_with(data.meetings().join(".recording"))
                && path != &data.meetings().join("recovery.json")
        })
        .collect();

    let offer = keeping.0.lock().unwrap().recovery.take().unwrap();
    discard_recovery_offer_in(&store, &state_with(Runtime::default()), &offer);

    assert_eq!(holding(&data.0, RECOVERED), Vec::<PathBuf>::new());
    assert_eq!(live_recordings(&data.meetings()), Vec::<PathBuf>::new());
    assert!(store.read_recovery().is_none());
    assert_eq!(files(&data.0), outside);
    assert_eq!(store.audio_parts(&sibling).len(), 1);
}

#[test]
fn reset_settings_removes_preferences_and_preparations_and_leaves_meetings_untouched() {
    let data = DataFolder::new("reset");
    let store = Store::open(Some(data.meetings()), false);
    keep_meeting(&store, SIBLING, true);
    crashed_session(&store, RECOVERED, None);
    let prepared = crate::prepared_meetings::Store::open(Some(data.prepared_path()));
    prepared
        .put(
            "fictional-key",
            crate::prepared_meetings::Entry {
                notes: format!("Bring the {DELETED} seed list."),
                focus: vec![],
                session_mode: None,
                end_epoch_s: crate::prepared_meetings::now_s() + 3_600,
                description: None,
            },
            crate::prepared_meetings::now_s(),
        )
        .unwrap();
    let (settings, _) = crate::settings::Store::open(Some(data.0.join("settings.json")), false);
    let meetings = files(&data.meetings());
    let integrations = files(&data.0.join("integrations"));

    crate::settings_commands::reset_stored(&settings, Some(&prepared)).unwrap();

    assert!(!data.0.join("settings.json").exists());
    assert!(!data.prepared_path().exists());
    assert_eq!(holding(&data.0, DELETED), Vec::<PathBuf>::new());
    assert_eq!(files(&data.meetings()), meetings);
    assert_eq!(files(&data.0.join("integrations")), integrations);
}

#[test]
fn deleting_a_parent_never_recreates_it_from_resume_or_recovery() {
    for recover in [false, true] {
        for all in [false, true] {
            for (delete_first, missed_notification) in [(false, false), (true, false), (true, true)]
            {
                if recover && missed_notification {
                    continue;
                }
                let data = DataFolder::new("deleted-continuation");
                let store = Store::open(Some(data.meetings()), false);
                let recordings = Mutex::new(recording_lifecycle::State::default());
                let (earlier, _) = ended_session(&store, &recordings, DELETED, false);
                let mut copy = earlier.keepable_meeting(false).unwrap();
                copy.meeting_notes = Some(format!("Earlier summary {DELETED}"));
                let id = store.keep("Earlier", copy.clone()).unwrap().id;
                let (mut engine, session) = ended_session(&store, &recordings, SIBLING, false);
                engine.continue_meeting(
                    earlier
                        .resume_point(Some((id.clone(), copy)), false)
                        .unwrap(),
                );
                engine.update_notes(format!("{DELETED} notes")).unwrap();
                engine
                    .set_focus(vec![format!("Agree the {DELETED} orchard plan")])
                    .unwrap();
                let recovery = recovery_of(&engine).unwrap();
                store.write_recovery(&recovery).unwrap();
                let state = state_with(Runtime {
                    engine,
                    ..Runtime::default()
                });
                let remove = || {
                    if all {
                        delete_all_in(&store, &state).unwrap();
                    } else {
                        delete_meeting_in(&store, &state, &id).unwrap();
                    }
                };
                if missed_notification {
                    // Force the queued update to discover the missing parent itself.
                    if all {
                        store.delete_all().unwrap();
                    } else {
                        store.delete(&id).unwrap();
                    }
                } else if delete_first {
                    remove();
                }
                if recover {
                    let result = save_recovery(&store, recovery.clone());
                    if delete_first {
                        assert!(matches!(result, Err(Error::Missing)));
                    } else {
                        assert_eq!(result.unwrap().id, id);
                    }
                } else {
                    handle_live_session_ended(
                        &store,
                        AfterSessionKeep::Auto,
                        &state,
                        &Keeping::default(),
                        &crate::saved_meeting_notes::SavedNotes::default(),
                        &recordings,
                        session,
                        false,
                    );
                    if !delete_first {
                        assert_eq!(store.open_meeting(&id).unwrap().content.transcript.len(), 2);
                    }
                }
                if !delete_first {
                    remove();
                }
                assert!(store.write_recovery(&recovery).is_err());
                let runtime = state.0.lock().unwrap();
                let engine = &runtime.engine;
                assert!(engine.keepable_meeting(false).is_none());
                if !delete_first {
                    assert!(engine.new_transcript_only().is_none());
                    drop(store);
                    let reopened = Store::open(Some(data.meetings()), false);
                    assert!(reopened.list(None).meetings.is_empty());
                    assert!(reopened.read_recovery().is_none());
                    assert!(holding(&data.0, DELETED).is_empty());
                    continue;
                }
                assert!(engine.unsaved_continuation());
                let mut next = crate::carry_over(engine, Engine::live());
                next.start().unwrap();
                assert!(next.state.notes.is_empty());
                assert!(next.state.focus.is_empty());
                let new = engine.new_transcript_only().unwrap();
                assert_eq!(new.transcript.len(), 1);
                assert!(new.transcript[0].text.contains(SIBLING));
                assert!(!serde_json::to_string(&new).unwrap().contains(DELETED));
                drop(store);
                let reopened = Store::open(Some(data.meetings()), false);
                assert!(reopened.list(None).meetings.is_empty());
                assert!(reopened.read_recovery().is_none());
                assert!(holding(&data.0, DELETED).is_empty());
                let saved = reopened.keep("New session", new).unwrap();
                drop(reopened);
                let disk = Store::open(Some(data.meetings()), false);
                let lines = disk.open_meeting(&saved.id).unwrap().content.transcript;
                assert_eq!(lines.len(), 1);
                assert!(lines[0].text.contains(SIBLING));
                assert!(holding(&data.0, DELETED).is_empty());
            }
        }
    }
}

#[test]
fn deletion_across_saved_recovery_and_working_copies() {
    #[derive(Clone, Copy, Debug)]
    enum Step {
        FailedMove,
        Intent,
        Moved,
        Published,
        FailedClear,
        Complete,
    }
    for all in [false, true] {
        for step in [
            Step::FailedMove,
            Step::Intent,
            Step::Moved,
            Step::Published,
            Step::FailedClear,
            Step::Complete,
        ] {
            let data = DataFolder::new("recording-order");
            let root = data.meetings();
            let store = Store::open(Some(root.clone()), false);
            let recordings = Mutex::new(recording_lifecycle::State::default());
            let (mut engine, _) = ended_session(&store, &recordings, DELETED, false);
            engine.update_notes(format!("{DELETED} notes")).unwrap();
            engine
                .set_focus(vec![format!("Agree the {DELETED} orchard plan")])
                .unwrap();
            let delayed = recovery_of(&engine).unwrap();
            assert!(delayed.kept_id.is_none());
            let recording = engine.recording_id().to_owned();
            assert_eq!(
                delayed.content.recording_ids,
                std::slice::from_ref(&recording)
            );
            store.write_recovery(&delayed).unwrap();
            let path = root.join("recovery.json");
            let checkpoint = fs::read(&path).unwrap();
            let id = save_recovery(&store, delayed.clone()).unwrap().id;
            assert_eq!(
                store.open_meeting(&id).unwrap().content.recording_ids,
                std::slice::from_ref(&recording)
            );
            let state = state_with(Runtime {
                engine,
                ..Default::default()
            });
            let remove = || {
                if all {
                    delete_all_in(&store, &state).map(|_| ())
                } else {
                    delete_meeting_in(&store, &state, &id)
                }
            };
            let journal = data.0.join("meetings.deletions");
            let source = if all { root.clone() } else { root.join(&id) };
            match step {
                Step::FailedMove => {
                    let mut permissions = fs::metadata(&source).unwrap().permissions();
                    let old = permissions.clone();
                    permissions.set_readonly(true);
                    fs::set_permissions(&source, permissions).unwrap();
                    let result = remove();
                    fs::set_permissions(&source, old).unwrap();
                    assert!(result.is_err());
                    assert_eq!(fs::read(&path).unwrap(), checkpoint);
                    assert!(state
                        .0
                        .lock()
                        .unwrap()
                        .engine
                        .resume_point(None, false)
                        .is_some());
                }
                Step::Intent | Step::Moved | Step::Published => {
                    // Reconstruct the durable boundaries without running cleanup.
                    fs::create_dir_all(&journal).unwrap();
                    let now = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .unwrap()
                        .as_secs();
                    let record = serde_json::json!({"ids":{(id.clone()):now,(recording.clone()):now},"all_at":all.then_some(now)});
                    fs::write(journal.join("pending.json"), record.to_string()).unwrap();
                    if !matches!(step, Step::Intent) {
                        fs::rename(&source, journal.join("removed")).unwrap();
                    }
                    if matches!(step, Step::Published) {
                        fs::write(journal.join("ids.json"), record.to_string()).unwrap();
                    }
                }
                Step::FailedClear | Step::Complete => {
                    remove().unwrap();
                    let runtime = state.0.lock().unwrap();
                    assert!(runtime.engine.resume_point(None, false).is_none());
                    assert!(runtime.engine.state.transcript.is_empty());
                    assert!(runtime.engine.state.notes.is_empty());
                    assert!(runtime.engine.state.focus.is_empty());
                    assert!(runtime.engine.meeting_title().is_none());
                    assert!(store.write_recovery(&delayed).is_err());
                    if matches!(step, Step::FailedClear) {
                        fs::create_dir_all(&root).unwrap();
                        fs::write(&path, &checkpoint).unwrap();
                    }
                }
            }
            drop(store);
            let disk = Store::open(Some(root), false);
            let intact = matches!(step, Step::FailedMove | Step::Intent);
            assert_eq!(disk.open_meeting(&id).is_ok(), intact, "{step:?} all={all}");
            assert_eq!(disk.read_recovery().is_some(), intact, "{step:?} all={all}");
            if !intact {
                assert!(disk.write_recovery(&delayed).is_err());
                assert!(save_recovery(&disk, delayed.clone()).is_err());
                assert!(disk.keep("Late", delayed.content).is_err());
                assert!(disk.list(None).meetings.is_empty());
                assert!(!fs::read_to_string(data.meetings().join("index.json"))
                    .unwrap_or_default()
                    .contains(DELETED));
                assert!(!journal.join("removed").exists());
                let record: serde_json::Value =
                    serde_json::from_slice(&fs::read(journal.join("ids.json")).unwrap()).unwrap();
                assert_eq!(record.as_object().unwrap().len(), 2);
                assert!(record["ids"]
                    .as_object()
                    .unwrap()
                    .iter()
                    .all(|(key, time)| (key == &id || key == &recording) && time.is_u64()));
            }
        }
    }
}

#[test]
fn legacy_recovery_without_identity_requires_a_warning_then_disappears_after_delete_all() {
    let data = DataFolder::new("legacy-offer");
    let store = Store::open(Some(data.meetings()), false);
    let recordings = Mutex::new(recording_lifecycle::State::default());
    let (engine, _) = ended_session(&store, &recordings, RECOVERED, false);
    let mut copy = recovery_of(&engine).unwrap();
    copy.content.recording_ids.clear();
    copy.content.started_at_ms = 1000;
    store.write_recovery(&copy).unwrap();
    let path = data.meetings().join("recovery.json");
    let original = fs::read(&path).unwrap();
    let id = keep_meeting(&store, DELETED, false);
    store.delete(&id).unwrap();
    let offer = store.read_recovery().unwrap();
    assert!(store.uncertain_recovery(&offer));
    store.delete_all().unwrap();
    fs::create_dir_all(data.meetings()).unwrap();
    fs::write(&path, original).unwrap();
    let reopened = Store::open(Some(data.meetings()), false);
    assert!(reopened.read_recovery().is_none());
    assert!(save_recovery(&reopened, copy).is_err());
}

#[test]
fn undecided_recovery_keeps_audio_while_new_capture_saves_and_deletion_waits() {
    for missing in [false, true] {
        for keep in [false, true] {
            let data = DataFolder::new("damaged-record");
            let root = data.meetings();
            let journal = data.0.join("meetings.deletions");
            let store = Store::open(Some(root.clone()), false);
            let id = keep_meeting(&store, DELETED, false);
            store.delete(&id).unwrap();
            crashed_session(&store, RECOVERED, None);
            drop(store);
            let record = journal.join("ids.json");
            if missing {
                fs::remove_file(&record).unwrap();
            } else {
                fs::write(&record, b"{").unwrap();
            }
            let disk = Store::open(Some(root.clone()), false);
            let pending = disk.read_recovery().unwrap();
            assert!(disk.uncertain_recovery(&pending));
            recording_lifecycle::clean_at_launch(&disk, None);
            assert_eq!(live_recordings(&root).len(), 1);
            assert!(disk.write_recovery(&pending).is_err());
            assert!(save_recovery(&disk, pending.clone()).is_err());
            assert_eq!(disk.delete_all(), Err(Error::PendingRecovery));
            let recordings = Mutex::new(recording_lifecycle::State::default());
            let (engine, session) = ended_session(&disk, &recordings, SIBLING, true);
            disk.begin_capture(&engine);
            disk.write_recovery(&recovery_of(&engine).unwrap()).unwrap();
            let state = state_with(Runtime {
                engine,
                ..Default::default()
            });
            assert_eq!(
                handle_live_session_ended(
                    &disk,
                    AfterSessionKeep::Auto,
                    &state,
                    &Keeping::default(),
                    &crate::saved_meeting_notes::SavedNotes::default(),
                    &recordings,
                    session,
                    false
                ),
                StopOutcome::Kept
            );
            drop(disk);
            let disk = Store::open(Some(root.clone()), false);
            let saved = disk.list(None).meetings[0].id.clone();
            assert_eq!(disk.audio_parts(&saved).len(), 1);
            assert_eq!(disk.delete(&saved), Err(Error::PendingRecovery));
            assert_eq!(disk.read_recovery().unwrap(), pending);
            if keep {
                disk.fail_next_index_commit_for_test();
                assert!(disk.decide_copy(&pending, true).is_err());
                assert_eq!(disk.read_recovery().unwrap(), pending);
                assert_eq!(live_recordings(&root).len(), 1);
            }
            let decision = disk.decide_copy(&pending, keep).unwrap();
            assert!(disk.decide_copy(&pending, keep).is_err());
            assert!(disk.read_recovery().is_none());
            assert_eq!(disk.list(None).meetings.len(), if keep { 2 } else { 1 });
            if let Some(meeting) = decision {
                assert_eq!(disk.audio_parts(&meeting.id).len(), 1);
            }
            assert!(disk.write_recovery(&pending).is_err());
            drop(disk);
            let reopened = Store::open(Some(root), false);
            assert!(reopened.read_recovery().is_none());
            assert!(record.is_file());
            if !missing {
                assert!(fs::read_dir(&journal)
                    .unwrap()
                    .flatten()
                    .any(|e| e.file_name().to_string_lossy().starts_with("damaged-")));
            }
            reopened.delete(&saved).unwrap();
        }
    }
}

#[test]
fn damaged_saved_body_does_not_reopen_resume() {
    for all in [false, true] {
        let data = DataFolder::new("damaged-body");
        let store = Store::open(Some(data.meetings()), false);
        let recordings = Mutex::new(recording_lifecycle::State::default());
        let (engine, _) = ended_session(&store, &recordings, DELETED, false);
        let copy = recovery_of(&engine).unwrap();
        let id = save_recovery(&store, copy.clone()).unwrap().id;
        let state = state_with(Runtime {
            engine,
            ..Default::default()
        });
        fs::write(data.meetings().join(&id).join("meeting.json"), b"{").unwrap();
        if all {
            delete_all_in(&store, &state).unwrap();
        } else {
            delete_meeting_in(&store, &state, &id).unwrap();
        }
        assert!(state
            .0
            .lock()
            .unwrap()
            .engine
            .resume_point(None, false)
            .is_none());
        let disk = Store::open(Some(data.meetings()), false);
        assert!(disk.write_recovery(&copy).is_err());
        assert!(disk.list(None).meetings.is_empty());
    }
}

#[test]
fn bulk_deletion_distinguishes_later_legacy_captures_from_unknown_age() {
    let data = DataFolder::new("legacy-age");
    let root = data.meetings();
    let store = Store::open(Some(root.clone()), false);
    let recordings = Mutex::new(recording_lifecycle::State::default());
    let (engine, _) = ended_session(&store, &recordings, SIBLING, false);
    let mut copy = recovery_of(&engine).unwrap();
    copy.content.recording_ids.clear();
    store.delete_all().unwrap();
    let record: serde_json::Value =
        serde_json::from_slice(&fs::read(data.0.join("meetings.deletions/ids.json")).unwrap())
            .unwrap();
    let at = record["all_at"].as_u64().unwrap() * 1000;
    fs::create_dir_all(&root).unwrap();
    for (time, expected) in [
        (at - 1000, None),
        (0, Some(true)),
        (at, Some(true)),
        (at + 1000, Some(false)),
    ] {
        copy.content.started_at_ms = time;
        let mut value = serde_json::to_value(&copy).unwrap();
        value["version"] = serde_json::json!(1);
        fs::write(root.join("recovery.json"), value.to_string()).unwrap();
        let disk = Store::open(Some(root.clone()), false);
        assert_eq!(
            disk.read_recovery().map(|r| disk.uncertain_recovery(&r)),
            expected
        );
    }
}

#[test]
fn discard_after_failed_audio_attachment_leaves_no_saved_transcript() {
    let data = DataFolder::new("attachment");
    let root = data.meetings();
    let store = Store::open(Some(root.clone()), false);
    let id = keep_meeting(&store, DELETED, false);
    store.delete(&id).unwrap();
    crashed_session(&store, RECOVERED, None);
    fs::write(data.0.join("meetings.deletions/ids.json"), b"{").unwrap();
    let copy = store.read_recovery().unwrap();
    let mut other = copy.clone();
    other.title = Some("Different offer".into());
    assert!(store.decide_copy(&other, true).is_err());
    let name = fs::read_dir(root.join("undecided"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .file_name();
    let destination = root.join(name);
    fs::create_dir_all(&destination).unwrap();
    fs::write(destination.join("audio"), b"busy").unwrap();
    assert!(store.decide_copy(&copy, true).is_err());
    assert_eq!(live_recordings(&root).len(), 1);
    assert!(store.list(None).meetings.is_empty());
    store.decide_copy(&copy, false).unwrap();
    drop(store);
    let reopened = Store::open(Some(root), false);
    assert!(reopened.list(None).meetings.is_empty());
    assert!(reopened.read_recovery().is_none());
}

#[test]
fn damaged_move_waits_only_while_an_offer_remains() {
    let data = DataFolder::new("pending-move");
    let root = data.meetings();
    let journal = data.0.join("meetings.deletions");
    let store = Store::open(Some(root.clone()), false);
    let id = keep_meeting(&store, DELETED, false);
    let sibling = keep_meeting(&store, SIBLING, false);
    crashed_session(&store, RECOVERED, None);
    drop(store);
    fs::create_dir_all(&journal).unwrap();
    fs::rename(root.join(id), journal.join("removed")).unwrap();
    fs::write(journal.join("pending.json"), b"{").unwrap();
    let disk = Store::open(Some(root.clone()), false);
    let offer = disk.read_recovery().unwrap();
    assert_eq!(disk.delete(&sibling), Err(Error::PendingRecovery));
    disk.decide_copy(&offer, false).unwrap();
    drop(disk);
    fs::create_dir_all(root.join("undecided")).unwrap();
    let reopened = Store::open(Some(root), false);
    reopened.delete(&sibling).unwrap();
    assert!(fs::read_dir(journal).unwrap().flatten().any(|entry| entry
        .path()
        .join("removed")
        .is_dir()
        && fs::read(entry.path().join("pending.json")).unwrap() == b"{"));
}

#[test]
fn deletion_ends_the_new_capture_exception_even_if_the_record_later_breaks() {
    for all in [false, true] {
        let data = DataFolder::new("late-save");
        let store = Store::open(Some(data.meetings()), false);
        let recordings = Mutex::new(recording_lifecycle::State::default());
        let (engine, _) = ended_session(&store, &recordings, DELETED, false);
        store.begin_capture(&engine);
        let late = recovery_of(&engine).unwrap();
        let saved = store.keep(DELETED, late.content.clone()).unwrap();
        if all {
            store.delete_all().unwrap();
        } else {
            store.delete(&saved.id).unwrap();
        }
        fs::write(data.0.join("meetings.deletions/ids.json"), b"{").unwrap();
        assert!(store.write_recovery(&late).is_err());
        assert!(store.keep(DELETED, late.content).is_err());
    }
}
