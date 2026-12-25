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
        .keep(&format!("{marker} planning"), content.clone())
        .unwrap()
        .id;
    recording_lifecycle::attach_in(&recordings, store, session, &id, &content);
    assert_eq!(store.audio_parts(&id).len(), usize::from(record));
    id
}

#[test]
fn saved_text_survives_missing_audio_and_both_windows_can_report_the_loss() {
    for resumed in [false, true] {
        for (record, blocked, gone) in [
            (false, false, false),
            (true, false, false),
            (true, true, false),
            (true, false, true),
        ] {
            let data = DataFolder::new("stop-attachment-notice");
            let root = data.meetings();
            let store = Store::open(Some(root.clone()), false);
            let recordings = Mutex::new(recording_lifecycle::State::default());
            let (mut engine, session) = ended_session(&store, &recordings, RECOVERED, record);
            let mut parent = None;
            if resumed {
                let earlier_recordings = Mutex::new(recording_lifecycle::State::default());
                let (earlier, old) = ended_session(&store, &earlier_recordings, SIBLING, true);
                let copy = earlier.keepable_meeting(false).unwrap();
                let id = store.keep("Earlier", copy.clone()).unwrap().id;
                assert_eq!(
                    recording_lifecycle::attach_in(&earlier_recordings, &store, old, &id, &copy),
                    None
                );
                engine.continue_meeting(
                    earlier
                        .resume_point(Some((id.clone(), copy)), false)
                        .unwrap(),
                );
                recordings
                    .lock()
                    .unwrap()
                    .set_ended_offset_for_test(engine.meeting_offset_ms());
                parent = Some(id);
            }
            let offset = engine.meeting_offset_ms();
            assert_eq!(offset > 0, resumed);
            if blocked {
                // Fail the metadata write only after the encoder finished.
                let dir = live_recordings(&root).pop().unwrap();
                assert!(dir.join("audio.json").is_file());
                fs::create_dir(dir.join("audio.tmp")).unwrap();
            }
            if gone {
                lose_recording(&root);
            }
            let state = state_with(Runtime {
                engine,
                ..Runtime::default()
            });
            let keeping = Keeping::default();
            assert_eq!(
                handle_live_session_ended(
                    &store,
                    AfterSessionKeep::Auto,
                    &state,
                    &keeping,
                    &crate::saved_meeting_notes::SavedNotes::default(),
                    &recordings,
                    session,
                    false,
                ),
                StopOutcome::Kept
            );
            let expected = if gone {
                Some("This session’s audio wasn’t saved.")
            } else {
                blocked.then_some(recording_lifecycle::AUDIO_WAITS)
            };
            let runtime = state.0.lock().unwrap();
            let prompt = runtime.end_prompt.as_ref().unwrap();
            assert_eq!(prompt.state, EndPromptState::Saved);
            assert_eq!(prompt.error.as_deref(), expected);
            let kept = keeping.0.lock().unwrap();
            let saved = kept.kept.as_ref().unwrap();
            assert_eq!(saved.audio_save_error, expected);
            assert_eq!(saved.session, session);
            assert_eq!(live_recordings(&root).len(), usize::from(blocked));
            let reopened = Store::open(Some(root.clone()), false);
            if let Some(id) = parent {
                assert_eq!(saved.id, id);
            }
            assert_eq!(
                reopened
                    .open_meeting(&saved.id)
                    .unwrap()
                    .content
                    .transcript
                    .len(),
                1 + usize::from(resumed)
            );
            assert_eq!(
                reopened.audio_parts(&saved.id).len(),
                usize::from(resumed) + usize::from(record && !blocked && !gone)
            );
            // Only the part that was recorded and lost is named; with
            // recording off, nothing is claimed.
            let named = |named: bool| if named { vec![offset] } else { vec![] };
            assert_eq!(reopened.missing_audio(&saved.id), named(gone));
            assert_eq!(reopened.waiting_audio(&saved.id), named(blocked));
        }
    }
}

/// Takes the one finished recording away before it can be attached.
fn lose_recording(root: &Path) {
    fs::remove_dir_all(live_recordings(root).pop().unwrap()).unwrap();
}

/// Records and finishes a fictional session, then attaches it to `id` at
/// `offset`. Returns whether the attachment was reported as failed.
fn attach_part(store: &Store, root: &Path, id: &str, offset: u64, lost: bool) -> bool {
    let recordings = Mutex::new(recording_lifecycle::State::default());
    let (engine, session) = ended_session(store, &recordings, SIBLING, true);
    let content = engine.keepable_meeting(false).unwrap();
    recordings.lock().unwrap().set_ended_offset_for_test(offset);
    if lost {
        lose_recording(root);
    }
    recording_lifecycle::attach_in(&recordings, store, session, id, &content).is_some()
}

#[test]
fn a_missing_audio_note_outlives_edits_older_builds_and_later_recordings() {
    let data = DataFolder::new("missing-audio-note");
    let root = data.meetings();
    let store = Store::open(Some(root.clone()), false);
    let id = keep_meeting(&store, RECOVERED, true);
    let folder = root.join(&id);
    let before = fs::read(folder.join("meeting.json")).unwrap();

    assert!(attach_part(&store, &root, &id, 720_000, true));
    // An older build reads exactly the meeting it always did.
    assert_eq!(fs::read(folder.join("meeting.json")).unwrap(), before);
    let note = fs::read(folder.join("audio-missing.json")).unwrap();
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&note).unwrap(),
        serde_json::json!({"version": 1, "offsetsMs": [720_000]})
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(folder.join("audio-missing.json"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    // Rewriting the meeting, as an edit or an older build does, keeps it.
    store.rename(&id, "Fictional crate review").unwrap();
    // A later part that is saved does not bring the lost one back.
    assert!(!attach_part(&store, &root, &id, 1_440_000, false));
    let reopened = Store::open(Some(root.clone()), false);
    assert_eq!(reopened.audio_parts(&id).len(), 2);
    assert_eq!(reopened.missing_audio(&id), [720_000]);
    // Saving the lost part after all does.
    assert!(!attach_part(&reopened, &root, &id, 720_000, false));
    assert!(reopened.missing_audio(&id).is_empty());
    assert_eq!(reopened.audio_parts(&id).len(), 3);
}

#[test]
fn a_damaged_or_newer_missing_audio_note_claims_nothing_and_hides_no_meeting() {
    let data = DataFolder::new("missing-audio-format");
    let root = data.meetings();
    let store = Store::open(Some(root.clone()), false);
    let id = keep_meeting(&store, RECOVERED, false);
    let path = root.join(&id).join("audio-missing.json");
    // Meetings from before the note, or never recorded, have no file.
    assert!(!path.exists() && store.missing_audio(&id).is_empty());

    fs::write(&path, b"{\"version\":1,\"offs").unwrap();
    assert!(store.missing_audio(&id).is_empty());
    assert!(store.open_meeting(&id).is_ok());

    // A later loss leaves a file this build cannot use exactly as it is.
    let oversized = format!(
        r#"{{"version":1,"offsetsMs":[0],"pad":"{}"}}"#,
        "x".repeat(17_000)
    );
    for unusable in [
        r#"{"version":1,"offs"#,
        r#"{"version":2,"offsetsMs":[0]}"#,
        r#"{"version":2,"parts":[]}"#,
        &oversized,
    ] {
        fs::write(&path, unusable).unwrap();
        assert!(store.missing_audio(&id).is_empty());
        assert!(attach_part(&store, &root, &id, 5_000, true));
        assert_eq!(fs::read(&path).unwrap(), unusable.as_bytes());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let earlier = br#"{"version":1,"offsetsMs":[0]}"#;
        fs::write(&path, earlier).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o000)).unwrap();
        assert!(attach_part(&store, &root, &id, 9_000, true));
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        assert_eq!(fs::read(&path).unwrap(), earlier);
        assert_eq!(store.missing_audio(&id), [0]);
    }
    assert_eq!(store.list(None).unreadable, 0);
}

#[test]
fn deleting_a_meeting_removes_its_missing_audio_note_for_good() {
    for all in [false, true] {
        let data = DataFolder::new("missing-audio-delete");
        let root = data.meetings();
        let store = Store::open(Some(root.clone()), false);
        let id = keep_meeting(&store, DELETED, false);
        assert!(attach_part(&store, &root, &id, 0, true));
        assert!(root.join(&id).join("audio-missing.json").is_file());
        assert_eq!(store.missing_audio(&id), [0]);
        let recordings = Mutex::new(recording_lifecycle::State::default());
        let (engine, session) = ended_session(&store, &recordings, SIBLING, true);
        let content = engine.keepable_meeting(false).unwrap();
        if all {
            store.delete_all().unwrap();
        } else {
            store.delete(&id).unwrap();
        }
        // An attachment that lost the race must not recreate the folder.
        assert!(
            recording_lifecycle::attach_in(&recordings, &store, session, &id, &content).is_some()
        );
        assert!(!root.join(&id).exists());
        assert!(store.missing_audio(&id).is_empty());
        assert!(!files(&data.0)
            .keys()
            .any(|path| path.ends_with("audio-missing.json")));
    }
}

#[test]
fn an_unrelated_new_session_inherits_no_missing_audio() {
    let data = DataFolder::new("unrelated-session");
    let store = Store::open(Some(data.meetings()), false);
    let recordings = Mutex::new(recording_lifecycle::State::default());
    ended_session(&store, &recordings, RECOVERED, true);
    let (engine, session) = ended_session(&store, &recordings, SIBLING, true);
    let content = engine.keepable_meeting(false).unwrap();
    let id = store.keep("Fictional", content.clone()).unwrap().id;
    assert_eq!(
        recording_lifecycle::attach_in(&recordings, &store, session, &id, &content),
        None
    );
    assert_eq!(store.audio_parts(&id).len(), 1);
    assert!(store.missing_audio(&id).is_empty());
}

#[test]
fn a_transcript_recovered_after_a_restart_says_when_its_audio_was_lost() {
    for lost in [false, true] {
        let data = DataFolder::new("missing-audio-recovery");
        let root = data.meetings();
        let store = Store::open(Some(root.clone()), false);
        crashed_session(&store, RECOVERED, None);
        if lost {
            // The crash came before the recording's timing was written.
            let dir = live_recordings(&root).pop().unwrap();
            fs::remove_file(dir.join("audio.json")).unwrap();
        }
        let store = Store::open(Some(root.clone()), false);
        let offer = store.read_recovery().unwrap();
        let saved = save_recovery(&store, offer.clone()).unwrap();
        finish_recovery_offer(&store, &offer, Some(&saved.id));
        let reopened = Store::open(Some(root), false);
        assert_eq!(reopened.audio_parts(&saved.id).len(), usize::from(!lost));
        assert_eq!(
            reopened.missing_audio(&saved.id),
            if lost { vec![0] } else { vec![] }
        );
    }
}

#[test]
fn a_recovered_continuation_that_can_be_retried_claims_no_loss() {
    let data = DataFolder::new("missing-audio-retry");
    let root = data.meetings();
    let (store, id, offer) = linked_fixture(&data);
    let dir = live_recordings(&root).pop().unwrap();
    fs::create_dir(dir.join("audio.tmp")).unwrap();
    // Keeping fails as a whole: the recording is still there to try again.
    assert!(store.decide_copy(&offer, true).is_err());
    assert!(store.missing_audio(&id).is_empty());
    assert_eq!(live_recordings(&root).len(), 1);

    fs::remove_dir(dir.join("audio.tmp")).unwrap();
    let store = Store::open(Some(root), false);
    let offer = store.read_recovery().unwrap();
    store.decide_copy(&offer, true).unwrap();
    assert_eq!(store.audio_parts(&id).len(), 1);
    assert!(store.missing_audio(&id).is_empty());
}

#[test]
fn a_queued_recovery_whose_recording_is_gone_says_so_once_kept() {
    let data = DataFolder::new("missing-audio-queued");
    let root = data.meetings();
    let store = Store::open(Some(root.clone()), false);
    let offer = crashed_session(&store, RECOVERED, None);
    fs::create_dir_all(root.join("undecided")).unwrap();
    fs::rename(
        root.join("recovery.json"),
        root.join("undecided").join("ab".repeat(16)),
    )
    .unwrap();
    fs::remove_dir_all(live_recordings(&root).pop().unwrap()).unwrap();
    let store = Store::open(Some(root.clone()), false);
    let saved = store.decide_copy(&offer, true).unwrap().unwrap();
    let reopened = Store::open(Some(root), false);
    assert_eq!(reopened.list(None).meetings.len(), 1);
    assert_eq!(reopened.missing_audio(&saved.id), [0]);
}

/// The save and attachment behind the dock's Keep meeting, in Ask mode. The
/// command around them needs a running desktop app, so its prompt and status
/// reply are not covered here.
#[test]
fn ask_mode_keep_saves_the_text_and_says_when_its_audio_waits() {
    for blocked in [false, true] {
        let data = DataFolder::new("ask-attachment-notice");
        let root = data.meetings();
        let store = Store::open(Some(root.clone()), false);
        let recordings = Mutex::new(recording_lifecycle::State::default());
        let (engine, session) = ended_session(&store, &recordings, RECOVERED, true);
        store.begin_capture(&engine);
        let state = state_with(Runtime {
            engine,
            ..Runtime::default()
        });
        let keeping = Keeping::default();
        let notes = crate::saved_meeting_notes::SavedNotes::default();
        assert_eq!(
            handle_live_session_ended(
                &store,
                AfterSessionKeep::Ask,
                &state,
                &keeping,
                &notes,
                &recordings,
                session,
                false,
            ),
            StopOutcome::Publish
        );
        // Asking neither saves the meeting nor gives up its recording.
        assert!(store.list(None).meetings.is_empty());
        let recovery = store.read_recovery().unwrap();
        assert_eq!(recovery.content.transcript.len(), 1);
        let dir = live_recordings(&root).pop().unwrap();
        if blocked {
            fs::create_dir(dir.join("audio.tmp")).unwrap();
        }

        let mut runtime = state.0.lock().unwrap();
        let prompt = runtime.end_prompt.as_ref().unwrap();
        assert_eq!(prompt.state, EndPromptState::Ask);
        assert_eq!(prompt.error, None);
        let (content, allowance) = runtime.engine.keepable_with_allowance(false).unwrap();
        let (saved, audio_save_error) = publish_session(
            &mut runtime,
            &keeping,
            &store,
            &notes,
            session,
            "Fictional planning",
            false,
            content,
            allowance,
            |id, content| recording_lifecycle::attach_in(&recordings, &store, session, id, content),
        )
        .unwrap();
        let expected = blocked.then_some(recording_lifecycle::AUDIO_WAITS);
        assert_eq!(audio_save_error, expected);
        let kept = keeping.0.lock().unwrap();
        let kept = kept.kept.as_ref().unwrap();
        assert_eq!((kept.session, &kept.id), (session, &saved.id));
        assert_eq!(kept.audio_save_error, expected);
        assert_eq!(live_recordings(&root).len(), usize::from(blocked));
        let reopened = Store::open(Some(root), false);
        assert!(reopened.next_offer().is_none());
        assert_eq!(
            reopened
                .open_meeting(&saved.id)
                .unwrap()
                .content
                .transcript
                .len(),
            1
        );
        assert!(reopened.missing_audio(&saved.id).is_empty());
        if blocked {
            assert!(store.audio_parts(&saved.id).is_empty());
            fs::remove_dir(dir.join("audio.tmp")).unwrap();
        }
        // The copy of the app that made the recording is still open, so only
        // that one moves it.
        assert_eq!(store.audio_parts(&saved.id).len(), 1);
    }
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
    // The run that crashed held its recording; the next one holds none.
    let audio = recovery.recording.as_ref().unwrap();
    store.let_go_of_recording(&store.recording_dir(&audio.folder).unwrap());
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

/// Whether `path` is a recording's lock file: `.recording/<id>.lock`.
fn is_recording_lock(path: &Path) -> bool {
    path.parent()
        .is_some_and(|dir| dir.file_name().is_some_and(|name| name == ".recording"))
        && path
            .file_name()
            .and_then(|name| name.to_str()?.strip_suffix(".lock"))
            .is_some_and(crate::meeting_history::valid_id)
}

/// Every file under `root`, with its bytes. Windows lets nobody read a locked
/// file, so a recording's lock is listed by name and checked to be empty.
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
            } else if is_recording_lock(&path) {
                assert_eq!(fs::metadata(&path).unwrap().len(), 0, "{path:?}");
                found.insert(path, Vec::new());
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
        .map(|entries| entries.flatten().map(|e| e.path()))
        .map(|paths| paths.filter(|path| path.is_dir()).collect())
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
    forget_deleted_meeting_in(&store, &keeping, &deleted);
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
    store.delete(&deleted).unwrap();
    forget_deleted_meeting_in(&store, &keeping, &deleted);

    assert!(keeping.0.lock().unwrap().recovery.is_none());
    assert!(store.read_recovery().is_none());
    assert!(!data.meetings().join("recovery.json").exists());
    assert_eq!(live_recordings(&data.meetings()), Vec::<PathBuf>::new());
    assert_eq!(holding(&data.0, DELETED), Vec::<PathBuf>::new());
    assert_eq!(store.list(None).meetings.len(), 1);
    assert!(store.open_meeting(&sibling).is_ok());
}

#[test]
fn delayed_decision_after_parent_deletion_retires_the_prompt_and_audio() {
    let data = DataFolder::new("late-decision");
    let store = Store::open(Some(data.meetings()), false);
    let id = keep_meeting(&store, DELETED, false);
    crashed_session(&store, DELETED, Some(&id));
    let keeping = Keeping::default();
    keeping.0.lock().unwrap().recovery = store.read_recovery();
    let offer = keeping.0.lock().unwrap().take_offer(0).unwrap();

    // Delete wins the session lock while the recovery command waits.
    store.delete(&id).unwrap();
    forget_deleted_meeting_in(&store, &keeping, &id);
    let result = store.decide_copy(&offer, true);
    assert!(result.is_err());
    let mut current = keeping.0.lock().unwrap();
    current.finish_decision(&store, 0, offer, result.is_err());
    assert!(current.recovery.is_none());
    assert!(live_recordings(&data.meetings()).is_empty());
    assert!(holding(&data.0, DELETED).is_empty());
    assert!(Store::open(Some(data.meetings()), false)
        .read_recovery()
        .is_none());
}

#[test]
fn delayed_decision_advances_to_an_independent_recovery_when_the_parent_is_gone() {
    let data = DataFolder::new("late-sibling");
    let (store, id, offer) = linked_fixture(&data);
    let sibling = crashed_session(&store, SIBLING, None);
    let keeping = Keeping::default();
    keeping.0.lock().unwrap().recovery = Some(offer);
    let taken = keeping.0.lock().unwrap().take_offer(0).unwrap();
    store.delete(&id).unwrap();
    forget_deleted_meeting_in(&store, &keeping, &id);
    let mut current = keeping.0.lock().unwrap();
    current.finish_decision(&store, 0, taken, true);
    assert!(current.take_offer(0).is_err());
    let prompt = serde_json::to_value(current.recovery_offer(&store).unwrap()).unwrap();
    assert_eq!(prompt["offerId"], 1);
    assert!(prompt.get("retryOf").is_none());
    assert_eq!(current.take_offer(1).unwrap(), sibling);
    assert_eq!(live_recordings(&data.meetings()).len(), 1);
}

#[test]
fn delayed_decision_cannot_restore_a_queue_after_delete_all() {
    let data = DataFolder::new("late-queue");
    let (store, _, offer) = linked_fixture(&data);
    let keeping = Keeping::default();
    keeping.0.lock().unwrap().recovery = Some(offer);
    let taken = keeping.0.lock().unwrap().take_offer(0).unwrap();
    delete_all_in(&store, &state_with(Runtime::default()), &keeping, None).unwrap();
    let mut current = keeping.0.lock().unwrap();
    current.finish_decision(&store, 0, taken, true);
    assert!(current.recovery.is_none());
    assert!(store.read_recovery().is_none());
}

#[test]
fn delayed_decision_can_retry_a_valid_offer_after_an_unrelated_deletion() {
    let data = DataFolder::new("late-retry");
    let (store, _, offer) = linked_fixture(&data);
    let id = keep_meeting(&store, DELETED, false);
    let keeping = Keeping::default();
    keeping.0.lock().unwrap().recovery = Some(offer.clone());
    let taken = keeping.0.lock().unwrap().take_offer(0).unwrap();
    store.delete(&id).unwrap();
    forget_deleted_meeting_in(&store, &keeping, &id);
    let mut current = keeping.0.lock().unwrap();
    current.finish_decision(&store, 0, taken, true);
    assert!(current.take_offer(0).is_err());
    let prompt = serde_json::to_value(current.recovery_offer(&store).unwrap()).unwrap();
    assert_eq!(prompt["offerId"], 1);
    assert_eq!(prompt["retryOf"], 0);
    assert_eq!(current.take_offer(1).unwrap(), offer);
    assert!(current.recovery_offer(&store).is_none());
    assert_eq!(live_recordings(&data.meetings()).len(), 1);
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

        forget_deleted_meeting_in(&store, &keeping, &deleted);

        let offer = keeping.0.lock().unwrap().recovery.clone();
        assert_eq!(offer.unwrap().kept_id.as_deref(), continues);
        assert_eq!(
            fs::read(data.meetings().join("recovery.json")).unwrap(),
            recovery_file
        );
        assert_eq!(files(&data.meetings().join(".recording")), before);
        let answered = store.read_recovery().unwrap();
        finish_recovery_offer(&store, &answered, None);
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
    let mut live = Recovery {
        title: Some(format!("{RECOVERED} planning")),
        kept_id: None,
        content: offer.content.clone(),
        recording: None,
    };
    {
        let runtime = state.0.lock().unwrap();
        store.begin_capture(&runtime.engine);
        live.content.recording_ids = runtime.engine.capture_ids().unwrap();
    }
    store.write_recovery(&live).unwrap();

    store.delete(&deleted).unwrap();
    forget_deleted_meeting_in(&store, &keeping, &deleted);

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

    let changed = state_with(runtime);
    assert_eq!(
        delete_all_in(&store, &changed, &keeping, Some(&prepared)).unwrap(),
        2
    );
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
            delete_all_in(&store, state, &Keeping::default(), None)
                .err()
                .as_deref(),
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
    assert_eq!(
        delete_all_in(&store, &state, &Keeping::default(), None).unwrap(),
        1
    );
    assert!(store.open_meeting(&sibling).is_err());
}

#[test]
fn older_offer_survives_deletion_of_a_different_queued_parent_and_its_audio() {
    let data = DataFolder::new("queued-parents");
    let (store, first, offer) = linked_fixture(&data);
    let second = keep_meeting(&store, DELETED, false);
    let later = crashed_session(&store, DELETED, Some(&second));

    // Relaunch with the first offer still pending and checkpoint a third meeting.
    let store = Store::open(Some(data.meetings()), false);
    assert_eq!(store.read_recovery(), Some(offer.clone()));
    let recordings = Mutex::new(recording_lifecycle::State::default());
    let (engine, _) = ended_session(&store, &recordings, SIBLING, false);
    store.begin_capture(&engine);
    write_recovery(&store, &engine);
    assert!(store.queued(&later));
    assert_eq!(live_recordings(&data.meetings()).len(), 2);

    store.delete(&second).unwrap();
    assert!(holding(&data.0, DELETED).is_empty());
    assert_eq!(live_recordings(&data.meetings()).len(), 1);
    assert_eq!(store.decide_copy(&offer, true).unwrap().unwrap().id, first);
    assert_eq!(store.audio_parts(&first).len(), 1);
    assert_eq!(store.read_recovery(), recovery_of(&engine));
}

#[test]
fn older_offer_linked_keep_after_a_later_ask_checkpoint() {
    check_older_offer_cleanup(OlderOffer::LinkedKeep);
}

#[test]
fn older_offer_linked_discard_after_a_later_ask_checkpoint() {
    check_older_offer_cleanup(OlderOffer::LinkedDiscard);
}

#[test]
fn older_offer_discard_preserves_a_later_ask_checkpoint() {
    check_older_offer_cleanup(OlderOffer::Discard);
}

#[test]
fn older_offer_parent_deletion_preserves_a_later_ask_checkpoint() {
    check_older_offer_cleanup(OlderOffer::DeleteParent);
}

#[test]
fn older_offer_keep_preserves_a_later_ask_checkpoint() {
    check_older_offer_cleanup(OlderOffer::Keep);
}

#[test]
fn older_offer_can_still_be_kept_when_delete_all_is_refused() {
    let data = DataFolder::new("refused-delete-all");
    let store = Store::open(Some(data.meetings()), false);
    let keeping = Keeping::default();
    keeping.0.lock().unwrap().recovery = Some(crashed_session(&store, RECOVERED, None));
    let offer = keeping.0.lock().unwrap().take_offer(0).unwrap();
    let mut engine = Engine::live();
    engine.start().unwrap();
    let state = state_with(Runtime {
        engine,
        ..Runtime::default()
    });
    assert_eq!(
        delete_all_in(&store, &state, &keeping, None).unwrap_err(),
        DELETE_WHILE_LIVE
    );
    let saved = decide_recovery_in(&store, &state, &keeping, 0, &offer, true, false)
        .unwrap()
        .unwrap();
    let reopened = Store::open(Some(data.meetings()), false);
    assert_eq!(reopened.audio_parts(&saved.id).len(), 1);
    assert_eq!(
        reopened.open_meeting(&saved.id).unwrap().content.transcript,
        offer.content.transcript
    );
}

#[test]
fn older_offer_waiting_to_save_cannot_recreate_a_meeting_after_delete_all() {
    check_older_offer_cleanup(OlderOffer::DeleteAllBeforeKeep);
}

enum OlderOffer {
    DeleteAllBeforeKeep,
    LinkedKeep,
    LinkedDiscard,
    Keep,
    Discard,
    DeleteParent,
}

fn check_older_offer_cleanup(action: OlderOffer) {
    let data = DataFolder::new("older-offer");
    let store = Store::open(Some(data.meetings()), false);
    let parent = matches!(
        action,
        OlderOffer::DeleteParent | OlderOffer::LinkedKeep | OlderOffer::LinkedDiscard
    )
    .then(|| keep_meeting(&store, DELETED, false));
    crashed_session(&store, RECOVERED, parent.as_deref());
    let keeping = Keeping::default();
    keeping.0.lock().unwrap().recovery = store.read_recovery();

    // Leave the launch offer open, then stop a different meeting under Ask.
    let recordings = Mutex::new(recording_lifecycle::State::default());
    let (engine, session) = ended_session(&store, &recordings, SIBLING, false);
    store.begin_capture(&engine);
    let state = state_with(Runtime {
        engine,
        ..Runtime::default()
    });
    assert_eq!(
        handle_live_session_ended(
            &store,
            AfterSessionKeep::Ask,
            &state,
            &keeping,
            &crate::saved_meeting_notes::SavedNotes::default(),
            &recordings,
            session,
            false,
        ),
        StopOutcome::Publish
    );
    let expected = recovery_of(&state.0.lock().unwrap().engine).unwrap();
    assert!(expected.content.transcript[0].text.contains(SIBLING));
    if let Some(id) = parent {
        if matches!(action, OlderOffer::DeleteParent) {
            delete_meeting_in(&store, &state, &id).unwrap();
            forget_deleted_meeting_in(&store, &keeping, &id);
            assert!(holding(&data.0, RECOVERED).is_empty());
        } else {
            let offer = keeping.0.lock().unwrap().take_offer(0).unwrap();
            let keep = matches!(action, OlderOffer::LinkedKeep);
            let decision = store.decide_copy(&offer, keep).unwrap();
            assert_eq!(decision.map(|saved| saved.id), keep.then(|| id.clone()));
            assert_eq!(store.audio_parts(&id).len(), usize::from(keep));
        }
    } else {
        let offer = keeping.0.lock().unwrap().take_offer(0).unwrap();
        // The later checkpoint moved it out of the way, not away.
        assert!(store.queued(&offer) && !store.uncertain_recovery(&offer));
        if matches!(action, OlderOffer::DeleteAllBeforeKeep) {
            delete_all_in(&store, &state, &keeping, None).unwrap();
            let result = decide_recovery_in(&store, &state, &keeping, 0, &offer, true, false);
            let reopened = Store::open(Some(data.meetings()), false);
            assert!(reopened.list(None).meetings.is_empty());
            assert!(reopened.read_recovery().is_none());
            assert!(holding(&data.0, RECOVERED).is_empty());
            assert!(matches!(result, Err(Error::Missing)));
            return;
        }
        if matches!(action, OlderOffer::Keep) {
            let saved = decide_recovery_in(&store, &state, &keeping, 0, &offer, true, false)
                .unwrap()
                .unwrap();
            assert_eq!(store.audio_parts(&saved.id).len(), 1);
        } else {
            decide_recovery_in(&store, &state, &keeping, 0, &offer, false, false).unwrap();
        }
    }
    assert!(keeping.0.lock().unwrap().recovery.is_none());
    assert!(live_recordings(&data.meetings()).is_empty());
    let reopened = Store::open(Some(data.meetings()), false);
    assert_eq!(reopened.read_recovery(), Some(expected));
}

#[test]
fn older_offer_cleanup_compares_the_contents_even_without_a_live_capture() {
    let data = DataFolder::new("changed-checkpoint");
    let store = Store::open(Some(data.meetings()), false);
    let recordings = Mutex::new(recording_lifecycle::State::default());
    let (engine, _) = ended_session(&store, &recordings, RECOVERED, false);
    store.begin_capture(&engine);
    write_recovery(&store, &engine);
    let offer = store.read_recovery().unwrap();
    let mut updated = offer.clone();
    updated.content.transcript[0].text = "The crates ship on Monday.".into();
    store.write_recovery(&updated).unwrap();
    drop(store);
    let store = Store::open(Some(data.meetings()), false);
    store.clear_answered_recovery(&offer, false);
    assert_eq!(store.read_recovery(), Some(updated.clone()));
    store.clear_answered_recovery(&updated, false);
    assert!(store.read_recovery().is_none());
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
    finish_recovery_offer(&store, &offer, None);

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

    // Two ended sessions: one never saved, whose notes the preparation held,
    // and one that is saved.
    let mut unsaved = Engine::live();
    unsaved.update_notes("Fictional seed list.".into()).unwrap();
    let mut saved = Engine::live();
    saved.update_notes("Fictional seed list.".into()).unwrap();
    unsaved.text_stored(None, "Fictional seed list.".into(), vec![]);
    saved.text_stored(Some("kept".into()), "Fictional seed list.".into(), vec![]);
    for engine in [&mut unsaved, &mut saved] {
        crate::settings_commands::reset_stored(&settings, Some(&prepared), engine).unwrap();
    }
    for (engine, stored) in [(unsaved, None), (saved, Some("Fictional seed list."))] {
        let mut next = Engine::live();
        next.open_text(&engine, crate::working_copy(&Engine::default()));
        assert_eq!(next.state.replaced[0].notes.as_deref(), stored);
    }

    assert!(!data.0.join("settings.json").exists());
    assert!(!data.prepared_path().exists());
    assert_eq!(holding(&data.0, DELETED), Vec::<PathBuf>::new());
    assert_eq!(files(&data.meetings()), meetings);
    assert_eq!(files(&data.0.join("integrations")), integrations);
}

#[test]
fn deleted_source_rejects_late_notes_before_and_after_reopen() {
    use crate::meeting_notes::{Draft, Phase};
    for all in [false, true] {
        let data = DataFolder::new("late-notes");
        let store = Store::open(Some(data.meetings()), false);
        let id = keep_meeting(&store, DELETED, false);
        let sibling = keep_meeting(&store, SIBLING, false);
        let mut runtime = Runtime {
            engine: Engine::live(),
            ..Runtime::default()
        };
        let engine = &mut runtime.engine;
        engine.start().unwrap();
        let session = engine.session();
        engine.advance(5000);
        engine
            .ingest(
                session,
                Segment {
                    id: "fictional".into(),
                    at_ms: 5000,
                    end_ms: None,
                    speaker: "Kai".into(),
                    speaker_id: None,
                    text: DELETED.into(),
                },
            )
            .unwrap();
        engine.end();
        let plan = engine.meeting_notes_plan(false).unwrap();
        let _request = engine
            .begin_meeting_notes(false, &plan.fingerprint)
            .unwrap();
        engine.bind_notes_source(Some(id.clone()));
        let generation = engine.meeting_notes().generation();
        let state = state_with(runtime);
        delete_meeting_in(&store, &state, &sibling).unwrap();
        assert!(delete_meeting_in(&store, &state, &sibling).is_err());
        assert_eq!(
            state.0.lock().unwrap().engine.state.meeting_notes,
            Phase::Writing
        );
        if all {
            delete_all_in(&store, &state, &Keeping::default(), None).unwrap();
        } else {
            delete_meeting_in(&store, &state, &id).unwrap();
        }
        {
            let mut runtime = state.0.lock().unwrap();
            let engine = &mut runtime.engine;
            assert!(!engine.observe_meeting_notes_auth(session, generation, || panic!("late auth")));
            assert!(!engine.finish_meeting_notes_attempt(
                session,
                generation,
                crate::llm_provider::CueProvider::Anthropic,
                Ok(Draft {
                    markdown: "FictionalLateDraft".into(),
                    items: vec![],
                    notice: None,
                    spent_micro_usd: None
                }),
                None
            ));
            assert_eq!(engine.state.meeting_notes, Phase::Deleted);
            assert!(engine.meeting_notes().draft().is_none());
            assert!(engine.keep_meeting_notes("FictionalLateDraft").is_err());
            assert!(!engine.markdown().contains("FictionalLateDraft"));
        }
        drop(state);
        drop(store);
        let reopened = Store::open(Some(data.meetings()), false);
        assert!(reopened.open_meeting(&id).is_err());
        assert!(holding(&data.0, "FictionalLateDraft").is_empty());
        assert!(holding(&data.0, DELETED).is_empty());
    }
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
                        delete_all_in(&store, &state, &Keeping::default(), None).unwrap();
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
                    delete_all_in(&store, &state, &Keeping::default(), None).map(|_| ())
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
            delete_all_in(&store, &state, &Keeping::default(), None).unwrap();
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

fn queued_crash(data: &DataFolder) -> (Store, Recovery, Recovery) {
    let store = Store::open(Some(data.meetings()), false);
    let id = keep_meeting(&store, DELETED, false);
    store.delete(&id).unwrap();
    let mut old = crashed_session(&store, RECOVERED, None);
    old.content.recording_ids.clear();
    old.content.started_at_ms = 1000;
    fs::remove_file(data.meetings().join("recovery.json")).unwrap();
    store.write_recovery(&old).unwrap();
    let newer = crashed_session(&store, SIBLING, None);
    let disk = Store::open(Some(data.meetings()), false);
    let first = disk.read_recovery().unwrap();
    assert!(disk.uncertain_recovery(&first));
    (disk, first, newer)
}

/// A write of what is chosen for the next call changes the index. The Keep
/// of a queued recovery that was interrupted before its index write is
/// finished at launch only while the index has the bytes it had, so each of
/// these writes finishes it first.
#[test]
fn a_write_of_next_call_choices_first_finishes_an_interrupted_keep_of_a_queued_recovery() {
    use crate::meeting_history::{
        CommitmentSourceRef, CommitmentStatus, ConfirmCommitmentInput, NextCallChoice,
        UpdateCommitmentInput,
    };
    const TENTS: &str = "Mira books the harbour tents.";
    for case in ["tick", "untick", "clear", "clear what has no row"] {
        let data = DataFolder::new("next-call-keep");
        let (store, old, newer) = queued_crash(&data);
        store.decide_copy(&old, false).unwrap();
        let queued = store.next_offer().unwrap();
        assert_eq!(queued.recording, newer.recording);
        assert!(store.queued(&queued));
        let recordings = Mutex::new(recording_lifecycle::State::default());
        let (engine, _) = ended_session(&store, &recordings, "harbour-fair", false);
        let mut content = engine.keepable_meeting(false).unwrap();
        content.meeting_notes = Some(format!("## Action items\n- {TENTS}\n"));
        let kept = store.keep("Harbour Fair planning", content).unwrap();
        let record = store
            .confirm_commitment(ConfirmCommitmentInput {
                meeting_id: kept.id.clone(),
                meeting_revision: kept.revision,
                notes_revision: 1,
                sources: vec![CommitmentSourceRef::Note {
                    line_number: 2,
                    section_heading: "Action items".into(),
                    line_text: format!("- {TENTS}"),
                }],
                quoted_text: TENTS.into(),
                correction: Default::default(),
            })
            .unwrap();
        let choice = NextCallChoice::Commitment {
            id: record.id.clone(),
            series_id: None,
        };
        if case != "tick" {
            assert_eq!(store.set_next_call_choice(&choice, true), Ok(true));
        }
        if case == "clear what has no row" {
            store
                .update_commitment(UpdateCommitmentInput {
                    id: record.id.clone(),
                    meeting_revision: record.meeting_revision,
                    correction: None,
                    status: Some(CommitmentStatus::Closed),
                })
                .unwrap();
        }
        // The Keep puts the meeting's file in place and the app stops
        // before the list names it.
        store.interrupt_linked_for_test("before standalone index commit");
        let interrupted = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            store.decide_copy(&queued, true)
        }));
        assert!(interrupted.is_err(), "{case}");
        drop(store);

        // The next launch writes the choices before anything looks at
        // recoveries.
        let disk = Store::open(Some(data.meetings()), false);
        let changed = match case {
            "tick" => disk.set_next_call_choice(&choice, true).unwrap(),
            "untick" => disk.set_next_call_choice(&choice, false).unwrap(),
            "clear" => disk.clear_next_call(false).unwrap().removed == 1,
            _ => disk.clear_next_call(true).unwrap().removed == 1,
        };
        assert!(changed, "{case}");
        let list = disk.list(None);
        assert_eq!((list.meetings.len(), list.unreadable), (2, 0), "{case}");
        assert_eq!(
            disk.list_next_call().unwrap().rows.len(),
            usize::from(case == "tick")
        );
    }
}

#[test]
fn second_crash_survives_both_decisions_autosave_and_launch_cleanup() {
    for keep in [false, true] {
        let data = DataFolder::new("queue");
        let (store, old, newer) = queued_crash(&data);
        store.decide_copy(&old, keep).unwrap();
        let next = store.next_offer().expect("second crash must be offered");
        assert_eq!(next.recording, newer.recording);
        assert!(!store.uncertain_recovery(&next));
        let recordings = Mutex::new(recording_lifecycle::State::default());
        let (engine, session) = ended_session(&store, &recordings, DELETED, true);
        store.begin_capture(&engine);
        store
            .write_recovery(&recovery_of(&engine).unwrap())
            .unwrap();
        let state = state_with(Runtime {
            engine,
            ..Default::default()
        });
        assert_eq!(
            handle_live_session_ended(
                &store,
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
        let disk = Store::open(Some(data.meetings()), false);
        recording_lifecycle::clean_at_launch(&disk, None);
        assert_eq!(disk.read_recovery().unwrap().recording, next.recording);
        assert_eq!(live_recordings(&data.meetings()).len(), 1);
        let saved = disk.decide_copy(&next, keep).unwrap();
        assert_eq!(saved.is_some(), keep);
        if let Some(saved) = saved {
            assert_eq!(disk.audio_parts(&saved.id).len(), 1);
        }
        assert!(disk.next_offer().is_none());
        assert!(live_recordings(&data.meetings()).is_empty());
    }
}

#[test]
fn publication_survives_unlink_failure_and_interrupted_cleanup() {
    for crash in [false, true] {
        let data = DataFolder::new("publication");
        let (store, old, newer) = queued_crash(&data);
        store.interrupt_cleanup_for_test(crash);
        if crash {
            let interrupted = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                store.decide_copy(&old, true)
            }));
            assert!(interrupted.is_err());
        } else {
            assert!(
                store.decide_copy(&old, true).is_ok(),
                "index already committed"
            );
            assert!(store.decide_copy(&old, false).is_err());
        }
        let disk = Store::open(Some(data.meetings()), false);
        assert_eq!(disk.read_recovery().unwrap().recording, newer.recording);
        assert!(disk.decide_copy(&old, false).is_err());
        let list = disk.list(None);
        assert_eq!(list.meetings.len(), 1);
        assert_eq!(disk.audio_parts(&list.meetings[0].id).len(), 1);
    }
}

#[test]
fn damaged_deletion_record_refuses_resume_but_allows_a_fresh_save() {
    let data = DataFolder::new("resume-damage");
    let store = Store::open(Some(data.meetings()), false);
    let journal = data.0.join("meetings.deletions");
    fs::create_dir_all(&journal).unwrap();
    fs::write(journal.join("ids.json"), b"{").unwrap();
    let recordings = Mutex::new(recording_lifecycle::State::default());
    let (engine, _) = ended_session(&store, &recordings, RECOVERED, false);
    store.begin_capture(&engine);
    store
        .keep("Fresh", engine.keepable_meeting(false).unwrap())
        .unwrap();
    assert!(store
        .check_resume()
        .unwrap_err()
        .contains("Start a new meeting"));
}

#[test]
fn damage_after_resume_preserves_checkpoint_and_saved_audio() {
    let data = DataFolder::new("mid-session");
    let store = Store::open(Some(data.meetings()), false);
    let recordings = Mutex::new(recording_lifecycle::State::default());
    let (earlier, _) = ended_session(&store, &recordings, RECOVERED, false);
    let copy = earlier.keepable_meeting(false).unwrap();
    let id = store.keep("Earlier", copy.clone()).unwrap().id;
    store.check_resume().unwrap();
    let (mut engine, session) = ended_session(&store, &recordings, SIBLING, true);
    engine.continue_meeting(
        earlier
            .resume_point(Some((id.clone(), copy)), false)
            .unwrap(),
    );
    store.begin_capture(&engine);
    let journal = data.0.join("meetings.deletions");
    fs::create_dir_all(&journal).unwrap();
    fs::write(journal.join("ids.json"), b"{").unwrap();
    let checkpoint = recovery_of(&engine).unwrap();
    store.write_recovery(&checkpoint).unwrap();
    let mut unrelated = checkpoint.clone();
    unrelated.content.recording_ids.remove(0);
    assert_eq!(
        store.write_recovery(&unrelated),
        Err(Error::PendingRecovery)
    );
    assert_eq!(
        store.read_recovery().unwrap().content.recording_ids,
        checkpoint.content.recording_ids
    );
    let state = state_with(Runtime {
        engine,
        ..Default::default()
    });
    assert_eq!(
        update_resumed_meeting_in(&store, &state, &Keeping::default(), &recordings, session),
        Some(StopOutcome::Kept)
    );
    recording_lifecycle::clean_at_launch(&store, None);
    assert_eq!(store.audio_parts(&id).len(), 1);
    assert!(store.read_recovery().is_none());
}

#[test]
fn active_checkpoint_is_never_offered_after_an_older_decision() {
    let data = DataFolder::new("active-checkpoint");
    let (store, old, _) = queued_crash(&data);
    let recordings = Mutex::new(recording_lifecycle::State::default());
    let (engine, _) = ended_session(&store, &recordings, DELETED, false);
    store.begin_capture(&engine);
    let active = recovery_of(&engine).unwrap();
    store.write_recovery(&active).unwrap();
    store.decide_copy(&old, false).unwrap();
    let next = store.next_offer().unwrap();
    store.decide_copy(&next, false).unwrap();
    assert!(store.next_offer().is_none());
    assert_eq!(
        store.read_recovery().unwrap().content.recording_ids,
        active.content.recording_ids
    );
}

fn linked_fixture(data: &DataFolder) -> (Store, String, Recovery) {
    let store = Store::open(Some(data.meetings()), false);
    let recordings = Mutex::new(recording_lifecycle::State::default());
    let (earlier, _) = ended_session(&store, &recordings, RECOVERED, false);
    let copy = earlier.keepable_meeting(false).unwrap();
    let id = store.keep("Earlier", copy.clone()).unwrap().id;
    let (mut engine, _) = ended_session(&store, &recordings, SIBLING, true);
    engine.continue_meeting(
        earlier
            .resume_point(Some((id.clone(), copy)), false)
            .unwrap(),
    );
    store.begin_capture(&engine);
    let mut crash = recovery_of(&engine).unwrap();
    crash.kept_id = Some(id.clone());
    crash.recording = Some(RecoveredAudio {
        folder: recordings.lock().unwrap().ended_folder_for_test().unwrap(),
        offset_ms: 1000,
    });
    store.write_recovery(&crash).unwrap();
    let dir = data.meetings().join("undecided");
    fs::create_dir_all(&dir).unwrap();
    fs::rename(
        data.meetings().join("recovery.json"),
        dir.join("abcdef0123456789abcdef0123456789"),
    )
    .unwrap();
    let disk = Store::open(Some(data.meetings()), false);
    let offered = disk.read_recovery().unwrap();
    assert!(!disk.uncertain_recovery(&offered));
    assert!(disk.queued(&offered));
    (disk, id, offered)
}

#[cfg(unix)]
#[test]
fn review_linked_unlink() {
    use std::os::unix::fs::PermissionsExt;
    let data = DataFolder::new("linked-unlink");
    let (s, id, r) = linked_fixture(&data);
    let dir = data.meetings().join("undecided");
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o500)).unwrap();
    let result = s.decide_copy(&r, true);
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(result.unwrap().unwrap().id, id);
    assert_eq!(s.audio_parts(&id).len(), 1);
    let disk = Store::open(Some(data.meetings()), false);
    assert!(disk.next_offer().is_none());
    assert_eq!(disk.audio_parts(&id).len(), 1);
}

#[test]
fn review_linked_attach() {
    for queued in [false, true] {
        let data = DataFolder::new("linked-attach");
        let (s, id, r) = linked_fixture(&data);
        if !queued {
            fs::rename(
                data.meetings()
                    .join("undecided/abcdef0123456789abcdef0123456789"),
                data.meetings().join("recovery.json"),
            )
            .unwrap();
            fs::remove_dir(data.meetings().join("undecided")).unwrap();
            assert!(!s.queued(&r));
        }
        let audio = data.meetings().join(&id).join("audio");
        fs::write(&audio, b"blocked").unwrap();
        let before = s.open_meeting(&id).unwrap();
        assert!(s.decide_copy(&r, true).is_err());
        assert_eq!(before, s.open_meeting(&id).unwrap());
        fs::remove_file(&audio).unwrap();
        let disk = Store::open(Some(data.meetings()), false);
        recording_lifecycle::clean_at_launch(&disk, None);
        assert_eq!(disk.read_recovery().unwrap(), r);
        assert!(disk
            .recording_dir(&r.recording.as_ref().unwrap().folder)
            .unwrap()
            .is_dir());
        assert_eq!(disk.decide_copy(&r, true).unwrap().unwrap().id, id);
        assert_eq!(disk.audio_parts(&id).len(), 1);
        assert!(disk.read_recovery().is_none());
    }
}

#[test]
fn review_linked_interruptions() {
    for point in [
        "before attachment",
        "after attachment",
        "after publication",
        "after promotion",
        "before unlink",
        "unlink failure",
    ] {
        let data = DataFolder::new("interrupt");
        let (store, id, copy) = linked_fixture(&data);
        if point == "before unlink" || point == "unlink failure" {
            store.interrupt_cleanup_for_test(point == "before unlink");
        } else {
            store.interrupt_linked_for_test(point);
        }
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            store.decide_copy(&copy, true)
        }));
        if point == "unlink failure" {
            assert_eq!(result.unwrap().unwrap().unwrap().id, id);
            store.rename(&id, "Later title").unwrap();
        } else {
            assert!(result.is_err());
        }
        drop(store);
        let disk = Store::open(Some(data.meetings()), false);
        let offer = disk.read_recovery();
        recording_lifecycle::clean_at_launch(&disk, None);
        if matches!(point, "before attachment" | "after attachment") {
            assert_eq!(offer.as_ref(), Some(&copy));
            assert!(disk.audio_parts(&id).is_empty());
            assert_eq!(disk.decide_copy(&copy, true).unwrap().unwrap().id, id);
        } else {
            assert!(offer.is_none());
            if point == "unlink failure" {
                assert_eq!(disk.open_meeting(&id).unwrap().title, "Later title");
            }
        }
        assert!(disk.decide_copy(&copy, false).is_err());
        assert_eq!(disk.audio_parts(&id).len(), 1);
        assert_eq!(
            disk.open_meeting(&id).unwrap().content.recording_ids,
            copy.content.recording_ids
        );
        let again = Store::open(Some(data.meetings()), false);
        assert!(again.read_recovery().is_none());
        assert_eq!(again.audio_parts(&id).len(), 1);
    }
}

#[test]
fn review_linked_deleted_parent_cannot_return_after_failed_unlink() {
    let data = DataFolder::new("deleted-parent");
    let (store, id, copy) = linked_fixture(&data);
    store.interrupt_cleanup_for_test(false);
    store.decide_copy(&copy, true).unwrap();
    store.delete(&id).unwrap();
    let disk = Store::open(Some(data.meetings()), false);
    assert!(disk.read_recovery().is_none());
    assert!(disk.decide_copy(&copy, true).is_err());
    assert!(disk.list(None).meetings.is_empty());
    assert!(disk.audio_parts(&id).is_empty());
}

#[test]
fn review_linked_index_repair_uses_committed_body() {
    let data = DataFolder::new("linked-index");
    let (store, id, copy) = linked_fixture(&data);
    store.fail_next_index_commit_for_test();
    let saved = store.decide_copy(&copy, true).unwrap().unwrap();
    let disk = Store::open(Some(data.meetings()), false);
    assert!(disk.read_recovery().is_none());
    assert_eq!(disk.list(None).meetings[0], saved);
    assert_eq!(disk.audio_parts(&id).len(), 1);
    assert!(disk.decide_copy(&copy, false).is_err());
}

#[test]
fn extra_missing_operation_marker() {
    for marker in ["missing", "malformed", "unreadable"] {
        let data = DataFolder::new("missing-marker");
        let (s, id, r) = linked_fixture(&data);
        let recordings = Mutex::new(recording_lifecycle::State::default());
        let (engine, session) = ended_session(&s, &recordings, DELETED, true);
        let content = engine.keepable_meeting(false).unwrap();
        recording_lifecycle::attach_in(&recordings, &s, session, &id, &content);
        let existing = s.audio_parts(&id)[0].0.clone();
        let before = files(&existing);
        s.interrupt_linked_for_test("after attachment");
        assert!(
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| s.decide_copy(&r, true)))
                .is_err()
        );
        drop(s);
        let stage = data
            .meetings()
            .join(&id)
            .join("audio/abcdef0123456789abcdef0123456789");
        assert!(stage.is_dir());
        let path = stage.join(".recovery-operation");
        match marker {
            "missing" => assert!(!path.exists()),
            "malformed" => fs::write(path, b"!").unwrap(),
            _ => fs::create_dir(path).unwrap(),
        }
        let disk = Store::open(Some(data.meetings()), false);
        assert_eq!(disk.audio_parts(&id).len(), 1);
        let offered = disk.read_recovery().unwrap();
        assert_eq!(offered, r);
        disk.decide_copy(&offered, false).unwrap();
        assert_eq!(disk.audio_parts(&id).len(), 1);
        assert_eq!(before, files(&existing));
    }
}

#[test]
fn extra_unreadable_parent() {
    let data = DataFolder::new("receipt-unreadable");
    let (s, id, r) = linked_fixture(&data);
    s.interrupt_cleanup_for_test(false);
    s.decide_copy(&r, true).unwrap();
    drop(s);
    let body = data.meetings().join(&id).join("meeting.json");
    let original = fs::read(&body).unwrap();
    fs::write(&body, br#"{"version":99}"#).unwrap();
    let disk = Store::open(Some(data.meetings()), false);
    assert!(disk.read_recovery().is_none());
    assert!(disk.decide_copy(&r, false).is_err());
    fs::write(&body, &original).unwrap();
    assert!(disk.read_recovery().is_none());
    assert_eq!(disk.audio_parts(&id).len(), 1);
    assert_eq!(
        disk.open_meeting(&id).unwrap().content.recording_ids,
        r.content.recording_ids
    );
}

#[test]
fn extra_unlink_discard() {
    let data = DataFolder::new("discard-unlink");
    let (s, id, r) = linked_fixture(&data);
    s.interrupt_cleanup_for_test(false);
    assert!(s.decide_copy(&r, false).is_err());
    let disk = Store::open(Some(data.meetings()), false);
    let offered = disk.read_recovery().unwrap();
    assert_eq!(offered, r);
    assert!(
        disk.decide_copy(&offered, true).is_ok(),
        "Unlink error left an offer that can no longer Keep"
    );
    assert_eq!(disk.audio_parts(&id).len(), 1);
}

#[test]
fn extra_receipt_exposed() {
    let data = DataFolder::new("receipt-wire");
    let (s, id, r) = linked_fixture(&data);
    s.decide_copy(&r, true).unwrap();
    let meeting = s.open_meeting(&id).unwrap();
    let exposed = serde_json::to_value(&meeting).unwrap();
    assert!(
        exposed.get("recoveryReceipts").is_none(),
        "internal operation IDs present on command return"
    );
}

#[test]
fn extra_interrupted_discard() {
    let data = DataFolder::new("discard-crash");
    let (s, id, r) = linked_fixture(&data);
    s.interrupt_linked_for_test("after discard");
    assert!(
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| s.decide_copy(&r, false)))
            .is_err()
    );
    drop(s);
    let disk = Store::open(Some(data.meetings()), false);
    assert!(disk.read_recovery().is_none());
    assert!(live_recordings(&data.meetings()).is_empty());
    assert!(disk.audio_parts(&id).is_empty());
    assert!(disk.decide_copy(&r, true).is_err());
}

#[test]
fn extra_receipt_validation_and_compatibility() {
    let data = DataFolder::new("receipt-validation");
    let (s, id, r) = linked_fixture(&data);
    let body = data.meetings().join(&id).join("meeting.json");
    let mut disk: serde_json::Value = serde_json::from_slice(&fs::read(&body).unwrap()).unwrap();
    assert!(disk.get("recoveryReceipts").is_none());
    let prior = disk.clone();
    let valid = "abcdef0123456789abcdef0123456789";
    for bad in [
        serde_json::json!(["bad"]),
        serde_json::json!([valid, valid]),
        serde_json::json!((0..=crate::meeting_history::MAX_MEETINGS)
            .map(|i| format!("{i:032x}"))
            .collect::<Vec<_>>()),
    ] {
        disk["recoveryReceipts"] = bad;
        fs::write(&body, serde_json::to_vec(&disk).unwrap()).unwrap();
        assert!(s.open_meeting(&id).is_err());
        // Its meeting is damaged, so the copy is offered on its own.
        assert_eq!(s.read_recovery().as_ref(), Some(&r));
    }
    fs::write(&body, serde_json::to_vec(&prior).unwrap()).unwrap();
    s.decide_copy(&r, true).unwrap();
    s.rename(&id, "Later edits").unwrap();
    let disk: serde_json::Value = serde_json::from_slice(&fs::read(&body).unwrap()).unwrap();
    assert_eq!(disk["recoveryReceipts"], serde_json::json!([valid]));
}

#[test]
fn followup_missing_index() {
    let data = DataFolder::new("receipt-missing-index");
    let (s, id, r) = linked_fixture(&data);
    s.interrupt_cleanup_for_test(false);
    s.decide_copy(&r, true).unwrap();
    drop(s);
    let ix = data.meetings().join("index.json");
    let original = fs::read(&ix).unwrap();
    fs::remove_file(&ix).unwrap();
    let disk = Store::open(Some(data.meetings()), false);
    assert!(disk.read_recovery().is_none());
    assert!(disk.decide_copy(&r, false).is_err());
    assert!(!ix.exists());
    assert!(data
        .meetings()
        .join("undecided/abcdef0123456789abcdef0123456789")
        .is_file());
    fs::write(&ix, &original).unwrap();
    assert!(disk.read_recovery().is_none());
    assert_eq!(disk.audio_parts(&id).len(), 1);
    assert_eq!(
        disk.open_meeting(&id).unwrap().content.recording_ids,
        r.content.recording_ids
    );
}

#[test]
fn followup_orphan_cleanup() {
    let data = DataFolder::new("empty-undecided");
    let (s, _, r) = linked_fixture(&data);
    s.interrupt_linked_for_test("after discard");
    assert!(
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| s.decide_copy(&r, false)))
            .is_err()
    );
    drop(s);
    let disk = Store::open(Some(data.meetings()), false);
    assert!(disk.read_recovery().is_none());
    assert!(!data.meetings().join("undecided").exists());
    let stray = disk.new_recording_dir().unwrap();
    fs::write(stray.join("fictional.aac"), b"synthetic orphan").unwrap();
    drop(disk);
    let disk = Store::open(Some(data.meetings()), false);
    recording_lifecycle::clean_at_launch(&disk, None);
    assert!(
        !stray.exists(),
        "empty undecided directory blocks unrelated orphan cleanup after restart"
    );
}

#[test]
fn followup_fallback_publication() {
    let data = DataFolder::new("uncertain-copy");
    let (s, id, r) = linked_fixture(&data);
    let journal = data.0.join("meetings.deletions");
    fs::create_dir_all(&journal).unwrap();
    fs::write(journal.join("ids.json"), b"{").unwrap();
    assert!(s.uncertain_recovery(&r));
    s.interrupt_cleanup_for_test(false);
    let kept = s.decide_copy(&r, true).unwrap().unwrap();
    assert_ne!(kept.id, id);
    assert_eq!(s.audio_parts(&kept.id).len(), 1);
    drop(s);
    let disk = Store::open(Some(data.meetings()), false);
    assert!(disk.read_recovery().is_none());
    assert!(
        !data
            .meetings()
            .join("undecided/abcdef0123456789abcdef0123456789")
            .exists(),
        "published standalone transcript still on disk after cleanup retry"
    );
}

#[cfg(unix)]
#[test]
fn followup_promotion_retry() {
    use std::os::unix::fs::PermissionsExt;
    let data = DataFolder::new("promotion");
    let (s, id, r) = linked_fixture(&data);
    s.interrupt_linked_for_test("after publication");
    assert!(
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| s.decide_copy(&r, true))).is_err()
    );
    drop(s);
    let dir = data.meetings().join(&id).join("audio");
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o500)).unwrap();
    let disk = Store::open(Some(data.meetings()), false);
    assert!(disk.read_recovery().is_none());
    assert!(disk.audio_parts(&id).is_empty());
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
    assert!(disk.read_recovery().is_none());
    assert_eq!(disk.audio_parts(&id).len(), 1);
    assert!(disk.read_recovery().is_none());
    assert_eq!(disk.audio_parts(&id).len(), 1);
}

#[test]
fn followup_unreadable_copy_protects_recording() {
    let data = DataFolder::new("unreadable-pending");
    let (s, _, r) = linked_fixture(&data);
    let source = s.recording_dir(&r.recording.unwrap().folder).unwrap();
    fs::write(
        data.meetings()
            .join("undecided/abcdef0123456789abcdef0123456789"),
        b"{",
    )
    .unwrap();
    let disk = Store::open(Some(data.meetings()), false);
    assert!(disk.read_recovery().is_none());
    recording_lifecycle::clean_at_launch(&disk, None);
    assert!(source.is_dir());
}

fn interrupt_standalone(data: &DataFolder, point: &'static str) -> (String, Recovery) {
    let (s, old, newer) = queued_crash(data);
    s.decide_copy(&old, false).unwrap();
    let r = s.next_offer().unwrap();
    assert_eq!(r.recording, newer.recording);
    assert!(!s.uncertain_recovery(&r));
    assert!(s.queued(&r));
    let id = fs::read_dir(data.meetings().join("undecided"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .file_name()
        .into_string()
        .unwrap();
    s.interrupt_linked_for_test(point);
    let interrupted =
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| s.decide_copy(&r, true)));
    assert!(interrupted.is_err());
    (id, r)
}

#[test]
fn interrupted_standalone_publication_is_visible() {
    for point in [
        "before standalone attachment",
        "before standalone index commit",
    ] {
        let data = DataFolder::new("standalone");
        let (id, r) = interrupt_standalone(&data, point);
        for _ in 0..2 {
            let disk = Store::open(Some(data.meetings()), false);
            assert!(disk.read_recovery().is_none());
            assert!(disk.decide_copy(&r, false).is_err());
            let list = disk.list(None);
            assert_eq!(list.unreadable, 0);
            assert_eq!(list.meetings.len(), 1);
            assert_eq!(list.meetings[0].id, id);
            assert_eq!(disk.audio_parts(&id).len(), 1);
            assert_eq!(
                disk.open_meeting(&id).unwrap().content.recording_ids,
                r.content.recording_ids
            );
        }
    }
}

#[test]
fn interrupted_standalone_waits_for_original_index_and_valid_evidence() {
    for which in ["index.json", "changed index", "intent", "body"] {
        let data = DataFolder::new("unknown-publication");
        let (id, r) = interrupt_standalone(&data, "before standalone index commit");
        let path = match which {
            "intent" => data.meetings().join(&id).join(".keep-intent"),
            "body" => data.meetings().join(&id).join("meeting.json"),
            _ => data.meetings().join("index.json"),
        };
        let original = fs::read(&path).unwrap();
        if which == "index.json" {
            fs::remove_file(&path).unwrap();
        } else {
            let mut altered = original.clone();
            altered.push(b' ');
            fs::write(&path, altered).unwrap();
        }
        let disk = Store::open(Some(data.meetings()), false);
        assert!(disk.read_recovery().is_none());
        let listing = disk.list(None);
        assert_eq!(listing.unreadable, 1);
        assert!(listing.meetings.is_empty());
        assert!(disk.decide_copy(&r, false).is_err());
        assert!(disk.decide_copy(&r, true).is_err());
        fs::write(path, original).unwrap();
        let disk = Store::open(Some(data.meetings()), false);
        assert!(disk.read_recovery().is_none());
        assert_eq!(disk.list(None).meetings.len(), 1);
        assert_eq!(disk.audio_parts(&id).len(), 1);
    }
}

#[test]
fn interrupted_standalone_retired_id_never_reappears() {
    let data = DataFolder::new("retired-standalone");
    let (id, r) = interrupt_standalone(&data, "before standalone index commit");
    let journal = data.0.join("meetings.deletions/ids.json");
    let mut record: serde_json::Value =
        serde_json::from_slice(&fs::read(&journal).unwrap()).unwrap();
    record["ids"][&id] = serde_json::json!(1);
    fs::write(journal, serde_json::to_vec(&record).unwrap()).unwrap();
    let disk = Store::open(Some(data.meetings()), false);
    assert!(disk.read_recovery().is_none());
    assert!(disk.decide_copy(&r, true).is_err());
    assert!(disk.list(None).meetings.is_empty());
}

#[test]
fn absent_canonical_body_after_attachment() {
    let data = DataFolder::new("missing-body");
    let (id, r) = interrupt_standalone(&data, "before standalone index commit");
    let dir = data.meetings().join(&id);
    fs::rename(dir.join("meeting.json"), data.0.join("saved-body")).unwrap();
    assert!(dir.join(".keep-intent").is_file());
    let disk = Store::open(Some(data.meetings()), false);
    let offer = disk.read_recovery();
    let count = disk.list(None).unreadable;
    let discarded = offer
        .as_ref()
        .is_some_and(|o| o.recording == r.recording && disk.decide_copy(o, false).is_ok());
    drop(disk);
    let disk = Store::open(Some(data.meetings()), false);
    recording_lifecycle::clean_at_launch(&disk, None);
    eprintln!(
        "offered={} unreadable={} discarded={} remaining parts={}",
        offer.is_some(),
        count,
        discarded,
        disk.audio_parts(&id).len()
    );
    assert!(
        !discarded || disk.audio_parts(&id).is_empty(),
        "Discard left attached audio behind"
    );
    assert!(offer.is_none() && count == 1);
    assert!(disk.decide_copy(&r, true).is_err());
    assert!(disk.decide_copy(&r, false).is_err());
    assert_eq!(disk.audio_parts(&id).len(), 1);
    fs::rename(data.0.join("saved-body"), dir.join("meeting.json")).unwrap();
    for _ in 0..2 {
        let disk = Store::open(Some(data.meetings()), false);
        assert!(disk.read_recovery().is_none());
        assert_eq!(disk.list(None).unreadable, 0);
        assert_eq!(disk.list(None).meetings.len(), 1);
        assert_eq!(disk.audio_parts(&id).len(), 1);
    }
}

#[test]
fn changed_pending_copy_after_attachment() {
    let data = DataFolder::new("changed-pending");
    let (id, _) = interrupt_standalone(&data, "before standalone index commit");
    let path = data.meetings().join("undecided").join(&id);
    let original = fs::read(&path).unwrap();
    let mut altered = original.clone();
    altered.push(b' ');
    fs::write(&path, altered).unwrap();
    let disk = Store::open(Some(data.meetings()), false);
    assert!(disk.read_recovery().is_none());
    assert_eq!(disk.list(None).unreadable, 1);
    assert!(disk.list(None).meetings.is_empty());
    fs::write(path, original).unwrap();
    assert!(disk.read_recovery().is_none());
    assert_eq!(disk.list(None).meetings.len(), 1);
    assert_eq!(disk.audio_parts(&id).len(), 1);
}

#[test]
fn standalone_known_failure_allows_retry_and_interrupted_rollback_keeps_proof() {
    for rollback in [false, true] {
        let data = DataFolder::new("rollback");
        let (store, old, _) = queued_crash(&data);
        store.decide_copy(&old, false).unwrap();
        let copy = store.next_offer().unwrap();
        let op = fs::read_dir(data.meetings().join("undecided"))
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .file_name();
        let dir = data.meetings().join(op);
        if rollback {
            store.fail_next_index_commit_for_test();
            store.interrupt_linked_for_test("after standalone audio rollback");
            assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(
                || store.decide_copy(&copy, true)
            ))
            .is_err());
            assert!(dir.join("meeting.json").is_file());
            assert!(dir.join(".keep-intent").is_file());
        } else {
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("audio"), b"blocked").unwrap();
            assert!(store.decide_copy(&copy, true).is_err());
            assert!(!dir.join(".keep-intent").exists());
            fs::remove_file(dir.join("audio")).unwrap();
        }
        assert!(store
            .recording_dir(&copy.recording.as_ref().unwrap().folder)
            .unwrap()
            .is_dir());
        let disk = Store::open(Some(data.meetings()), false);
        if !rollback {
            assert_eq!(disk.read_recovery().unwrap(), copy);
            disk.decide_copy(&copy, true).unwrap();
        }
        assert!(disk.read_recovery().is_none());
        let list = disk.list(None);
        assert_eq!(list.meetings.len(), 1);
        assert_eq!(disk.audio_parts(&list.meetings[0].id).len(), 1);
    }
}

#[test]
fn corrupt_cross_meeting_index_recording_ids_do_not_hide_or_poison_sibling() {
    for damaged_deleted_body in [false, true] {
        let data = DataFolder::new("corrupt-cross-index");
        let root = data.meetings();
        let store = Store::open(Some(root.clone()), false);
        let recordings = Mutex::new(recording_lifecycle::State::default());

        let (engine_a, _) = ended_session(&store, &recordings, DELETED, false);
        let copy_a = recovery_of(&engine_a).unwrap();
        let id_a = save_recovery(&store, copy_a.clone()).unwrap().id;
        let rec_a = copy_a.content.recording_ids[0].clone();

        let (engine_b, _) = ended_session(&store, &recordings, SIBLING, false);
        let copy_b = recovery_of(&engine_b).unwrap();
        let id_b = save_recovery(&store, copy_b.clone()).unwrap().id;
        let rec_b = copy_b.content.recording_ids[0].clone();

        // Corrupt index.json so meeting A's cached recording_ids include sibling B's
        // meeting ID and sibling B's recording ID.
        let index_path = root.join("index.json");
        let mut index: serde_json::Value =
            serde_json::from_slice(&fs::read(&index_path).unwrap()).unwrap();
        for entry in index["meetings"].as_array_mut().unwrap() {
            if entry["id"].as_str() == Some(id_a.as_str()) {
                entry["recordingIds"] = serde_json::json!([rec_a, id_b, rec_b]);
            }
        }
        fs::write(&index_path, serde_json::to_vec(&index).unwrap()).unwrap();

        if damaged_deleted_body {
            fs::write(root.join(&id_a).join("meeting.json"), b"{").unwrap();
        }

        store.delete(&id_a).unwrap();

        // Deleted meeting A and its real recording remain retired.
        assert_eq!(store.open_meeting(&id_a), Err(Error::Missing));
        assert!(store.deleted_recording(&rec_a));
        assert!(store.write_recovery(&copy_a).is_err());

        // Unrelated sibling B must remain visible, openable, and writable.
        assert!(
            store.list(None).meetings.iter().any(|m| m.id == id_b),
            "sibling hidden in list (damaged_deleted_body={damaged_deleted_body})"
        );
        assert!(
            store.open_meeting(&id_b).is_ok(),
            "sibling unreadable (damaged_deleted_body={damaged_deleted_body})"
        );
        assert!(
            !store.deleted_recording(&rec_b),
            "sibling recording tombstoned (damaged_deleted_body={damaged_deleted_body})"
        );
        store.update(&id_b, copy_b.content.clone()).unwrap();

        // Reopening runs Deleted::launch; sibling B must survive launch reconciliation.
        let disk = Store::open(Some(root), false);
        assert!(
            disk.list(None).meetings.iter().any(|m| m.id == id_b),
            "sibling dropped on reopen (damaged_deleted_body={damaged_deleted_body})"
        );
        assert!(disk.open_meeting(&id_b).is_ok());
    }
}

#[test]
fn stale_overlapping_store_cannot_write_or_clobber_after_damaged_record_replacement() {
    // Case A: store1 opened before damage; store2 replaces damaged ids.json.
    {
        let data = DataFolder::new("stale-before-damage");
        let root = data.meetings();
        let journal = data.0.join("meetings.deletions");
        let store1 = Store::open(Some(root.clone()), false);
        let recordings = Mutex::new(recording_lifecycle::State::default());

        let (engine_del, _) = ended_session(&store1, &recordings, DELETED, false);
        let late = recovery_of(&engine_del).unwrap();
        let deleted_id = store1.keep(DELETED, late.content.clone()).unwrap().id;
        let sibling_id = keep_meeting(&store1, SIBLING, false);
        store1.delete(&deleted_id).unwrap();

        // Simulate damaged deletion record while store1 is still alive.
        fs::write(journal.join("ids.json"), b"{").unwrap();

        // Second Store opens with no pending copies and replaces damaged ids.json.
        let store2 = Store::open(Some(root.clone()), false);
        store2.delete(&sibling_id).unwrap();
        let kept2_id = keep_meeting(&store2, "kept-two", false);
        let record_after_store2 = fs::read(journal.join("ids.json")).unwrap();

        // Stale store1 must not resurrect, mutate, or clobber store2's replaced record.
        assert_eq!(
            store1.keep(DELETED, late.content.clone()),
            Err(Error::PendingRecovery)
        );
        assert_eq!(store1.write_recovery(&late), Err(Error::PendingRecovery));
        assert_eq!(store1.delete(&kept2_id), Err(Error::PendingRecovery));
        assert_eq!(store1.delete_all(), Err(Error::PendingRecovery));
        assert_eq!(
            store1.rename(&kept2_id, "Stale rename"),
            Err(Error::PendingRecovery)
        );
        assert!(store1.check_resume().is_err());
        assert!(store1.deleted_recording(&kept2_id));
        assert_eq!(
            fs::read(journal.join("ids.json")).unwrap(),
            record_after_store2
        );
        assert_eq!(
            store2.open_meeting(&kept2_id).unwrap().title,
            "kept-two planning"
        );
        assert_eq!(store2.list(None).meetings.len(), 1);
    }

    // Case B: store1 opened while ids.json was damaged (with pending copy and a
    // fresh current_capture); store2 later replaces damaged ids.json.
    {
        let data = DataFolder::new("stale-while-damaged");
        let root = data.meetings();
        let journal = data.0.join("meetings.deletions");
        let initial = Store::open(Some(root.clone()), false);
        let old_id = keep_meeting(&initial, DELETED, false);
        initial.delete(&old_id).unwrap();
        let pending = crashed_session(&initial, RECOVERED, None);
        drop(initial);

        fs::write(journal.join("ids.json"), b"{").unwrap();

        let store1 = Store::open(Some(root.clone()), false);
        let recordings = Mutex::new(recording_lifecycle::State::default());
        let (fresh_engine, _) = ended_session(&store1, &recordings, SIBLING, false);
        store1.begin_capture(&fresh_engine);
        let fresh_copy = recovery_of(&fresh_engine).unwrap();

        // Discard pending copy, then store2 opens and replaces the damaged record.
        store1.decide_copy(&pending, false).unwrap();
        let store2 = Store::open(Some(root.clone()), false);
        let kept2_id = keep_meeting(&store2, "fresh-two", false);
        let record_after_store2 = fs::read(journal.join("ids.json")).unwrap();

        // Even with current_capture set on store1, store1 is now stale after replacement.
        assert_eq!(
            store1.keep(SIBLING, fresh_copy.content.clone()),
            Err(Error::PendingRecovery)
        );
        assert_eq!(
            store1.write_recovery(&fresh_copy),
            Err(Error::PendingRecovery)
        );
        assert_eq!(store1.delete(&kept2_id), Err(Error::PendingRecovery));
        assert_eq!(store1.delete_all(), Err(Error::PendingRecovery));
        assert_eq!(
            fs::read(journal.join("ids.json")).unwrap(),
            record_after_store2
        );
        assert_eq!(store2.list(None).meetings.len(), 1);
    }
}

#[path = "resumed_audio_tests.rs"]
mod resumed_audio;
