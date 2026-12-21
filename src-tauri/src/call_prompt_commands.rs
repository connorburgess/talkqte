//! The call-starting prompt's commands and its macOS watcher thread. The
//! settings are the main window's; the companion can only answer an offer.

use crate::{
    call_prompt::{Answer, CallEndAnswer, Settings},
    AppState,
};
#[cfg(target_os = "macos")]
use tauri::Manager;

fn main_only(window: &tauri::WebviewWindow) -> Result<(), String> {
    (window.label() == "main")
        .then_some(())
        .ok_or_else(|| "Only the notebook can change this.".into())
}

fn changed(app: &tauri::AppHandle, runtime: &mut crate::Runtime) {
    crate::publish(app, runtime);
}

#[tauri::command]
pub(crate) fn call_prompt_settings(
    window: tauri::WebviewWindow,
    state: tauri::State<AppState>,
) -> Result<Settings, String> {
    main_only(&window)?;
    let runtime = state.0.lock().map_err(|_| "The session is unavailable.")?;
    Ok(runtime.call_prompt.settings().clone())
}

/// Turn the prompt or auto-start on or off; the choice is saved. Off stops
/// every read of the microphone's in-use state and the frontmost application.
#[tauri::command]
pub(crate) fn set_call_prompt(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    state: tauri::State<AppState>,
    enabled: Option<bool>,
    auto_start: Option<bool>,
) -> Result<Settings, String> {
    main_only(&window)?;
    if crate::settings::lab_run() && (enabled == Some(true) || auto_start == Some(true)) {
        return Err("Lab runs do not enable the call-starting offer or automatic start.".into());
    }
    let settings = {
        let mut runtime = state.0.lock().map_err(|_| "The session is unavailable.")?;
        let mut did_change = false;
        if let Some(enabled) = enabled {
            did_change |= runtime.call_prompt.set_enabled(enabled);
        }
        if let Some(auto_start) = auto_start {
            did_change |= runtime.call_prompt.set_auto_start(auto_start);
        }
        if did_change {
            changed(&app, &mut runtime);
        }
        crate::settings_commands::record_call_prompt(&app, &runtime.call_prompt);
        runtime.call_prompt.settings().clone()
    };
    crate::companion::refresh(&app);
    Ok(settings)
}

#[tauri::command]
pub(crate) fn clear_call_prompt_apps(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    state: tauri::State<AppState>,
) -> Result<Settings, String> {
    main_only(&window)?;
    let mut runtime = state.0.lock().map_err(|_| "The session is unavailable.")?;
    runtime.call_prompt.clear_not_for();
    crate::settings_commands::record_call_prompt(&app, &runtime.call_prompt);
    Ok(runtime.call_prompt.settings().clone())
}

/// The companion's answer to offer `id`. Start immediately begins a live
/// session (or opens the notebook if keys are missing).
#[tauri::command]
pub(crate) fn respond_to_call_prompt(
    app: tauri::AppHandle,
    state: tauri::State<AppState>,
    id: u64,
    answer: Answer,
) -> Result<(), String> {
    let start = {
        let mut runtime = state.0.lock().map_err(|_| "The session is unavailable.")?;
        let start = runtime
            .call_prompt
            .answer(id, answer, std::time::Instant::now());
        // Not for this app and Don't ask again are saved choices.
        crate::settings_commands::record_call_prompt(&app, &runtime.call_prompt);
        changed(&app, &mut runtime);
        start
    };
    crate::companion::refresh(&app);
    if let Some(_preselect) = start {
        if crate::live_unavailable().is_some() {
            // Keys are missing: bring the notebook forward so the person sees why.
            crate::menu_bar::show_notebook(&app);
        } else {
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                let _ = crate::start_live_session_now(app, None, false, None).await;
            });
        }
    }
    Ok(())
}

// Claim the capture handles while the prompt and session are still protected
// by the same runtime lock. Delayed cleanup must never look up the next session.
#[derive(Default)]
struct CallEndUpdate {
    changed: bool,
    stop: Option<crate::Live>,
}

fn answer_call_end(runtime: &mut crate::Runtime, id: u64, answer: CallEndAnswer) -> CallEndUpdate {
    let outcome = runtime.call_prompt.answer_call_end(id, answer);
    CallEndUpdate {
        changed: outcome.changed,
        stop: if outcome.stop_and_save {
            runtime.take_live_for_stop()
        } else {
            None
        },
    }
}

#[cfg(any(target_os = "macos", test))]
fn observe_live_speech(runtime: &mut crate::Runtime, now: std::time::Instant) -> CallEndUpdate {
    let speech = runtime.call_prompt.observe_speech(
        runtime.engine.session(),
        runtime.engine.lines_heard(),
        now,
    );
    let stop = if speech.auto_save {
        let note = match speech.auto_save_reason {
            Some(crate::call_prompt::CallEndReason::CallEnded) => {
                "TalkQTE stopped automatically because the “Call ended” prompt went unanswered."
                    .to_string()
            }
            _ => format!(
                "TalkQTE stopped automatically because the “No final transcript lines” prompt went unanswered. Neither source supplied a new final line for at least {} minutes before the prompt appeared.",
                crate::call_prompt::NO_SPEECH_PROMPT.as_secs() / 60
            ),
        };
        runtime.engine.note_ended_automatically(&note);
        runtime.take_live_for_stop()
    } else {
        None
    };
    CallEndUpdate {
        changed: speech.changed || speech.auto_save,
        stop,
    }
}

// Draining transcription takes the runtime lock again, so finish outside it.
async fn finish_call_end(app: tauri::AppHandle, live: crate::Live) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || crate::finish_live_with(&app, live, true, true))
        .await
        .map_err(|_| "Could not finish the live session.".into())
}

/// The companion's answer to a dock stop prompt `id`.
#[tauri::command]
pub(crate) async fn respond_to_call_end_prompt(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    id: u64,
    answer: CallEndAnswer,
) -> Result<(), String> {
    let stop = {
        let mut runtime = state.0.lock().map_err(|_| "The session is unavailable.")?;
        let update = answer_call_end(&mut runtime, id, answer);
        if update.changed {
            changed(&app, &mut runtime);
        }
        update.stop
    };
    crate::companion::refresh(&app);
    if let Some(live) = stop {
        finish_call_end(app, live).await?;
    }
    Ok(())
}

/// Read the local call metadata signals while the prompt or auto-start is on,
/// or while a live session is running (for call-end detection). Nothing at all
/// is read otherwise. The reads happen without the runtime lock.
#[cfg(target_os = "macos")]
pub(crate) fn install(app: &tauri::AppHandle) {
    if crate::settings::lab_run() {
        return;
    }
    let app = app.clone();
    let _ = std::thread::Builder::new()
        .name("talkqte-call-prompt".into())
        .spawn(move || loop {
            std::thread::sleep(crate::call_prompt::POLL);
            let state = app.state::<AppState>();
            if !state.0.lock().is_ok_and(|runtime| {
                runtime.call_prompt.watching() || runtime.live_session_running()
            }) {
                continue;
            }
            let signals = crate::call_prompt::native::read();
            let can_auto_start = !crate::settings::lab_run() && crate::live_unavailable().is_none();
            let microphone_busy = app
                .state::<crate::microphone::Controller>()
                .try_not_capturing()
                != Some(true)
                || app.state::<crate::dictation::Controller>().is_active();
            let own_camera_preview = app
                .state::<crate::camera_check::Controller>()
                .try_not_capturing()
                != Some(true);
            let Ok(mut runtime) = state.0.lock() else {
                continue;
            };
            let live_session = runtime
                .live_session_running()
                .then(|| runtime.engine.session());
            let busy = microphone_busy || runtime.live_session_open();
            let observation = runtime.call_prompt.observe_session_with_camera_preview(
                &signals,
                live_session,
                busy,
                own_camera_preview,
                can_auto_start,
                std::time::Instant::now(),
            );
            // Known-call hangup stops cleanly after CALL_END_AUTO_SAVE unless
            // call media resumes or Keep recording was pressed; the no-speech
            // backstop waits NO_SPEECH_PROMPT + AUTO_SAVE_AFTER_PROMPT and is
            // withdrawn by a new final transcript line.
            let speech = if live_session.is_some() {
                observe_live_speech(&mut runtime, std::time::Instant::now())
            } else {
                CallEndUpdate::default()
            };
            if observation.prompt_changed || observation.call_end_changed || speech.changed {
                changed(&app, &mut runtime);
            }
            let auto_start = observation.auto_start;
            let should_refresh = observation.prompt_changed
                || observation.call_end_changed
                || speech.changed
                || auto_start.is_some();
            drop(runtime);
            if should_refresh {
                crate::companion::refresh(&app);
            }
            if let Some(live) = speech.stop {
                let app = app.clone();
                tauri::async_runtime::spawn(async move {
                    let _ = finish_call_end(app, live).await;
                });
            }
            if auto_start.is_some() {
                let app = app.clone();
                tauri::async_runtime::spawn(async move {
                    let _ = crate::start_live_session_now(app, None, true, None).await;
                });
            }
        });
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn install(_: &tauri::AppHandle) {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::call_prompt::{
        Frontmost, Signals, AUTO_SAVE_AFTER_PROMPT, CALL_END_AUTO_SAVE, CALL_END_GRACE,
        NO_SPEECH_PROMPT,
    };
    use std::time::{Duration, Instant};

    fn start(runtime: &mut crate::Runtime, microphone: u64) -> u64 {
        let ticket = runtime.begin_live_start().unwrap();
        let session = runtime.install_live_start(&ticket).unwrap();
        assert!(runtime.reserve_live_microphone(&ticket.guard(), session, microphone));
        runtime
            .engine
            .update_notes(format!("Fictional session {session}"))
            .unwrap();
        session
    }

    fn quiet_prompt(runtime: &mut crate::Runtime) -> (u64, Instant) {
        let now = Instant::now();
        observe_live_speech(runtime, now);
        let at = now + NO_SPEECH_PROMPT;
        let prompt = observe_live_speech(runtime, at);
        assert!(prompt.changed && prompt.stop.is_none());
        (runtime.call_prompt.call_end_prompt().unwrap().id, at)
    }

    fn check_claim(
        runtime: &mut crate::Runtime,
        session: u64,
        update: CallEndUpdate,
        reason: Option<&str>,
    ) {
        // Hold cleanup as if the blocking worker has not run yet. No other
        // Stop can take these handles and no new start can slip into the gap.
        assert!(update.changed);
        let live = update.stop.unwrap();
        assert_eq!(live.session, session);
        assert_eq!(live.microphone, Some(17));
        assert!(runtime.engine.is_live_stopping());
        assert!(runtime.begin_live_start().is_err());
        assert!(runtime.take_live_for_stop().is_none());
        assert!(runtime.engine.finish_live_stop(live.session));

        let kept = runtime.engine.keepable_meeting(false).unwrap();
        assert_eq!(kept.notes, format!("Fictional session {session}"));
        let resumed = runtime.engine.resume_point(None, false).unwrap();
        assert_eq!(resumed.reason, kept.ended_automatically);
        match reason {
            Some(reason) => assert!(kept.ended_automatically.unwrap().contains(reason)),
            None => assert!(kept.ended_automatically.is_none()),
        }

        let next = start(runtime, 27);
        assert_ne!(next, session);
        assert!(!runtime.engine.finish_live_stop(live.session));
        assert!(runtime.live_session_running());
        assert_eq!(runtime.live.as_ref().unwrap().microphone, Some(27));
    }

    #[test]
    fn dock_stop_claims_the_prompt_session_before_cleanup_is_scheduled() {
        let mut runtime = crate::Runtime::default();
        let session = start(&mut runtime, 17);
        let (id, _) = quiet_prompt(&mut runtime);
        let update = answer_call_end(&mut runtime, id, CallEndAnswer::StopAndSave);
        check_claim(&mut runtime, session, update, None);

        let (replacement, _) = quiet_prompt(&mut runtime);
        let stale = answer_call_end(&mut runtime, id, CallEndAnswer::StopAndSave);
        assert!(!stale.changed && stale.stop.is_none());
        let keep = answer_call_end(&mut runtime, replacement, CallEndAnswer::KeepRecording);
        assert!(keep.changed && keep.stop.is_none());
        assert!(runtime.live_session_running());
        assert_eq!(runtime.live.unwrap().microphone, Some(27));
    }

    #[test]
    fn missing_final_lines_timeout_claims_the_original_capture_before_unlock() {
        let mut runtime = crate::Runtime::default();
        let session = start(&mut runtime, 17);
        let (_, at) = quiet_prompt(&mut runtime);
        let update = observe_live_speech(&mut runtime, at + AUTO_SAVE_AFTER_PROMPT);
        check_claim(
            &mut runtime,
            session,
            update,
            Some("“No final transcript lines” prompt went unanswered"),
        );
    }

    #[test]
    fn hangup_timeout_claims_the_original_capture_before_unlock() {
        let mut runtime = crate::Runtime::default();
        let session = start(&mut runtime, 17);
        let now = Instant::now();
        let call = Signals {
            microphone_in_use: true,
            active_mic_apps: vec![Frontmost {
                bundle_id: "com.tinyspeck.slackmacgap".into(),
                name: "Slack".into(),
            }],
            ..Signals::default()
        };
        runtime
            .call_prompt
            .observe_session(&call, Some(session), true, false, now);
        observe_live_speech(&mut runtime, now);
        let inactive = now + Duration::from_secs(60);
        for at in [inactive, inactive + CALL_END_GRACE] {
            runtime.call_prompt.observe_session(
                &Signals::default(),
                Some(session),
                true,
                false,
                at,
            );
        }
        let update =
            observe_live_speech(&mut runtime, inactive + CALL_END_GRACE + CALL_END_AUTO_SAVE);
        check_claim(
            &mut runtime,
            session,
            update,
            Some("“Call ended” prompt went unanswered"),
        );
    }
}
