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
struct State {
    /// The session being recorded now.
    live: Option<(u64, Recorder)>,
    /// A finished recording not yet kept or deleted: session, folder, and
    /// where it starts in its meeting.
    ended: Option<(u64, PathBuf, u64)>,
}

static STATE: Mutex<State> = Mutex::new(State {
    live: None,
    ended: None,
});

fn folder_name(dir: &std::path::Path) -> Option<String> {
    dir.file_name()?.to_str().map(str::to_string)
}

/// At launch: delete what an earlier run left, except the recording the
/// recovery file names.
pub(crate) fn clean_at_launch(store: &Store, keep: Option<&str>) {
    store.clean_recordings(keep);
}

/// Called once a live session is installed, before its capture starts, so
/// every transcription feed it makes can tee into the recording.
pub(crate) fn start(app: &tauri::AppHandle, session: u64) {
    // A finished recording of an earlier session that was not kept goes now,
    // as its transcript does.
    discard_ended(app);
    let Some(store) = app.try_state::<Store>() else {
        return;
    };
    let wanted = {
        let state = app.state::<AppState>();
        let Ok(runtime) = state.0.lock() else {
            return;
        };
        runtime.engine.state.record_audio && runtime.engine.session() == session
    };
    if !wanted || crate::settings::lab_run() {
        return;
    }
    let Some(encoder) = audio_recording::encoder() else {
        return;
    };
    let Ok(dir) = store.new_recording_dir() else {
        set_state(app, session, false, Some(NOT_STARTED.into()));
        return;
    };
    let stop_app = app.clone();
    let recorder = Recorder::start(dir.clone(), encoder, move |reason| {
        set_state(&stop_app, session, false, Some(reason));
    });
    let Ok(recorder) = recorder else {
        store.discard_recording(&dir);
        set_state(app, session, false, Some(NOT_STARTED.into()));
        return;
    };
    audio_recording::set_current(Some((session, recorder.tee())));
    if let Ok(mut state) = STATE.lock() {
        state.live = Some((session, recorder));
    }
    set_state(app, session, true, None);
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

/// Called when the session has ended and its capture has stopped: writes the
/// last queued audio and closes the files. The folder then waits to be kept.
pub(crate) fn finish(app: &tauri::AppHandle, session: u64) {
    let recorder = STATE.lock().ok().and_then(|mut state| {
        if state
            .live
            .as_ref()
            .is_some_and(|(live, _)| *live == session)
        {
            state.live.take()
        } else {
            None
        }
    });
    let Some((_, recorder)) = recorder else {
        return;
    };
    audio_recording::set_current(None);
    let offset = app
        .state::<AppState>()
        .0
        .lock()
        .map_or(0, |runtime| runtime.engine.meeting_offset_ms());
    let dir = recorder.dir().to_path_buf();
    recorder.finish();
    if let Ok(mut state) = STATE.lock() {
        state.ended = Some((session, dir, offset));
    }
    set_state(app, session, false, None);
}

/// Moves `session`'s finished recording into kept meeting `id`.
pub(crate) fn attach(app: &tauri::AppHandle, session: u64, id: &str) {
    let ended = STATE.lock().ok().and_then(|mut state| {
        if state
            .ended
            .as_ref()
            .is_some_and(|(ended, ..)| *ended == session)
        {
            state.ended.take()
        } else {
            None
        }
    });
    let (Some((_, dir, offset)), Some(store)) = (ended, app.try_state::<Store>()) else {
        return;
    };
    if store.attach_audio(id, &dir, offset).is_err() {
        // A meeting that cannot take it keeps no stray copy behind.
        store.discard_recording(&dir);
    }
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

/// Deletes `session`'s finished recording now, when the session ended with
/// nothing to keep (no transcript and no notes): no meeting or recovery file
/// will ever name it, so it must not wait on disk for the next session or
/// launch.
pub(crate) fn discard_ended_for(app: &tauri::AppHandle, session: u64) {
    let dir = STATE
        .lock()
        .ok()
        .and_then(|mut state| take_ended_for(&mut state, session));
    if let (Some(dir), Some(store)) = (dir, app.try_state::<Store>()) {
        store.discard_recording(&dir);
    }
}

/// Deletes a finished recording that will not be kept.
pub(crate) fn discard_ended(app: &tauri::AppHandle) {
    let ended = STATE.lock().ok().and_then(|mut state| state.ended.take());
    if let (Some((_, dir, _)), Some(store)) = (ended, app.try_state::<Store>()) {
        store.discard_recording(&dir);
    }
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
        if store.attach_audio(id, &dir, audio.offset_ms).is_err() {
            store.discard_recording(&dir);
        }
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
}
