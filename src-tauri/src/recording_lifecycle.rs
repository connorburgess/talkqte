//! When a live session's local audio recording starts, stops, joins its kept
//! meeting or is deleted. The recording itself is in `audio_recording.rs`.
//!
//! - Starts with a live session when the person's setting is on, the
//!   history folder is usable (never in a lab run) and this build can encode.
//! - Stops when the session ends, after capture has stopped.
//! - Joins the kept meeting when the session is kept, auto-saved, updated by
//!   Resume, or recovered after a crash; is deleted when the session is not
//!   kept, as soon as a session ends with nothing to keep (no transcript, no
//!   notes), when the next session starts, or when its recovery is discarded.
//!   A crash leaves the folder; the next launch keeps it only if the recovery
//!   file names it.

use crate::{
    audio_recording::{self, Recorder},
    engine::RecordingState,
    meeting_history::{RecoveredAudio, Store},
    AppState,
};
use std::{path::PathBuf, sync::Mutex};
use tauri::Manager;

#[derive(Default)]
pub(crate) struct State {
    /// The session being recorded now.
    live: Option<(u64, Recorder)>,
    /// A finished recording not yet kept or deleted: session, folder, and
    /// where it starts in its meeting.
    ended: Option<(u64, PathBuf, u64)>,
    /// Recordings deleted while their text could still be kept: the session
    /// that would keep it, and where each started in the meeting.
    lost: Option<(u64, Vec<u64>)>,
}

static STATE: Mutex<State> = Mutex::new(State {
    live: None,
    ended: None,
    lost: None,
});

#[cfg(test)]
impl State {
    /// The folder name of the finished recording waiting to be kept.
    pub(crate) fn ended_folder_for_test(&self) -> Option<String> {
        self.ended.as_ref().and_then(|(_, dir, _)| folder_name(dir))
    }

    /// Where the waiting recording starts, as `finish` reads it for a
    /// resumed session.
    pub(crate) fn set_ended_offset_for_test(&mut self, offset_ms: u64) {
        if let Some((_, _, offset)) = &mut self.ended {
            *offset = offset_ms;
        }
    }
}

pub(crate) fn state() -> &'static Mutex<State> {
    &STATE
}

/// Whether a local audio recording is active or its state is currently busy.
pub(crate) fn is_active() -> bool {
    is_active_in(&STATE)
}

pub(crate) fn is_active_in(state: &Mutex<State>) -> bool {
    match state.try_lock() {
        Ok(guard) => guard.live.is_some(),
        Err(_) => true,
    }
}

pub(crate) enum StartOutcome {
    Off,
    Started(audio_recording::Tee),
    Failed,
}

fn folder_name(dir: &std::path::Path) -> Option<String> {
    dir.file_name()?.to_str().map(str::to_string)
}

/// At launch: delete what an earlier run left, except the recording the
/// recovery file names.
pub(crate) fn clean_at_launch(store: &Store, keep: Option<&str>) {
    store.clean_recordings(keep);
}

/// Starts a local recording in `state` when `record_audio` is on, this is not
/// a lab run, and `encoder` is available; always clears any unkept recording
/// left by an earlier session first.
pub(crate) fn start_in(
    state: &Mutex<State>,
    store: &Store,
    session: u64,
    record_audio: bool,
    lab_run: bool,
    encoder: Option<audio_recording::OpenEncoder>,
    on_stop: impl Fn(String) + Send + Sync + 'static,
) -> StartOutcome {
    discard_ended_in(state, store);
    if !record_audio || lab_run {
        return StartOutcome::Off;
    }
    let Some(encoder) = encoder else {
        return StartOutcome::Off;
    };
    let Ok(dir) = store.new_recording_dir() else {
        return StartOutcome::Failed;
    };
    let Ok(recorder) = Recorder::start(dir.clone(), encoder, on_stop) else {
        store.discard_recording(&dir);
        return StartOutcome::Failed;
    };
    let tee = recorder.tee();
    if let Ok(mut guard) = state.lock() {
        guard.live = Some((session, recorder));
    }
    StartOutcome::Started(tee)
}

/// Called once a live session is installed, before its capture starts, so
/// every transcription feed it makes can tee into the recording.
pub(crate) fn start(app: &tauri::AppHandle, session: u64) {
    // A finished recording of an earlier session that was not kept goes now,
    // as its transcript does.
    let Some(store) = app.try_state::<Store>() else {
        return;
    };
    let wanted = {
        let state = app.state::<AppState>();
        let Ok(runtime) = state.0.lock() else {
            discard_ended_in(&STATE, &store);
            return;
        };
        runtime.engine.state.record_audio && runtime.engine.session() == session
    };
    let continues = app
        .state::<AppState>()
        .0
        .lock()
        .is_ok_and(|runtime| runtime.engine.continues_meeting());
    let stop_app = app.clone();
    let outcome = start_in(
        &STATE,
        &store,
        session,
        wanted,
        crate::settings::lab_run(),
        audio_recording::encoder(),
        move |reason| {
            set_state(&stop_app, session, false, Some(reason));
        },
    );
    carry_lost_in(&STATE, session, continues);
    match outcome {
        StartOutcome::Off => {}
        StartOutcome::Started(tee) => {
            audio_recording::set_current(Some((session, tee)));
            set_state(app, session, true, None);
        }
        StartOutcome::Failed => {
            set_state(app, session, false, Some(NOT_STARTED.into()));
        }
    }
}

/// `session` has started and any earlier recording is gone. If it continues
/// that meeting, what was lost is still said when the meeting is kept.
pub(crate) fn carry_lost_in(state: &Mutex<State>, session: u64, continues: bool) {
    if let Ok(mut guard) = state.lock() {
        guard.lost = guard
            .lost
            .take()
            .filter(|_| continues)
            .map(|(_, offsets)| (session, offsets));
    }
}

const NOT_STARTED: &str = concat!(
    "the recording could not be started on ",
    crate::platform::this_device!(),
    "."
);

fn set_state(app: &tauri::AppHandle, session: u64, on: bool, stopped: Option<String>) {
    let state = app.state::<AppState>();
    let Ok(mut runtime) = state.0.lock() else {
        return;
    };
    if runtime.engine.session() != session {
        return;
    }
    // A stop reason, once said, stays for the rest of the session, and so
    // does having recorded at all.
    let earlier = runtime.engine.state.recording.clone();
    let stopped = stopped.or_else(|| earlier.as_ref().and_then(|r| r.stopped.clone()));
    let captured = on || earlier.is_some_and(|r| r.captured);
    runtime.engine.set_recording(Some(RecordingState {
        on,
        captured,
        stopped,
    }));
    crate::publish(app, &mut runtime);
    drop(runtime);
    crate::companion::refresh(app);
}

/// Finishes `session`'s live recording in `state`, leaving its folder waiting
/// to be kept or discarded. Returns whether `session` had an active recording.
pub(crate) fn finish_in(state: &Mutex<State>, session: u64, offset: u64) -> bool {
    let recorder = state.lock().ok().and_then(|mut guard| {
        if guard
            .live
            .as_ref()
            .is_some_and(|(live, _)| *live == session)
        {
            guard.live.take()
        } else {
            None
        }
    });
    let Some((_, recorder)) = recorder else {
        return false;
    };
    let dir = recorder.dir().to_path_buf();
    recorder.finish();
    if let Ok(mut guard) = state.lock() {
        guard.ended = Some((session, dir, offset));
    }
    true
}

/// Called when the session has ended and its capture has stopped: writes the
/// last queued audio and closes the files. The folder then waits to be kept.
pub(crate) fn finish(app: &tauri::AppHandle, session: u64) {
    let has_live = STATE.lock().ok().is_some_and(|state| {
        state
            .live
            .as_ref()
            .is_some_and(|(live, _)| *live == session)
    });
    if !has_live {
        return;
    }
    audio_recording::set_current(None);
    let offset = app
        .state::<AppState>()
        .0
        .lock()
        .map_or(0, |runtime| runtime.engine.meeting_offset_ms());
    if finish_in(&STATE, session, offset) {
        set_state(app, session, false, None);
    }
}

/// Moves `session`'s finished recording in `state` into kept meeting `id`.
/// Only a failed attachment needs a warning. Recording can be off. Parts lost
/// before this session are noted with the meeting only.
pub(crate) fn attach_in(
    state: &Mutex<State>,
    store: &Store,
    session: u64,
    id: &str,
) -> Option<&'static str> {
    let lost = state
        .lock()
        .ok()
        .and_then(|mut guard| guard.lost.take_if(|(lost, _)| *lost == session));
    for offset in lost.into_iter().flat_map(|(_, offsets)| offsets) {
        let _ = store.note_missing_audio(id, offset);
    }
    let ended = state.lock().ok().and_then(|mut guard| {
        if guard
            .ended
            .as_ref()
            .is_some_and(|(ended, ..)| *ended == session)
        {
            guard.ended.take()
        } else {
            None
        }
    });
    let (_, dir, offset) = ended?;
    if !attach_or_note(store, id, &dir, offset) {
        return Some("This session’s audio wasn’t saved.");
    }
    None
}

/// Moves a recording into kept meeting `id`. If that fails, deletes it and
/// leaves a note with the meeting, so reopening it still says audio is
/// missing. Deleting first frees the space the note may need.
fn attach_or_note(store: &Store, id: &str, dir: &std::path::Path, offset: u64) -> bool {
    if store.attach_audio(id, dir, offset).is_ok() {
        return true;
    }
    store.discard_recording(dir);
    let _ = store.note_missing_audio(id, offset);
    false
}

/// Attach the current recording using the same store that saved the text.
pub(crate) fn attach(store: &Store, session: u64, id: &str) -> Option<&'static str> {
    attach_in(&STATE, store, session, id)
}

/// The finished recording of `session`, taken out of `state`; any other
/// session's is left where it is.
fn take_ended_for(state: &mut State, session: u64) -> Option<PathBuf> {
    if state
        .ended
        .as_ref()
        .is_some_and(|(ended, ..)| *ended == session)
    {
        state.ended.take().map(|(_, dir, _)| dir)
    } else {
        None
    }
}

/// Deletes `session`'s finished recording in `state` now, when the session
/// ended with nothing to keep (no transcript and no notes): no meeting or
/// recovery file will ever name it, so it must not wait on disk for the next
/// session or launch.
pub(crate) fn discard_ended_for_in(state: &Mutex<State>, store: &Store, session: u64) {
    let dir = state
        .lock()
        .ok()
        .and_then(|mut guard| take_ended_for(&mut guard, session));
    if let Some(dir) = dir {
        store.discard_recording(&dir);
    }
}

/// Deletes any finished recording in `state` that will not be kept. Its text
/// can still be, by Resume or an explicit Keep, so the loss is remembered.
pub(crate) fn discard_ended_in(state: &Mutex<State>, store: &Store) {
    let ended = state.lock().ok().and_then(|mut guard| {
        let (session, dir, offset) = guard.ended.take()?;
        let mut lost = guard
            .lost
            .take()
            .filter(|(lost, _)| *lost == session)
            .map_or_else(Vec::new, |(_, offsets)| offsets);
        lost.push(offset);
        guard.lost = Some((session, lost));
        Some((session, dir, offset))
    });
    if let Some((_, dir, _)) = ended {
        store.discard_recording(&dir);
    }
}

/// Deletes a finished recording that will not be kept.
pub(crate) fn discard_ended(app: &tauri::AppHandle) {
    let Some(store) = app.try_state::<Store>() else {
        return;
    };
    discard_ended_in(&STATE, &store);
}

/// The recording of `session`, running or finished, as the recovery file
/// names it.
pub(crate) fn recovered_audio(session: u64, offset_ms: u64) -> Option<RecoveredAudio> {
    let state = STATE.lock().ok()?;
    let dir = match (&state.live, &state.ended) {
        (Some((live, recorder)), _) if *live == session => recorder.dir().to_path_buf(),
        (_, Some((ended, dir, _))) if *ended == session => dir.clone(),
        _ => return None,
    };
    Some(RecoveredAudio {
        folder: folder_name(&dir)?,
        offset_ms,
    })
}

/// A recovered transcript was kept as meeting `id`: its recording joins it.
pub(crate) fn attach_recovered(store: &Store, audio: &RecoveredAudio, id: &str) {
    if let Some(dir) = store.recording_dir(&audio.folder) {
        attach_or_note(store, id, &dir, audio.offset_ms);
    }
}

/// A recovered transcript was discarded: so is its recording.
pub(crate) fn discard_recovered(store: &Store, audio: &RecoveredAudio) {
    if let Some(dir) = store.recording_dir(&audio.folder) {
        store.discard_recording(&dir);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_named_sessions_finished_recording_is_taken() {
        let mut state = State {
            live: None,
            ended: Some((7, PathBuf::from("/history/.recording/a"), 0)),
            lost: None,
        };
        assert_eq!(take_ended_for(&mut state, 8), None);
        assert!(state.ended.is_some());
        assert_eq!(
            take_ended_for(&mut state, 7),
            Some(PathBuf::from("/history/.recording/a"))
        );
        assert!(state.ended.is_none());
        assert_eq!(take_ended_for(&mut state, 7), None);
    }

    #[test]
    fn active_recording_check_reports_idle_and_busy_lock() {
        let state = Mutex::new(State::default());
        assert!(!is_active_in(&state));

        // While another thread or flush holds the recording mutex, treat it as active.
        let guard = state.lock().unwrap();
        assert!(is_active_in(&state));
        drop(guard);
        assert!(!is_active_in(&state));
    }

    #[test]
    fn empty_session_recording_folder_is_deleted_immediately_on_discard() {
        use std::sync::{
            atomic::{AtomicU64, Ordering},
            Arc,
        };
        struct NoopEncoder;
        impl audio_recording::Encoder for NoopEncoder {
            fn write(&mut self, _: &[f32]) -> Result<(), String> {
                Ok(())
            }
            fn finish(self: Box<Self>) -> Result<(), String> {
                Ok(())
            }
        }
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!(
            "talkqte-recording-lifecycle-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let store = Store::open(Some(root.clone()), false);
        let state = Mutex::new(State::default());
        let open: audio_recording::OpenEncoder =
            Arc::new(|_| Ok(Box::new(NoopEncoder) as Box<dyn audio_recording::Encoder>));

        let outcome = start_in(&state, &store, 11, true, false, Some(open), |_| {});
        assert!(matches!(outcome, StartOutcome::Started(_)));
        let dir = state
            .lock()
            .unwrap()
            .live
            .as_ref()
            .expect("live recording")
            .1
            .dir()
            .to_path_buf();
        assert!(dir.exists(), "recording folder created on start");

        // End the empty (zero-frame) session without sending any audio chunks.
        assert!(finish_in(&state, 11, 0));
        assert!(dir.exists(), "folder waits until session keeps or discards");

        // Discarding a different session leaves session 11's folder untouched.
        discard_ended_for_in(&state, &store, 99);
        assert!(dir.exists());

        // Discarding session 11 deletes the empty recording folder immediately (PR #725).
        discard_ended_for_in(&state, &store, 11);
        assert!(
            !dir.exists(),
            "empty session recording folder must be deleted immediately"
        );
        let _ = std::fs::remove_dir_all(root);
    }
}
