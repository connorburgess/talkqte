//! When a live session's local audio recording starts, stops, joins its kept
//! meeting or is deleted. The recording itself is in `audio_recording.rs`.
//!
//! - Starts with a live session when the person's setting is on, the
//!   history folder is usable (never in a lab run) and this build can encode.
//! - Stops when the session ends, after capture has stopped.
//! - Waits when an unsaved meeting is resumed: the new session takes it over
//!   and records into the same folder (`meeting_history/resumed_audio.rs`),
//!   so every part is kept, recovered or deleted together.
//! - Joins the kept meeting when the session is kept, auto-saved, updated by
//!   Resume, or recovered after a crash; is deleted when the session is not
//!   kept, as soon as a session ends with nothing to keep (no transcript, no
//!   notes), when a different session starts (unless its save was wanted and
//!   failed: then it waits with its recovery copy), or when its recovery is
//!   discarded.
//!   A crash leaves the folder; a launch keeps it only while a recovery copy
//!   names it. So does a refused move into the kept meeting, which leaves a
//!   copy of its own for the next try.

use crate::{
    audio_recording::{self, Recorder},
    engine::RecordingState,
    meeting_history::{real_dir, Attached, Content, LetGo, RecoveredAudio, Recovery, Store},
    AppState,
};
use std::{path::PathBuf, sync::Mutex};
use tauri::Manager;

#[derive(Default)]
pub(crate) struct State {
    /// The session being recorded now.
    live: Option<(u64, Recorder)>,
    /// A finished recording not yet kept or deleted.
    ended: Option<Ended>,
    /// Recordings deleted while their text could still be kept: the session
    /// that would keep it, and where each started in the meeting.
    lost: Option<(u64, Vec<u64>)>,
}

struct Ended {
    /// The session that would keep it: the one that recorded it, or the one
    /// that has since resumed its meeting.
    session: u64,
    dir: PathBuf,
    /// Where each recorded part starts in the meeting, the folder's own first.
    offsets: Vec<u64>,
    /// Where the session that resumed the meeting starts in it.
    resumed_at: Option<u64>,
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
        self.ended.as_ref().and_then(|e| folder_name(&e.dir))
    }

    /// Where the waiting recording starts, as `finish` reads it for a
    /// resumed session.
    pub(crate) fn set_ended_offset_for_test(&mut self, offset_ms: u64) {
        if let Some(ended) = &mut self.ended {
            ended.offsets = vec![offset_ms];
        }
    }
}

pub(crate) fn state() -> &'static Mutex<State> {
    &STATE
}

/// Whether a local audio recording is active or its state is currently busy.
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

/// At launch: delete what an earlier run left, except the recordings that
/// recovery copies name, and the pictures of shared screens that anything does.
pub(crate) fn clean_at_launch(store: &Store, keep: Option<&str>) {
    store.clean_recordings(keep);
    store.clean_pictures();
}

/// Starts a local recording in `state` when `record_audio` is on, this is not
/// a lab run, and `encoder` is available. Any unkept recording of a meeting
/// this session does not continue (`carry_in`) is deleted first.
pub(crate) fn start_in(
    state: &Mutex<State>,
    store: &Store,
    session: u64,
    record_audio: bool,
    lab_run: bool,
    encoder: Option<audio_recording::OpenEncoder>,
    on_stop: impl Fn(String) + Send + Sync + 'static,
) -> StartOutcome {
    store.leave_pictures(Some(session));
    let earlier = state.lock().ok().and_then(|guard| {
        let ended = guard.ended.as_ref().filter(|e| e.session == session)?;
        Some((ended.dir.clone(), ended.resumed_at?))
    });
    if earlier.is_none() {
        discard_ended_in(state, store);
        if let Ok(mut guard) = state.lock() {
            guard.lost.take_if(|(lost, _)| *lost != session);
        }
    }
    if !record_audio || lab_run {
        return StartOutcome::Off;
    }
    let Some(encoder) = encoder else {
        return StartOutcome::Off;
    };
    let resumed = earlier.is_some();
    let dir = match earlier {
        Some((earlier, offset)) => store.new_recording_part(&earlier, offset),
        None => store.new_recording_dir(),
    };
    let Ok(dir) = dir else {
        return StartOutcome::Failed;
    };
    let Ok(recorder) = Recorder::start(dir.clone(), encoder, on_stop) else {
        store.discard_recording(&dir);
        return StartOutcome::Failed;
    };
    if !resumed {
        store.hold_recording(&dir);
    }
    let tee = recorder.tee();
    if let Ok(mut guard) = state.lock() {
        guard.live = Some((session, recorder));
    }
    StartOutcome::Started(tee)
}

/// Called once a live session is installed, before its capture starts, so
/// every transcription feed it makes can tee into the recording.
pub(crate) fn start(app: &tauri::AppHandle, session: u64) {
    let Some(store) = app.try_state::<Store>() else {
        return;
    };
    let (wanted, resumed_at) = {
        let state = app.state::<AppState>();
        // Whose the finished recording is cannot be told, so it stays.
        let Ok(runtime) = state.0.lock() else {
            return;
        };
        let engine = &runtime.engine;
        let current = engine.session() == session;
        (
            engine.state.record_audio && current,
            (current && engine.continues_meeting()).then(|| engine.meeting_offset_ms()),
        )
    };
    // Resume keeps the earlier part's recording with the meeting. Otherwise a
    // finished recording that was not kept goes now, as its transcript does.
    if let Some(offset) = resumed_at {
        carry_in(&STATE, &store, session, offset);
    }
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

/// `session` resumes the meeting that just ended, `offset_ms` into it: the
/// recording and the pictures waiting to be kept, and what is known to be lost,
/// are now its own. Called before `start_in`, which deletes any other recording.
pub(crate) fn carry_in(state: &Mutex<State>, store: &Store, session: u64, offset_ms: u64) {
    store.carry_pictures(session);
    let Ok(mut guard) = state.lock() else {
        return;
    };
    // Its folder can be gone, for example after Delete all meetings.
    let gone = guard.ended.take_if(|ended| !real_dir(&ended.dir));
    if let Some(ended) = &mut guard.ended {
        ended.session = session;
        ended.resumed_at = Some(offset_ms);
    }
    if let Some((lost, _)) = &mut guard.lost {
        *lost = session;
    }
    if let Some(gone) = gone {
        guard
            .lost
            .get_or_insert((session, Vec::new()))
            .1
            .extend(gone.offsets);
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
        match &mut guard.ended {
            Some(ended) if dir.parent() == Some(&ended.dir) => {
                ended.offsets.extend(ended.resumed_at);
            }
            ended => {
                *ended = Some(Ended {
                    session,
                    dir,
                    offsets: vec![offset],
                    resumed_at: None,
                });
            }
        }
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

/// The recording is safe, but not in its saved meeting yet.
pub(crate) const AUDIO_WAITS: &str =
    "This session’s audio isn’t in the meeting yet. TalkQTE will try again.";

/// Moves `session`'s finished recording in `state` into kept meeting `id`,
/// saved as `content`.
/// Only one that is lost or has to wait needs a word. Recording can be off.
/// Parts lost before this session are noted with the meeting only.
pub(crate) fn attach_in(
    state: &Mutex<State>,
    store: &Store,
    session: u64,
    id: &str,
    content: &Content,
) -> Option<&'static str> {
    let lost = state
        .lock()
        .ok()
        .and_then(|mut guard| guard.lost.take_if(|(lost, _)| *lost == session));
    for offset in lost.into_iter().flat_map(|(_, offsets)| offsets) {
        let _ = store.note_missing_audio(id, offset);
    }
    let ended = state
        .lock()
        .ok()
        .and_then(|mut guard| take_ended_for(&mut guard, session))?;
    store.let_go_of_recording(&ended.dir);
    match store.attach_recording(id, content, &ended.dir, &ended.offsets) {
        Attached::Saved => None,
        Attached::Waiting => Some(AUDIO_WAITS),
        Attached::Lost => Some("This session’s audio wasn’t saved."),
    }
}

/// The finished recording of `session`, taken out of `state`; any other
/// session's is left where it is.
fn take_ended_for(state: &mut State, session: u64) -> Option<Ended> {
    state.ended.take_if(|ended| ended.session == session)
}

/// Deletes `session`'s finished recording in `state` now: it ended with
/// nothing to keep or under Don't save, so the recording must not wait on disk
/// for the next session or launch. If another session has resumed the meeting
/// since, the recording is that one's and stays.
///
/// The pictures of its shared screens go too.
pub(crate) fn discard_ended_for_in(state: &Mutex<State>, store: &Store, session: u64) {
    discard_audio_for(state, store, session);
    store.discard_pictures(session);
}

fn discard_audio_for(state: &Mutex<State>, store: &Store, session: u64) {
    discard_taken(state, store, |state| take_ended_for(state, session));
}

/// Why a confirmed Discard was refused. It can be tried again.
#[derive(Debug, PartialEq)]
pub(crate) enum DiscardRefused {
    /// The text may remain, and any audio does.
    Whole,
    /// The text remains, but its audio is already deleted.
    AudioGone,
}

/// Lets the ended `session`, whose meeting was recorded as `ids`, go. False if
/// the queue could not be checked for another copy of it.
pub(crate) fn let_go_in(
    state: &Mutex<State>,
    store: &Store,
    session: u64,
    ids: &[String],
    how: LetGo,
) -> Result<bool, DiscardRefused> {
    let mut checked = true;
    if how == LetGo::Discarded {
        checked = store.discard_copies(ids).map_err(|_| {
            if audio_gone(state, store, session) {
                DiscardRefused::AudioGone
            } else {
                DiscardRefused::Whole
            }
        })?;
        discard_ended_for_in(state, store, session);
    }
    discard_ended_in(state, store);
    store.leave_pictures(None);
    Ok(checked)
}

/// Whether the ended `session` had audio that is now deleted. A Keep then notes
/// it as missing.
fn audio_gone(state: &Mutex<State>, store: &Store, session: u64) -> bool {
    let dir = state.lock().ok().and_then(|guard| {
        let ended = guard.ended.as_ref().filter(|e| e.session == session)?;
        Some(ended.dir.clone())
    });
    if let Some(dir) = dir {
        if dir.try_exists().unwrap_or(true) {
            return false;
        }
        discard_audio_for(state, store, session);
    }
    state.lock().is_ok_and(|guard| {
        let lost = guard.lost.as_ref();
        lost.is_some_and(|(lost, _)| *lost == session)
    })
}

/// The ended session is left (`LetGo::Left`): deletes its finished recording
/// in `state`, unless its save was wanted and failed. Then it waits on disk
/// with the recovery copy that names it.
pub(crate) fn discard_ended_in(state: &Mutex<State>, store: &Store) {
    let dir = state
        .lock()
        .ok()
        .and_then(|guard| Some(guard.ended.as_ref()?.dir.clone()));
    if let Some(dir) = dir.filter(|dir| store.recording_waits(dir)) {
        store.let_go_of_recording(&dir);
        if let Ok(mut guard) = state.lock() {
            guard.ended = None;
        }
        return;
    }
    discard_taken(state, store, |state| state.ended.take());
}

/// The text can still be kept, by Resume or an explicit Keep, so the loss is
/// remembered.
fn discard_taken(
    state: &Mutex<State>,
    store: &Store,
    take: impl FnOnce(&mut State) -> Option<Ended>,
) {
    let dir = state.lock().ok().and_then(|mut guard| {
        let ended = take(&mut guard)?;
        let mut lost = guard
            .lost
            .take()
            .filter(|(lost, _)| *lost == ended.session)
            .map_or_else(Vec::new, |(_, offsets)| offsets);
        lost.extend(ended.offsets);
        guard.lost = Some((ended.session, lost));
        Some(ended.dir)
    });
    if let Some(dir) = dir {
        store.discard_recording(&dir);
    }
}

/// The recording of `session`, running or finished, as the recovery file
/// names it. For a resumed unsaved meeting that is the first part's folder,
/// which holds the later parts too.
pub(crate) fn recovered_audio_in(
    state: &Mutex<State>,
    session: u64,
    offset_ms: u64,
) -> Option<RecoveredAudio> {
    let state = state.lock().ok()?;
    let (dir, offset_ms) = match (&state.ended, &state.live) {
        (Some(ended), _) if ended.session == session => {
            (ended.dir.as_path(), *ended.offsets.first()?)
        }
        (_, Some((live, recorder))) if *live == session => (recorder.dir(), offset_ms),
        _ => return None,
    };
    Some(RecoveredAudio {
        folder: folder_name(dir)?,
        offset_ms,
    })
}

/// A recovered transcript was kept as meeting `id`: its recording joins it.
pub(crate) fn attach_recovered(store: &Store, copy: &Recovery, audio: &RecoveredAudio, id: &str) {
    if let Some(dir) = store.recording_dir(&audio.folder) {
        store.attach_recording(id, &copy.content, &dir, &[audio.offset_ms]);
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
            ended: Some(Ended {
                session: 7,
                dir: PathBuf::from("/history/.recording/a"),
                offsets: vec![0],
                resumed_at: None,
            }),
            lost: None,
        };
        assert!(take_ended_for(&mut state, 8).is_none());
        assert!(state.ended.is_some());
        assert_eq!(
            take_ended_for(&mut state, 7).map(|ended| ended.dir),
            Some(PathBuf::from("/history/.recording/a"))
        );
        assert!(state.ended.is_none());
        assert!(take_ended_for(&mut state, 7).is_none());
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
