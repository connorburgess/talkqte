#[cfg(all(
    feature = "native-acceptance-host",
    any(not(debug_assertions), not(target_os = "macos"))
))]
compile_error!("native-acceptance-host is available only in debug macOS builds");
#[cfg(feature = "native-acceptance-host")]
mod native_acceptance;

// `native-audio-spike` reads launch settings that list applications and start
// capture with the scope notice taken as acknowledged. It exists for debug
// lab builds only: a release build with it must not exist.
#[cfg(all(not(debug_assertions), feature = "native-audio-spike"))]
compile_error!("native-audio-spike is a development feature; never build a release with it");

/// Marks an executable built with `native-audio-spike`, so the release
/// pre-flight can tell a development build from its bytes
/// (`scripts/release-preflight.mjs`).
#[cfg(feature = "native-audio-spike")]
#[used]
static DEVELOPMENT_MARKER: [u8; 46] = *b"talkqte-development-feature:native-audio-spike";

pub mod anthropic_api;
pub mod application_audio;
#[cfg(any(target_os = "macos", windows))]
mod application_audio_host;
pub mod audio_recording;
pub mod audio_tap;
pub mod build_info;
pub mod calendar;
pub mod calendar_agenda;
mod calendar_agenda_commands;
#[cfg(target_os = "macos")]
mod calendar_agenda_macos;
mod calendar_commands;
mod calendar_series_commands;
pub mod call_prompt;
mod call_prompt_commands;
pub mod camera_check;
mod camera_check_commands;
#[cfg(target_os = "macos")]
mod camera_check_macos;
mod capture_control;
#[cfg(feature = "claude-cli")]
pub mod claude_cli;
mod companion;
#[cfg(target_os = "macos")]
mod companion_macos;
#[cfg(windows)]
mod companion_windows;
pub mod context;
mod context_import;
pub mod context_refresh;
mod context_runtime;
#[cfg(test)]
mod cue_budget_tests;
pub mod cue_evaluator;
pub mod cue_outcome_history;
#[cfg(all(
    debug_assertions,
    target_os = "macos",
    feature = "native-audio-spike",
    feature = "lab-evaluator"
))]
mod dev_lab_source;
#[cfg(all(
    debug_assertions,
    any(feature = "claude-cli", feature = "lab-evaluator"),
    feature = "native-audio-spike"
))]
mod dev_model;
#[cfg(all(
    debug_assertions,
    target_os = "macos",
    feature = "native-audio-spike",
    feature = "lab-evaluator"
))]
mod dev_off;
#[cfg(all(
    debug_assertions,
    target_os = "macos",
    feature = "native-audio-spike",
    feature = "lab-evaluator"
))]
mod dev_source_observation;
#[cfg(all(
    debug_assertions,
    target_os = "macos",
    feature = "native-audio-spike",
    feature = "lab-evaluator"
))]
mod dev_stop;
#[cfg(debug_assertions)]
mod dev_user_name;
pub mod dictation;
pub mod direct_calendar;
mod direct_calendar_commands;
pub mod echo_cancel;
pub mod engine;
mod export_file;
pub mod fireflies;
mod fireflies_commands;
pub mod fireflies_host;
pub mod gemini_api;
pub mod granola;
pub mod integration_catalog;
#[cfg(all(
    debug_assertions,
    target_os = "macos",
    feature = "native-audio-spike",
    feature = "lab-evaluator"
))]
mod lab_evaluator;
pub mod live;
#[cfg(not(feature = "native-acceptance-host"))]
mod live_admission;
mod live_control;
pub mod live_list;
mod live_source;
pub mod llm_provider;
mod login_item;
pub mod meet_names;
mod meet_names_commands;
#[cfg(target_os = "macos")]
mod meet_names_macos;
pub mod meeting_history;
mod meeting_history_commands;
pub mod meeting_notes;
mod meeting_notes_commands;
mod meeting_qa;
mod meeting_qa_commands;
pub mod meetings_for_ai_apps;
mod meetings_for_ai_apps_commands;
mod menu_bar;
mod microphone;
#[cfg(target_os = "macos")]
mod microphone_macos_aec;
#[cfg(target_os = "macos")]
mod native_session_clock;
#[cfg(target_os = "macos")]
mod native_source;
mod notes_allowance;
pub mod notes_file;
pub mod openai_api;
#[cfg(test)]
mod own_key_selected_tests;
mod permission_check;
pub mod platform;
#[cfg(test)]
pub mod playback;
pub mod prepared_meetings;
mod processing_commands;
pub mod processing_reviews;
mod provider_key_commands;
pub mod provider_keys;
mod recording_lifecycle;
mod saved_meeting_notes;
mod screen_pictures;
mod screen_reader;
mod screen_reader_commands;
#[cfg(target_os = "macos")]
mod screen_reader_macos;
pub mod screen_text;
#[cfg(any(
    test,
    all(
        debug_assertions,
        target_os = "macos",
        feature = "lab-evaluator",
        feature = "native-audio-spike"
    )
))]
mod selected_attestation;
pub mod settings;
mod settings_commands;
#[cfg(any(target_os = "macos", windows))]
mod source_feed;
mod speaker_name_commands;
mod speaker_name_suggestions;
pub mod system_audio_tap;
pub mod timing_log;
pub mod transcription;
mod update_commands;
mod updates;

use engine::{CompanionPosition, Engine, QuestionSize, Response, Sensitivity};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};
use tauri::{Emitter, Manager};
use tauri_plugin_dialog::DialogExt;

struct Runtime {
    engine: Engine,
    last_tick: Instant,
    /// Active time below one millisecond, retained across syncs.
    tick_remainder: Duration,
    tick_session: u64,
    export: Option<String>,
    /// The running live session, if any. Finish it outside this lock, because
    /// delivering transcript lines takes the lock.
    live: Option<Live>,
    live_start: live_control::StartGate,
    #[cfg(all(
        debug_assertions,
        target_os = "macos",
        feature = "native-audio-spike",
        feature = "lab-evaluator"
    ))]
    lab_stop_drains: dev_stop::Drains,
    /// The approved application-audio source feeding the live session, if
    /// any. Dropping it cancels that source's operation.
    live_source: Option<live_source::LiveSource>,
    /// A live session started for an application source alone, if any.
    source_session: Option<live_source::SourceSession>,
    /// The Deepgram budget of the running microphone session, made by its
    /// start, so an application joining that session spends the same one.
    live_budget: Option<(u64, transcription::cloud::Budget)>,
    /// The listed application the development join setting will attach to
    /// the next microphone session, which is then declared with it. Taken by
    /// that one session.
    dev_join_application: Option<application_audio::Application>,
    /// The join setting declared its application once; it never does again.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    dev_join_declared: bool,
    /// The call-starting prompt: on by default (off in lab runs).
    call_prompt: call_prompt::Watcher,
    /// Opt-in macOS Calendar pre-call prompt: off unless the person turns it on.
    calendar: calendar::Watcher,
    calendar_agenda: calendar_agenda::Agenda,
    /// The running session's reader of the meeting window, if it has one.
    screen_reader: screen_reader::Slot,
    /// Matched calendar event title passed to the next live session start.
    pending_calendar_title: Option<String>,
    /// That event's start and end, when it was the only candidate: the
    /// agenda time check's meeting. In memory only.
    pending_calendar_window: Option<(i64, i64)>,
    /// The Home agenda meeting being prepared: while set, the notebook's
    /// notes, focus, and session type are that meeting's and are saved for it.
    prepared: Option<prepared_meetings::Selected>,
    /// The prepared meeting's other attendees (names, sides), keyed by its
    /// prepared key: in memory only, never saved or sent to a provider,
    /// handed to that meeting's live session at start and cleared when
    /// another meeting is prepared, on Unselect, when the setting is turned
    /// off and on calendar disconnect.
    prepared_attendees: Option<(String, speaker_name_suggestions::attendees::Roster)>,
    /// Incremented whenever attendee data is cleared (calendar disconnect or
    /// turning attendee sides off) so an in-flight prepared-attendee read that
    /// started before the clear cannot re-install stale attendees afterwards.
    attendee_clear_epoch: u64,
    /// The free working copy of notes, focus, and session type, set aside
    /// while a meeting is prepared; restored on Unselect, or at the next
    /// session that does not start from a prepared meeting.
    free_copy: Option<WorkingCopy>,
    /// End-of-call prompt for the floating companion when a non-empty live
    /// session ends.
    end_prompt: Option<engine::EndPrompt>,
    /// A source-only live session ended during `sync`, waiting to notify
    /// `meeting_history_commands::on_live_session_ended` outside the lock.
    ended_source_session: Option<u64>,
    processing_reviews: processing_reviews::Reviews,
    processing_status: engine::ProcessingTracker,
    /// Prior notes the user imported this session, in memory only.
    context: context::ContextStore,
    /// Source IDs of kept meetings (`Provider::History`) auto-selected for
    /// this session.
    pub(crate) auto_context_ids: std::collections::HashSet<String>,
    /// Source IDs of kept meetings explicitly removed during this session,
    /// so auto-selection never re-adds them.
    pub(crate) dismissed_auto_context_ids: std::collections::HashSet<String>,
    /// The latest ranking of prior context asked for, and the latest one
    /// applied. An older ranking never replaces a newer one, and a start
    /// waits for the one still out.
    auto_context_asked: u64,
    auto_context_done: u64,
    /// A listed note source kept for selection, retry, or cancellation.
    pending_import: Option<context_import::PendingImport>,
    /// Identity of the latest explicit file read; cancellation/replacement wins.
    pending_file_pick: Option<Arc<()>>,
    /// The explicit Granola update check and what it last found.
    refresh: context_refresh::Refresh,
    /// The Granola session for this app run, once the person has signed in.
    granola: Option<granola::Shared>,
    /// Set while a Granola sign-in waits for the browser; cleared to cancel.
    granola_sign_in: Option<Arc<AtomicBool>>,
}

impl Default for Runtime {
    fn default() -> Self {
        Self {
            engine: Engine::default(),
            last_tick: Instant::now(),
            tick_remainder: Duration::ZERO,
            tick_session: 0,
            export: None,
            live: None,
            live_start: live_control::StartGate::default(),
            #[cfg(all(
                debug_assertions,
                target_os = "macos",
                feature = "native-audio-spike",
                feature = "lab-evaluator"
            ))]
            lab_stop_drains: dev_stop::Drains::default(),
            live_source: None,
            source_session: None,
            live_budget: None,
            dev_join_application: None,
            dev_join_declared: false,
            call_prompt: call_prompt::Watcher::default(),
            calendar: calendar::Watcher::default(),
            calendar_agenda: calendar_agenda::Agenda::default(),
            screen_reader: screen_reader::Slot::default(),
            pending_calendar_title: None,
            pending_calendar_window: None,
            prepared: None,
            prepared_attendees: None,
            attendee_clear_epoch: 0,
            free_copy: None,
            end_prompt: None,
            ended_source_session: None,
            processing_reviews: processing_reviews::Reviews::default(),
            processing_status: engine::ProcessingTracker::default(),
            context: context::ContextStore::default(),
            auto_context_ids: std::collections::HashSet::new(),
            dismissed_auto_context_ids: std::collections::HashSet::new(),
            auto_context_asked: 0,
            auto_context_done: 0,
            pending_import: None,
            pending_file_pick: None,
            refresh: context_refresh::Refresh::default(),
            granola: None,
            granola_sign_in: None,
        }
    }
}

impl Runtime {
    fn sync(&mut self) {
        self.sync_at(Instant::now());
    }

    /// The Markdown a person reviews before saving, kept so the save dialog
    /// writes exactly that text. It is the notes, plus the session's
    /// transcript and cues only when the person chose to keep the meeting. A
    /// running live session is refused, and refusing it drops any earlier
    /// preview.
    #[cfg(test)]
    fn prepare_export(&mut self) -> Result<String, String> {
        self.prepare_export_with_selection(None)
    }

    fn prepare_export_with_selection(
        &mut self,
        selection: Option<&engine::ExportSelection>,
    ) -> Result<String, String> {
        // Block export during capture. Local recovery is handled separately.
        if self.engine.state.live
            && matches!(
                self.engine.state.status,
                engine::Status::Running | engine::Status::Paused
            )
        {
            self.export = None;
            return Err("End the live session before exporting.".into());
        }
        let markdown = self.engine.markdown_with_selection(selection);
        self.export = Some(markdown.clone());
        Ok(markdown)
    }

    fn sync_at(&mut self, now: Instant) {
        let delta = now.duration_since(self.last_tick);
        self.last_tick = now;
        if self.tick_session != self.engine.session() {
            // Replay and a replacement engine each issue a new session ID.
            self.tick_session = self.engine.session();
            self.tick_remainder = Duration::ZERO;
        }
        if self.engine.state.status == engine::Status::Running {
            let elapsed = delta + self.tick_remainder;
            let millis = elapsed.as_millis();
            self.tick_remainder =
                Duration::from_nanos(u64::from(elapsed.subsec_nanos() % 1_000_000));
            self.engine
                .advance(u64::try_from(millis).unwrap_or(u64::MAX));
        } else {
            // The close request's reply may land after the session ended.
            self.engine.poll_live_list();
        }
        self.processing_reviews.reconcile(&self.engine);
        self.reconcile_live_source();
    }

    /// Read the same live clock arithmetic as `sync_at` without advancing the
    /// engine, polling a provider or reconciling capture. A transport worker
    /// calls this only after obtaining the Runtime lock without waiting.
    #[cfg(all(
        debug_assertions,
        target_os = "macos",
        feature = "native-audio-spike",
        feature = "lab-evaluator"
    ))]
    fn lab_clock_at(&self, now: Instant) -> Option<lab_evaluator::ClockSample> {
        let session = self.engine.session();
        if !self.engine.state.live
            || self.engine.state.status != engine::Status::Running
            || self.engine.is_live_stopping()
            || self.live.as_ref()?.session != session
        {
            return None;
        }
        let remainder = if self.tick_session == session {
            self.tick_remainder
        } else {
            Duration::ZERO
        };
        let delta = now.checked_duration_since(self.last_tick)?;
        let millis = delta.checked_add(remainder)?.as_millis();
        let elapsed_ms = self
            .engine
            .state
            .elapsed_ms
            .saturating_add(u64::try_from(millis).unwrap_or(u64::MAX))
            .min(self.engine.state.duration_ms);
        Some(lab_evaluator::ClockSample {
            session_id: session,
            elapsed_ms,
        })
    }
}

struct AppState(Mutex<Runtime>);

#[cfg(all(
    debug_assertions,
    target_os = "macos",
    feature = "native-audio-spike",
    feature = "lab-evaluator"
))]
fn sample_lab_clock(state: &Mutex<Runtime>) -> Option<lab_evaluator::ClockSample> {
    let runtime = state.try_lock().ok()?;
    // Sample after acquiring the lock: never estimate from a cached tick or
    // from an Instant older than a concurrently completed clock update.
    runtime.lab_clock_at(Instant::now())
}

// Emit while holding the state lock, preserving revision order across commands/ticks.
fn publish(app: &tauri::AppHandle, runtime: &mut Runtime) {
    // Every start comes through here before the notebook sees its text.
    meeting_history_commands::keep_last_edits(app, runtime);
    runtime.engine.sync_audio_approved();
    let _ = app.emit_to("main", "session:changed", &runtime.engine.state);
    let cue_state = meeting_history_commands::companion_snapshot(app, runtime);
    let emitted = app.emit_to("cue", "cue:changed", &cue_state).is_ok();
    #[cfg(all(
        debug_assertions,
        target_os = "macos",
        feature = "native-audio-spike",
        feature = "lab-evaluator"
    ))]
    lab_evaluator::observe_published(&runtime.engine, &cue_state, emitted);
    // Publication success is not evidence that the companion painted a cue.
    let _ = emitted;
    timing_log::observe_published(&runtime.engine);
    publish_processing(app, runtime);
    if let Some(session) = runtime.ended_source_session.take() {
        let handle = app.clone();
        tauri::async_runtime::spawn_blocking(move || {
            meeting_history_commands::on_live_session_ended(&handle, session);
        });
    }
}

fn capture_state(snapshot: Option<microphone::Snapshot>) -> engine::CaptureState {
    use engine::CaptureState;
    use microphone::Status;
    match snapshot {
        None => CaptureState::Unknown,
        Some(s) => match s.status {
            Status::Off => CaptureState::Off,
            Status::Starting => CaptureState::Starting,
            Status::Listening => CaptureState::Running,
            Status::Stopping => CaptureState::Stopping,
            Status::Error if s.can_start => CaptureState::Off,
            Status::Error => CaptureState::Stopping,
        },
    }
}

fn publish_processing(app: &tauri::AppHandle, runtime: &mut Runtime) -> engine::ProcessingSnapshot {
    // Never wait behind device startup/teardown while holding Runtime. Unknown
    // remains explicit; neither engine End nor a busy lock confirms capture off.
    let controller = app.state::<microphone::Controller>();
    let (generation, microphone) = controller.control_snapshot();
    let capture = capture_state(microphone);
    #[cfg(any(target_os = "macos", windows))]
    let source = application_audio_host::source_status(app).map(|source| {
        let combined = application_audio_host::overall_capture(capture, source.phase);
        (combined, (capture, source))
    });
    #[cfg(not(any(target_os = "macos", windows)))]
    let source: Option<(
        engine::CaptureState,
        (engine::CaptureState, engine::SourceCapture),
    )> = None;
    let (capture, source) = match source {
        Some((combined, source)) => (combined, Some(source)),
        None => (capture, None),
    };
    let (operation, mut startup) = runtime
        .live_start
        .control()
        .unwrap_or((None, engine::StartupState::Unknown));
    // Loading describes the model, not microphone permission/startup.
    if runtime.live.is_some() && startup == engine::StartupState::Loading {
        startup = engine::StartupState::Idle;
    }
    let target = engine::StopTarget {
        operation,
        microphone: generation.to_string(),
    };
    let (snapshot, changed) = runtime.processing_status.update_with_source(
        &runtime.engine,
        capture,
        target,
        startup,
        source,
    );
    if changed {
        let _ = app.emit_to("main", "processing:changed", &snapshot);
    }
    snapshot
}

#[tauri::command]
fn processing_snapshot(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    state: tauri::State<AppState>,
) -> Result<engine::ProcessingSnapshot, String> {
    if window.label() != "main" {
        return Err("Processing status is available in the notebook only.".into());
    }
    let mut runtime = state
        .0
        .lock()
        .map_err(|_| "Processing status is unavailable.")?;
    Ok(publish_processing(&app, &mut runtime))
}

fn change(
    app: &tauri::AppHandle,
    state: &AppState,
    action: impl FnOnce(&mut Engine) -> Result<(), String>,
) -> Result<(), String> {
    change_runtime(app, state, |runtime| action(&mut runtime.engine))
}

fn change_runtime(
    app: &tauri::AppHandle,
    state: &AppState,
    action: impl FnOnce(&mut Runtime) -> Result<(), String>,
) -> Result<(), String> {
    let mut runtime = state
        .0
        .lock()
        .map_err(|_| "The session is unavailable. Please restart TalkQTE.")?;
    runtime.sync();
    let result = action(&mut runtime);
    let Runtime {
        engine,
        processing_reviews,
        ..
    } = &mut *runtime;
    processing_reviews.reconcile(engine);
    publish(app, &mut runtime);
    drop(runtime);
    companion::refresh(app);
    result
}

/// A change to a saved display choice or the name: applied as any change,
/// then that one setting, as the engine now holds it, is written to the
/// settings file. Only the field the person changed is saved, so a
/// development launch setting applied over the file is never written.
fn change_setting(
    app: &tauri::AppHandle,
    state: &AppState,
    action: impl FnOnce(&mut Engine) -> Result<(), String>,
    save: impl FnOnce(&engine::Snapshot, &mut settings::Settings),
) -> Result<(), String> {
    change(app, state, action)?;
    if let Ok(runtime) = state.0.lock() {
        settings_commands::record(app, |settings| save(&runtime.engine.state, settings));
    }
    Ok(())
}

#[tauri::command]
fn snapshot(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    state: tauri::State<AppState>,
) -> Result<serde_json::Value, String> {
    let runtime = state.0.lock().map_err(|_| "The session is unavailable.")?;
    if window.label() == "cue" {
        serde_json::to_value(meeting_history_commands::companion_snapshot(&app, &runtime))
    } else {
        serde_json::to_value(&runtime.engine.state)
    }
    .map_err(|_| "Could not read the session.".into())
}

/// The engine for a new live session: the lab's backend when a lab launch
/// selects it; with the `claude-cli` development feature the Claude Code
/// backend; otherwise the Anthropic API with the person's own key when one is
/// stored, or the plain engine with no cue backend. Each sends nothing until
/// the person approves the session review.
pub(crate) fn live_engine(sources: &engine::SessionSources) -> Engine {
    // "Mentioned you" follows the person's setting, carried over from the
    // engine it replaces (`carry_over`).
    live_engine_backend(sources)
}

fn live_engine_backend(sources: &engine::SessionSources) -> Engine {
    #[cfg(all(
        debug_assertions,
        target_os = "macos",
        feature = "native-audio-spike",
        feature = "lab-evaluator"
    ))]
    if lab_evaluator::selected() {
        // An explicit malformed selection stays unavailable in the lab path;
        // only an absent selector may use the existing default below.
        return lab_evaluator::connected_engine(sources);
    }
    #[cfg(feature = "claude-cli")]
    return claude_cli::connected_engine(sources);
    #[cfg(not(feature = "claude-cli"))]
    {
        let model = llm_provider::resolved_cue_model();
        let key_provider = model.provider.key_provider();
        if provider_keys::global().is_set(key_provider) {
            // The person's own key: sends nothing until the session review is
            // approved, and never falls back to another service.
            match model.provider {
                llm_provider::CueProvider::Anthropic => {
                    anthropic_api::connected_engine_for(model, sources)
                }
                llm_provider::CueProvider::OpenAi => openai_api::connected_engine(model, sources),
                llm_provider::CueProvider::Gemini => gemini_api::connected_engine(model, sources),
            }
        } else {
            let _ = sources;
            Engine::live()
        }
    }
}

/// Hands a source's turn in progress to the engine, and the companion's
/// transcript peek only while it is open. Nothing is kept or sent.
fn publish_forming(
    app: &tauri::AppHandle,
    session: u64,
    origin: engine::LineOrigin,
    forming: transcription::cloud::Forming,
) {
    let state = app.state::<AppState>();
    let Ok(mut runtime) = state.0.lock() else {
        return;
    };
    runtime.sync();
    if runtime.engine.forming_from(session, origin, forming) {
        publish(app, &mut runtime);
    }
}

/// A fresh engine that keeps the person's display choices and notes.
fn carry_over(previous: &Engine, mut next: Engine) -> Engine {
    let state = &previous.state;
    // Both windows ignore a snapshot older than the last one they saw, so
    // a replacement engine must not start its revisions over: the notebook
    // would keep the old clock and the companion would open for a question
    // it never receives.
    next.state.revision = state.revision;
    next.state.cleared_working_copy = state.cleared_working_copy;
    next.state.text = state.text;
    next.state.replaced = state.replaced.clone();
    next.set_sensitivity(state.sensitivity);
    next.set_overlay(state.overlay_enabled);
    next.set_companion_position(state.companion_position);
    next.set_question_size(state.question_size);
    next.set_mention_cues(state.mention_cues);
    next.set_time_check(state.time_check);
    next.set_record_audio(state.record_audio);
    next.state.notes = state.notes.clone();
    next.state.user_name = state.user_name.clone();
    next.copy_focus_from(previous);
    next.copy_notes_from(previous);
    next.continue_sessions_from(previous);
    next
}

#[tauri::command]
fn set_live_cues_paused(
    app: tauri::AppHandle,
    state: tauri::State<AppState>,
    paused: bool,
) -> Result<(), String> {
    change(&app, &state, |e| e.set_live_cues_paused(paused))
}
/// Turns the live list off or on for this session only; cues and
/// transcription carry on.
#[tauri::command]
fn set_live_list_off(
    app: tauri::AppHandle,
    state: tauri::State<AppState>,
    off: bool,
) -> Result<(), String> {
    change(&app, &state, |e| e.set_live_list_off(off))
}
#[tauri::command]
fn respond_to_cue(
    app: tauri::AppHandle,
    state: tauri::State<AppState>,
    id: String,
    response: Response,
) -> Result<(), String> {
    change(&app, &state, |e| e.respond(&id, response))
}
/// Holds the cue until it is dismissed, from either window.
#[tauri::command]
fn inspect_cue(
    app: tauri::AppHandle,
    state: tauri::State<AppState>,
    id: String,
) -> Result<(), String> {
    change(&app, &state, |e| e.inspect_cue(&id))
}
#[tauri::command]
fn set_companion_position(
    app: tauri::AppHandle,
    state: tauri::State<AppState>,
    value: CompanionPosition,
) -> Result<(), String> {
    // A preset replaces wherever the person dragged the window to, now and
    // at the next launch.
    companion::reset_drag(&app);
    settings_commands::record(&app, |settings| settings.companion_dragged = None);
    change_setting(
        &app,
        &state,
        |e| {
            e.set_companion_position(value);
            Ok(())
        },
        |s, saved| saved.companion_position = s.companion_position,
    )
}
#[tauri::command]
fn set_question_size(
    app: tauri::AppHandle,
    state: tauri::State<AppState>,
    value: QuestionSize,
) -> Result<(), String> {
    change_setting(
        &app,
        &state,
        |e| {
            e.set_question_size(value);
            Ok(())
        },
        |s, saved| saved.question_size = s.question_size,
    )
}
#[tauri::command]
fn update_notes(
    app: tauri::AppHandle,
    state: tauri::State<AppState>,
    notes: String,
    text: u64,
) -> Result<(), String> {
    change(&app, &state, |e| e.edit_notes(text, notes))?;
    save_prepared(&app);
    Ok(())
}
#[tauri::command]
fn set_user_name(
    app: tauri::AppHandle,
    state: tauri::State<AppState>,
    name: Option<String>,
) -> Result<(), String> {
    change_setting(
        &app,
        &state,
        |e| e.set_user_name(name),
        |s, saved| saved.user_name = s.user_name.clone(),
    )
}
#[tauri::command]
fn set_session_mode(
    app: tauri::AppHandle,
    state: tauri::State<AppState>,
    mode: cue_evaluator::SessionMode,
    text: u64,
) -> Result<(), String> {
    if settings::lab_run() || cfg!(feature = "claude-cli") {
        return Err("Session types require the standard own-key cue provider.".into());
    }
    change(&app, &state, |e| {
        e.check_text(text)?;
        e.set_session_mode(mode)
    })?;
    save_prepared(&app);
    Ok(())
}
#[tauri::command]
async fn set_focus(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    lines: Vec<String>,
    text: u64,
) -> Result<(), String> {
    change(&app, &state, |e| e.edit_focus(text, lines))?;
    save_prepared(&app);
    refresh_auto_prior_context_soon(&app);
    Ok(())
}

/// The notebook's notes, focus, and session type, after a prepared meeting
/// is selected or unselected, for the window to show.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct WorkingCopy {
    pub(crate) notes: String,
    pub(crate) focus: Vec<String>,
    pub(crate) session_mode: cue_evaluator::SessionMode,
}

fn working_copy(engine: &Engine) -> WorkingCopy {
    WorkingCopy {
        notes: engine.state.notes.clone(),
        focus: engine.state.focus.clone(),
        session_mode: engine.state.session_mode,
    }
}

/// Shows `copy` in the order the window asked for it, so its saves keep their
/// place and the text its number.
fn apply_working_copy(engine: &mut Engine, copy: WorkingCopy) {
    let _ = engine.update_notes(copy.notes);
    let _ = engine.set_focus(copy.focus);
    let _ = engine.set_session_mode(copy.session_mode);
}

impl Runtime {
    fn prepared_entry_snapshot(&self) -> Option<(String, prepared_meetings::Entry)> {
        if self.engine.state.live || self.engine.state.status != engine::Status::Ready {
            return None;
        }
        self.prepared.as_ref().map(|selected| {
            let entry = prepared_meetings::Entry {
                notes: self.engine.state.notes.clone(),
                focus: self.engine.state.focus.clone(),
                session_mode: (self.engine.state.session_mode
                    != cue_evaluator::SessionMode::Meeting)
                    .then_some(self.engine.state.session_mode),
                end_epoch_s: selected.end_epoch_s,
                description: None,
            };
            (selected.key.clone(), entry)
        })
    }

    fn apply_selected_prepared(
        &mut self,
        key: String,
        (start_epoch_s, end_epoch_s): (i64, i64),
        title: String,
        saved: prepared_meetings::Entry,
        allow_interview: bool,
    ) -> Result<WorkingCopy, String> {
        if self.engine.state.live || self.engine.state.status != engine::Status::Ready {
            return Err("A meeting can be prepared only before a session starts.".into());
        }
        let mode = if allow_interview {
            saved.effective_session_mode()
        } else {
            cue_evaluator::SessionMode::Meeting
        };
        let free = if self.prepared.is_none() {
            Some(working_copy(&self.engine))
        } else {
            None
        };
        self.engine.update_notes(saved.notes)?;
        if let Some(free) = free {
            self.free_copy = Some(free);
        }
        // A stored focus that no longer passes the engine's checks is left out.
        if self.engine.set_focus(saved.focus).is_err() {
            let _ = self.engine.set_focus(Vec::new());
        }
        let _ = self.engine.set_session_mode(mode);
        self.engine.set_meeting_title(Some(title));
        self.prepared_attendees = None;
        self.prepared = Some(prepared_meetings::Selected {
            key,
            start_epoch_s,
            end_epoch_s,
            series: None,
        });
        Ok(working_copy(&self.engine))
    }

    /// Notes which repeating calendar event the meeting being prepared is an
    /// occurrence of, if it is still the one prepared. Memory only.
    fn set_prepared_series(&mut self, key: &str, series: direct_calendar::SeriesFingerprint) {
        if let Some(selected) = self.prepared.as_mut().filter(|s| s.key == key) {
            selected.series = Some(series);
        }
    }

    /// Drops the prepared meeting's repeating-event fingerprint: every one
    /// (`None`: the setting was turned off, or every meeting was deleted) or
    /// the one carrying this account tag (that account was disconnected).
    pub(crate) fn forget_prepared_series(&mut self, account_tag: Option<&str>) {
        if let Some(selected) = self.prepared.as_mut() {
            if selected
                .series
                .as_ref()
                .is_some_and(|series| account_tag.is_none_or(|tag| series.account() == tag))
            {
                selected.series = None;
            }
        }
    }

    /// Drops every attendee read from a calendar: the prepared meeting's,
    /// and the live session's with any open side offer they shaped. Calendar
    /// disconnect and turning attendee sides off both call this.
    fn clear_attendee_data(&mut self) {
        self.attendee_clear_epoch = self.attendee_clear_epoch.wrapping_add(1);
        self.prepared_attendees = None;
        self.engine.set_speaker_attendees(None);
    }

    fn attendee_clear_epoch(&self) -> u64 {
        self.attendee_clear_epoch
    }

    /// Installs attendees fetched for a prepared meeting only if the setting
    /// is still on, no disconnect/clear happened since the read began, and
    /// that meeting is still the one prepared.
    fn install_prepared_attendees(
        &mut self,
        key: String,
        roster: speaker_name_suggestions::attendees::Roster,
        epoch: u64,
        speaker_sides_enabled: bool,
    ) -> bool {
        if speaker_sides_enabled
            && self.attendee_clear_epoch == epoch
            && self
                .prepared
                .as_ref()
                .is_some_and(|selected| selected.key == key)
        {
            self.prepared_attendees = Some((key, roster));
            true
        } else {
            false
        }
    }

    /// The session just installed is the selected meeting's, which is no longer
    /// selected. What its preparation holds of the text is still stored there
    /// if the session is never saved; it may hold none, if it was cleared.
    pub(crate) fn prepared_started(&mut self, store: Option<&prepared_meetings::Store>) {
        let Some((selected, store)) = self.prepared.take().zip(store) else {
            return;
        };
        if let Ok(Some(entry)) = store.get(&selected.key, prepared_meetings::now_s()) {
            self.engine.text_stored(None, entry.notes, entry.focus);
        }
        // A continuation updates the meeting it resumes: it is not another
        // saved occurrence, so it carries no fingerprint.
        let series = selected
            .series
            .filter(|_| self.engine.resumed_kept().is_none());
        store.started_from(self.engine.history_session(), selected.key, series);
    }

    /// The notebook is ready with no meeting selected, and the person's own
    /// notes are the text shown: nothing waits unseen. Every way back to the
    /// ready notebook goes through here.
    fn show_own_text(&mut self, open: impl FnOnce(&mut Engine, WorkingCopy)) {
        if self.engine.state.live
            || self.engine.state.status != engine::Status::Ready
            || self.prepared.is_some()
        {
            return;
        }
        if let Some(free) = self.free_copy.take() {
            open(&mut self.engine, free);
            self.engine.set_meeting_title(None);
        }
    }

    /// Ends `session` once its capture has been released, if it is still the
    /// one stopping. If nothing was heard or written the notebook is ready
    /// again, and a save still on its way for that session's text is refused.
    fn finish_live_session(&mut self, session: u64) -> bool {
        let ended = self.engine.finish_live_stop(session);
        if ended {
            self.engine.return_to_ready_if_empty();
            self.show_own_text(Engine::open_text_here);
        }
        ended
    }

    fn apply_unselect_prepared(&mut self) -> Result<(WorkingCopy, bool), String> {
        let mut changed = false;
        self.prepared_attendees = None;
        if self.prepared.take().is_some()
            && !self.engine.state.live
            && self.engine.state.status == engine::Status::Ready
        {
            self.show_own_text(apply_working_copy);
            self.engine.set_meeting_title(None);
            changed = true;
        }
        Ok((working_copy(&self.engine), changed))
    }
}

/// Saves the notebook's notes, focus, and session type for the prepared
/// meeting, if one is selected and no session exists. Written outside the
/// session lock.
fn save_prepared(app: &tauri::AppHandle) {
    let pending = {
        let state = app.state::<AppState>();
        let Ok(runtime) = state.0.lock() else {
            return;
        };
        runtime.prepared_entry_snapshot()
    };
    if let (Some((key, entry)), Some(store)) =
        (pending, app.try_state::<prepared_meetings::Store>())
    {
        let _ = store.put(&key, entry, prepared_meetings::now_s());
    }
}

/// Selecting a Home agenda meeting: its saved notes, focus, and session type
/// become the notebook's, and the free working copy is set aside (once;
/// switching between meetings keeps the first free copy). Before a session only.
/// Answers as soon as the text is swapped, since the notebook holds its fields
/// until then: attendees and prior context are read afterwards.
#[tauri::command]
async fn select_prepared_meeting(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    occurrence_key: String,
    start_epoch_s: i64,
    end_epoch_s: i64,
    title: String,
) -> Result<WorkingCopy, String> {
    if occurrence_key.is_empty() || occurrence_key.len() > 2048 {
        return Err("That meeting could not be prepared.".into());
    }
    let key = prepared_meetings::key(&occurrence_key, start_epoch_s);
    let saved = app
        .try_state::<prepared_meetings::Store>()
        .and_then(|store| store.get(&key, prepared_meetings::now_s()).ok().flatten())
        .unwrap_or_default();
    let allow_interview = !settings::lab_run() && !cfg!(feature = "claude-cli");
    let series = direct_calendar_commands::prepared_series(&app, &occurrence_key);
    let copy = {
        let mut runtime = state.0.lock().map_err(|_| "The session is unavailable.")?;
        runtime.sync();
        let copy = runtime.apply_selected_prepared(
            key.clone(),
            (start_epoch_s, end_epoch_s),
            title,
            saved,
            allow_interview,
        )?;
        // Which repeating event this is, from the synced copy in memory: no
        // request is made. Read before the session lock is taken, so the
        // calendar's lock is never held inside it.
        if let Some(series) = series {
            runtime.set_prepared_series(&key, series);
        }
        publish(&app, &mut runtime);
        copy
    };
    if speaker_sides_on(&app) {
        let reader = app.clone();
        drop(read_prepared_attendees(
            &app,
            key,
            move || direct_calendar_commands::prepared_attendees(&reader, &occurrence_key),
            speaker_sides_on,
        ));
    }
    refresh_auto_prior_context_soon(&app);
    Ok(copy)
}

fn speaker_sides_on(app: &tauri::AppHandle) -> bool {
    app.try_state::<settings::Store>()
        .is_some_and(|store| store.saved().speaker_sides_from_attendees)
}

/// Reads the attendees of the meeting just prepared, when it comes from a
/// connected Google calendar and the setting is on, and keeps them for that
/// meeting only if it is still the one prepared: not once its session has
/// started. Returns at once; the read may take as long as the network does.
/// Any failure reads nothing.
fn read_prepared_attendees<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    key: String,
    read: impl FnOnce() -> Option<speaker_name_suggestions::attendees::Roster> + Send + 'static,
    wanted: impl FnOnce(&tauri::AppHandle<R>) -> bool + Send + 'static,
) -> tauri::async_runtime::JoinHandle<()> {
    let state = app.state::<AppState>();
    let epoch = state.0.lock().ok().map(|r| r.attendee_clear_epoch());
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let Some((epoch, roster)) = epoch.zip(read()) else {
            return;
        };
        let wanted = wanted(&app);
        let state = app.state::<AppState>();
        let Ok(mut runtime) = state.0.lock() else {
            return;
        };
        // The setting may have been turned off, a calendar disconnected,
        // another meeting prepared or this one started while the read was out.
        runtime.install_prepared_attendees(key, roster, epoch, wanted);
    })
}

/// Drops every attendee held, prepared or in the live session's
/// suggestions (setting turned off, calendar disconnected).
pub(crate) fn clear_attendee_data(app: &tauri::AppHandle) {
    let state = app.state::<AppState>();
    let Ok(mut runtime) = state.0.lock() else {
        return;
    };
    runtime.clear_attendee_data();
    publish(app, &mut runtime);
}

/// Drops the repeating-event fingerprint held for a prepared meeting and for
/// a started session: every one, or those of one account tag. The setting
/// turned off, a calendar disconnected, every meeting deleted.
pub(crate) fn forget_calendar_series(app: &tauri::AppHandle, account_tag: Option<&str>) {
    if let Ok(mut runtime) = app.state::<AppState>().0.lock() {
        runtime.forget_prepared_series(account_tag);
    }
    if let Some(store) = app.try_state::<prepared_meetings::Store>() {
        store.forget_series(account_tag);
    }
}

/// Unselect, Ad-hoc session or Clear: the free working copy comes back,
/// unchanged. The meeting's preparation stays saved for it.
#[tauri::command]
async fn unselect_prepared_meeting(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<WorkingCopy, String> {
    let copy = {
        let mut runtime = state.0.lock().map_err(|_| "The session is unavailable.")?;
        runtime.sync();
        let (copy, changed) = runtime.apply_unselect_prepared()?;
        if changed {
            publish(&app, &mut runtime);
        }
        copy
    };
    refresh_auto_prior_context_soon(&app);
    Ok(copy)
}

impl Runtime {
    fn may_go_home(&self) -> Result<(), String> {
        if self.live_session_open() || self.source_session.is_some() || self.live_source.is_some() {
            return Err("Stop the live session before returning to Notebook home.".into());
        }
        Ok(())
    }

    /// Returns an ended session back to the default Ready state while keeping
    /// any saved meeting intact and restoring any free working copy set aside
    /// for a prepared meeting. Refuses while a live session is active.
    fn reset_to_notebook_home(&mut self) -> Result<WorkingCopy, String> {
        self.may_go_home()?;
        if !self.engine.state.live && self.engine.state.status == engine::Status::Ready {
            self.show_own_text(apply_working_copy);
            return Ok(working_copy(&self.engine));
        }
        self.engine.cancel_meeting_notes();
        let mut next = carry_over(&self.engine, Engine::default());
        next.state.notes.clear();
        let _ = next.set_focus(Vec::new());
        let _ = next.set_session_mode(cue_evaluator::SessionMode::Meeting);
        next.next_session_slot();
        self.export = None;
        self.end_prompt = None;
        self.call_prompt.clear_live();
        self.ended_source_session = None;
        self.processing_reviews.clear();
        self.prepared = None;
        self.prepared_attendees = None;
        self.pending_calendar_title = None;
        self.pending_calendar_window = None;
        self.engine = next;
        self.show_own_text(apply_working_copy);
        Ok(working_copy(&self.engine))
    }
}

/// Dismisses the ended-session view and returns to default Notebook Home
/// (Ready state), preserving anything already saved in Meetings.
#[tauri::command]
async fn return_to_notebook_home(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    discard: bool,
) -> Result<meeting_history_commands::Home, String> {
    if window.label() != "main" {
        return Err("Return to Notebook home from the notebook window.".into());
    }
    let home = {
        let mut runtime = state.0.lock().map_err(|_| "The session is unavailable.")?;
        runtime.sync();
        let home = meeting_history_commands::go_home_in(
            &mut runtime,
            app.try_state::<meeting_history::Store>().as_deref(),
            recording_lifecycle::state(),
            discard,
        )?;
        publish(&app, &mut runtime);
        home
    };
    refresh_auto_prior_context_soon(&app);
    companion::refresh(&app);
    Ok(home)
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct MeetingRef {
    occurrence_key: String,
    start_epoch_s: i64,
}

/// Which agenda meetings have notes or focus saved, for the quiet markers.
#[tauri::command]
fn prepared_meeting_markers(
    app: tauri::AppHandle,
    meetings: Vec<MeetingRef>,
) -> Result<Vec<prepared_meetings::Marker>, String> {
    if meetings.len() > 500 {
        return Err("Too many meetings.".into());
    }
    let Some(store) = app.try_state::<prepared_meetings::Store>() else {
        return Ok(vec![prepared_meetings::Marker::default(); meetings.len()]);
    };
    let keys: Vec<String> = meetings
        .iter()
        .map(|m| prepared_meetings::key(&m.occurrence_key, m.start_epoch_s))
        .collect();
    store.markers(&keys, prepared_meetings::now_s())
}

/// A session saved to Meetings, with the notes and focus its saved meeting
/// holds: if it started from a prepared meeting, that meeting's notes and
/// focus are dropped once they are in the saved meeting.
pub(crate) fn prepared_session_kept(
    app: &tauri::AppHandle,
    session: u64,
    saved_notes: &str,
    saved_focus: &[String],
) {
    if let Some(store) = app.try_state::<prepared_meetings::Store>() {
        let _ = store.session_kept(
            session,
            saved_notes,
            saved_focus,
            prepared_meetings::now_s(),
        );
    }
}

/// "Mentioned you" cues on or off: a line that names the person shows at
/// most once every three minutes. Saved in Settings.
#[tauri::command]
fn set_mention_cues(
    app: tauri::AppHandle,
    state: tauri::State<AppState>,
    enabled: bool,
) -> Result<(), String> {
    change_setting(
        &app,
        &state,
        |e| {
            e.set_mention_cues(enabled);
            Ok(())
        },
        |s, saved| saved.mention_cues = s.mention_cues,
    )
}

/// The agenda time check on or off: near the end of a calendar meeting,
/// one card with the time left and the Focus lines not raised. Saved in
/// Settings; on unless turned off.
#[tauri::command]
fn set_time_check(
    app: tauri::AppHandle,
    state: tauri::State<AppState>,
    enabled: bool,
) -> Result<(), String> {
    change_setting(
        &app,
        &state,
        |e| {
            e.set_time_check(enabled);
            Ok(())
        },
        |s, saved| saved.time_check = s.time_check,
    )
}

/// Keep a local audio recording of each live session, on this Mac only.
/// Saved in Settings; it applies from the next session that starts.
#[tauri::command]
fn set_record_audio(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    state: tauri::State<AppState>,
    enabled: bool,
) -> Result<(), String> {
    if window.label() != "main" {
        return Err("Change audio recording in the notebook's Settings.".into());
    }
    change_setting(
        &app,
        &state,
        |e| {
            e.set_record_audio(enabled);
            Ok(())
        },
        |s, saved| saved.record_audio = s.record_audio,
    )
}

#[tauri::command]
fn set_sensitivity(
    app: tauri::AppHandle,
    state: tauri::State<AppState>,
    value: Sensitivity,
) -> Result<(), String> {
    change_setting(
        &app,
        &state,
        |e| {
            e.set_sensitivity(value);
            Ok(())
        },
        |s, saved| saved.sensitivity = s.sensitivity,
    )
}
#[tauri::command]
fn set_overlay(
    app: tauri::AppHandle,
    state: tauri::State<AppState>,
    enabled: bool,
) -> Result<(), String> {
    change(&app, &state, |e| {
        e.set_overlay(enabled);
        Ok(())
    })
}

/// Validated native toggle for the floating dock's read-only prepared-notes
/// peek. Resizes the companion window cleanly and never grants or widens
/// provider processing.
#[tauri::command]
fn set_companion_notes_peek(
    app: tauri::AppHandle,
    state: tauri::State<AppState>,
    open: bool,
) -> Result<(), String> {
    let result = {
        let mut runtime = state
            .0
            .lock()
            .map_err(|_| "The session is unavailable. Please restart TalkQTE.")?;
        runtime.sync();
        if open && runtime.call_prompt.call_end_prompt().is_some() {
            return Err("Answer the call-ended prompt before peeking prepared notes.".into());
        }
        let result = runtime.engine.set_companion_notes_peek(open);
        let Runtime {
            engine,
            processing_reviews,
            ..
        } = &mut *runtime;
        processing_reviews.reconcile(engine);
        publish(&app, &mut runtime);
        result
    };
    companion::refresh(&app);
    result
}

/// Validated native toggle for the companion's read-only transcript peek:
/// the last transcript lines of the running live session, shown inside the
/// app only while open. Resizes the companion window like the notes peek and
/// never sends, stores, or widens anything.
#[tauri::command]
fn set_companion_transcript_peek(
    app: tauri::AppHandle,
    state: tauri::State<AppState>,
    open: bool,
) -> Result<(), String> {
    let result = {
        let mut runtime = state
            .0
            .lock()
            .map_err(|_| "The session is unavailable. Please restart TalkQTE.")?;
        runtime.sync();
        if open && runtime.call_prompt.call_end_prompt().is_some() {
            return Err("Answer the call-ended prompt before opening the transcript.".into());
        }
        let result = runtime.engine.set_companion_transcript_peek(open);
        publish(&app, &mut runtime);
        result
    };
    companion::refresh(&app);
    result
}

/// Validated native toggle for the dock's read-only Live list peek, at the
/// standard or tall height. Opening it marks the list's changes seen; it
/// never sends, stores, or widens anything.
#[tauri::command]
fn set_companion_list_peek(
    app: tauri::AppHandle,
    state: tauri::State<AppState>,
    open: bool,
    tall: Option<bool>,
) -> Result<(), String> {
    let result = {
        let mut runtime = state
            .0
            .lock()
            .map_err(|_| "The session is unavailable. Please restart TalkQTE.")?;
        runtime.sync();
        if open && runtime.call_prompt.call_end_prompt().is_some() {
            return Err("Answer the call-ended prompt before opening the live list.".into());
        }
        let result = runtime
            .engine
            .set_companion_list_peek(open, tall.unwrap_or(false));
        publish(&app, &mut runtime);
        result
    };
    companion::refresh(&app);
    result
}

/// Validates and stores the user-adjusted companion transcript peek height
/// (clamped to `[232, 520]` logical px and the active monitor's work area).
/// Never exposes or alters notes, transcripts, or capture settings.
#[tauri::command]
fn set_companion_transcript_height(app: tauri::AppHandle, height: f64) -> Result<f64, String> {
    companion::set_transcript_height(&app, height)
}

#[tauri::command]
fn export_preview(
    state: tauri::State<AppState>,
    selection: Option<engine::ExportSelection>,
) -> Result<String, String> {
    state
        .0
        .lock()
        .map_err(|_| "Could not prepare the export.")?
        .prepare_export_with_selection(selection.as_ref())
}

/// The person's answer about a line suppressed as a likely echo: keep it as
/// theirs, or remove it from the transcript and the kept meeting. Notebook
/// only. A line kept is still never sent to a cue model.
#[tauri::command]
fn resolve_echo_line(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    state: tauri::State<AppState>,
    id: String,
    keep: bool,
) -> Result<(), String> {
    if window.label() != "main" {
        return Err("Only the notebook can change the transcript.".into());
    }
    let mut runtime = state.0.lock().map_err(|_| "The notebook is unavailable.")?;
    runtime.engine.resolve_echo(&id, keep)?;
    runtime.export = None;
    publish(&app, &mut runtime);
    Ok(())
}

/// Marks or unmarks a line of the running session. Notebook only: the
/// companion is not told which lines are marked.
#[tauri::command]
fn mark_transcript_line(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    state: tauri::State<AppState>,
    session: String,
    id: String,
    marked: bool,
) -> Result<(), String> {
    if window.label() != "main" {
        return Err("Only the notebook can mark transcript lines.".into());
    }
    let mut runtime = state.0.lock().map_err(|_| "The notebook is unavailable.")?;
    runtime.engine.mark_transcript_line(&session, &id, marked)?;
    publish(&app, &mut runtime);
    Ok(())
}

/// Renames a diarized remote speaker across this session's transcript and
/// meeting record. Notebook only.
#[tauri::command]
fn rename_speaker(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    state: tauri::State<AppState>,
    session: String,
    speaker_id: u32,
    name: String,
) -> Result<(), String> {
    if window.label() != "main" {
        return Err("Only the notebook can rename speakers.".into());
    }
    let mut runtime = state.0.lock().map_err(|_| "The notebook is unavailable.")?;
    runtime
        .engine
        .rename_session_speaker(&session, speaker_id, &name)?;
    runtime.export = None;
    publish(&app, &mut runtime);
    Ok(())
}

/// Marks a diarized remote speaker as the same person as another in this
/// session's transcript view, transcript export and meeting-notes request.
#[tauri::command]
fn merge_speaker(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    state: tauri::State<AppState>,
    session: String,
    speaker_id: u32,
    into_speaker_id: u32,
) -> Result<(), String> {
    if window.label() != "main" {
        return Err("Only the notebook can join speakers.".into());
    }
    let mut runtime = state.0.lock().map_err(|_| "The notebook is unavailable.")?;
    runtime
        .engine
        .merge_session_speaker(&session, speaker_id, into_speaker_id)?;
    runtime.export = None;
    publish(&app, &mut runtime);
    Ok(())
}

/// Undoes `merge_speaker`: the speaker's lines show their own label again.
#[tauri::command]
fn unmerge_speaker(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    state: tauri::State<AppState>,
    session: String,
    speaker_id: u32,
) -> Result<(), String> {
    if window.label() != "main" {
        return Err("Only the notebook can split speakers.".into());
    }
    let mut runtime = state.0.lock().map_err(|_| "The notebook is unavailable.")?;
    runtime
        .engine
        .unmerge_session_speaker(&session, speaker_id)?;
    runtime.export = None;
    publish(&app, &mut runtime);
    Ok(())
}

#[tauri::command]
fn set_keep_meeting(
    app: tauri::AppHandle,
    state: tauri::State<AppState>,
    keep: bool,
) -> Result<(), String> {
    let mut runtime = state.0.lock().map_err(|_| "The notebook is unavailable.")?;
    runtime.engine.set_keep_meeting(keep);
    runtime.export = None;
    publish(&app, &mut runtime);
    Ok(())
}

#[tauri::command]
async fn export_markdown(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<bool, String> {
    let markdown = state
        .0
        .lock()
        .map_err(|_| "Could not prepare the export.")?
        .export
        .clone()
        .ok_or("Review the export before choosing a destination.")?;
    tauri::async_runtime::spawn_blocking(move || {
        let Some(file) = app
            .dialog()
            .file()
            .add_filter("Markdown", &["md"])
            .set_file_name("talkqte-notes.md")
            .blocking_save_file()
        else {
            return Ok(false);
        };
        let path = file
            .into_path()
            .map_err(|_| "Choose a local file destination.")?;
        export_file::write(&path, &markdown)?;
        Ok(true)
    })
    .await
    .map_err(|_| "Could not open the save dialog.")?
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct LiveStatus {
    available: bool,
    reason: Option<&'static str>,
    /// The cloud service this launch transcribes with, when one is
    /// selected; absent otherwise, and then nothing is transcribed.
    #[serde(skip_serializing_if = "Option::is_none")]
    transcription: Option<&'static str>,
    /// What Start hears and sends to `transcription`, in the processing
    /// review's words; absent when nothing is transcribed.
    #[serde(skip_serializing_if = "Option::is_none")]
    audio_sources: Option<String>,
    /// The cue provider configured for live sessions, when one is available.
    #[serde(skip_serializing_if = "Option::is_none")]
    cue_provider: Option<&'static str>,
    /// The next session keeps a live list: an own-key cue connection with
    /// the setting on. Named before Start, beside the processing details.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    live_list: bool,
}

/// Why a live session cannot start, if it cannot. Audio is sent to
/// the chosen transcription provider only once a cue review is approved, so a
/// start needs both a cue connection and a transcription credential: the
/// person's own keys, or in a development launch the lab's or Claude Code
/// connection and a token file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LiveUnavailable {
    /// No cue key is stored and no development cue connection exists.
    Build,
    /// Neither the selected transcription key nor the selected cue key is
    /// stored, and no development connection supplies them.
    BothKeysMissing(transcription::cloud::Provider),
    /// The provider refused the stored cue key.
    CueKeyRejected,
    /// No transcription key is stored for the selected provider and no
    /// development launch selects one.
    Selection(transcription::cloud::Provider),
    Settings,
    TokenMetadata,
    /// The transcription provider refused the stored key.
    KeyRejected(transcription::cloud::Provider),
    /// The Keychain could not be read for the transcription key.
    KeyUnreadable(transcription::cloud::Provider),
    /// The Keychain could not be read for the cue key.
    CueKeyUnreadable,
}

impl LiveUnavailable {
    #[cfg(test)]
    fn message(self) -> &'static str {
        self.message_for(llm_provider::CueProvider::Anthropic)
    }

    fn message_for(self, provider: llm_provider::CueProvider) -> &'static str {
        use llm_provider::CueProvider;
        use transcription::cloud::Provider as SttProvider;
        match self {
            Self::Build => match provider {
                CueProvider::Anthropic => {
                    "Add your Anthropic API key in Settings to start a live session."
                }
                CueProvider::OpenAi => {
                    "Add your OpenAI API key in Settings to start a live session."
                }
                CueProvider::Gemini => {
                    "Add your Gemini API key in Settings to start a live session."
                }
            },
            Self::BothKeysMissing(stt) => match (stt, provider) {
                (SttProvider::Deepgram, CueProvider::Anthropic) => {
                    "Add your Deepgram (transcription) and Anthropic (cues) API keys in Settings to start a live session."
                }
                (SttProvider::Deepgram, CueProvider::OpenAi) => {
                    "Add your Deepgram (transcription) and OpenAI (cues) API keys in Settings to start a live session."
                }
                (SttProvider::Deepgram, CueProvider::Gemini) => {
                    "Add your Deepgram (transcription) and Gemini (cues) API keys in Settings to start a live session."
                }
                (SttProvider::ElevenLabs, CueProvider::Anthropic) => {
                    "Add your ElevenLabs (transcription) and Anthropic (cues) API keys in Settings to start a live session."
                }
                (SttProvider::ElevenLabs, CueProvider::OpenAi) => {
                    "Add your ElevenLabs (transcription) and OpenAI (cues) API keys in Settings to start a live session."
                }
                (SttProvider::ElevenLabs, CueProvider::Gemini) => {
                    "Add your ElevenLabs (transcription) and Gemini (cues) API keys in Settings to start a live session."
                }
            },
            Self::CueKeyRejected => match provider {
                CueProvider::Anthropic => {
                    "Anthropic rejected your API key. Replace it in Settings to start a live session."
                }
                CueProvider::OpenAi => {
                    "OpenAI rejected your API key. Replace it in Settings to start a live session."
                }
                CueProvider::Gemini => {
                    "Gemini rejected your API key. Replace it in Settings to start a live session."
                }
            },
            Self::Selection(SttProvider::Deepgram) => {
                "Add your Deepgram API key in Settings to start a live session."
            }
            Self::Selection(SttProvider::ElevenLabs) => {
                "Add your ElevenLabs API key in Settings to start a live session."
            }
            Self::Settings | Self::TokenMetadata => {
                "The cloud transcription settings are not usable."
            }
            Self::KeyRejected(SttProvider::Deepgram) => {
                "Deepgram rejected your API key. Replace it in Settings to start a live session."
            }
            Self::KeyRejected(SttProvider::ElevenLabs) => {
                "ElevenLabs rejected your API key. Replace it in Settings to start a live session."
            }
            Self::KeyUnreadable(SttProvider::Deepgram) => {
                concat!("Your Deepgram key could not be read from ", crate::platform::key_store!(), ". Check it in Settings.")
            }
            Self::KeyUnreadable(SttProvider::ElevenLabs) => {
                concat!("Your ElevenLabs key could not be read from ", crate::platform::key_store!(), ". Check it in Settings.")
            }
            Self::CueKeyUnreadable => match provider {
                CueProvider::Anthropic => {
                    concat!("Your Anthropic key could not be read from ", crate::platform::key_store!(), ". Check it in Settings.")
                }
                CueProvider::OpenAi => {
                    concat!("Your OpenAI key could not be read from ", crate::platform::key_store!(), ". Check it in Settings.")
                }
                CueProvider::Gemini => {
                    concat!("Your Gemini key could not be read from ", crate::platform::key_store!(), ". Check it in Settings.")
                }
            },
        }
    }
}

/// Whether this build registers a cue connection for live sessions: the
/// lab's, the development Claude Code connection, or the person's own
/// chosen cue provider key.
/// The stored provider keys a live session started now will use: the
/// transcription key, the cue key, and the meeting-notes key (notes and Ask
/// may run during the session). Only keys that are stored are listed; a
/// missing required key has already refused the start.
pub(crate) fn session_key_providers(
    transcription: Option<provider_keys::Provider>,
    cue: provider_keys::Provider,
    notes: provider_keys::Provider,
    is_set: impl Fn(provider_keys::Provider) -> bool,
) -> Vec<provider_keys::Provider> {
    let mut providers = Vec::new();
    for provider in transcription.into_iter().chain([cue, notes]) {
        if !providers.contains(&provider) && is_set(provider) {
            providers.push(provider);
        }
    }
    providers
}

/// What the person is told when a key could not be read before capture.
pub(crate) fn session_key_failure(
    provider: provider_keys::Provider,
    error: provider_keys::KeyError,
) -> String {
    match error {
        provider_keys::KeyError::NotSet(_) => format!(
            "Add your {} key in Settings → Providers & keys, then start again. Nothing was captured.",
            provider.name()
        ),
        _ => format!(
            "TalkQTE could not read your {} key from {}, so the session did not start and nothing was captured. {}",
            provider.name(),
            platform::key_store!(),
            if cfg!(target_os = "macos") {
                "If macOS asked for your Keychain password, choose Always Allow, then start again."
            } else if cfg!(windows) {
                "Check the key in Settings → Providers & keys, then start again."
            } else {
                "Unlock your desktop keyring or allow access, then start again."
            }
        ),
    }
}

/// Reads every key the session will use before any capture starts, so a
/// Keychain dialog can only appear at Start, never in the middle of a
/// meeting. Lab runs use their own credentials and read nothing here.
fn prepare_session_keys() -> Result<(), String> {
    if crate::settings::lab_run() || cfg!(feature = "claude-cli") {
        return Ok(());
    }
    let keys = provider_keys::global();
    let transcription = (!transcription::cloud::dev_selected())
        .then(|| transcription::cloud::provider().key_provider());
    let providers = session_key_providers(
        transcription,
        llm_provider::resolved_cue_model().provider.key_provider(),
        llm_provider::resolved_notes_model().provider.key_provider(),
        |provider| keys.is_set(provider),
    );
    keys.prepare(&providers)
        .map_err(|(provider, error)| session_key_failure(provider, error))
}

fn cue_connection_for(
    cue_provider: llm_provider::CueProvider,
    status: &impl Fn() -> provider_keys::KeysStatus,
) -> Result<(), LiveUnavailable> {
    #[cfg(all(
        debug_assertions,
        target_os = "macos",
        feature = "native-audio-spike",
        feature = "lab-evaluator"
    ))]
    if lab_evaluator::selected() {
        return Ok(());
    }
    if cfg!(feature = "claude-cli") {
        return Ok(());
    }
    let status = status();
    let key_status = match cue_provider {
        llm_provider::CueProvider::Anthropic => status.anthropic,
        llm_provider::CueProvider::OpenAi => status.openai,
        llm_provider::CueProvider::Gemini => status.gemini,
    };
    match key_status.state {
        provider_keys::KeyState::Set => Ok(()),
        provider_keys::KeyState::Rejected => Err(LiveUnavailable::CueKeyRejected),
        provider_keys::KeyState::NotSet => Err(LiveUnavailable::Build),
        provider_keys::KeyState::Unreadable => Err(LiveUnavailable::CueKeyUnreadable),
    }
}

pub(crate) fn live_availability() -> Result<(), LiveUnavailable> {
    let status = std::cell::OnceCell::new();
    live_availability_with_status(&|| *status.get_or_init(|| provider_keys::global().status()))
}

fn live_availability_with_status(
    status: &impl Fn() -> provider_keys::KeysStatus,
) -> Result<(), LiveUnavailable> {
    live_availability_for_providers(
        status,
        transcription::cloud::active_provider(),
        llm_provider::cue_provider(),
    )
}

fn live_availability_for_providers(
    status: &impl Fn() -> provider_keys::KeysStatus,
    stt_provider: transcription::cloud::Provider,
    cue_provider: llm_provider::CueProvider,
) -> Result<(), LiveUnavailable> {
    let dev = transcription::cloud::dev_selected();
    classify_live_availability(
        cue_connection_for(cue_provider, status),
        || {
            dev || !matches!(
                status().of(stt_provider.key_provider()).state,
                provider_keys::KeyState::NotSet
            )
        },
        || {
            if dev {
                transcription::cloud::readiness()
            } else {
                transcription::cloud::readiness_with_status(&status(), stt_provider)
            }
        },
        stt_provider,
    )
}

fn classify_live_availability(
    cue_connection: Result<(), LiveUnavailable>,
    selected: impl FnOnce() -> bool,
    readiness: impl FnOnce() -> Result<(), transcription::cloud::ReadinessFailure>,
    provider: transcription::cloud::Provider,
) -> Result<(), LiveUnavailable> {
    match cue_connection {
        Ok(()) => {}
        Err(LiveUnavailable::Build) => {
            return if !selected() {
                Err(LiveUnavailable::BothKeysMissing(provider))
            } else {
                Err(LiveUnavailable::Build)
            };
        }
        Err(other) => return Err(other),
    }
    if !selected() {
        return Err(LiveUnavailable::Selection(provider));
    }
    readiness().map_err(|failure| match failure {
        transcription::cloud::ReadinessFailure::Settings => LiveUnavailable::Settings,
        transcription::cloud::ReadinessFailure::TokenMetadata => LiveUnavailable::TokenMetadata,
        transcription::cloud::ReadinessFailure::NoKey => LiveUnavailable::Selection(provider),
        transcription::cloud::ReadinessFailure::KeyRejected => {
            LiveUnavailable::KeyRejected(provider)
        }
        transcription::cloud::ReadinessFailure::KeyUnreadable => {
            LiveUnavailable::KeyUnreadable(provider)
        }
    })
}

pub(crate) fn live_unavailable() -> Option<&'static str> {
    let provider = llm_provider::cue_provider();
    live_availability()
        .err()
        .map(|err| err.message_for(provider))
}

fn cue_provider_name_for(
    cue_provider: llm_provider::CueProvider,
    status: &impl Fn() -> provider_keys::KeysStatus,
) -> Option<&'static str> {
    if cue_connection_for(cue_provider, status).is_err() {
        return None;
    }
    #[cfg(all(
        debug_assertions,
        target_os = "macos",
        feature = "native-audio-spike",
        feature = "lab-evaluator"
    ))]
    if lab_evaluator::selected() {
        return Some("Claude");
    }
    if cfg!(feature = "claude-cli") {
        return Some("Claude");
    }
    Some(cue_provider.name())
}

/// Stops what only makes sense with the notebook in view: the camera check
/// and a check of what Google Meet shows. Called when the notebook closes,
/// hides or is destroyed and when the app quits. Never waits.
pub(crate) fn stop_local_checks<R: tauri::Runtime>(app: &tauri::AppHandle<R>) {
    camera_check_commands::stop_on_lifecycle(app);
    meet_names_commands::cancel(app);
}

/// Whether a live session started without a joined application hears the
/// system audio beside the microphone.
fn start_hears_system_audio() -> bool {
    cfg!(any(target_os = "macos", windows)) && !crate::settings::lab_run()
}

/// The sources Start names before a session: the system audio only where
/// this system offers it, so a Windows older than version 2004, or a macOS
/// without the process tap, is told the microphone alone.
fn start_sources(call_audio_available: bool) -> engine::SessionSources {
    if start_hears_system_audio() && call_audio_available {
        engine::SessionSources::system_audio()
    } else {
        engine::SessionSources::microphone()
    }
}

#[tauri::command]
fn live_status() -> LiveStatus {
    live_status_with_keys(provider_keys::global())
}

fn live_status_with_keys(keys: &provider_keys::Keys) -> LiveStatus {
    live_status_with(keys, system_audio_tap::available())
}

fn live_status_with(keys: &provider_keys::Keys, call_audio_available: bool) -> LiveStatus {
    live_status_with_providers(
        keys,
        call_audio_available,
        transcription::cloud::active_provider(),
        llm_provider::cue_provider(),
    )
}

fn live_status_with_providers(
    keys: &provider_keys::Keys,
    call_audio_available: bool,
    stt_provider: transcription::cloud::Provider,
    cue_provider_choice: llm_provider::CueProvider,
) -> LiveStatus {
    let snapshot = std::cell::OnceCell::new();
    let status = || *snapshot.get_or_init(|| keys.status());
    let reason = live_availability_for_providers(&status, stt_provider, cue_provider_choice)
        .err()
        .map(|err| err.message_for(cue_provider_choice));
    let cue_provider = cue_provider_name_for(cue_provider_choice, &status);
    let transcription = (transcription::cloud::dev_selected()
        || transcription::cloud::selected_with_status(&status(), stt_provider))
    .then_some(stt_provider.name());
    LiveStatus {
        available: reason.is_none(),
        reason,
        audio_sources: transcription.map(|_| start_sources(call_audio_available).heard()),
        transcription,
        cue_provider,
        // Development connections report as "Claude" and never keep a list.
        live_list: cue_provider.is_some_and(|name| name != "Claude")
            && llm_provider::preferences().live_list,
    }
}

/// Microphone audio handed to a cloud stream, a tenth of a second at a time.
const CLOUD_CHUNK_MS: u64 = 100;

/// What the notebook shows about prior notes picked from a file, Granola or
/// kept meetings.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PickedNotes {
    pub(crate) files: Vec<notes_file::FileReadResult>,
    pub(crate) file_name: String,
    pub(crate) notes: Vec<notes_file::NoteSummary>,
    /// Notes in the source that are not listed: beyond the limit or without
    /// kept notes.
    pub(crate) skipped: usize,
    /// Whether a note without a date asks for one: a Markdown or text file.
    pub(crate) asks_for_dates: bool,
}

#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct ContextItemView {
    #[serde(flatten)]
    item: context::ContextItem,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    auto_selected: bool,
}

fn context_views(runtime: &Runtime) -> Vec<ContextItemView> {
    runtime
        .context
        .items()
        .iter()
        .map(|item| ContextItemView {
            auto_selected: item.provider == context::Provider::History
                && runtime.auto_context_ids.contains(&item.source_id),
            item: item.clone(),
        })
        .collect()
}

impl Runtime {
    /// Applies a ranking unless a later one was asked for meanwhile.
    fn apply_ranked_prior_context(
        &mut self,
        asked: u64,
        candidates: Option<Vec<context::ContextItem>>,
    ) -> Option<(bool, bool)> {
        if asked != self.auto_context_asked {
            return None;
        }
        self.auto_context_done = asked;
        Some(self.apply_auto_prior_context(candidates))
    }

    /// Updates auto-selected kept meetings while preserving manual imports and
    /// respecting per-session removals. Returns `(context_changed, cue_changed)`.
    pub(crate) fn apply_auto_prior_context(
        &mut self,
        candidates: Option<Vec<context::ContextItem>>,
    ) -> (bool, bool) {
        let non_auto_count = self
            .context
            .items()
            .iter()
            .filter(|item| {
                !(item.provider == context::Provider::History
                    && self.auto_context_ids.contains(&item.source_id))
            })
            .count();
        let capacity = context::MAX_ITEMS
            .saturating_sub(non_auto_count)
            .min(meeting_history::MAX_AUTO_PRIOR_CONTEXT);

        let desired: Vec<context::ContextItem> = match candidates {
            Some(list) if capacity > 0 => list
                .into_iter()
                .filter(|item| {
                    item.provider == context::Provider::History
                        && !self.dismissed_auto_context_ids.contains(&item.source_id)
                        && !self.context.items().iter().any(|existing| {
                            existing.provider == context::Provider::History
                                && existing.source_id == item.source_id
                                && !self.auto_context_ids.contains(&existing.source_id)
                        })
                })
                .take(capacity)
                .collect(),
            _ => Vec::new(),
        };

        let current: Vec<context::ContextItem> = self
            .context
            .items()
            .iter()
            .filter(|item| {
                item.provider == context::Provider::History
                    && self.auto_context_ids.contains(&item.source_id)
            })
            .cloned()
            .collect();
        if current == desired {
            return (false, false);
        }

        let old_ids: Vec<String> = self.auto_context_ids.drain().collect();
        for id in old_ids {
            self.context.remove(context::Provider::History, &id);
            self.refresh.forget(context::Provider::History, &id);
        }
        if desired.is_empty() {
            return (true, self.sync_prior_notes());
        }
        let ids: Vec<String> = desired.iter().map(|item| item.source_id.clone()).collect();
        let (_, cue_changed) = self.merge_imported_notes(context::Provider::History, &ids, desired);
        for id in ids {
            let trimmed = id.trim();
            if self.context.items().iter().any(|item| {
                item.provider == context::Provider::History && item.source_id == trimmed
            }) {
                self.auto_context_ids.insert(trimmed.to_string());
            }
        }
        (true, cue_changed)
    }
}

/// The title that ranks earlier saved meetings: a scripted replay's title,
/// otherwise the meeting prepared from the Home agenda.
fn prior_context_title(engine: &Engine) -> Option<String> {
    let title = engine.state.title.trim();
    if !title.is_empty() {
        return Some(title.to_owned());
    }
    engine.meeting_title().map(str::to_owned)
}

pub(crate) fn refresh_auto_prior_context_sync(app: &tauri::AppHandle) {
    if settings::lab_run() {
        return;
    }
    let enabled = app
        .try_state::<settings::Store>()
        .is_none_or(|store| store.saved().auto_prior_context);
    let Some(history) = app.try_state::<meeting_history::Store>() else {
        return;
    };
    let (should_suggest, focus, title, dismissed_count) = {
        let state = app.state::<AppState>();
        let Ok(runtime) = state.0.lock() else {
            return;
        };
        let ready =
            runtime.engine.state.status == engine::Status::Ready && !runtime.engine.state.live;
        let title = prior_context_title(&runtime.engine);
        (
            enabled && ready,
            runtime.engine.state.focus.clone(),
            title,
            runtime.dismissed_auto_context_ids.len(),
        )
    };
    let candidates = if should_suggest {
        let limit = meeting_history::MAX_AUTO_PRIOR_CONTEXT.saturating_add(dismissed_count);
        history
            .suggest_prior_context(&focus, title.as_deref(), limit)
            .ok()
    } else if !enabled {
        Some(Vec::new())
    } else {
        return;
    };
    let Some(candidates) = candidates else {
        return;
    };
    let state = app.state::<AppState>();
    let Ok(mut runtime) = state.0.lock() else {
        return;
    };
    if enabled
        && (runtime.engine.state.status != engine::Status::Ready || runtime.engine.state.live)
    {
        return;
    }
    let arg = enabled.then_some(candidates);
    let (changed, cue_changed) = runtime.apply_auto_prior_context(arg);
    if changed {
        emit_context(app, &mut runtime, cue_changed);
    }
}

pub(crate) async fn refresh_auto_prior_context(app: &tauri::AppHandle) {
    if let Some(asked) = ask_for_auto_prior_context(app) {
        rank_auto_prior_context(app, asked).await;
    }
}

/// As `refresh_auto_prior_context`, for a command that must answer at once.
/// A start that comes before it is done ranks again itself.
fn refresh_auto_prior_context_soon(app: &tauri::AppHandle) {
    if let Some(asked) = ask_for_auto_prior_context(app) {
        let app = app.clone();
        tauri::async_runtime::spawn(async move { rank_auto_prior_context(&app, asked).await });
    }
}

fn ask_for_auto_prior_context(app: &tauri::AppHandle) -> Option<u64> {
    if settings::lab_run() {
        return None;
    }
    let state = app.state::<AppState>();
    let mut runtime = state.0.lock().ok()?;
    runtime.auto_context_asked += 1;
    Some(runtime.auto_context_asked)
}

/// Before a session begins: its meeting's earlier meetings may still be being
/// ranked, and a ranking that finishes after the start is dropped.
async fn finish_prior_context<F: std::future::Future<Output = ()>>(
    state: &AppState,
    rank: impl FnOnce() -> F,
) {
    let ranking = state
        .0
        .lock()
        .is_ok_and(|runtime| runtime.auto_context_asked != runtime.auto_context_done);
    if ranking {
        rank().await;
    }
}

async fn rank_auto_prior_context(app: &tauri::AppHandle, asked: u64) {
    let enabled = app
        .try_state::<settings::Store>()
        .is_none_or(|store| store.saved().auto_prior_context);
    if app.try_state::<meeting_history::Store>().is_none() {
        return;
    }
    let (ready, focus, title, dismissed_count) = {
        let state = app.state::<AppState>();
        let Ok(runtime) = state.0.lock() else {
            return;
        };
        let ready =
            runtime.engine.state.status == engine::Status::Ready && !runtime.engine.state.live;
        let title = prior_context_title(&runtime.engine);
        (
            ready,
            runtime.engine.state.focus.clone(),
            title,
            runtime.dismissed_auto_context_ids.len(),
        )
    };
    if enabled && !ready {
        return;
    }
    let candidates = if enabled {
        let handle = app.clone();
        let limit = meeting_history::MAX_AUTO_PRIOR_CONTEXT.saturating_add(dismissed_count);
        let Ok(Ok(found)) = tauri::async_runtime::spawn_blocking(move || {
            handle
                .state::<meeting_history::Store>()
                .suggest_prior_context(&focus, title.as_deref(), limit)
        })
        .await
        else {
            return;
        };
        Some(found)
    } else {
        None
    };
    let state = app.state::<AppState>();
    let Ok(mut runtime) = state.0.lock() else {
        return;
    };
    if enabled
        && (runtime.engine.state.status != engine::Status::Ready || runtime.engine.state.live)
    {
        return;
    }
    let Some((changed, cue_changed)) = runtime.apply_ranked_prior_context(asked, candidates) else {
        return;
    };
    if changed {
        emit_context(app, &mut runtime, cue_changed);
    }
}

fn publish_context(app: &tauri::AppHandle, runtime: &mut Runtime) -> bool {
    // The engine may quote an imported note as a context reminder or project it
    // into an open dock prepared-notes peek.
    let cue_changed = runtime.sync_prior_notes();
    emit_context(app, runtime, cue_changed);
    cue_changed
}

/// Tells the windows about prior notes the engine has already been given.
pub(crate) fn emit_context(app: &tauri::AppHandle, runtime: &mut Runtime, cue_changed: bool) {
    if cue_changed {
        // A changed or removed note may be visible in either window, even held.
        publish(app, runtime);
    }
    let views = context_views(runtime);
    let _ = app.emit_to("main", "context:changed", &views);
    publish_processing(app, runtime);
}

/// Lets the user choose a notes file, reads it, and lists its notes for
/// selection. Nothing is imported until `import_context_notes`.
#[tauri::command]
async fn pick_context_file(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<Option<PickedNotes>, String> {
    let ticket = begin_file_pick(&state)?;
    let picker = app.clone();
    let picked = tauri::async_runtime::spawn_blocking(move || {
        picker
            .dialog()
            .file()
            .add_filter("Notes", &notes_file::EXTENSIONS)
            .blocking_pick_files()
            .map(|files| {
                files
                    .into_iter()
                    .map(|file| {
                        file.into_path()
                            .map_err(|_| "Choose local files.".to_string())
                    })
                    .collect::<Result<Vec<_>, _>>()
            })
    })
    .await
    .map_err(|_| "Could not open the file chooser.")?;
    let Some(paths) = picked.transpose()? else {
        clear_file_pick(&state, &ticket);
        return Ok(None);
    };
    if paths.is_empty() {
        clear_file_pick(&state, &ticket);
        return Ok(None);
    }
    read_context_files(&state, ticket, paths).await.map(Some)
}

/// An explicit local path avoids the system chooser when its service is unavailable.
/// It lists a file only; selection/import and processing approval stay separate.
#[tauri::command]
async fn read_context_file_path(
    state: tauri::State<'_, AppState>,
    path: String,
) -> Result<PickedNotes, String> {
    let path = notes_file::explicit_path(&path)?;
    let ticket = begin_file_pick(&state)?;
    read_context_file(&state, ticket, path).await
}

fn begin_file_pick(state: &AppState) -> Result<Arc<()>, String> {
    let mut runtime = state.0.lock().map_err(|_| "The notebook is unavailable.")?;
    let ticket = Arc::new(());
    runtime.pending_file_pick = Some(ticket.clone());
    runtime.pending_import = None;
    Ok(ticket)
}

fn clear_file_pick(state: &AppState, ticket: &Arc<()>) {
    if let Ok(mut runtime) = state.0.lock() {
        if runtime
            .pending_file_pick
            .as_ref()
            .is_some_and(|current| Arc::ptr_eq(current, ticket))
        {
            runtime.pending_file_pick = None;
        }
    }
}

async fn read_context_file(
    state: &AppState,
    ticket: Arc<()>,
    path: std::path::PathBuf,
) -> Result<PickedNotes, String> {
    let file_name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let source = tauri::async_runtime::spawn_blocking(move || notes_file::FileSource::read(&path))
        .await
        .map_err(|_| "The file could not be read.")??;
    let notes = source.summaries();
    let skipped = source.skipped;
    let asks_for_dates = context::NoteSource::asks_for_dates(&source);
    let mut runtime = state.0.lock().map_err(|_| "The notebook is unavailable.")?;
    finish_file_pick(&mut runtime, &ticket, source)?;
    Ok(PickedNotes {
        files: vec![],
        file_name,
        notes,
        skipped,
        asks_for_dates,
    })
}

async fn read_context_files(
    state: &AppState,
    ticket: Arc<()>,
    paths: Vec<std::path::PathBuf>,
) -> Result<PickedNotes, String> {
    let count = paths.len();
    let (source, notes, files) =
        tauri::async_runtime::spawn_blocking(move || notes_file::FileSource::read_batch(&paths))
            .await
            .map_err(|_| "The selected files could not be read.")??;
    let skipped = source.skipped;
    let mut runtime = state.0.lock().map_err(|_| "The notebook is unavailable.")?;
    finish_file_pick(&mut runtime, &ticket, source)?;
    let file_name = if count == 1 {
        files
            .first()
            .map(|file| file.file_name.clone())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| "1 file".into())
    } else {
        format!("{count} files")
    };
    Ok(PickedNotes {
        file_name,
        notes,
        skipped,
        asks_for_dates: true,
        files,
    })
}

fn finish_file_pick(
    runtime: &mut Runtime,
    ticket: &Arc<()>,
    source: notes_file::FileSource,
) -> Result<(), String> {
    if !runtime
        .pending_file_pick
        .as_ref()
        .is_some_and(|current| Arc::ptr_eq(current, ticket))
    {
        return Err("The file selection changed. Choose notes again.".into());
    }
    runtime.pending_file_pick = None;
    runtime.pending_import = Some(context_import::PendingImport::new(Box::new(source)));
    Ok(())
}

/// Imports the selected notes from the file read by `pick_context_file`.
#[tauri::command]
async fn import_context_notes(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    ids: Vec<String>,
    // Dates entered for Markdown or plain-text notes that have none.
    dates: Option<std::collections::HashMap<String, String>>,
) -> Result<context::MergeOutcome, String> {
    // The fetch may go to a provider, so it runs off the main thread and
    // outside the lock, with real pauses between retries.
    let (mut attempt, provider) = {
        let mut runtime = state.0.lock().map_err(|_| "The notebook is unavailable.")?;
        let pending = runtime
            .pending_import
            .as_mut()
            .ok_or("Choose notes first.")?;
        let provider = pending.provider();
        if provider == context::Provider::Granola && ids.len() > 10 {
            return Err("Choose up to 10 Granola notes per import.".into());
        }
        (
            pending.start().ok_or("An import is already running.")?,
            provider,
        )
    };
    let selection = ids.clone();
    let dates = dates.unwrap_or_default();
    let (attempt, fetched) = tauri::async_runtime::spawn_blocking(move || {
        let fetched = attempt.fetch_with_dates(&selection, &dates);
        (attempt, fetched)
    })
    .await
    .map_err(|_| "The notes could not be read. Close the chooser and try again.".to_string())?;
    let mut runtime = state.0.lock().map_err(|_| "The notebook is unavailable.")?;
    if !runtime
        .pending_import
        .as_mut()
        .is_some_and(|pending| pending.restore(attempt))
    {
        return Err("Import cancelled. Nothing was imported.".into());
    }
    let fetched = fetched.map_err(|error| match error {
        context::FetchError::Failed(context::ConnectionStatus::Expired) => {
            "Granola's sign-in has expired. Close this chooser, disconnect, and connect again."
        }
        context::FetchError::Failed(context::ConnectionStatus::Revoked) => {
            "Granola withdrew this app's access. Close this chooser, disconnect, and connect again if you want to."
        }
        context::FetchError::Failed(context::ConnectionStatus::RateLimited { .. }) => {
            "Granola asked for a pause. Try importing again in a moment."
        }
        context::FetchError::Failed(context::ConnectionStatus::UnsupportedFormat) => {
            "Granola returned a note format TalkQTE cannot read yet. Nothing was imported. Cancel to return to your notebook."
        }
        _ => "The selected notes could not be read. Nothing was imported. Try again, or cancel to choose other notes.",
    })?;
    runtime.pending_import = None;
    if provider == context::Provider::History {
        for id in &ids {
            let trimmed = id.trim();
            runtime.auto_context_ids.remove(trimmed);
            runtime.dismissed_auto_context_ids.remove(trimmed);
        }
    }
    let (outcome, cue_changed) = runtime.merge_imported_notes(provider, &ids, fetched);
    emit_context(&app, &mut runtime, cue_changed);
    drop(runtime);
    if cue_changed {
        companion::refresh(&app);
    }
    Ok(outcome)
}

#[tauri::command]
fn cancel_context_import(state: tauri::State<AppState>) {
    if let Ok(mut runtime) = state.0.lock() {
        runtime.pending_import = None;
        runtime.pending_file_pick = None;
    }
}

#[tauri::command]
fn context_items(state: tauri::State<AppState>) -> Result<Vec<ContextItemView>, String> {
    state
        .0
        .lock()
        .map(|runtime| context_views(&runtime))
        .map_err(|_| "The notebook is unavailable.".into())
}

/// Removes one imported note; an explicit choice, separate from anything else.
#[tauri::command]
fn remove_context_item(
    app: tauri::AppHandle,
    state: tauri::State<AppState>,
    provider: context::Provider,
    source_id: String,
) -> Result<(), String> {
    let mut runtime = state.0.lock().map_err(|_| "The notebook is unavailable.")?;
    let Some(cue_changed) = runtime.remove_imported_note(provider, &source_id) else {
        return Err("That note is no longer imported.".into());
    };
    if provider == context::Provider::History {
        let trimmed = source_id.trim().to_string();
        runtime.auto_context_ids.remove(&trimmed);
        runtime.dismissed_auto_context_ids.insert(trimmed);
    }
    emit_context(&app, &mut runtime, cue_changed);
    drop(runtime);
    if cue_changed {
        companion::refresh(&app);
    }
    Ok(())
}

/// Removes every note imported from a file; an explicit choice that leaves
/// nothing of them in memory.
#[tauri::command]
fn remove_context_from(
    app: tauri::AppHandle,
    state: tauri::State<AppState>,
) -> Result<usize, String> {
    let mut runtime = state.0.lock().map_err(|_| "The notebook is unavailable.")?;
    let history_ids: Vec<String> = runtime
        .context
        .items()
        .iter()
        .filter(|item| item.provider == context::Provider::History)
        .map(|item| item.source_id.clone())
        .collect();
    for id in history_ids {
        runtime.dismissed_auto_context_ids.insert(id);
    }
    runtime.auto_context_ids.clear();
    let removed = runtime.context.remove_all_from(context::Provider::File)
        + runtime.context.remove_all_from(context::Provider::Granola)
        + runtime.context.remove_all_from(context::Provider::History);
    runtime.pending_import = None;
    runtime.refresh.forget_all();
    let cue_changed = publish_context(&app, &mut runtime);
    drop(runtime);
    if cue_changed {
        companion::refresh(&app);
    }
    Ok(removed)
}

/// What the interface may know about the Granola connection: whether one is
/// open and which tools the server offered. Never account identity.
#[derive(Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct GranolaStatus {
    connected: bool,
    tools: Vec<String>,
    /// Whether this connection can verify its workspace for an update check.
    update_check: bool,
    freshness: Vec<context_refresh::NoteFreshness>,
}

fn granola_status_now(runtime: &Runtime) -> GranolaStatus {
    GranolaStatus {
        connected: runtime.granola.is_some(),
        tools: runtime
            .granola
            .as_ref()
            .map(granola::Shared::tool_names)
            .unwrap_or_default(),
        update_check: runtime
            .granola
            .as_ref()
            .is_some_and(context_refresh::RefreshSource::binding_supported),
        freshness: runtime.refresh.freshness(&runtime.context),
    }
}

fn granola_error(error: &context::SourceError) -> String {
    match error {
        context::SourceError::Expired => "Granola's sign-in has expired; connect again.".into(),
        context::SourceError::Revoked => {
            "Granola withdrew this app's access; connect again if you want to.".into()
        }
        context::SourceError::RateLimited { .. } => {
            "Granola asked for a pause; try again in a moment.".into()
        }
        context::SourceError::Interrupted => "Granola could not be reached.".into(),
        context::SourceError::Unavailable => "Granola's notes are not available right now.".into(),
        context::SourceError::UnsupportedFormat => {
            "Granola returned a note format TalkQTE cannot read yet.".into()
        }
    }
}

/// Signs in to Granola in the person's browser and opens a session. Nothing
/// is read until they list and choose notes; the tokens stay in memory.
#[tauri::command]
async fn connect_granola(state: tauri::State<'_, AppState>) -> Result<GranolaStatus, String> {
    let cancel = state
        .0
        .lock()
        .map_err(|_| "The notebook is unavailable.")?
        .begin_granola_sign_in()?;
    let waiting = cancel.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let tokens = granola::sign_in(
            &|url| open::that(url).map_err(|_| "The browser could not be opened.".to_string()),
            &|| waiting.load(Ordering::Relaxed),
        )?;
        if waiting.load(Ordering::Relaxed) {
            return Err("Sign-in cancelled.".into());
        }
        granola::Connection::open(&tokens).map_err(|error| granola_error(&error))
    })
    .await
    .map_err(|_| "The sign-in could not finish.".to_string());
    state
        .0
        .lock()
        .map_err(|_| "The notebook is unavailable.")?
        .finish_granola_sign_in(&cancel, result.and_then(|opened| opened))
}

impl Runtime {
    /// Registers a sign-in and returns the flag that cancels it; one at a
    /// time, and never beside an open connection.
    fn begin_granola_sign_in(&mut self) -> Result<Arc<AtomicBool>, String> {
        if self.granola.is_some() {
            return Err("Disconnect Granola before connecting again.".into());
        }
        if self.granola_sign_in.is_some() {
            return Err("A Granola sign-in is already in progress.".into());
        }
        let cancel = Arc::new(AtomicBool::new(false));
        self.granola_sign_in = Some(cancel.clone());
        Ok(cancel)
    }

    /// Ends the sign-in that `cancel` belongs to and keeps its connection,
    /// unless it failed or was cancelled.
    fn finish_granola_sign_in(
        &mut self,
        cancel: &AtomicBool,
        result: Result<granola::Connection, String>,
    ) -> Result<GranolaStatus, String> {
        self.granola_sign_in = None;
        let connection = result?;
        // A cancel that arrived after the browser returned still wins.
        if cancel.load(Ordering::Relaxed) {
            return Err("Sign-in cancelled.".into());
        }
        self.granola = Some(granola::Shared::new(connection));
        Ok(granola_status_now(self))
    }

    /// Forgets the Granola session and cancels a sign-in still waiting for
    /// the browser. Imported notes stay.
    fn disconnect_granola(&mut self) -> GranolaStatus {
        if let Some(connection) = self.granola.take() {
            connection.disconnect();
        }
        // Visible to the windows only through `disconnect_granola` below.
        self.disconnect_update_checks();
        if let Some(cancel) = &self.granola_sign_in {
            cancel.store(true, Ordering::Relaxed);
        }
        if self
            .pending_import
            .as_ref()
            .is_some_and(|source| source.provider() == context::Provider::Granola)
        {
            self.pending_import = None;
        }
        granola_status_now(self)
    }
    /// Applies a finished Granola listing only if `shared` is still the active
    /// connection. A disconnect or account replacement while listing wins even
    /// when the in-flight call returned `SourceError::Revoked`.
    fn finish_granola_listing(
        &mut self,
        shared: &granola::Shared,
        result: Result<(Vec<notes_file::NoteSummary>, usize), String>,
    ) -> Result<PickedNotes, String> {
        if !shared.is_current(self.granola.as_ref()) {
            return Err("The Granola connection changed. Choose notes again.".into());
        }
        let (notes, skipped) = result?;
        self.pending_file_pick = None;
        self.pending_import = Some(context_import::PendingImport::new(Box::new(shared.clone())));
        Ok(PickedNotes {
            files: vec![],
            file_name: "Granola · the last 30 days".into(),
            notes,
            skipped,
            asks_for_dates: false,
        })
    }

    /// Applies finished Granola Focus suggestions only if `shared` is still
    /// the active connection.
    fn finish_granola_focus_suggestions(
        &self,
        shared: &granola::Shared,
        result: Result<Vec<String>, String>,
    ) -> Result<Vec<String>, String> {
        if !shared.is_current(self.granola.as_ref()) {
            return Err("The Granola connection changed. Ask for suggestions again.".into());
        }
        result
    }
}

#[tauri::command]
fn cancel_granola_sign_in(state: tauri::State<AppState>) {
    if let Ok(runtime) = state.0.lock() {
        if let Some(cancel) = &runtime.granola_sign_in {
            cancel.store(true, Ordering::Relaxed);
        }
    }
}

#[tauri::command]
fn granola_status(state: tauri::State<AppState>) -> Result<GranolaStatus, String> {
    state
        .0
        .lock()
        .map(|runtime| granola_status_now(&runtime))
        .map_err(|_| "The notebook is unavailable.".into())
}

/// Lists the signed-in person's recent notes to choose from, the way a
/// picked file is listed; only the ticked notes are fetched afterwards.
#[tauri::command]
async fn list_granola_notes(state: tauri::State<'_, AppState>) -> Result<PickedNotes, String> {
    let shared = state
        .0
        .lock()
        .map_err(|_| "The notebook is unavailable.")?
        .granola
        .clone()
        .ok_or("Connect Granola first.")?;
    let listing = shared.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        listing.list_recent().map_err(|error| granola_error(&error))
    })
    .await
    .map_err(|_| "Granola's notes could not be listed.".to_string())?;
    let mut runtime = state.0.lock().map_err(|_| "The notebook is unavailable.")?;
    runtime.finish_granola_listing(&shared, result)
}

/// Asks Granola's assistant one fixed question about the person's recent
/// meetings and returns candidate focus lines for them to tick. Only
/// offered when the server lists the tool; nothing is stored.
#[tauri::command]
async fn suggest_granola_focus(state: tauri::State<'_, AppState>) -> Result<Vec<String>, String> {
    let shared = state
        .0
        .lock()
        .map_err(|_| "The notebook is unavailable.")?
        .granola
        .clone()
        .ok_or("Connect Granola first.")?;
    if !shared.can_suggest() {
        return Err(
            "This Granola account does not offer the assistant that answers questions.".into(),
        );
    }
    let request = shared.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        request.suggest_focus().map_err(|error| match error {
            context::SourceError::Interrupted => {
                "Granola's assistant did not answer in time; try again.".to_string()
            }
            other => granola_error(&other),
        })
    })
    .await
    .map_err(|_| "Granola's suggestions could not be fetched.".to_string())?;
    let runtime = state.0.lock().map_err(|_| "The notebook is unavailable.")?;
    runtime.finish_granola_focus_suggestions(&shared, result)
}

/// Checks once, on request, whether the imported Granola notes are still the
/// provider's latest revisions. See `context_refresh.rs` for the rules.
#[tauri::command]
async fn check_granola_updates(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<context_refresh::Report, String> {
    let (ticket, shared) = {
        let mut runtime = state.0.lock().map_err(|_| "The notebook is unavailable.")?;
        let shared = runtime.granola.clone().ok_or("Connect Granola first.")?;
        if !context_refresh::RefreshSource::binding_supported(&shared) {
            return Err("This Granola connection cannot be checked for updates yet.".into());
        }
        let runtime = &mut *runtime;
        let ticket = runtime
            .refresh
            .begin(&runtime.context)
            .map_err(|error| match error {
                context_refresh::BeginError::Running => "A check is already running.",
                context_refresh::BeginError::Unsettled => {
                    "The earlier check has not finished at Granola yet. Try again in a moment."
                }
                context_refresh::BeginError::NoNotes => "No Granola notes are selected.",
            })?;
        (ticket, shared)
    };
    let finished = tauri::async_runtime::spawn_blocking(move || {
        let result =
            context_refresh::run(&ticket, Box::new(shared), context_refresh::CHECK_TIMEOUT);
        (ticket, result)
    })
    .await;
    let Ok((ticket, result)) = finished else {
        // Without a ticket to apply, end the check so another can start.
        if let Ok(mut runtime) = state.0.lock() {
            runtime.refresh.stop();
        }
        return Err("The check could not finish.".into());
    };
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as u64);
    let (report, refresh_companion) = {
        let mut runtime = state.0.lock().map_err(|_| "The notebook is unavailable.")?;
        let runtime = &mut *runtime;
        let (report, cue_changed) = runtime.finish_update_check(&ticket, result, now_ms);
        if let Some(cue_changed) = cue_changed {
            emit_context(&app, runtime, cue_changed);
        }
        (report, cue_changed == Some(true))
    };
    if refresh_companion {
        companion::refresh(&app);
    }
    Ok(report)
}

/// Stops a running update check; its result is discarded. A request already
/// sent may still finish at the provider.
#[tauri::command]
fn stop_granola_update_check(state: tauri::State<AppState>) {
    if let Ok(mut runtime) = state.0.lock() {
        runtime.refresh.stop();
    }
}

/// Forgets the Granola session. Imported notes stay until removed, as they
/// would for a file; nothing is written back.
#[tauri::command]
fn disconnect_granola(
    app: tauri::AppHandle,
    state: tauri::State<AppState>,
) -> Result<GranolaStatus, String> {
    let (status, refresh_companion) = {
        let mut runtime = state.0.lock().map_err(|_| "The notebook is unavailable.")?;
        let before = runtime.engine.state.revision;
        let status = runtime.disconnect_granola();
        // A reminder's warning or open dock peek may lose its confirmation time.
        let changed = runtime.engine.state.revision != before;
        if changed {
            publish(&app, &mut runtime);
        }
        (status, changed)
    };
    if refresh_companion {
        companion::refresh(&app);
    }
    Ok(status)
}

/// A live session's parts: the engine session it feeds, the microphone start
/// capturing for it, its runner once capture has begun, and on macOS the
/// global system audio tap when active.
struct Live {
    operation: Option<String>,
    session: u64,
    microphone: Option<u64>,
    runner: Option<live::LiveSession>,
    system_audio: Option<system_audio_tap::Handle>,
}

/// Finishes a live session already taken out of the runtime: releases its
/// microphone, stops any global system audio tap, transcribes the queued audio
/// (`flush`) or discards it, then ends the engine session if it is still the
/// one this fed. Blocks; call it without holding the runtime lock, because
/// delivering lines takes it.
fn finish_live(app: &tauri::AppHandle, live: Live, flush: bool) {
    finish_live_with(app, live, flush, false);
}

fn finish_live_with(app: &tauri::AppHandle, live: Live, flush: bool, force_save: bool) {
    #[cfg(all(
        debug_assertions,
        target_os = "macos",
        feature = "native-audio-spike",
        feature = "lab-evaluator"
    ))]
    let empty_source_handle = live.microphone.is_none() && live.runner.is_none();
    if let Some(generation) = live.microphone {
        let controller = app.state::<microphone::Controller>().inner().clone();
        microphone::stop_blocking(app, controller, generation);
    }
    if let Some(system_audio) = live.system_audio {
        system_audio.stop(flush);
    }
    if let Some(runner) = live.runner {
        if flush {
            runner.stop();
        } else {
            runner.end();
        }
    }
    // Capture has stopped: the local recording writes its last audio.
    recording_lifecycle::finish(app, live.session);
    let state = app.state::<AppState>();
    let mut ended = false;
    let finished = change_runtime(app, &state, |runtime| {
        ended = runtime.finish_live_session(live.session);
        Ok(())
    })
    .is_ok();
    if finished && ended {
        meeting_history_commands::on_live_session_ended_with(app, live.session, force_save);
    }
    #[cfg(all(
        debug_assertions,
        target_os = "macos",
        feature = "native-audio-spike",
        feature = "lab-evaluator"
    ))]
    if finished {
        if let Ok(mut runtime) = state.0.lock() {
            runtime
                .lab_stop_drains
                .acknowledge(live.session, empty_source_handle);
        }
    }
    let _ = finished;
}

/// A microphone session's cloud stream ended with a failure: the session
/// records why and stops, as if Stop were chosen, without flushing to any
/// other recognizer. Runs off the feeding thread, which the stop joins.
fn stop_after_cloud_failure(
    app: &tauri::AppHandle,
    session: u64,
    failure: transcription::cloud::SttFailure,
) {
    let app = app.clone();
    std::thread::spawn(move || {
        let live = app
            .state::<AppState>()
            .0
            .lock()
            .ok()
            .and_then(|mut runtime| {
                runtime
                    .engine
                    .cloud_transcription_stopped(session, failure.code());
                let live = runtime
                    .live
                    .as_ref()
                    .is_some_and(|live| live.session == session)
                    .then(|| runtime.take_live_for_stop())
                    .flatten();
                publish(&app, &mut runtime);
                live
            });
        if let Some(live) = live {
            finish_live(&app, live, false);
        }
    });
}

/// Starts a live session: the microphone feeds cloud transcription, and cue
/// processing is enabled for the session in one step (except in lab runs,
/// which keep their explicit manual review). A build or launch without cloud
/// transcription refuses the start; nothing is transcribed on this device.
/// `check_only` says whether the start would be refused, and starts nothing.
#[tauri::command]
async fn start_live_session(
    app: tauri::AppHandle,
    application: Option<String>,
    title: Option<String>,
    check_only: Option<bool>,
) -> Result<(), String> {
    let check_only = check_only.unwrap_or(false);
    start_live_session_with(app, application, false, title, None, check_only).await
}

/// Resume this meeting: a new live session that continues the meeting that
/// just ended, into the same kept meeting, with a gap marker for the time in
/// between. It starts exactly as a new session does: keys are read again
/// before capture and the session's review is approved again.
#[tauri::command]
async fn resume_live_session(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    check_only: Option<bool>,
) -> Result<(), String> {
    if window.label() != "main" {
        return Err("Resume the meeting from the notebook.".into());
    }
    let (session, kept) = {
        let state = app.state::<AppState>();
        let runtime = state.0.lock().map_err(|_| "The session is unavailable.")?;
        if runtime.engine.keepable_meeting(false).is_none() {
            return Err("There is no ended meeting to resume.".into());
        }
        let keeping = app.state::<meeting_history_commands::Keeping>();
        (
            runtime.engine.history_session(),
            meeting_history_commands::kept_to_resume(&runtime.engine, &keeping),
        )
    };
    app.state::<meeting_history::Store>().check_resume()?;
    let include_application = kept.as_ref().is_some_and(|(_, include)| *include);
    let kept = match kept {
        Some((id, _)) => meeting_history_commands::kept_content(&app, id.clone())
            .await
            .map(|content| (id, content)),
        None => None,
    };
    start_live_session_with(
        app,
        None,
        false,
        None,
        Some(live_control::ResumeRequest {
            origin_session: session,
            kept,
            include_application,
        }),
        check_only.unwrap_or(false),
    )
    .await
}

pub(crate) async fn start_live_session_now(
    app: tauri::AppHandle,
    application: Option<String>,
    auto_started: bool,
    title: Option<String>,
) -> Result<(), String> {
    start_live_session_with(app, application, auto_started, title, None, false).await
}

#[cfg(feature = "native-acceptance-host")]
async fn start_live_session_with(
    app: tauri::AppHandle,
    application: Option<String>,
    auto_started: bool,
    title: Option<String>,
    resume: Option<live_control::ResumeRequest>,
    check_only: bool,
) -> Result<(), String> {
    if application.is_some()
        || auto_started
        || title
            .as_deref()
            .is_some_and(|t| t != "Fictional Orchard planning")
    {
        return Err("Only the fixed synthetic source/title is accepted.".into());
    }
    if check_only {
        return Ok(());
    }
    native_acceptance::start(&app, resume)
}

#[cfg(not(feature = "native-acceptance-host"))]
async fn start_live_session_with(
    app: tauri::AppHandle,
    application: Option<String>,
    auto_started: bool,
    title: Option<String>,
    resume: Option<live_control::ResumeRequest>,
    check_only: bool,
) -> Result<(), String> {
    let state = app.state::<AppState>();
    let microphone = app.state::<microphone::Controller>();
    {
        if let Some(reason) = live_unavailable() {
            return Err(reason.into());
        }
        let admitted = live_admission::admit(
            &app,
            live_admission::Request {
                application,
                title,
                resume,
                check_only,
            },
            || {
                // Made only once this start holds the gate, so a refused
                // second start can never replace or reuse this session's
                // minute budget.
                let streams = transcription::cloud::streams()
                    .map_err(|_| "The cloud transcription settings are not usable.")?;
                // Keys are read here, before capture, while the start can
                // still be cancelled: a Keychain dialog appears now, not
                // mid-meeting.
                prepare_session_keys()?;
                Ok(streams)
            },
        )
        .await?;
        let Some(live_admission::Admitted {
            ticket: start,
            loaded: streams,
            joining,
            use_system_audio,
        }) = admitted
        else {
            return Ok(());
        };
        finish_prior_context(&state, || refresh_auto_prior_context(&app)).await;
        let budget = streams.budget();
        let (opener, reopener) = streams.into_parts();
        let (session, session_started_at) = {
            let mut runtime = state.0.lock().map_err(|_| "The session is unavailable.")?;
            runtime.sync();
            let session = runtime.install_live_start_with(&start, auto_started)?;
            if let Some(store) = app.try_state::<meeting_history::Store>() {
                store.begin_capture(&runtime.engine);
            }
            // A prepared meeting's session carries its notes, focus, and
            // session type; its preparation drops them once the session is
            // saved. Any other new session already received the free working
            // copy before start.
            // Its attendees, if read, go to this session's speaker
            // suggestions only; any other start holds none.
            let attendees = runtime.prepared_attendees.take();
            if let Some(selected) = &runtime.prepared {
                let roster = attendees
                    .filter(|(key, _)| *key == selected.key)
                    .map(|(_, roster)| roster);
                runtime.engine.set_speaker_attendees(roster);
            }
            runtime.prepared_started(app.try_state::<prepared_meetings::Store>().as_deref());
            let started_at = runtime.engine.state.elapsed_ms;
            // An application joining this session spends the same budget.
            runtime.live_budget = budget.clone().map(|budget| (session, budget));
            publish(&app, &mut runtime);
            (session, started_at)
        };
        // Before capture, so every transcription feed of the session can
        // hand its audio to the local recording, when the person keeps one.
        recording_lifecycle::start(&app, session);
        screen_reader::start(&app, session);
        companion::refresh(&app);
        let handle = app.clone();
        let controller = microphone.inner().clone();
        let stopper = controller.clone();
        let reservation_app = app.clone();
        let start_guard = start.guard();
        let on_reserved: microphone::OnReserved = Box::new(move |generation| {
            reservation_app
                .state::<AppState>()
                .0
                .lock()
                .is_ok_and(|mut runtime| {
                    runtime.reserve_live_microphone(&start_guard, session, generation)
                })
        });
        let on_tap: microphone::OnTap = Box::new(move |generation, chunker, captured_at| {
            // The cloud stream takes short fixed chunks.
            let approval_app = handle.clone();
            let failure_app = handle.clone();
            let keep_app = handle.clone();
            let dropped_app = handle.clone();
            let reconnect_app = handle.clone();
            let forming_app = handle.clone();
            let sink_app = handle.clone();
            // Read before the session lock: kept with the meeting so an echo
            // analysis can tell whether voice processing ran.
            let backend = stopper.capture_backend(generation);
            let sink = move |session, segment| {
                let state = sink_app.state::<AppState>();
                let mut runtime = state.0.lock().map_err(|_| "The session is unavailable.")?;
                runtime.sync();
                let result = runtime.ingest_timed(session, segment);
                publish(&sink_app, &mut runtime);
                result
            };
            // Attach the runner only to the session that asked for it.
            let kept = handle
                .state::<AppState>()
                .0
                .lock()
                .is_ok_and(|mut runtime| {
                    runtime.sync();
                    let engine = &runtime.engine;
                    if !(engine.state.live
                        && engine.session() == session
                        && engine.state.status == engine::Status::Running)
                    {
                        return false;
                    }
                    // Line times count captured samples from when capture
                    // began, not from now: this may run long after, behind
                    // the session lock, while the tap keeps capturing.
                    let started_at = live::capture_origin_ms(engine.state.elapsed_ms, captured_at);
                    let Some(live) = runtime
                        .live
                        .as_mut()
                        .filter(|live| live.session == session && live.runner.is_none())
                    else {
                        return false;
                    };
                    live.microphone = Some(generation);
                    live.runner = Some(live::LiveSession::start_cloud(
                        chunker,
                        session,
                        started_at,
                        transcription::cloud::CloudFeed::new(
                            session,
                            2,
                            opener,
                            move || {
                                approval_app
                                    .state::<AppState>()
                                    .0
                                    .lock()
                                    .ok()
                                    .and_then(|runtime| runtime.engine.audio_approval(session))
                            },
                            sink,
                        )
                        // Before the recording: with `TALKQTE_ECHO_CANCEL=on`
                        // both get the microphone with the call's echo removed
                        // (macOS and Windows); by default it passes as captured.
                        .with_echo_cancelling(echo_cancel::link::microphone_reference_for(session))
                        .with_recording(
                            audio_recording::tee_for(session),
                            audio_recording::Track::Microphone,
                        )
                        .stop_sending_when(move || {
                            keep_app.state::<AppState>().0.lock().map_or(
                                Some(transcription::cloud::SttFailure::Withdrawn),
                                |runtime| {
                                    transcription::cloud::withdrawal(
                                        runtime.engine.audio_withdrawal(session),
                                    )
                                },
                            )
                        })
                        .on_dropped(move || {
                            let state = dropped_app.state::<AppState>();
                            if let Ok(mut runtime) = state.0.lock() {
                                runtime.engine.cloud_transcription_dropped(session);
                                publish(&dropped_app, &mut runtime);
                            };
                        })
                        .on_failure(move |failure| {
                            stop_after_cloud_failure(&failure_app, session, failure)
                        })
                        .on_reconnect(move |lost_ms| {
                            let state = reconnect_app.state::<AppState>();
                            if let Ok(mut runtime) = state.0.lock() {
                                runtime
                                    .engine
                                    .cloud_transcription_reconnected(session, lost_ms);
                                publish(&reconnect_app, &mut runtime);
                            };
                        })
                        .on_forming(move |session, forming| {
                            publish_forming(
                                &forming_app,
                                session,
                                engine::LineOrigin::Microphone,
                                forming,
                            )
                        })
                        .with_reopener(reopener),
                    ));
                    runtime.engine.microphone_opened(session, backend);
                    true
                });
            if !kept {
                microphone::stop_blocking(&handle, stopper, generation);
            }
        });
        match microphone::start(
            app.clone(),
            controller.clone(),
            Some((CLOUD_CHUNK_MS, on_tap)),
            Some(on_reserved),
        )
        .await
        {
            Ok(generation) => {
                let orphaned = state.0.lock().map_or(true, |mut runtime| {
                    match runtime.live.as_mut().filter(|live| live.session == session) {
                        Some(live) => {
                            live.microphone = Some(generation);
                            false
                        }
                        None => true,
                    }
                });
                if orphaned {
                    // Stopped while capture was being requested.
                    let handle = app.clone();
                    tauri::async_runtime::spawn_blocking(move || {
                        microphone::stop_blocking(&handle, controller, generation)
                    });
                } else if let Some((_, review)) = joining {
                    // The microphone is capturing for this session; now the
                    // reviewed application joins it. A refusal leaves the
                    // microphone running and the session says so.
                    if application_source::join(&app, &review).is_err() {
                        if let Ok(mut runtime) = state.0.lock() {
                            runtime.engine.application_ended(session, "not_started");
                            publish(&app, &mut runtime);
                        }
                    }
                } else if use_system_audio {
                    #[cfg(any(target_os = "macos", windows))]
                    start_system_audio_tap(&app, session, session_started_at, budget);
                    #[cfg(not(any(target_os = "macos", windows)))]
                    let _ = (session_started_at, budget);
                }
                Ok(())
            }
            Err(error) => {
                // Capture never began, so the session ends with nothing in it.
                let live = state.0.lock().ok().and_then(|mut runtime| {
                    if runtime
                        .live
                        .as_ref()
                        .is_some_and(|live| live.session == session)
                    {
                        runtime.take_live_for_stop()
                    } else {
                        None
                    }
                });
                if let Some(live) = live {
                    let handle = app.clone();
                    let _ = tauri::async_runtime::spawn_blocking(move || {
                        finish_live(&handle, live, false)
                    })
                    .await;
                }
                Err(error)
            }
        }
    }
}

/// Starts the call audio (`Them`) beside the running microphone (`You`) for
/// `session`: every application except TalkQTE, through the macOS 14.2+ Core
/// Audio global tap or, on Windows 10 version 2004 and later, WASAPI process
/// loopback excluding TalkQTE's own process tree. If it is unavailable (an
/// older system, permission denied, or any start failure), the session falls
/// back cleanly to microphone-only and says so.
#[cfg(any(target_os = "macos", windows))]
fn start_system_audio_tap(
    app: &tauri::AppHandle,
    session: u64,
    session_started_at: u64,
    budget: Option<transcription::cloud::Budget>,
) {
    let state = app.state::<AppState>();
    let Ok(streams) = transcription::cloud::streams_sharing(budget) else {
        if let Ok(mut runtime) = state.0.lock() {
            runtime.engine.application_ended(session, "not_started");
            publish(app, &mut runtime);
        }
        return;
    };
    let (opener, reopener) = streams.into_parts();
    let approval_app = app.clone();
    let keep_app = app.clone();
    let dropped_app = app.clone();
    let reconnect_app = app.clone();
    let forming_app = app.clone();
    let failure_app = app.clone();
    let sink_app = app.clone();
    let attached_app = app.clone();
    let unavailable_app = app.clone();

    let feed = transcription::cloud::CloudFeed::new(
        session,
        1,
        opener,
        move || {
            approval_app
                .state::<AppState>()
                .0
                .lock()
                .ok()
                .and_then(|runtime| runtime.engine.audio_approval(session))
        },
        move |session, segment| {
            let state = sink_app.state::<AppState>();
            let mut runtime = state.0.lock().map_err(|_| "The session is unavailable.")?;
            runtime.sync();
            let result =
                runtime.ingest_timed_from(session, engine::LineOrigin::Application, segment);
            publish(&sink_app, &mut runtime);
            result
        },
    )
    .with_recording(
        audio_recording::tee_for(session),
        audio_recording::Track::Call,
    )
    .with_echo_reference(echo_cancel::link::reference_for(session))
    .stop_sending_when(move || {
        keep_app.state::<AppState>().0.lock().map_or(
            Some(transcription::cloud::SttFailure::Withdrawn),
            |runtime| transcription::cloud::withdrawal(runtime.engine.audio_withdrawal(session)),
        )
    })
    .on_dropped(move || {
        if let Ok(mut runtime) = dropped_app.state::<AppState>().0.lock() {
            runtime.engine.cloud_transcription_dropped(session);
            publish(&dropped_app, &mut runtime);
        }
    })
    .on_failure(move |failure| {
        // Heard alone, because the microphone never started, the call
        // audio's failure is the session's: it stops as a microphone
        // session does when its stream fails.
        let alone = failure_app
            .state::<AppState>()
            .0
            .lock()
            .is_ok_and(|runtime| {
                runtime.engine.session() == session
                    && runtime
                        .engine
                        .sources()
                        .is_some_and(|sources| !sources.microphone)
            });
        if alone {
            stop_after_cloud_failure(&failure_app, session, failure);
        } else if let Ok(mut runtime) = failure_app.state::<AppState>().0.lock() {
            runtime.engine.source_transcription_stopped(
                session,
                engine::LineOrigin::Application,
                failure.code(),
            );
            publish(&failure_app, &mut runtime);
        }
    })
    .on_reconnect(move |lost_ms| {
        if let Ok(mut runtime) = reconnect_app.state::<AppState>().0.lock() {
            runtime
                .engine
                .cloud_transcription_reconnected(session, lost_ms);
            publish(&reconnect_app, &mut runtime);
        }
    })
    .on_forming(move |session, forming| {
        publish_forming(
            &forming_app,
            session,
            engine::LineOrigin::Application,
            forming,
        )
    })
    .with_reopener(reopener);

    let handle = system_audio_tap::Handle::start(
        session,
        session_started_at,
        feed,
        move || {
            if let Ok(mut runtime) = attached_app.state::<AppState>().0.lock() {
                runtime.engine.application_attached(session);
                publish(&attached_app, &mut runtime);
            }
        },
        move |err| {
            let alone = unavailable_app
                .state::<AppState>()
                .0
                .lock()
                .is_ok_and(|runtime| {
                    runtime.engine.session() == session
                        && runtime
                            .engine
                            .sources()
                            .is_some_and(|sources| !sources.microphone)
                });
            if alone && err == system_audio_tap::TapError::StreamEnded {
                // Heard alone because the microphone was unavailable: when the
                // call-audio capture stream itself drops, end the session off
                // the tap thread (which finish_live joins).
                let app = unavailable_app.clone();
                std::thread::spawn(move || {
                    let live = app
                        .state::<AppState>()
                        .0
                        .lock()
                        .ok()
                        .and_then(|mut runtime| {
                            let live = runtime
                                .live
                                .as_ref()
                                .is_some_and(|live| live.session == session)
                                .then(|| runtime.take_live_for_stop())
                                .flatten();
                            publish(&app, &mut runtime);
                            live
                        });
                    if let Some(live) = live {
                        finish_live(&app, live, false);
                    }
                });
            } else if let Ok(mut runtime) = unavailable_app.state::<AppState>().0.lock() {
                runtime.engine.application_ended(session, err.ended_code());
                publish(&unavailable_app, &mut runtime);
            }
        },
    );

    let installed = state.0.lock().is_ok_and(|mut runtime| {
        match runtime.live.as_mut().filter(|live| live.session == session) {
            Some(live) => {
                live.system_audio = Some(handle);
                true
            }
            None => false,
        }
    });
    if !installed {
        // Session ended before the handle could be stored; Drop stops it.
    }
}

/// The application the person chose to hear beside the microphone.
mod application_source {
    /// The name of the application under `review`, and the review, if that
    /// review is the host's current one.
    #[cfg(any(target_os = "macos", windows))]
    pub(crate) fn reviewed<R: tauri::Runtime>(
        app: &tauri::AppHandle<R>,
        review: &str,
    ) -> Result<(crate::application_audio::Application, String), String> {
        use tauri::Manager;
        app.try_state::<crate::application_audio_host::Host>()
            .and_then(|host| host.reviewed_application(review))
            .map(|application| (application, review.to_owned()))
            .ok_or_else(|| "The selected application changed. Choose it again.".into())
    }

    /// Start the reviewed application into the running microphone session.
    #[cfg(any(target_os = "macos", windows))]
    pub(crate) fn join(app: &tauri::AppHandle, review: &str) -> Result<(), ()> {
        use tauri::Manager;
        let host = app
            .try_state::<crate::application_audio_host::Host>()
            .ok_or(())?;
        host.start(review).map_err(drop)
    }

    #[cfg(not(any(target_os = "macos", windows)))]
    pub(crate) fn reviewed<R: tauri::Runtime>(
        _: &tauri::AppHandle<R>,
        _: &str,
    ) -> Result<(crate::application_audio::Application, String), String> {
        Err("This build cannot hear another application.".into())
    }

    #[cfg(not(any(target_os = "macos", windows)))]
    pub(crate) fn join(_: &tauri::AppHandle, _: &str) -> Result<(), ()> {
        Err(())
    }
}

/// Stops a live session: capture stops first, queued audio is transcribed,
/// then the session ends. Also cancels model loading before capture exists.
#[tauri::command]
async fn stop_live_session(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<(), String> {
    // Nothing in the dock ends a session; only the notebook may.
    if window.label() != "main" {
        return Err("End the live session from the notebook.".into());
    }
    end_live_session(app, state).await
}

async fn end_live_session(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<(), String> {
    let live = {
        let mut runtime = state.0.lock().map_err(|_| "The session is unavailable.")?;
        let live = runtime.take_live_for_stop();
        publish(&app, &mut runtime);
        live
    };
    let Some(live) = live else {
        return Ok(());
    };
    tauri::async_runtime::spawn_blocking(move || finish_live(&app, live, true))
        .await
        .map_err(|_| "Could not finish the live session.".into())
}

fn application_context<R: tauri::Runtime>() -> tauri::Context<R> {
    #[cfg(not(feature = "native-acceptance-host"))]
    {
        tauri::generate_context!()
    }
    #[cfg(feature = "native-acceptance-host")]
    {
        tauri::generate_context!("tauri.acceptance.conf.json")
    }
}

pub fn run() {
    // `talkqte mcp` is another program in the same executable: it is chosen
    // here, before anything of Tauri exists, and never reaches the app.
    if meetings_for_ai_apps::asked(std::env::args_os()) {
        meetings_for_ai_apps::run();
        return;
    }
    #[cfg(feature = "native-acceptance-host")]
    native_acceptance::run();
    #[cfg(not(feature = "native-acceptance-host"))]
    run_application();
}

// Retain references for normal command compilation without ever entering the
// ordinary setup in the host. Only the non-host run() branch calls this.
#[cfg_attr(feature = "native-acceptance-host", allow(dead_code))]
fn run_application() {
    let context = application_context();
    #[cfg(target_os = "macos")]
    let context = companion_macos::configure(context);
    let mut updater_builder = tauri_plugin_updater::Builder::new();
    if let Some(pubkey) = updates::compile_time_pubkey() {
        updater_builder = updater_builder.pubkey(pubkey);
    }
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_process::init())
        .plugin(updater_builder.build())
        .manage(AppState(Mutex::new(Runtime::default())))
        .manage(companion::WindowState::default())
        .manage(microphone::Controller::default())
        .manage(camera_check::Controller::for_app())
        .manage(meet_names_commands::Controller::for_app())
        .manage(screen_reader_commands::ScreenAccess::for_app())
        .manage(dictation::Controller::default())
        .manage(menu_bar::Shown::default())
        .manage(login_item::LoginItems(login_item::for_app()))
        .manage(calendar_commands::CalendarBackend(calendar::for_app()))
        .invoke_handler(tauri::generate_handler![
            #[cfg(any(target_os = "macos", windows))]
            application_audio_host::app::application_audio,
            capture_control::stop_capture,
            platform::platform_capabilities,
            build_info::build_info,
            calendar_agenda_commands::calendar_agenda,
            calendar_agenda_commands::set_calendar_agenda,
            calendar_agenda_commands::set_included_calendars,
            calendar_agenda_commands::refresh_calendar_agenda,
            calendar_commands::calendar_settings,
            calendar_commands::set_calendar_prompts,
            calendar_commands::respond_to_calendar_prompt,
            calendar_commands::open_calendar_settings,
            call_prompt_commands::call_prompt_settings,
            call_prompt_commands::set_call_prompt,
            call_prompt_commands::clear_call_prompt_apps,
            call_prompt_commands::respond_to_call_prompt,
            call_prompt_commands::respond_to_call_end_prompt,
            processing_commands::review_processing_scope,
            processing_commands::approve_processing_scope,
            processing_commands::cancel_processing_review,
            processing_commands::revoke_processing,
            processing_commands::turn_off_processing,
            processing_commands::set_processing_paused,
            processing_snapshot,
            snapshot,
            set_live_cues_paused,
            set_live_list_off,
            respond_to_cue,
            inspect_cue,
            set_companion_position,
            set_question_size,
            update_notes,
            set_sensitivity,
            set_mention_cues,
            set_time_check,
            set_record_audio,
            set_user_name,
            set_focus,
            select_prepared_meeting,
            unselect_prepared_meeting,
            prepared_meeting_markers,
            set_session_mode,
            set_overlay,
            set_companion_notes_peek,
            set_companion_transcript_peek,
            set_companion_list_peek,
            set_companion_transcript_height,
            export_preview,
            export_markdown,
            set_keep_meeting,
            resolve_echo_line,
            mark_transcript_line,
            rename_speaker,
            merge_speaker,
            unmerge_speaker,
            speaker_name_commands::speaker_name_suggestions,
            speaker_name_commands::respond_speaker_name,
            settings_commands::speaker_sides_from_attendees,
            settings_commands::set_speaker_sides_from_attendees,
            calendar_series_commands::suggest_calendar_series,
            calendar_series_commands::set_suggest_calendar_series,
            calendar_series_commands::calendar_series_state,
            calendar_series_commands::accept_calendar_series,
            calendar_series_commands::decline_calendar_series,
            meeting_qa_commands::question_scope,
            meeting_qa_commands::ask_question,
            meeting_qa_commands::cancel_question,
            meeting_qa_commands::question_history,
            meeting_qa_commands::selected_lines_scope,
            meeting_qa_commands::ask_selected_lines,
            meeting_qa_commands::marks_draft_scope,
            meeting_qa_commands::draft_from_marks,
            meeting_qa_commands::open_meeting_panel,
            meeting_notes_commands::meeting_notes_plan,
            meeting_notes_commands::write_meeting_notes,
            meeting_notes_commands::cancel_meeting_notes,
            meeting_notes_commands::meeting_notes_result,
            meeting_notes_commands::keep_meeting_notes,
            meeting_notes_commands::discard_meeting_notes,
            meeting_notes_commands::meeting_notes_model,
            meeting_notes_commands::set_meeting_notes_model,
            meeting_history_commands::meeting_history_status,
            meeting_history_commands::set_after_session_keep,
            meeting_history_commands::keep_meeting_in_history,
            meeting_history_commands::update_kept_session_meeting,
            meeting_history_commands::answer_recovery,
            meeting_history_commands::kept_meeting_audio_parts,
            meeting_history_commands::kept_meeting_audio,
            meeting_history_commands::kept_meeting_missing_audio,
            meeting_history_commands::kept_meetings,
            meeting_history_commands::open_kept_meeting,
            meeting_history_commands::rename_kept_meeting,
            meeting_history_commands::rename_kept_meeting_speaker,
            meeting_history_commands::merge_kept_meeting_speaker,
            meeting_history_commands::unmerge_kept_meeting_speaker,
            meeting_history_commands::edit_kept_meeting_notes,
            meeting_history_commands::set_kept_line_mark,
            meeting_history_commands::remove_kept_screens,
            meeting_history_commands::kept_screen_picture,
            meeting_history_commands::save_kept_screen_picture,
            meeting_history_commands::session_screens,
            meeting_history_commands::remove_session_screens,
            saved_meeting_notes::commands::saved_notes_plan,
            saved_meeting_notes::commands::write_saved_notes,
            saved_meeting_notes::commands::cancel_saved_notes,
            saved_meeting_notes::commands::replace_saved_notes,
            meeting_history_commands::set_kept_meeting_archived,
            meeting_history_commands::set_kept_meeting_shared_with_ai_apps,
            meetings_for_ai_apps_commands::meetings_for_ai_apps_status,
            meetings_for_ai_apps_commands::set_meetings_for_ai_apps,
            meeting_history_commands::set_auto_prior_context,
            meeting_history_commands::delete_kept_meeting,
            meeting_history_commands::delete_all_kept_meetings,
            meeting_history_commands::create_meeting_folder,
            meeting_history_commands::rename_meeting_folder,
            meeting_history_commands::delete_meeting_folder,
            meeting_history_commands::set_kept_meeting_folder,
            meeting_history_commands::position_kept_meeting,
            meeting_history_commands::kept_meeting_export_preview,
            meeting_history_commands::export_kept_meeting,
            meeting_history_commands::list_kept_meetings_for_context,
            meeting_history_commands::list_meeting_series,
            meeting_history_commands::create_meeting_series,
            meeting_history_commands::add_meetings_to_series,
            meeting_history_commands::unlink_meeting_from_series,
            meeting_history_commands::read_meeting_series_loose_ends,
            meeting_history_commands::verify_meeting_series_sources,
            meeting_history_commands::add_series_change,
            meeting_history_commands::remove_series_change,
            meeting_history_commands::set_next_call_choice,
            meeting_history_commands::clear_next_call,
            meeting_history_commands::list_next_call,
            meeting_history_commands::confirm_meeting_commitment,
            meeting_history_commands::keep_line_commitment,
            meeting_history_commands::update_meeting_commitment,
            meeting_history_commands::remove_meeting_commitment,
            meeting_history_commands::undo_remove_meeting_commitment,
            meeting_history_commands::list_meeting_commitments,
            meeting_history_commands::respond_to_end_prompt,
            live_status,
            direct_calendar_commands::direct_calendar_status,
            direct_calendar_commands::open_meeting_link,
            direct_calendar_commands::direct_calendar_connect,
            direct_calendar_commands::direct_calendar_cancel_connect,
            direct_calendar_commands::direct_calendar_select,
            direct_calendar_commands::direct_calendar_sync,
            direct_calendar_commands::direct_calendar_set_auto_sync,
            direct_calendar_commands::direct_calendar_disconnect,
            fireflies_commands::fireflies_status,
            fireflies_commands::fireflies_connect,
            fireflies_commands::fireflies_set_auto_sync,
            fireflies_commands::fireflies_sync_now,
            fireflies_commands::fireflies_pause_sync,
            fireflies_commands::fireflies_disconnect,
            fireflies_commands::fireflies_catalog_list,
            fireflies_commands::fireflies_body_read,
            fireflies_commands::fireflies_delete_local_archive,
            provider_key_commands::provider_keys_status,
            provider_key_commands::set_provider_key,
            provider_key_commands::test_provider_key,
            provider_key_commands::remove_provider_key,
            permission_check::check_permissions,
            screen_reader_commands::screen_reading_status,
            screen_reader_commands::allow_screen_reading,
            screen_reader_commands::set_screen_reading,
            screen_reader_commands::open_screen_reading_settings,
            screen_reader_commands::stop_screen_reading,
            meet_names_commands::meet_names_check,
            meet_names_commands::meet_names_request_access,
            meet_names_commands::cancel_meet_names_check,
            provider_key_commands::cue_usage,
            provider_key_commands::transcription_provider,
            provider_key_commands::set_transcription_provider,
            provider_key_commands::provider_preferences,
            provider_key_commands::set_cue_provider,
            provider_key_commands::set_cue_model_override,
            provider_key_commands::set_cue_running_list,
            provider_key_commands::set_cue_utterances,
            provider_key_commands::set_live_list,
            provider_key_commands::set_notes_model_override,
            provider_key_commands::transcription_language,
            provider_key_commands::set_transcription_language,
            companion::companion_anchor,
            companion::drag_companion,
            pick_context_file,
            read_context_file_path,
            import_context_notes,
            cancel_context_import,
            context_items,
            remove_context_item,
            remove_context_from,
            connect_granola,
            cancel_granola_sign_in,
            granola_status,
            list_granola_notes,
            disconnect_granola,
            suggest_granola_focus,
            check_granola_updates,
            stop_granola_update_check,
            start_live_session,
            stop_live_session,
            resume_live_session,
            return_to_notebook_home,
            microphone::microphone_snapshot,
            microphone::default_input_device_name,
            microphone::start_microphone,
            microphone::stop_microphone,
            camera_check_commands::camera_check_snapshot,
            camera_check_commands::camera_check_start,
            camera_check_commands::camera_check_select_device,
            camera_check_commands::camera_check_stop,
            camera_check_commands::camera_check_frame,
            camera_check_commands::camera_check_heartbeat,
            camera_check_commands::open_camera_settings,
            dictation::note_dictation_snapshot,
            dictation::start_note_dictation,
            dictation::stop_note_dictation,
            settings_commands::settings_status,
            settings_commands::panel_sizes,
            settings_commands::set_panel_sizes,
            settings_commands::reset_settings,
            settings_commands::presence_settings,
            settings_commands::set_keep_running_in_menu_bar,
            settings_commands::set_open_at_login,
            settings_commands::open_login_items,
            update_commands::update_status,
            update_commands::set_check_for_updates_at_launch,
            update_commands::check_for_updates,
            update_commands::download_and_install_update
        ])
        .setup(|app| {
            // The person's saved settings, before anything is published. A
            // lab run reads none (settings.rs).
            settings_commands::load(app.handle());
            app.manage(update_commands::Controller::for_app(app.handle()));
            update_commands::schedule_launch_check(app.handle());
            // Kept meetings: off in a lab run, read only when asked.
            meeting_history_commands::manage(app);
            // Notes and focus prepared for calendar meetings; memory only in
            // a lab run.
            app.manage(prepared_meetings::Store::open(
                (!settings::lab_run())
                    .then(|| app.path().app_data_dir().ok())
                    .flatten()
                    .map(|dir| dir.join("prepared-meetings.json")),
            ));
            app.manage(meeting_qa::SavedQuestions::default());
            direct_calendar_commands::manage(app);
            // A series suggested by the calendar: the saved setting reaches
            // the sync, and records of accounts no longer connected go,
            // before anything is shown.
            app.manage(calendar_series_commands::Joined::default());
            calendar_series_commands::at_launch(app.handle());
            fireflies_commands::manage(app);
            // Pre-select relevant recent kept meetings (notes only) when
            // enabled; lab runs skip this completely.
            refresh_auto_prior_context_sync(app.handle());
            // A lab launch may give the user's name; it is set before the
            // first session, as if typed in Settings, over any saved name,
            // and is never written to the settings file.
            #[cfg(debug_assertions)]
            {
                dev_user_name::initialize();
                if let Ok(mut runtime) = app.state::<AppState>().0.lock() {
                    dev_user_name::apply(&mut runtime.engine);
                }
            }
            #[cfg(all(
                debug_assertions,
                any(feature = "claude-cli", feature = "lab-evaluator"),
                feature = "native-audio-spike"
            ))]
            dev_model::initialize();
            #[cfg(all(
                debug_assertions,
                target_os = "macos",
                feature = "native-audio-spike",
                feature = "lab-evaluator"
            ))]
            {
                lab_evaluator::initialize_from_environment();
                let handle = app.handle().clone();
                lab_evaluator::set_clock_sampler(Arc::new(move || {
                    let state = handle.try_state::<AppState>()?;
                    sample_lab_clock(&state.0)
                }));
            }
            #[cfg(target_os = "macos")]
            companion_macos::hide_controls(app)?;
            #[cfg(any(target_os = "macos", windows))]
            application_audio_host::install(app.handle())?;
            call_prompt_commands::install(app.handle());
            meeting_history_commands::install_recovery_writer(app.handle());
            camera_check_commands::install(app.handle());
            calendar_commands::install(app.handle());
            calendar_agenda_commands::install(app.handle());
            // The menu bar item, from the first state.
            let first = app
                .state::<AppState>()
                .0
                .lock()
                .map(|runtime| menu_bar::state_of(&runtime))
                .unwrap_or_default();
            menu_bar::install(app.handle(), first);
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                let mut last_placement = Instant::now();
                let mut runtime_mode = companion::Mode::Hidden;
                loop {
                    std::thread::sleep(std::time::Duration::from_millis(200));
                    let state = handle.state::<AppState>();
                    let Ok(mut runtime) = state.0.lock() else {
                        break;
                    };
                    let before = runtime.engine.state.revision;
                    runtime.sync();
                    let unseen = runtime.tend_screen_reader();
                    if unseen || runtime.engine.state.revision != before {
                        publish(&handle, &mut runtime);
                    }
                    // A live session whose microphone was refused, failed, or
                    // stopped elsewhere ends rather than run with nothing
                    // listening, unless the microphone never captured and the
                    // call audio did start: then it runs on with the call
                    // audio alone. The check never waits on the device.
                    let controller = handle.state::<microphone::Controller>();
                    let lost = runtime
                        .live
                        .as_ref()
                        .and_then(|live| live.microphone)
                        .is_some_and(|generation| {
                            controller.try_is_live(generation) == Some(false)
                        });
                    if lost {
                        match runtime.microphone_lost() {
                            live_control::MicrophoneLost::Ended(Some(live)) => {
                                publish(&handle, &mut runtime);
                                let app = handle.clone();
                                tauri::async_runtime::spawn_blocking(move || {
                                    finish_live(&app, live, true)
                                });
                            }
                            live_control::MicrophoneLost::Ended(None)
                            | live_control::MicrophoneLost::Waiting => {}
                            live_control::MicrophoneLost::CallAudioOnly { microphone, runner } => {
                                publish(&handle, &mut runtime);
                                if microphone.is_some() || runner.is_some() {
                                    let app = handle.clone();
                                    let controller = controller.inner().clone();
                                    tauri::async_runtime::spawn_blocking(move || {
                                        if let Some(generation) = microphone {
                                            microphone::stop_blocking(&app, controller, generation);
                                        }
                                        if let Some(runner) = runner {
                                            runner.stop();
                                        }
                                    });
                                }
                            }
                        }
                    }
                    if let Some((session, budget)) = runtime.live_budget.clone() {
                        runtime
                            .engine
                            .cloud_transcription_left(session, budget.left());
                    }
                    let cue = runtime.cue_snapshot();
                    publish_processing(&handle, &mut runtime);
                    let menu = menu_bar::state_of(&runtime);
                    let mic_snapshot = handle.state::<microphone::Controller>().try_status();
                    let dictation_active = handle.state::<dictation::Controller>().is_active();
                    let update_hold = runtime.update_hold(mic_snapshot, dictation_active);
                    drop(runtime);
                    menu_bar::update(&handle, menu);
                    microphone::refresh(&handle);
                    dictation::refresh(&handle);
                    update_commands::refresh_with_hold(&handle, update_hold);
                    let Some(microphone) = mic_snapshot else {
                        continue;
                    };
                    let mode = companion::Mode::for_snapshot(&cue, microphone);
                    let needs_placement =
                        mode != runtime_mode || last_placement.elapsed().as_secs() >= 1;
                    runtime_mode = mode;
                    if needs_placement {
                        companion::refresh(&handle);
                        last_placement = Instant::now();
                    }
                }
            });
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() == "main" && matches!(event, tauri::WindowEvent::Focused(true)) {
                calendar_agenda_commands::resume(window.app_handle());
            }
            if window.label() == "main"
                && matches!(
                    event,
                    tauri::WindowEvent::Moved(_) | tauri::WindowEvent::ScaleFactorChanged { .. }
                )
            {
                companion::refresh(window.app_handle());
            }
            if window.label() == "cue" {
                if let tauri::WindowEvent::Moved(position) = event {
                    companion::moved(window.app_handle(), (position.x, position.y));
                }
            }
            if window.label() == "main" {
                if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                    let app = window.app_handle();
                    stop_local_checks(app);
                    let keep = app
                        .try_state::<settings::Store>()
                        .is_some_and(|store| settings_commands::keeps_running(&store));
                    // A meeting in progress outlives its notebook window.
                    let live = app
                        .state::<AppState>()
                        .0
                        .lock()
                        .is_ok_and(|runtime| runtime.live_session_open());
                    match menu_bar::on_close(keep, menu_bar::has_item(app), live) {
                        menu_bar::Close::Hide => {
                            api.prevent_close();
                            menu_bar::hide_notebook(app);
                        }
                        menu_bar::Close::Minimize => {
                            api.prevent_close();
                            let _ = window.minimize();
                        }
                        menu_bar::Close::Quit => app.exit(0),
                    }
                } else if matches!(event, tauri::WindowEvent::Destroyed) {
                    stop_local_checks(window.app_handle());
                }
            }
        })
        .build(context)
        .expect("TalkQTE could not start")
        .run(|app, event| {
            // Clicking TalkQTE in the Dock or Finder brings the notebook back.
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen { .. } = event {
                menu_bar::show_notebook(app);
            }
            if matches!(
                event,
                tauri::RunEvent::ExitRequested { .. } | tauri::RunEvent::Exit
            ) {
                #[cfg(all(
                    debug_assertions,
                    target_os = "macos",
                    feature = "native-audio-spike",
                    feature = "lab-evaluator"
                ))]
                lab_evaluator::cancel_active(lab_evaluator::ControlReason::Exit);
                stop_local_checks(app);
                // Only a flag; the reader's thread is not waited for.
                if let Ok(mut runtime) = app.state::<AppState>().0.try_lock() {
                    runtime.screen_reader.end();
                }
                microphone::stop_on_exit(app);
                dictation::stop_on_exit(app);
                // End any model call still in flight, and its helpers.
                #[cfg(feature = "claude-cli")]
                claude_cli::end_all();
                #[cfg(any(target_os = "macos", windows))]
                application_audio_host::exit(app);
            }
        });
}

#[cfg(test)]
mod granola_privacy_tests;

#[cfg(test)]
mod auto_prior_context_tests {
    use super::*;

    fn history_item(id: &str, title: &str) -> context::ContextItem {
        context::ContextItem {
            provider: context::Provider::History,
            source_id: id.into(),
            title: title.into(),
            source_date: "2026-11-02".into(),
            excerpt: format!("Notes for {title}"),
            original_chars: None,
            revision: 1,
        }
    }

    fn file_item(id: &str, title: &str) -> context::ContextItem {
        context::ContextItem {
            provider: context::Provider::File,
            source_id: id.into(),
            title: title.into(),
            source_date: "2026-11-01".into(),
            excerpt: format!("File note for {title}"),
            original_chars: None,
            revision: 1,
        }
    }

    #[test]
    fn per_session_removal_is_respected_and_manual_imports_stay_when_auto_is_off() {
        let mut runtime = Runtime::default();
        runtime.merge_imported_notes(
            context::Provider::File,
            &["manual-file".into()],
            vec![file_item("manual-file", "Manual file note")],
        );

        let (changed, _) = runtime.apply_auto_prior_context(Some(vec![
            history_item("m1", "Orchard sync"),
            history_item("m2", "Budget check"),
            history_item("m3", "Gate planning"),
        ]));
        assert!(changed);
        assert_eq!(runtime.context.items().len(), 4);
        assert!(runtime.auto_context_ids.contains("m2"));

        // Simulate user clicking Remove on m2 during this session.
        assert!(runtime
            .remove_imported_note(context::Provider::History, "m2")
            .is_some());
        runtime.auto_context_ids.remove("m2");
        runtime.dismissed_auto_context_ids.insert("m2".into());

        // Subsequent Focus update returns m2 again, plus m4; m2 stays removed.
        let (changed, _) = runtime.apply_auto_prior_context(Some(vec![
            history_item("m2", "Budget check"),
            history_item("m1", "Orchard sync"),
            history_item("m3", "Gate planning"),
            history_item("m4", "Seed order"),
        ]));
        assert!(changed);
        let history_ids: Vec<&str> = runtime
            .context
            .items()
            .iter()
            .filter(|i| i.provider == context::Provider::History)
            .map(|i| i.source_id.as_str())
            .collect();
        assert_eq!(history_ids, vec!["m1", "m3", "m4"]);
        assert!(!history_ids.contains(&"m2"));

        // Turning auto_prior_context off removes only auto-selected items, keeping manual file note.
        let (changed, _) = runtime.apply_auto_prior_context(None);
        assert!(changed);
        assert_eq!(runtime.context.items().len(), 1);
        assert_eq!(runtime.context.items()[0].source_id, "manual-file");
        assert!(runtime.auto_context_ids.is_empty());
    }

    #[test]
    fn auto_prior_context_respects_max_items_keeps_manual_history_and_is_idempotent() {
        let mut runtime = Runtime::default();
        // Manually import one kept meeting (Choose saved meetings) and 17 file notes = 18 manual items.
        runtime.merge_imported_notes(
            context::Provider::History,
            &["manual-kept".into()],
            vec![history_item("manual-kept", "Manual orchard review")],
        );
        let file_ids: Vec<String> = (0..17).map(|i| format!("f{i}")).collect();
        let file_notes: Vec<context::ContextItem> = file_ids
            .iter()
            .map(|id| file_item(id, &format!("Reference {id}")))
            .collect();
        runtime.merge_imported_notes(context::Provider::File, &file_ids, file_notes);
        assert_eq!(runtime.context.items().len(), 18);

        // Candidates include the already-manual kept meeting plus 3 new ones;
        // capacity is MAX_ITEMS - 18 = 2, and manual-kept is never duplicated or marked auto.
        let candidates = vec![
            history_item("manual-kept", "Manual orchard review"),
            history_item("a1", "Seed catalogue"),
            history_item("a2", "Compost schedule"),
            history_item("a3", "Gate hinges"),
        ];
        let (changed, _) = runtime.apply_auto_prior_context(Some(candidates.clone()));
        assert!(changed);
        assert_eq!(runtime.context.items().len(), context::MAX_ITEMS);
        assert!(!runtime.auto_context_ids.contains("manual-kept"));
        assert!(runtime.auto_context_ids.contains("a1"));
        assert!(runtime.auto_context_ids.contains("a2"));
        assert!(!runtime.auto_context_ids.contains("a3"));

        // Re-applying identical candidates is a no-op.
        assert_eq!(
            runtime.apply_auto_prior_context(Some(candidates)),
            (false, false)
        );

        // Turning auto off removes only auto-selected items and preserves manual-kept.
        let (changed, _) = runtime.apply_auto_prior_context(None);
        assert!(changed);
        assert_eq!(runtime.context.items().len(), 18);
        assert!(runtime
            .context
            .items()
            .iter()
            .any(|item| item.provider == context::Provider::History
                && item.source_id == "manual-kept"));
        assert!(runtime.auto_context_ids.is_empty());

        // When all MAX_ITEMS slots are held by manual imports, auto adds nothing and evicts nothing.
        let extra_ids = vec!["f17".to_string(), "f18".to_string()];
        let extra_notes = vec![file_item("f17", "Extra 17"), file_item("f18", "Extra 18")];
        runtime.merge_imported_notes(context::Provider::File, &extra_ids, extra_notes);
        assert_eq!(runtime.context.items().len(), context::MAX_ITEMS);
        assert_eq!(
            runtime.apply_auto_prior_context(Some(vec![history_item("a1", "Seed catalogue")])),
            (false, false)
        );
        assert!(runtime.auto_context_ids.is_empty());
    }

    #[test]
    fn replacing_auto_prior_context_withdraws_a_displayed_reminder_and_skips_invalid_ids() {
        let mut runtime = Runtime {
            engine: Engine::live(),
            ..Runtime::default()
        };
        runtime.engine.start().unwrap();
        runtime.engine.advance(10_000);

        let (changed, _) = runtime.apply_auto_prior_context(Some(vec![history_item(
            "m-compost",
            "Compost rota handover",
        )]));
        assert!(changed);

        // Trigger a context reminder quoting the auto-selected meeting.
        let session = runtime.engine.session();
        runtime
            .engine
            .ingest(
                session,
                engine::Segment {
                    end_ms: None,
                    id: "s1".into(),
                    at_ms: 9_000,
                    speaker: "Speaker 1".into(),
                    speaker_id: None,
                    text: "Let's get the compost rota handover sorted today.".into(),
                },
            )
            .unwrap();
        let shown = runtime
            .engine
            .state
            .cue
            .as_ref()
            .and_then(|cue| cue.note.as_ref())
            .expect("auto-selected kept meeting should raise a context reminder");
        assert_eq!(shown.provider, context::Provider::History.id());
        assert_eq!(shown.title, "Compost rota handover");

        // Replacing auto-selected context with a different meeting withdraws the displayed cue.
        let mut invalid = history_item("m-invalid", "Bad date meeting");
        invalid.source_date = "not-a-date".into();
        let (changed, cue_changed) = runtime.apply_auto_prior_context(Some(vec![
            history_item("m-orchard", "Orchard gate latch"),
            invalid,
        ]));
        assert!(changed);
        assert!(
            cue_changed,
            "withdrawing the displayed reminder must report cue_changed"
        );
        assert!(runtime.engine.state.cue.is_none());
        assert!(runtime.auto_context_ids.contains("m-orchard"));
        assert!(
            !runtime.auto_context_ids.contains("m-invalid"),
            "rejected candidates must not leave phantom auto_context_ids"
        );
    }
}

#[cfg(all(
    test,
    debug_assertions,
    target_os = "macos",
    feature = "native-audio-spike",
    feature = "lab-evaluator"
))]
mod lab_clock_tests {
    use super::*;

    fn live(now: Instant) -> Runtime {
        let mut runtime = Runtime {
            engine: Engine::live(),
            last_tick: now,
            ..Runtime::default()
        };
        runtime.engine.start().unwrap();
        runtime.tick_session = runtime.engine.session();
        runtime.live = Some(Live {
            operation: None,
            session: runtime.engine.session(),
            microphone: None,
            runner: None,
            system_audio: None,
        });
        runtime
    }

    #[test]
    fn sampled_clock_matches_next_sync_without_mutating_the_runtime() {
        let origin = Instant::now();
        let now = origin + Duration::from_micros(1_700);
        let mut runtime = live(origin);
        runtime.tick_remainder = Duration::from_micros(600);
        runtime.engine.state.elapsed_ms = 42;
        let revision = runtime.engine.state.revision;
        let sample = runtime.lab_clock_at(now).unwrap();
        assert_eq!(sample.session_id, runtime.engine.session());
        assert_eq!(sample.elapsed_ms, 44);
        assert_eq!(runtime.engine.state.elapsed_ms, 42);
        assert_eq!(runtime.engine.state.revision, revision);
        assert_eq!(runtime.last_tick, origin);
        assert_eq!(runtime.tick_remainder, Duration::from_micros(600));
        runtime.sync_at(now);
        assert_eq!(runtime.engine.state.elapsed_ms, sample.elapsed_ms);
        assert_eq!(runtime.tick_remainder, Duration::from_micros(300));
    }

    #[test]
    fn a_replaced_session_does_not_borrow_the_previous_fractional_remainder() {
        let origin = Instant::now();
        let mut runtime = live(origin);
        runtime.tick_session = runtime.engine.session() + 1;
        runtime.tick_remainder = Duration::from_micros(900);
        let now = origin + Duration::from_micros(200);
        let sample = runtime.lab_clock_at(now).unwrap();
        assert_eq!(sample.elapsed_ms, 0);
        runtime.sync_at(now);
        assert_eq!(runtime.engine.state.elapsed_ms, sample.elapsed_ms);
        assert_eq!(runtime.tick_remainder, Duration::from_micros(200));
    }

    #[test]
    fn stopped_draining_inactive_and_mismatched_sessions_cannot_calibrate() {
        let now = Instant::now();
        let mut runtime = live(now);
        runtime.engine.begin_live_stop();
        assert_eq!(runtime.engine.state.status, engine::Status::Running);
        assert!(runtime.lab_clock_at(now).is_none(), "Stop precedes drain");

        let mut runtime = live(now);
        runtime.live.as_mut().unwrap().session += 1;
        assert!(runtime.lab_clock_at(now).is_none());
        runtime.live = None;
        assert!(runtime.lab_clock_at(now).is_none());

        let mut runtime = live(now);
        runtime.engine.end();
        assert!(runtime.lab_clock_at(now).is_none());
        assert!(Runtime::default().lab_clock_at(now).is_none());
    }

    #[test]
    fn the_sampler_refuses_a_busy_runtime_without_waiting_for_it() {
        let state = Arc::new(Mutex::new(live(Instant::now())));
        let guard = state.lock().unwrap();
        let (send, receive) = std::sync::mpsc::channel();
        let owner = state.clone();
        let task = std::thread::spawn(move || {
            send.send(sample_lab_clock(&owner).is_none()).unwrap();
        });
        let result = receive.recv_timeout(Duration::from_secs(2));
        drop(guard);
        task.join().unwrap();
        assert!(result.unwrap());
        assert!(sample_lab_clock(&state).is_some());
    }

    #[test]
    fn a_clock_sample_older_than_the_last_tick_is_unavailable() {
        let now = Instant::now();
        let runtime = live(now + Duration::from_millis(1));
        assert!(runtime.lab_clock_at(now).is_none());
    }

    #[test]
    fn backend_selection_is_explicit_inert_and_never_falls_back_on_bad_settings() {
        let without = [
            "TALKQTE_DEV_CUE_BACKEND",
            "TALKQTE_DEV_LAB_DESCRIPTOR",
            "TALKQTE_DEV_LAB_PROVIDER",
            "TALKQTE_DEV_LAB_MODEL",
            "TALKQTE_DEV_LAB_EFFORT",
            "TALKQTE_DEV_LAB_CONTEXT",
            "TALKQTE_DEV_LAB_SPEND_CAP_MICRO_USD",
        ];
        for case in [
            "absent",
            "malformed",
            "valid",
            "api-fresh",
            "api-history",
            "api-empty-context",
            "api-invalid-context",
            "subscription-history",
            "orphan-history",
            "orphan-empty",
            "orphan-unknown",
        ] {
            let mut variables = vec![("TALKQTE_TEST_SELECTOR_CASE", case)];
            if case == "malformed" {
                variables.push(("TALKQTE_DEV_CUE_BACKEND", "fictional-invalid-selector"));
            } else if case == "valid" || case == "subscription-history" {
                variables.extend([
                    ("TALKQTE_DEV_CUE_BACKEND", "lab-subscription"),
                    (
                        "TALKQTE_DEV_LAB_DESCRIPTOR",
                        "/fictional-lab/run/descriptor.json",
                    ),
                    ("TALKQTE_DEV_LAB_PROVIDER", "codex"),
                    ("TALKQTE_DEV_LAB_MODEL", "gpt-6.1-sol"),
                    ("TALKQTE_DEV_LAB_EFFORT", "medium"),
                ]);
            }
            if case.starts_with("api-") {
                variables.extend([
                    ("TALKQTE_DEV_CUE_BACKEND", "lab-api"),
                    (
                        "TALKQTE_DEV_LAB_DESCRIPTOR",
                        "/fictional-lab/run/descriptor.json",
                    ),
                    ("TALKQTE_DEV_LAB_PROVIDER", "anthropic-api"),
                    ("TALKQTE_DEV_LAB_MODEL", "claude-opus-5-5"),
                    ("TALKQTE_DEV_LAB_EFFORT", "low"),
                    ("TALKQTE_DEV_LAB_SPEND_CAP_MICRO_USD", "250000"),
                ]);
            }
            match case {
                "api-history" | "subscription-history" | "orphan-history" => {
                    variables.push(("TALKQTE_DEV_LAB_CONTEXT", "bounded-history"))
                }
                "api-empty-context" | "orphan-empty" => {
                    variables.push(("TALKQTE_DEV_LAB_CONTEXT", ""))
                }
                "api-invalid-context" | "orphan-unknown" => {
                    variables.push(("TALKQTE_DEV_LAB_CONTEXT", "unknown"))
                }
                _ => {}
            }
            let result =
                crate::test_isolation::run("lab_clock_tests::selector_child", &variables, &without);
            assert!(result.left.is_empty(), "constructor wrote a file");
        }
        use std::os::unix::ffi::OsStringExt;
        let invalid = std::ffi::OsString::from_vec(vec![0xff]);
        for case in ["orphan-nonunicode", "api-nonunicode"] {
            let mut variables = vec![
                ("TALKQTE_TEST_SELECTOR_CASE", std::ffi::OsStr::new(case)),
                ("TALKQTE_DEV_LAB_CONTEXT", invalid.as_os_str()),
            ];
            if case == "api-nonunicode" {
                variables.extend([
                    ("TALKQTE_DEV_CUE_BACKEND", std::ffi::OsStr::new("lab-api")),
                    (
                        "TALKQTE_DEV_LAB_DESCRIPTOR",
                        std::ffi::OsStr::new("/fictional-lab/run/descriptor.json"),
                    ),
                    (
                        "TALKQTE_DEV_LAB_PROVIDER",
                        std::ffi::OsStr::new("anthropic-api"),
                    ),
                    (
                        "TALKQTE_DEV_LAB_MODEL",
                        std::ffi::OsStr::new("claude-opus-5-5"),
                    ),
                    ("TALKQTE_DEV_LAB_EFFORT", std::ffi::OsStr::new("low")),
                    (
                        "TALKQTE_DEV_LAB_SPEND_CAP_MICRO_USD",
                        std::ffi::OsStr::new("250000"),
                    ),
                ]);
            }
            let result = crate::test_isolation::run_os(
                "lab_clock_tests::selector_child",
                &variables,
                &without,
            );
            assert!(result.left.is_empty(), "constructor wrote a file");
        }
    }

    #[test]
    #[ignore = "run in an isolated process with frozen fictional settings"]
    fn selector_child() {
        lab_evaluator::initialize_from_environment();
        let case = std::env::var("TALKQTE_TEST_SELECTOR_CASE").unwrap();
        let mut engine = live_engine(&engine::SessionSources::microphone());
        engine.start().unwrap();
        let snapshot = engine.processing_snapshot(engine::CaptureState::Off, 0);
        match case.as_str() {
            "absent" => {
                assert!(!lab_evaluator::selected());
                #[cfg(feature = "claude-cli")]
                assert_eq!(snapshot.processor.unwrap().id, "claude-cli");
                #[cfg(not(feature = "claude-cli"))]
                assert!(snapshot.processor.is_none());
            }
            "malformed" => {
                assert!(lab_evaluator::selected());
                assert_eq!(snapshot.processor.unwrap().id, "lab-subscription");
                assert_eq!(
                    engine.evaluation_status(),
                    Some(engine::EvaluationStatus::Unavailable(
                        engine::EvaluationIssue::LabUnavailable
                    ))
                );
            }
            "valid" => {
                assert!(lab_evaluator::selected());
                let processor = snapshot.processor.unwrap();
                assert_eq!(processor.id, "lab-subscription");
                assert_eq!(processor.model, "gpt-6.1-sol");
                assert_eq!(snapshot.issue, None);
            }
            "api-fresh" | "api-history" => {
                let processor = snapshot.processor.unwrap();
                assert_eq!(processor.id, "lab-api");
                assert_eq!(
                    processor.data_policy.contains("24 segments"),
                    case == "api-history"
                );
                assert_eq!(snapshot.issue, None);
            }
            "api-empty-context"
            | "api-invalid-context"
            | "subscription-history"
            | "orphan-history"
            | "orphan-empty"
            | "orphan-unknown"
            | "orphan-nonunicode"
            | "api-nonunicode" => {
                assert!(lab_evaluator::selected());
                assert_eq!(
                    engine.evaluation_status(),
                    Some(engine::EvaluationStatus::Unavailable(
                        engine::EvaluationIssue::LabUnavailable
                    ))
                );
                assert!(engine
                    .review_processing(engine::ConversationScope::RecentAndNewSpeech, &[])
                    .is_err());
            }
            _ => panic!("unknown fictional selector case"),
        }
        assert!(!engine.has_processing_permission());
        assert!(!snapshot.sending);
    }
}

#[cfg(test)]
mod test_isolation;

#[cfg(test)]
mod carry_over_tests {
    use super::*;

    #[test]
    fn a_replacement_engine_continues_the_revision_count() {
        let mut previous = Engine::fictional();
        previous.start().unwrap();
        previous.advance(5_200);
        previous.pause().unwrap();
        previous.resume().unwrap();
        previous.end();
        let before = previous.state.revision;
        assert!(before >= 4, "the first session published several snapshots");
        let next = carry_over(&previous, Engine::live());
        assert!(next.state.revision > before);
        let again = carry_over(&next, Engine::default());
        assert!(again.state.revision > next.state.revision);
    }

    #[test]
    fn resetting_ended_session_returns_ready_home_preserving_settings_and_refusing_live() {
        let mut runtime = Runtime::default();
        runtime.engine.set_sensitivity(engine::Sensitivity::Quiet);
        runtime.engine.set_user_name(Some("Jordan".into())).unwrap();

        let ticket = runtime.begin_live_start().unwrap();
        let (ticket, ()) = ticket.load(|| Ok(())).unwrap();
        let session = runtime.install_live_start(&ticket).unwrap();
        drop(ticket);
        runtime
            .engine
            .update_notes("Fictional notes for ended meeting.".into())
            .unwrap();
        runtime
            .engine
            .set_focus(vec!["confirm the garden delivery window".into()])
            .unwrap();
        runtime.engine.advance(1_000);
        runtime
            .engine
            .ingest(
                session,
                engine::Segment {
                    end_ms: None,
                    id: "l1".into(),
                    at_ms: 1_000,
                    speaker: "You".into(),
                    speaker_id: None,
                    text: "Fictional status update.".into(),
                },
            )
            .unwrap();

        // Active live sessions cannot be reset away accidentally.
        assert_eq!(
            runtime.reset_to_notebook_home().err().as_deref(),
            Some("Stop the live session before returning to Notebook home.")
        );

        let _ = runtime.take_live_for_stop();
        assert!(runtime.engine.finish_live_stop(session));
        runtime.free_copy = Some(WorkingCopy {
            notes: "Free draft before prepared meeting.".into(),
            focus: vec!["free topic two words".into()],
            session_mode: cue_evaluator::SessionMode::Interview,
        });
        let ended_revision = runtime.engine.state.revision;
        let ended_session = runtime.engine.history_session();

        let copy = runtime.reset_to_notebook_home().unwrap();
        assert!(!runtime.engine.state.live);
        assert_eq!(runtime.engine.state.status, engine::Status::Ready);
        assert!(runtime.engine.state.transcript.is_empty());
        assert!(runtime.engine.state.revision > ended_revision);
        assert!(runtime.engine.history_session() > ended_session);
        assert_eq!(runtime.engine.state.sensitivity, engine::Sensitivity::Quiet);
        assert_eq!(runtime.engine.state.user_name.as_deref(), Some("Jordan"));
        assert_eq!(copy.notes, "Free draft before prepared meeting.");
        assert_eq!(copy.focus, vec!["free topic two words".to_string()]);
        assert_eq!(copy.session_mode, cue_evaluator::SessionMode::Interview);

        // A session without free_copy clears notes, focus, and session mode when returning home.
        let ticket = runtime.begin_live_start().unwrap();
        let (ticket, ()) = ticket.load(|| Ok(())).unwrap();
        let next_session = runtime.install_live_start(&ticket).unwrap();
        drop(ticket);
        runtime
            .engine
            .update_notes("Notes inside second meeting.".into())
            .unwrap();
        let _ = runtime.take_live_for_stop();
        assert!(runtime.engine.finish_live_stop(next_session));
        let clean = runtime.reset_to_notebook_home().unwrap();
        assert_eq!(clean.notes, "");
        assert!(clean.focus.is_empty());
        assert_eq!(clean.session_mode, cue_evaluator::SessionMode::Meeting);
    }
}

#[cfg(test)]
mod export_tests {
    use super::*;

    #[test]
    fn export_waits_for_stop_and_omits_the_transcript_of_an_unkept_session() {
        let mut runtime = Runtime::default();
        runtime
            .engine
            .update_notes("A fictional notebook line.".into())
            .unwrap();
        let reviewed = runtime.prepare_export().unwrap();
        assert!(reviewed.contains("A fictional notebook line."));
        assert_eq!(runtime.export.as_deref(), Some(reviewed.as_str()));

        // Starting a live session forgets the earlier preview, so the save
        // dialog has nothing to write while the microphone is in use.
        let ticket = runtime.begin_live_start().unwrap();
        let (ticket, ()) = ticket.load(|| Ok(())).unwrap(); // No model or device.
        let session = runtime.install_live_start(&ticket).unwrap();
        assert!(runtime.export.is_none());
        runtime.engine.advance(1_000);
        runtime
            .engine
            .ingest(
                session,
                engine::Segment {
                    end_ms: None,
                    id: "l1".into(),
                    at_ms: 1_000,
                    speaker: "Speaker".into(),
                    speaker_id: None,
                    text: "The greenhouse keys are in the blue tin.".into(),
                },
            )
            .unwrap();
        // The notebook still shows the line while export is unavailable.
        assert_eq!(runtime.engine.state.transcript.len(), 1);
        assert_eq!(
            runtime.prepare_export().unwrap_err(),
            "End the live session before exporting."
        );
        assert!(runtime.export.is_none());

        // While the session is stopping it is still running: still refused.
        runtime.engine.begin_live_stop();
        assert!(runtime.prepare_export().is_err());
        assert!(runtime.export.is_none());

        // This session was not kept. After Stop its preview includes only notes.
        runtime.engine.end();
        assert_eq!(runtime.engine.state.transcript.len(), 1);
        let after = runtime.prepare_export().unwrap();
        assert_eq!(after, "# TalkQTE notes\n\nA fictional notebook line.\n");
        assert!(!after.contains("blue tin"));
        assert_eq!(runtime.export.as_deref(), Some(after.as_str()));
    }

    #[test]
    fn a_live_session_is_open_from_its_start_until_it_ends() {
        let mut runtime = Runtime::default();
        assert!(!runtime.live_session_open());
        let ticket = runtime.begin_live_start().unwrap();
        assert!(runtime.live_session_open(), "while starting");
        drop(ticket);
        assert!(!runtime.live_session_open(), "a cancelled start");
        let ticket = runtime.begin_live_start().unwrap();
        let (ticket, ()) = ticket.load(|| Ok(())).unwrap();
        runtime.install_live_start(&ticket).unwrap();
        assert!(runtime.live_session_open(), "while running");
    }

    #[test]
    fn keeping_the_meeting_is_chosen_per_session_and_only_reviewed_text_is_saved() {
        // A plain live engine: phrase rules raise the cue in every build.
        let mut runtime = Runtime {
            engine: Engine::live(),
            ..Runtime::default()
        };
        runtime
            .engine
            .update_notes("Fictional notes beside the call.".into())
            .unwrap();
        runtime.engine.set_user_name(Some("Jordan".into())).unwrap();
        runtime.engine.start().unwrap();
        let session = runtime.engine.session();
        assert!(!runtime.engine.state.keep_meeting);
        runtime.engine.advance(65_000);
        runtime
            .engine
            .ingest(
                session,
                engine::Segment {
                    end_ms: None,
                    id: "l1".into(),
                    at_ms: 65_000,
                    speaker: "Speaker".into(),
                    speaker_id: None,
                    text: "Can someone take the fictional\ndraft soon?".into(),
                },
            )
            .unwrap();
        // The phrase rules raise a cue from that line.
        let cue = runtime.engine.state.cue.clone().expect("a cue is shown");
        // Choosing during the session still saves nothing while it runs.
        runtime.engine.set_keep_meeting(true);
        assert!(runtime.prepare_export().is_err());
        runtime.engine.end();
        let kept = runtime.prepare_export().unwrap();
        assert!(kept.starts_with("# TalkQTE notes\n\nFictional notes beside the call.\n"));
        assert!(kept.contains(&format!(
            "## Cues shown\n\n- 01:05 · {}: {}",
            cue.kind, cue.question
        )));
        assert!(kept.contains("## Transcript\n\n"));
        assert!(kept.contains("- 01:05 Can someone take the fictional draft soon?\n"));
        // Never the name, speaker labels or anything else.
        assert!(!kept.contains("Jordan") && !kept.contains("Speaker"));
        assert_eq!(runtime.export.as_deref(), Some(kept.as_str()));
        // Turning it off again leaves the notes only.
        runtime.engine.set_keep_meeting(false);
        assert_eq!(
            runtime.prepare_export().unwrap(),
            "# TalkQTE notes\n\nFictional notes beside the call.\n"
        );
        // The next session starts with the choice off and an empty record.
        runtime.engine.set_keep_meeting(true);
        runtime.engine.start().unwrap();
        assert!(!runtime.engine.state.keep_meeting);
        runtime.engine.set_keep_meeting(true);
        runtime.engine.end();
        let next = runtime.prepare_export().unwrap();
        assert!(next.contains("## Cues shown\n\nNone.\n"));
        assert!(next.contains("## Transcript\n\n"));
        assert!(!next.contains("draft soon"));
    }
}

#[cfg(test)]
mod processing_capture_tests {
    use super::*;

    #[test]
    fn capture_confirmation_comes_from_the_adapter_including_failed_cleanup() {
        use engine::CaptureState as C;
        use microphone::Status as M;
        assert_eq!(capture_state(None), C::Unknown);
        for (status, can_start, expected) in [
            (M::Off, true, C::Off),
            (M::Starting, false, C::Starting),
            (M::Listening, false, C::Running),
            (M::Stopping, false, C::Stopping),
            (M::Error, false, C::Stopping),
            (M::Error, true, C::Off),
        ] {
            assert_eq!(
                capture_state(Some(microphone::Snapshot {
                    status,
                    can_start,
                    ..microphone::Snapshot::default()
                })),
                expected
            );
        }
    }
}

#[cfg(test)]
mod session_clock_tests {
    use super::*;
    use std::time::Duration;

    /// A runtime replaying the engine's fictional test scenario.
    fn scripted() -> Runtime {
        Runtime {
            engine: Engine::fictional(),
            ..Runtime::default()
        }
    }

    #[test]
    fn frequent_syncs_preserve_elapsed_time_and_scripted_cue_timing() {
        let mut runtime = scripted();
        runtime.engine.start().unwrap();
        let origin = runtime.last_tick;
        let mut expected = Engine::fictional();
        expected.start().unwrap();
        // The same duration must have the same effect regardless of how often
        // commands, transcript delivery and the timer synchronize the clock.
        for tick in 1..=10_000 {
            runtime.sync_at(origin + Duration::from_micros(tick * 1_500));
        }
        expected.advance(15_000);
        assert_eq!(runtime.engine.state.elapsed_ms, 15_000);
        assert_eq!(
            runtime.engine.state.transcript.len(),
            expected.state.transcript.len()
        );
        assert_eq!(
            runtime.engine.state.cue.as_ref().map(|c| &c.id),
            expected.state.cue.as_ref().map(|c| &c.id)
        );
        assert_eq!(
            runtime.engine.state.cue.as_ref().unwrap().remaining_ms,
            11_000
        );
        runtime.sync_at(origin + Duration::from_millis(15_000));
        assert_eq!(runtime.engine.state.elapsed_ms, 15_000);
        runtime.sync_at(origin + Duration::from_millis(26_000));
        assert!(runtime.engine.state.cue.is_none());
    }

    #[test]
    fn pause_excludes_idle_time_but_keeps_the_same_sessions_fraction() {
        let mut runtime = scripted();
        let origin = runtime.last_tick;
        runtime.sync_at(origin + Duration::from_micros(10_750));
        runtime.engine.start().unwrap();
        runtime.sync_at(origin + Duration::from_micros(11_250));
        runtime.engine.pause().unwrap();
        runtime.sync_at(origin + Duration::from_micros(20_999_750));
        assert_eq!(runtime.engine.state.elapsed_ms, 0);
        runtime.engine.resume().unwrap();
        runtime.sync_at(origin + Duration::from_micros(21_000_250));
        assert_eq!(runtime.engine.state.elapsed_ms, 1);
    }

    #[test]
    fn replay_and_engine_replacement_do_not_inherit_a_fraction() {
        for replace in [false, true] {
            let mut runtime = scripted();
            let origin = runtime.last_tick;
            runtime.engine.start().unwrap();
            runtime.sync_at(origin + Duration::from_micros(900));
            runtime.engine.end();
            runtime.sync_at(origin + Duration::from_secs(10));
            if replace {
                runtime.engine = carry_over(&runtime.engine, Engine::live());
            }
            runtime.engine.start().unwrap();
            runtime.sync_at(origin + Duration::from_micros(10_000_500));
            assert_eq!(runtime.engine.state.elapsed_ms, 0);
            runtime.sync_at(origin + Duration::from_micros(10_001_000));
            assert_eq!(runtime.engine.state.elapsed_ms, 1);
        }
    }

    #[test]
    fn pausing_live_cues_does_not_pause_the_session_clock() {
        let mut runtime = Runtime {
            engine: Engine::live(),
            ..Runtime::default()
        };
        let origin = runtime.last_tick;
        runtime.engine.start().unwrap();
        runtime.sync_at(origin + Duration::from_micros(500));
        runtime.engine.set_live_cues_paused(true).unwrap();
        runtime.sync_at(origin + Duration::from_micros(1_000));
        assert_eq!(runtime.engine.state.elapsed_ms, 1);
        runtime.engine.set_live_cues_paused(false).unwrap();
        runtime.sync_at(origin + Duration::from_micros(1_500));
        runtime.sync_at(origin + Duration::from_micros(2_000));
        assert_eq!(runtime.engine.state.elapsed_ms, 2);
    }
}

#[cfg(test)]
mod live_readiness_diagnostics_tests {
    use super::*;
    use transcription::cloud::{Provider as SttProvider, ReadinessFailure};

    #[cfg(feature = "claude-cli")]
    #[test]
    fn cli_cue_readiness_does_not_query_personal_key_metadata() {
        assert_eq!(
            cue_connection_for(llm_provider::cue_provider(), &|| panic!(
                "personal metadata queried"
            )),
            Ok(())
        );
    }

    #[test]
    fn a_live_status_checks_metadata_once_and_next_operation_observes_external_changes() {
        use provider_keys::{Secret, SecretStore, StoreError};
        use std::sync::{
            atomic::{AtomicBool, AtomicUsize, Ordering},
            Arc,
        };
        struct MetadataOnly {
            present: Arc<AtomicBool>,
            scans: Arc<AtomicUsize>,
        }
        impl SecretStore for MetadataOnly {
            fn contains(&self, _: &str) -> Result<bool, StoreError> {
                self.scans.fetch_add(1, Ordering::SeqCst);
                Ok(self.present.load(Ordering::SeqCst))
            }
            fn get(&self, _: &str) -> Result<Option<Secret>, StoreError> {
                panic!("readiness must not retrieve secrets")
            }
            fn set(&self, _: &str, _: &Secret) -> Result<(), StoreError> {
                panic!("readiness must not write")
            }
            fn delete(&self, _: &str) -> Result<(), StoreError> {
                panic!("readiness must not delete")
            }
        }
        struct NoProbe;
        impl provider_keys::Probe for NoProbe {
            fn check(&self, _: provider_keys::Provider, _: &Secret) -> provider_keys::ProbeResult {
                panic!("readiness must not contact providers")
            }
        }
        let present = Arc::new(AtomicBool::new(true));
        let scans = Arc::new(AtomicUsize::new(0));
        let keys = provider_keys::Keys::new(
            Box::new(MetadataOnly {
                present: present.clone(),
                scans: scans.clone(),
            }),
            Box::new(NoProbe),
        );
        let ready = live_status_with(&keys, true);
        assert!(ready.available);
        // Start names what it hears beside where it sends it, in the review's
        // words: the system audio too where the platform captures it.
        assert_eq!(
            ready.audio_sources.as_deref(),
            ready.transcription.map(|_| if cfg!(windows) {
                "your microphone and Windows system audio (all apps except TalkQTE)"
            } else if cfg!(target_os = "macos") {
                "your microphone and macOS system audio (all apps except TalkQTE)"
            } else {
                "your microphone"
            })
        );
        // A Windows older than version 2004, or a macOS without the process
        // tap, hears the microphone only, and Start never claims more.
        let older = live_status_with(&keys, false);
        assert_eq!(
            older.audio_sources.as_deref(),
            older.transcription.map(|_| "your microphone")
        );
        assert_eq!(start_sources(false).heard(), "your microphone");
        assert_eq!(scans.load(Ordering::SeqCst), 10);
        // A later operation must see an external removal, without a secret cache.
        present.store(false, Ordering::SeqCst);
        let missing = live_status_with_keys(&keys);
        assert!(!missing.available);
        assert!(missing.transcription.is_none());
        assert!(missing.audio_sources.is_none());
        assert_eq!(missing.cue_provider.is_some(), cfg!(feature = "claude-cli"));
        assert_eq!(scans.load(Ordering::SeqCst), 15);
        present.store(true, Ordering::SeqCst);
        for provider in [
            provider_keys::Provider::Anthropic,
            provider_keys::Provider::OpenAi,
            provider_keys::Provider::Gemini,
        ] {
            keys.mark_rejected(&keys.revision_for_test(provider));
        }
        assert_eq!(
            live_status_with_keys(&keys).available,
            cfg!(feature = "claude-cli")
        );
        assert_eq!(scans.load(Ordering::SeqCst), 20);
    }

    #[test]
    fn readiness_preserves_short_circuit_order_and_public_refusals() {
        assert_eq!(
            classify_live_availability(
                Err(LiveUnavailable::Build),
                || true,
                || panic!("metadata read"),
                SttProvider::Deepgram,
            ),
            Err(LiveUnavailable::Build)
        );
        assert_eq!(
            classify_live_availability(
                Err(LiveUnavailable::Build),
                || false,
                || panic!("metadata read"),
                SttProvider::Deepgram,
            ),
            Err(LiveUnavailable::BothKeysMissing(SttProvider::Deepgram))
        );
        assert_eq!(
            classify_live_availability(
                Err(LiveUnavailable::Build),
                || false,
                || panic!("metadata read"),
                SttProvider::ElevenLabs,
            ),
            Err(LiveUnavailable::BothKeysMissing(SttProvider::ElevenLabs))
        );
        assert_eq!(
            classify_live_availability(
                Err(LiveUnavailable::CueKeyRejected),
                || panic!("selection read"),
                || panic!("metadata read"),
                SttProvider::Deepgram,
            ),
            Err(LiveUnavailable::CueKeyRejected)
        );
        assert_eq!(
            classify_live_availability(
                Err(LiveUnavailable::CueKeyUnreadable),
                || panic!("selection read"),
                || panic!("metadata read"),
                SttProvider::Deepgram,
            ),
            Err(LiveUnavailable::CueKeyUnreadable)
        );
        assert_eq!(
            classify_live_availability(
                Ok(()),
                || false,
                || panic!("metadata read"),
                SttProvider::Deepgram,
            ),
            Err(LiveUnavailable::Selection(SttProvider::Deepgram))
        );
        assert_eq!(
            classify_live_availability(
                Ok(()),
                || false,
                || panic!("metadata read"),
                SttProvider::ElevenLabs,
            ),
            Err(LiveUnavailable::Selection(SttProvider::ElevenLabs))
        );
        for (ready, expected) in [
            (
                Err(ReadinessFailure::Settings),
                Err(LiveUnavailable::Settings),
            ),
            (
                Err(ReadinessFailure::TokenMetadata),
                Err(LiveUnavailable::TokenMetadata),
            ),
            (
                Err(ReadinessFailure::NoKey),
                Err(LiveUnavailable::Selection(SttProvider::Deepgram)),
            ),
            (
                Err(ReadinessFailure::KeyRejected),
                Err(LiveUnavailable::KeyRejected(SttProvider::Deepgram)),
            ),
            (
                Err(ReadinessFailure::KeyUnreadable),
                Err(LiveUnavailable::KeyUnreadable(SttProvider::Deepgram)),
            ),
            (Ok(()), Ok(())),
        ] {
            assert_eq!(
                classify_live_availability(Ok(()), || true, || ready, SttProvider::Deepgram),
                expected
            );
        }
        assert_eq!(
            LiveUnavailable::Build.message(),
            "Add your Anthropic API key in Settings to start a live session."
        );
        assert_eq!(
            LiveUnavailable::BothKeysMissing(SttProvider::Deepgram).message(),
            "Add your Deepgram (transcription) and Anthropic (cues) API keys in Settings to start a live session."
        );
        assert_eq!(
            LiveUnavailable::BothKeysMissing(SttProvider::Deepgram)
                .message_for(llm_provider::CueProvider::OpenAi),
            "Add your Deepgram (transcription) and OpenAI (cues) API keys in Settings to start a live session."
        );
        assert_eq!(
            LiveUnavailable::BothKeysMissing(SttProvider::Deepgram)
                .message_for(llm_provider::CueProvider::Gemini),
            "Add your Deepgram (transcription) and Gemini (cues) API keys in Settings to start a live session."
        );
        assert_eq!(
            LiveUnavailable::BothKeysMissing(SttProvider::ElevenLabs)
                .message_for(llm_provider::CueProvider::Anthropic),
            "Add your ElevenLabs (transcription) and Anthropic (cues) API keys in Settings to start a live session."
        );
        assert_eq!(
            LiveUnavailable::BothKeysMissing(SttProvider::ElevenLabs)
                .message_for(llm_provider::CueProvider::OpenAi),
            "Add your ElevenLabs (transcription) and OpenAI (cues) API keys in Settings to start a live session."
        );
        assert_eq!(
            LiveUnavailable::BothKeysMissing(SttProvider::ElevenLabs)
                .message_for(llm_provider::CueProvider::Gemini),
            "Add your ElevenLabs (transcription) and Gemini (cues) API keys in Settings to start a live session."
        );
        assert_eq!(
            LiveUnavailable::CueKeyRejected.message(),
            "Anthropic rejected your API key. Replace it in Settings to start a live session."
        );
        assert_eq!(
            LiveUnavailable::Selection(SttProvider::Deepgram).message(),
            "Add your Deepgram API key in Settings to start a live session."
        );
        assert_eq!(
            LiveUnavailable::Selection(SttProvider::ElevenLabs).message(),
            "Add your ElevenLabs API key in Settings to start a live session."
        );
        assert_eq!(
            LiveUnavailable::KeyRejected(SttProvider::Deepgram).message(),
            "Deepgram rejected your API key. Replace it in Settings to start a live session."
        );
        assert_eq!(
            LiveUnavailable::KeyRejected(SttProvider::ElevenLabs).message(),
            "ElevenLabs rejected your API key. Replace it in Settings to start a live session."
        );
        assert_eq!(
            LiveUnavailable::Settings.message(),
            "The cloud transcription settings are not usable."
        );
        assert_eq!(
            LiveUnavailable::TokenMetadata.message(),
            LiveUnavailable::Settings.message()
        );
    }

    #[test]
    fn live_status_names_both_missing_selected_providers_and_prioritizes_rejected_or_unreadable() {
        use llm_provider::CueProvider;
        use provider_keys::{Provider as KeyProvider, Secret, SecretStore, StoreError};
        use std::collections::HashMap;
        use std::sync::{Arc, Mutex};

        #[derive(Clone, Copy)]
        enum Entry {
            Missing,
            Present,
            Unreadable,
        }

        struct MapStore(Arc<Mutex<HashMap<&'static str, Entry>>>);
        impl SecretStore for MapStore {
            fn contains(&self, account: &str) -> Result<bool, StoreError> {
                match self
                    .0
                    .lock()
                    .unwrap()
                    .get(account)
                    .copied()
                    .unwrap_or(Entry::Missing)
                {
                    Entry::Missing => Ok(false),
                    Entry::Present => Ok(true),
                    Entry::Unreadable => Err(StoreError::Unavailable),
                }
            }
            fn get(&self, _: &str) -> Result<Option<Secret>, StoreError> {
                panic!("readiness must not retrieve secrets")
            }
            fn set(&self, _: &str, _: &Secret) -> Result<(), StoreError> {
                panic!("readiness must not write")
            }
            fn delete(&self, _: &str) -> Result<(), StoreError> {
                panic!("readiness must not delete")
            }
        }
        struct NoProbe;
        impl provider_keys::Probe for NoProbe {
            fn check(&self, _: KeyProvider, _: &Secret) -> provider_keys::ProbeResult {
                panic!("readiness must not contact providers")
            }
        }

        let make_keys = |entries: &[(&'static str, Entry)]| {
            let map: HashMap<&'static str, Entry> = entries.iter().copied().collect();
            provider_keys::Keys::new(
                Box::new(MapStore(Arc::new(Mutex::new(map)))),
                Box::new(NoProbe),
            )
        };

        // Both missing: default Deepgram + Anthropic, plus alternate selected pairs.
        if !cfg!(feature = "claude-cli") {
            let empty = make_keys(&[]);
            for (stt, cue, expected) in [
                (
                    SttProvider::Deepgram,
                    CueProvider::Anthropic,
                    "Add your Deepgram (transcription) and Anthropic (cues) API keys in Settings to start a live session.",
                ),
                (
                    SttProvider::ElevenLabs,
                    CueProvider::OpenAi,
                    "Add your ElevenLabs (transcription) and OpenAI (cues) API keys in Settings to start a live session.",
                ),
                (
                    SttProvider::ElevenLabs,
                    CueProvider::Gemini,
                    "Add your ElevenLabs (transcription) and Gemini (cues) API keys in Settings to start a live session.",
                ),
            ] {
                let status = live_status_with_providers(&empty, true, stt, cue);
                assert!(!status.available);
                assert_eq!(status.reason, Some(expected));
            }

            // Only one missing: names only the remaining missing selected provider.
            let only_stt = make_keys(&[(KeyProvider::Deepgram.account(), Entry::Present)]);
            let status = live_status_with_providers(
                &only_stt,
                true,
                SttProvider::Deepgram,
                CueProvider::Anthropic,
            );
            assert!(!status.available);
            assert_eq!(
                status.reason,
                Some("Add your Anthropic API key in Settings to start a live session.")
            );

            let only_cue = make_keys(&[(KeyProvider::OpenAi.account(), Entry::Present)]);
            let status = live_status_with_providers(
                &only_cue,
                true,
                SttProvider::ElevenLabs,
                CueProvider::OpenAi,
            );
            assert!(!status.available);
            assert_eq!(
                status.reason,
                Some("Add your ElevenLabs API key in Settings to start a live session.")
            );

            // Rejected cue key keeps its specific message even when transcription key is missing.
            let cue_rejected = make_keys(&[(KeyProvider::Anthropic.account(), Entry::Present)]);
            cue_rejected.mark_rejected(&cue_rejected.revision_for_test(KeyProvider::Anthropic));
            let status = live_status_with_providers(
                &cue_rejected,
                true,
                SttProvider::Deepgram,
                CueProvider::Anthropic,
            );
            assert!(!status.available);
            assert_eq!(
                status.reason,
                Some("Anthropic rejected your API key. Replace it in Settings to start a live session.")
            );

            // Unreadable cue key keeps its specific message even when transcription key is missing.
            let cue_unreadable =
                make_keys(&[(KeyProvider::Anthropic.account(), Entry::Unreadable)]);
            let status = live_status_with_providers(
                &cue_unreadable,
                true,
                SttProvider::Deepgram,
                CueProvider::Anthropic,
            );
            assert!(!status.available);
            assert_eq!(
                status.reason,
                Some(concat!(
                    "Your Anthropic key could not be read from ",
                    crate::platform::key_store!(),
                    ". Check it in Settings."
                ))
            );

            // Unreadable transcription key keeps its specific message when cue key is set.
            let stt_unreadable = make_keys(&[
                (KeyProvider::Anthropic.account(), Entry::Present),
                (KeyProvider::Deepgram.account(), Entry::Unreadable),
            ]);
            let status = live_status_with_providers(
                &stt_unreadable,
                true,
                SttProvider::Deepgram,
                CueProvider::Anthropic,
            );
            assert!(!status.available);
            assert_eq!(
                status.reason,
                Some(concat!(
                    "Your Deepgram key could not be read from ",
                    crate::platform::key_store!(),
                    ". Check it in Settings."
                ))
            );

            // Rejected transcription key keeps its specific message when cue key is set.
            let stt_rejected = make_keys(&[
                (KeyProvider::OpenAi.account(), Entry::Present),
                (KeyProvider::ElevenLabs.account(), Entry::Present),
            ]);
            stt_rejected.mark_rejected(&stt_rejected.revision_for_test(KeyProvider::ElevenLabs));
            let status = live_status_with_providers(
                &stt_rejected,
                true,
                SttProvider::ElevenLabs,
                CueProvider::OpenAi,
            );
            assert!(!status.available);
            assert_eq!(
                status.reason,
                Some("ElevenLabs rejected your API key. Replace it in Settings to start a live session.")
            );
        }
    }
}

#[cfg(test)]
mod context_file_path_tests {
    use super::*;

    #[cfg(target_os = "macos")]
    #[test]
    fn native_path_invoke_uses_generated_acl_and_real_command_main_only() {
        use tauri::Manager;
        // Use the actual generated application manifest/capabilities, not an
        // empty mock ACL or a test-granted permission. Only the window runtime
        // is substituted; this invokes the real command through Tauri IPC.
        let mut context = application_context();
        context.config_mut().app.windows.clear();
        let app = tauri::test::mock_builder()
            .manage(AppState(Mutex::new(Runtime::default())))
            .invoke_handler(tauri::generate_handler![read_context_file_path])
            .build(context)
            .unwrap();
        let main = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
            .build()
            .unwrap();
        let cue = tauri::WebviewWindowBuilder::new(&app, "cue", Default::default())
            .build()
            .unwrap();
        let invoke =
            |window: &tauri::WebviewWindow<tauri::test::MockRuntime>, path: &str, url: &str| {
                tauri::test::get_ipc_response(
                    window,
                    tauri::webview::InvokeRequest {
                        cmd: "read_context_file_path".into(),
                        callback: tauri::ipc::CallbackFn(0),
                        error: tauri::ipc::CallbackFn(1),
                        url: url.parse().unwrap(),
                        body: tauri::ipc::InvokeBody::Json(serde_json::json!({"path":path})),
                        headers: Default::default(),
                        invoke_key: tauri::test::INVOKE_KEY.into(),
                    },
                )
            };
        let local = "http://127.0.0.1:1420";
        let rejected = invoke(&main, "relative.md", local).unwrap_err();
        assert!(
            rejected.as_str().unwrap().contains("full local file path"),
            "{rejected}"
        );
        let path = std::env::temp_dir().join(format!("talkqte-path-ipc-{}.md", std::process::id()));
        std::fs::write(
            &path,
            "---\ntitle: Fictional IPC plan\ndate: 2026-10-20\n---\nFictional whole note.",
        )
        .unwrap();
        let response = invoke(&main, path.to_str().unwrap(), local)
            .unwrap()
            .deserialize::<serde_json::Value>()
            .unwrap();
        assert_eq!(response["notes"].as_array().unwrap().len(), 1);
        assert_eq!(response["notes"][0]["title"], "Fictional IPC plan");
        assert!(app
            .state::<AppState>()
            .0
            .lock()
            .unwrap()
            .context
            .items()
            .is_empty());
        assert!(app
            .state::<AppState>()
            .0
            .lock()
            .unwrap()
            .pending_import
            .is_some());
        for (window, url) in [(&cue, local), (&main, "https://example.invalid/")] {
            let denied = invoke(window, path.to_str().unwrap(), url).unwrap_err();
            assert!(denied.as_str().unwrap().contains("not allowed"), "{denied}");
        }
        // Both denied invocations leave the earlier user preview intact.
        assert!(app
            .state::<AppState>()
            .0
            .lock()
            .unwrap()
            .pending_import
            .is_some());
        assert!(app
            .state::<AppState>()
            .0
            .lock()
            .unwrap()
            .context
            .items()
            .is_empty());
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn explicit_file_read_lists_without_import_and_canceled_or_replaced_reads_cannot_win() {
        let state = AppState(Mutex::new(Runtime::default()));
        let path =
            std::env::temp_dir().join(format!("talkqte-path-fallback-{}.md", std::process::id()));
        std::fs::write(
            &path,
            "---\ntitle: Fictional plan\ndate: 2026-10-20\n---\nReview the fictional plan.",
        )
        .unwrap();
        let initial = begin_file_pick(&state).unwrap();
        let listed =
            tauri::async_runtime::block_on(read_context_file(&state, initial, path.clone()))
                .unwrap();
        assert_eq!(listed.notes.len(), 1);
        assert_eq!(listed.notes[0].title, "Fictional plan");
        assert!(state.0.lock().unwrap().context.items().is_empty());
        let first = begin_file_pick(&state).unwrap();
        let second = begin_file_pick(&state).unwrap();
        let read = || {
            notes_file::FileSource::read(
                &notes_file::explicit_path(path.to_str().unwrap()).unwrap(),
            )
            .unwrap()
        };
        let mut runtime = state.0.lock().unwrap();
        assert!(finish_file_pick(&mut runtime, &first, read()).is_err());
        assert!(runtime.pending_import.is_none());
        finish_file_pick(&mut runtime, &second, read()).unwrap();
        assert!(runtime.pending_import.is_some());
        assert!(runtime.context.items().is_empty());
        // Cancel uses this same invalidation before any delayed read can install.
        runtime.pending_file_pick = None;
        assert!(finish_file_pick(&mut runtime, &second, read()).is_err());
        assert!(runtime.context.items().is_empty());
        drop(runtime);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn batch_read_returns_per_file_results_without_importing_and_rejects_stale_selection() {
        let state = AppState(Mutex::new(Runtime::default()));
        let root = std::env::temp_dir().join(format!(
            "talkqte-fictional-batch-command-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("reference.md");
        std::fs::write(&path, "# Fictional reference\nUse a fixed journey.").unwrap();
        let paths = vec![path, root.join("missing.md")];
        let stale = begin_file_pick(&state).unwrap();
        let latest = begin_file_pick(&state).unwrap();
        assert!(
            tauri::async_runtime::block_on(read_context_files(&state, stale, paths.clone()))
                .is_err()
        );
        assert!(state.0.lock().unwrap().pending_import.is_none());
        let result =
            tauri::async_runtime::block_on(read_context_files(&state, latest, paths.clone()))
                .unwrap();
        assert_eq!(result.notes.len(), 1);
        assert!(result.notes[0].source_date.is_empty());
        assert_eq!(result.files.len(), 2);
        assert!(result.files[1].error.is_some());
        assert!(state.0.lock().unwrap().context.items().is_empty());
        let canceled = begin_file_pick(&state).unwrap();
        state.0.lock().unwrap().pending_file_pick = None;
        assert!(
            tauri::async_runtime::block_on(read_context_files(&state, canceled, paths)).is_err()
        );
        assert!(state.0.lock().unwrap().pending_import.is_none());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn explicit_file_pipeline_refuses_missing_wrong_format_oversize_and_invalid_text_without_import(
    ) {
        let state = AppState(Mutex::new(Runtime::default()));
        let root =
            std::env::temp_dir().join(format!("talkqte-path-refusals-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        for (name, bytes) in [
            ("unsupported.pdf", b"fictional".to_vec()),
            ("invalid.txt", vec![0xff]),
            (
                "large.txt",
                vec![b'x'; (notes_file::MAX_FILE_BYTES + 1) as usize],
            ),
        ] {
            let path = root.join(name);
            std::fs::write(&path, bytes).unwrap();
            let ticket = begin_file_pick(&state).unwrap();
            assert!(
                tauri::async_runtime::block_on(read_context_file(&state, ticket, path)).is_err()
            );
            assert!(state.0.lock().unwrap().pending_import.is_none());
            assert!(state.0.lock().unwrap().context.items().is_empty());
        }
        let ticket = begin_file_pick(&state).unwrap();
        assert!(tauri::async_runtime::block_on(read_context_file(
            &state,
            ticket,
            root.join("missing.md")
        ))
        .is_err());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn explicit_file_path_rejects_expansion_urls_controls_and_unbounded_arguments() {
        for value in [
            "",
            "relative.md",
            "~/notes.md",
            "file:///notes.md",
            "https://example.test/notes.md",
            "//host/notes.md",
            r"\\host\notes.md",
            "/notes\n.md",
            "/notes\0.md",
            "/tmp/notes/../secret.md",
            "/tmp/..",
        ] {
            assert!(notes_file::explicit_path(value).is_err(), "{value:?}");
        }
        assert!(notes_file::explicit_path(&format!("/{}", "a".repeat(4096))).is_err());
        let absolute = std::env::temp_dir().join("fictional notes.md");
        assert_eq!(
            notes_file::explicit_path(absolute.to_str().unwrap()).unwrap(),
            absolute
        );
    }

    #[test]
    fn local_path_fallback_preview_and_import_stay_in_memory_and_excluded_from_exports_and_history()
    {
        let root = std::env::temp_dir().join(format!(
            "talkqte-fictional-p3-fallback-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let history_dir = root.join("history");
        let notes_dir = root.join("private-allotment-dir");
        std::fs::create_dir_all(&notes_dir).unwrap();

        // Seed an unrelated fictional saved meeting to verify preview/import never mutates history.
        let history = meeting_history::Store::open(Some(history_dir.clone()), false);
        let mut seed_engine = engine::Engine::live();
        seed_engine.start().unwrap();
        seed_engine
            .update_notes("Existing saved meeting line.".into())
            .unwrap();
        seed_engine.end();
        let saved = history
            .keep(
                "Fictional existing meeting",
                seed_engine.keepable_meeting(false).unwrap(),
            )
            .unwrap();
        let saved_before = history.open_meeting(&saved.id).unwrap();

        let state = AppState(Mutex::new(Runtime::default()));
        {
            let mut runtime = state.0.lock().unwrap();
            runtime.engine = engine::Engine::live();
            runtime
                .engine
                .update_notes("Own notebook line about seed packets.".into())
                .unwrap();
            runtime.engine.start().unwrap();
            runtime.engine.advance(2_000);
        }

        // Preview via the explicit local-path fallback: basename only, hashed ID, nothing imported.
        let md_path = notes_dir.join("orchard-handover.md");
        std::fs::write(
            &md_path,
            "---\ntitle: Orchard padlock handover\ndate: '2026-10-21'\n---\nPriya keeps the fictional brass key in the potting shed.\n",
        )
        .unwrap();
        let validated = notes_file::explicit_path(md_path.to_str().unwrap()).unwrap();
        let ticket = begin_file_pick(&state).unwrap();
        let picked =
            tauri::async_runtime::block_on(read_context_file(&state, ticket, validated)).unwrap();
        assert_eq!(picked.file_name, "orchard-handover.md");
        assert!(!picked.file_name.contains("private-allotment-dir"));
        assert_eq!(picked.notes.len(), 1);
        assert!(picked.notes[0].source_id.starts_with("file-"));
        assert!(!picked.notes[0].source_id.contains("private-allotment-dir"));
        assert!(state.0.lock().unwrap().context.items().is_empty());
        assert_eq!(history.list(None).meetings.len(), 1);
        assert_eq!(history.open_meeting(&saved.id).unwrap(), saved_before);

        // Import the single selected note through the pending import attempt.
        let selected_id = picked.notes[0].source_id.clone();
        let fetched = {
            let mut runtime = state.0.lock().unwrap();
            let mut attempt = runtime.pending_import.as_mut().unwrap().start().unwrap();
            attempt
                .fetch_with_dates(std::slice::from_ref(&selected_id), &Default::default())
                .unwrap()
        };
        {
            let mut runtime = state.0.lock().unwrap();
            runtime.pending_import = None;
            let (outcome, _) = runtime.merge_imported_notes(
                context::Provider::File,
                std::slice::from_ref(&selected_id),
                fetched,
            );
            assert_eq!(outcome.added, 1);
            let session = runtime.engine.session();
            runtime
                .engine
                .ingest(
                    session,
                    engine::Segment {
                        end_ms: None,
                        id: "seg-1".into(),
                        at_ms: 1_000,
                        speaker: "Speaker".into(),
                        speaker_id: None,
                        text: "Let's check the orchard padlock handover today.".into(),
                    },
                )
                .unwrap();
            // Even when a note reminder is raised, imported note text stays out of exports and kept meetings.
            runtime.engine.end();
            runtime.engine.set_keep_meeting(true);
            let notes_only = runtime.engine.markdown();
            let with_selection = runtime.engine.markdown_with_selection(None);
            let kept = runtime.engine.keepable_meeting(true).unwrap();
            let kept_json = serde_json::to_string(&kept).unwrap();
            for secret in [
                "brass key",
                "potting shed",
                "private-allotment-dir",
                "orchard-handover.md",
                selected_id.as_str(),
            ] {
                assert!(!notes_only.contains(secret), "notes export leaked {secret}");
                assert!(
                    !with_selection.contains(secret),
                    "full export leaked {secret}"
                );
                assert!(!kept_json.contains(secret), "kept meeting leaked {secret}");
            }
            assert!(runtime
                .remove_imported_note(context::Provider::File, &selected_id)
                .is_some());
            assert!(runtime.context.items().is_empty());
        }

        // Pre-existing saved meeting on disk is completely unchanged.
        assert_eq!(history.list(None).meetings.len(), 1);
        assert_eq!(history.open_meeting(&saved.id).unwrap(), saved_before);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn single_file_batch_uses_basename_and_multi_file_batch_stays_in_memory_and_out_of_exports() {
        let root = std::env::temp_dir().join(format!(
            "talkqte-fictional-batch-privacy-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let notes_dir = root.join("private-boathouse-dir");
        std::fs::create_dir_all(&notes_dir).unwrap();

        let state = AppState(Mutex::new(Runtime::default()));
        let single_path = notes_dir.join("single-note.md");
        std::fs::write(&single_path, "# Single note\nFictional boat paint list.").unwrap();

        // Single-file native batch pick uses the basename rather than "1 files".
        let first_ticket = begin_file_pick(&state).unwrap();
        let second_ticket = begin_file_pick(&state).unwrap();
        clear_file_pick(&state, &first_ticket);
        assert!(state.0.lock().unwrap().pending_file_pick.is_some());
        let single = tauri::async_runtime::block_on(read_context_files(
            &state,
            second_ticket,
            vec![single_path.clone()],
        ))
        .unwrap();
        assert_eq!(single.file_name, "single-note.md");
        assert!(!single.file_name.contains("private-boathouse-dir"));

        // Multi-file batch with 2 valid files and 1 invalid file.
        let second_path = notes_dir.join("dated-rota.txt");
        std::fs::write(
            &second_path,
            "Date: 2026-11-06\nFictional lantern schedule.",
        )
        .unwrap();
        let invalid_path = notes_dir.join("ignored.pdf");
        std::fs::write(&invalid_path, b"SECRET_PDF_CONTENT").unwrap();

        let batch_ticket = begin_file_pick(&state).unwrap();
        let batch = tauri::async_runtime::block_on(read_context_files(
            &state,
            batch_ticket,
            vec![single_path, second_path, invalid_path],
        ))
        .unwrap();
        assert_eq!(batch.file_name, "3 files");
        assert_eq!(batch.notes.len(), 2);
        assert_eq!(batch.files.len(), 3);
        let refusal = batch.files[2].error.as_deref().unwrap();
        assert!(!refusal.contains("private-boathouse-dir"));
        assert!(!refusal.contains("SECRET_PDF_CONTENT"));

        // Import both valid notes with an optional date for the undated Markdown file.
        let ids: Vec<String> = batch.notes.iter().map(|n| n.source_id.clone()).collect();
        let dates = std::collections::HashMap::from([(ids[0].clone(), "2026-11-05".to_string())]);
        let fetched = {
            let mut runtime = state.0.lock().unwrap();
            let mut attempt = runtime.pending_import.as_mut().unwrap().start().unwrap();
            attempt.fetch_with_dates(&ids, &dates).unwrap()
        };
        {
            let mut runtime = state.0.lock().unwrap();
            runtime.pending_import = None;
            runtime.engine = engine::Engine::live();
            runtime
                .engine
                .update_notes("Own fictional notebook line.".into())
                .unwrap();
            runtime.engine.start().unwrap();
            let (outcome, _) = runtime.merge_imported_notes(context::Provider::File, &ids, fetched);
            assert_eq!(outcome.added, 2);
            assert_eq!(runtime.context.items().len(), 2);
            assert_eq!(runtime.context.items()[0].source_date, "2026-11-05");
            assert_eq!(runtime.context.items()[1].source_date, "2026-11-06");

            runtime.engine.end();
            runtime.engine.set_keep_meeting(true);
            let notes_only = runtime.engine.markdown();
            let with_selection = runtime.engine.markdown_with_selection(None);
            let kept = runtime.engine.keepable_meeting(true).unwrap();
            let kept_json = serde_json::to_string(&kept).unwrap();
            for secret in [
                "boat paint list",
                "lantern schedule",
                "private-boathouse-dir",
                "single-note.md",
                "dated-rota.txt",
                ids[0].as_str(),
                ids[1].as_str(),
            ] {
                assert!(!notes_only.contains(secret), "notes export leaked {secret}");
                assert!(
                    !with_selection.contains(secret),
                    "full export leaked {secret}"
                );
                assert!(!kept_json.contains(secret), "kept meeting leaked {secret}");
            }
        }
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[cfg(all(test, target_os = "macos"))]
mod dictation_ipc_tests {
    use super::*;

    #[test]
    fn dictation_ipc_is_restricted_to_main_and_refuses_while_live_or_mic_is_active() {
        use tauri::Manager;
        let mut context = application_context();
        context.config_mut().app.windows.clear();
        let app = tauri::test::mock_builder()
            .manage(AppState(Mutex::new(Runtime::default())))
            .manage(microphone::Controller::default())
            .manage(dictation::Controller::default())
            .invoke_handler(tauri::generate_handler![
                dictation::note_dictation_snapshot,
                dictation::start_note_dictation,
                dictation::stop_note_dictation,
            ])
            .build(context)
            .unwrap();
        let main = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
            .build()
            .unwrap();
        let cue = tauri::WebviewWindowBuilder::new(&app, "cue", Default::default())
            .build()
            .unwrap();
        let invoke = |window: &tauri::WebviewWindow<tauri::test::MockRuntime>,
                      cmd: &str,
                      body: serde_json::Value,
                      url: &str| {
            tauri::test::get_ipc_response(
                window,
                tauri::webview::InvokeRequest {
                    cmd: cmd.into(),
                    callback: tauri::ipc::CallbackFn(0),
                    error: tauri::ipc::CallbackFn(1),
                    url: url.parse().unwrap(),
                    body: tauri::ipc::InvokeBody::Json(body),
                    headers: Default::default(),
                    invoke_key: tauri::test::INVOKE_KEY.into(),
                },
            )
        };
        let local = "http://127.0.0.1:1420";

        let snap: dictation::Snapshot = invoke(
            &main,
            "note_dictation_snapshot",
            serde_json::json!({}),
            local,
        )
        .unwrap()
        .deserialize()
        .unwrap();
        assert_eq!(snap.status, dictation::Status::Off);
        assert!(snap.can_start);

        // Companion window and untrusted origins cannot call dictation commands.
        for (window, url) in [(&cue, local), (&main, "https://example.invalid/")] {
            for (cmd, body) in [
                ("note_dictation_snapshot", serde_json::json!({})),
                (
                    "start_note_dictation",
                    serde_json::json!({ "target": "notes" }),
                ),
                ("stop_note_dictation", serde_json::json!({})),
            ] {
                let denied = invoke(window, cmd, body, url).unwrap_err();
                assert!(
                    denied.as_str().unwrap().contains("not allowed"),
                    "{cmd}: {denied}"
                );
            }
        }

        // Invalid target rejected.
        assert!(invoke(
            &main,
            "start_note_dictation",
            serde_json::json!({ "target": "other" }),
            local
        )
        .is_err());

        // Live session active refuses start_note_dictation before touching keys/mic.
        {
            let state = app.state::<AppState>();
            let mut runtime = state.0.lock().unwrap();
            runtime.engine = Engine::live();
            runtime.engine.start().unwrap();
        }
        let err = invoke(
            &main,
            "start_note_dictation",
            serde_json::json!({ "target": "notes" }),
            local,
        )
        .unwrap_err();
        assert_eq!(
            err.as_str().unwrap(),
            "Stop the live session before dictating."
        );
    }
}

#[cfg(all(test, target_os = "macos"))]
mod update_ipc_tests {
    use super::*;

    #[test]
    fn updater_commands_are_restricted_to_main_and_defer_when_busy_or_unconfigured() {
        use tauri::Manager;
        let mut context = application_context();
        context.config_mut().app.windows.clear();
        let (store, _) = settings::Store::open(None, false);
        let app = tauri::test::mock_builder()
            .plugin(tauri_plugin_process::init())
            .plugin(tauri_plugin_updater::Builder::new().build())
            .manage(AppState(Mutex::new(Runtime::default())))
            .manage(microphone::Controller::default())
            .manage(dictation::Controller::default())
            .manage(store)
            .manage(update_commands::Controller::new(
                "0.1.0".into(),
                false,
                false,
            ))
            .invoke_handler(tauri::generate_handler![
                update_commands::update_status,
                update_commands::set_check_for_updates_at_launch,
                update_commands::check_for_updates,
                update_commands::download_and_install_update,
            ])
            .build(context)
            .unwrap();
        let main = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
            .build()
            .unwrap();
        let cue = tauri::WebviewWindowBuilder::new(&app, "cue", Default::default())
            .build()
            .unwrap();
        let invoke = |window: &tauri::WebviewWindow<tauri::test::MockRuntime>,
                      cmd: &str,
                      body: serde_json::Value,
                      url: &str| {
            tauri::test::get_ipc_response(
                window,
                tauri::webview::InvokeRequest {
                    cmd: cmd.into(),
                    callback: tauri::ipc::CallbackFn(0),
                    error: tauri::ipc::CallbackFn(1),
                    url: url.parse().unwrap(),
                    body: tauri::ipc::InvokeBody::Json(body),
                    headers: Default::default(),
                    invoke_key: tauri::test::INVOKE_KEY.into(),
                },
            )
        };
        let local = "http://127.0.0.1:1420";

        // Main window reads unconfigured status safely without panic or network call.
        let status: serde_json::Value =
            invoke(&main, "update_status", serde_json::json!({}), local)
                .unwrap()
                .deserialize()
                .unwrap();
        assert_eq!(status["currentVersion"], "0.1.0");
        assert_eq!(status["configured"], false);
        assert_eq!(status["checkAtLaunch"], true);
        assert_eq!(status["phase"], "idle");

        // Unconfigured build reports clean error without touching network.
        let err = invoke(&main, "check_for_updates", serde_json::json!({}), local).unwrap_err();
        assert_eq!(err.as_str().unwrap(), updates::NOT_CONFIGURED_MESSAGE);
        let err = invoke(
            &main,
            "download_and_install_update",
            serde_json::json!({}),
            local,
        )
        .unwrap_err();
        assert_eq!(err.as_str().unwrap(), updates::NOT_CONFIGURED_MESSAGE);

        // Toggle check_for_updates_at_launch persists to settings store.
        let updated: serde_json::Value = invoke(
            &main,
            "set_check_for_updates_at_launch",
            serde_json::json!({ "enabled": false }),
            local,
        )
        .unwrap()
        .deserialize()
        .unwrap();
        assert_eq!(updated["checkAtLaunch"], false);
        assert!(
            !app.state::<settings::Store>()
                .saved()
                .check_for_updates_at_launch
        );

        // Companion window and untrusted origins are denied by capability boundaries.
        for (window, url) in [(&cue, local), (&main, "https://example.invalid/")] {
            for (cmd, body) in [
                ("update_status", serde_json::json!({})),
                (
                    "set_check_for_updates_at_launch",
                    serde_json::json!({ "enabled": true }),
                ),
                ("check_for_updates", serde_json::json!({})),
                ("download_and_install_update", serde_json::json!({})),
            ] {
                let denied = invoke(window, cmd, body, url).unwrap_err();
                assert!(
                    denied.as_str().unwrap().contains("not allowed"),
                    "{cmd}: {denied}"
                );
            }
        }
    }

    #[test]
    fn configured_updater_refuses_checks_and_installs_during_live_session_and_lab_runs() {
        use tauri::Manager;
        let mut context = application_context();
        context.config_mut().app.windows.clear();
        let (store, _) = settings::Store::open(None, false);
        let app = tauri::test::mock_builder()
            .manage(AppState(Mutex::new(Runtime::default())))
            .manage(microphone::Controller::default())
            .manage(dictation::Controller::default())
            .manage(store)
            .manage(update_commands::Controller::new(
                "0.1.0".into(),
                true,
                false,
            ))
            .invoke_handler(tauri::generate_handler![
                update_commands::update_status,
                update_commands::check_for_updates,
                update_commands::download_and_install_update,
            ])
            .build(context)
            .unwrap();
        let main = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
            .build()
            .unwrap();
        let invoke = |cmd: &str| {
            tauri::test::get_ipc_response(
                &main,
                tauri::webview::InvokeRequest {
                    cmd: cmd.into(),
                    callback: tauri::ipc::CallbackFn(0),
                    error: tauri::ipc::CallbackFn(1),
                    url: "http://127.0.0.1:1420".parse().unwrap(),
                    body: tauri::ipc::InvokeBody::Json(serde_json::json!({})),
                    headers: Default::default(),
                    invoke_key: tauri::test::INVOKE_KEY.into(),
                },
            )
        };

        {
            let state = app.state::<AppState>();
            let mut runtime = state.0.lock().unwrap();
            runtime.engine = Engine::live();
            runtime.engine.start().unwrap();
        }
        let status: serde_json::Value = invoke("update_status").unwrap().deserialize().unwrap();
        assert_eq!(status["hold"], "liveSession");
        assert_eq!(status["available"], serde_json::Value::Null);

        for cmd in ["check_for_updates", "download_and_install_update"] {
            let err = invoke(cmd).unwrap_err();
            assert_eq!(
                err.as_str().unwrap(),
                "Update paused until this session ends."
            );
        }

        // Paused live session still holds updates and refuses checks/installs.
        {
            let state = app.state::<AppState>();
            let mut runtime = state.0.lock().unwrap();
            runtime.engine.state.status = engine::Status::Paused;
        }
        let paused_status: serde_json::Value =
            invoke("update_status").unwrap().deserialize().unwrap();
        assert_eq!(paused_status["hold"], "liveSession");
        assert_eq!(paused_status["available"], serde_json::Value::Null);
        for cmd in ["check_for_updates", "download_and_install_update"] {
            let err = invoke(cmd).unwrap_err();
            assert_eq!(
                err.as_str().unwrap(),
                "Update paused until this session ends."
            );
        }

        // Active local recording still holds updates even if the session has ended.
        {
            let state = app.state::<AppState>();
            let mut runtime = state.0.lock().unwrap();
            runtime.engine.state.status = engine::Status::Ended;
            runtime.engine.set_recording(Some(engine::RecordingState {
                on: true,
                captured: true,
                stopped: None,
            }));
        }
        let rec_status: serde_json::Value = invoke("update_status").unwrap().deserialize().unwrap();
        assert_eq!(rec_status["hold"], "liveSession");
        assert_eq!(rec_status["available"], serde_json::Value::Null);
        for cmd in ["check_for_updates", "download_and_install_update"] {
            let err = invoke(cmd).unwrap_err();
            assert_eq!(
                err.as_str().unwrap(),
                "Update paused until this session ends."
            );
        }

        // Lab run refuses checks, installs, and preference writes.
        let mut lab_context = application_context();
        lab_context.config_mut().app.windows.clear();
        let (lab_store, _) = settings::Store::open(None, true);
        let lab_app = tauri::test::mock_builder()
            .manage(AppState(Mutex::new(Runtime::default())))
            .manage(microphone::Controller::default())
            .manage(dictation::Controller::default())
            .manage(lab_store)
            .manage(update_commands::Controller::new("0.1.0".into(), true, true))
            .invoke_handler(tauri::generate_handler![
                update_commands::update_status,
                update_commands::set_check_for_updates_at_launch,
                update_commands::check_for_updates,
                update_commands::download_and_install_update,
            ])
            .build(lab_context)
            .unwrap();
        let lab_main = tauri::WebviewWindowBuilder::new(&lab_app, "main", Default::default())
            .build()
            .unwrap();
        let lab_invoke = |cmd: &str, body: serde_json::Value| {
            tauri::test::get_ipc_response(
                &lab_main,
                tauri::webview::InvokeRequest {
                    cmd: cmd.into(),
                    callback: tauri::ipc::CallbackFn(0),
                    error: tauri::ipc::CallbackFn(1),
                    url: "http://127.0.0.1:1420".parse().unwrap(),
                    body: tauri::ipc::InvokeBody::Json(body),
                    headers: Default::default(),
                    invoke_key: tauri::test::INVOKE_KEY.into(),
                },
            )
        };
        let lab_status: serde_json::Value = lab_invoke("update_status", serde_json::json!({}))
            .unwrap()
            .deserialize()
            .unwrap();
        assert_eq!(lab_status["labRun"], true);
        assert_eq!(lab_status["checkAtLaunch"], false);
        assert_eq!(
            lab_invoke("check_for_updates", serde_json::json!({}))
                .unwrap_err()
                .as_str()
                .unwrap(),
            "Lab runs do not check for updates."
        );
        assert_eq!(
            lab_invoke("download_and_install_update", serde_json::json!({}))
                .unwrap_err()
                .as_str()
                .unwrap(),
            "Lab runs do not install updates."
        );
        assert_eq!(
            lab_invoke(
                "set_check_for_updates_at_launch",
                serde_json::json!({ "enabled": true })
            )
            .unwrap_err()
            .as_str()
            .unwrap(),
            "Lab runs do not save update settings."
        );
    }
}

#[cfg(test)]
mod session_key_tests {
    use super::{session_key_failure, session_key_providers};
    use crate::provider_keys::{KeyError, Provider};

    #[test]
    fn a_session_reads_each_stored_key_it_will_use_once() {
        let all_set = |_| true;
        assert_eq!(
            session_key_providers(
                Some(Provider::Deepgram),
                Provider::Anthropic,
                Provider::Anthropic,
                all_set,
            ),
            [Provider::Deepgram, Provider::Anthropic]
        );
        assert_eq!(
            session_key_providers(
                Some(Provider::ElevenLabs),
                Provider::OpenAi,
                Provider::Gemini,
                all_set,
            ),
            [Provider::ElevenLabs, Provider::OpenAi, Provider::Gemini]
        );
        // A development token file replaces the transcription key, and an
        // unset optional notes key is not read.
        assert_eq!(
            session_key_providers(None, Provider::Anthropic, Provider::OpenAi, |p| {
                p != Provider::OpenAi
            }),
            [Provider::Anthropic]
        );
    }

    #[test]
    fn a_key_that_cannot_be_read_names_the_provider_and_what_to_do() {
        let refused = session_key_failure(Provider::Deepgram, KeyError::Store);
        assert!(refused.starts_with(concat!(
            "TalkQTE could not read your Deepgram key from ",
            crate::platform::key_store!()
        )));
        #[cfg(target_os = "macos")]
        {
            assert!(refused
                .starts_with("TalkQTE could not read your Deepgram key from your Mac's Keychain"));
            assert!(refused.contains("choose Always Allow"));
        }
        #[cfg(windows)]
        assert!(
            refused.ends_with("Check the key in Settings → Providers & keys, then start again.")
        );
        #[cfg(not(target_os = "macos"))]
        assert!(!refused.contains("Keychain") && !refused.contains("macOS"));
        assert!(refused.contains("nothing was captured"));
        assert_eq!(
            session_key_failure(Provider::Anthropic, KeyError::NotSet(Provider::Anthropic)),
            "Add your Anthropic key in Settings → Providers & keys, then start again. Nothing was captured."
        );
    }
}

#[cfg(test)]
mod prepared_meeting_lifecycle_tests {
    use super::*;
    use crate::cue_evaluator::SessionMode;

    fn prepare(runtime: &mut Runtime, key: &str) {
        runtime
            .apply_selected_prepared(
                key.into(),
                (1_796_000_000, 1_796_003_600),
                format!("Fictional {key}"),
                prepared_meetings::Entry::default(),
                true,
            )
            .unwrap();
    }

    #[test]
    fn preparing_does_not_wait_for_attendees_and_a_late_answer_stays_out_of_other_meetings() {
        use speaker_name_suggestions::attendees::{clean_name, email_domain, Attendee, Roster};
        use std::sync::mpsc;

        let app = tauri::test::mock_builder()
            .manage(AppState(Mutex::new(Runtime::default())))
            .build(tauri::test::mock_context(tauri::test::noop_assets()))
            .unwrap();
        let state = app.state::<AppState>();
        for meanwhile in ["nothing", "another meeting", "a start"] {
            *state.0.lock().unwrap() = Runtime::default();
            prepare(&mut state.0.lock().unwrap(), "garden");
            let (answer, answered) = mpsc::channel::<()>();
            // Returns while the calendar has not answered.
            let read = read_prepared_attendees(
                app.handle(),
                "garden".into(),
                move || {
                    answered.recv_timeout(Duration::from_secs(5)).unwrap();
                    Some(Roster::classify(
                        Some("northwind.example"),
                        vec![Attendee {
                            name: clean_name("Ada Park"),
                            domain: email_domain("ada.park@northwind.example"),
                            is_self: false,
                        }],
                    ))
                },
                |_| true,
            );
            match meanwhile {
                "another meeting" => prepare(&mut state.0.lock().unwrap(), "orchard"),
                "a start" => {
                    let mut runtime = state.0.lock().unwrap();
                    let ticket = runtime.begin_live_start().unwrap();
                    runtime.install_live_start(&ticket).unwrap();
                    runtime.prepared = None;
                }
                _ => {}
            }
            answer.send(()).unwrap();
            tauri::async_runtime::block_on(read).unwrap();
            let runtime = state.0.lock().unwrap();
            assert_eq!(
                runtime.prepared_attendees.is_some(),
                meanwhile == "nothing",
                "{meanwhile}"
            );
            assert!(!runtime.engine.holds_speaker_attendees(), "{meanwhile}");
        }
    }

    #[test]
    fn a_start_waits_for_prior_context_that_is_still_being_ranked() {
        let state = AppState(Mutex::new(Runtime::default()));
        let ranked = std::cell::Cell::new(0);
        for still_out in [true, false] {
            state.0.lock().unwrap().auto_context_asked += u64::from(still_out);
            tauri::async_runtime::block_on(finish_prior_context(&state, || async {
                let mut runtime = state.0.lock().unwrap();
                let asked = runtime.auto_context_asked;
                runtime.apply_ranked_prior_context(asked, None).unwrap();
                ranked.set(ranked.get() + 1);
            }));
            let runtime = state.0.lock().unwrap();
            assert_eq!(runtime.auto_context_done, runtime.auto_context_asked);
        }
        assert_eq!(ranked.get(), 1, "nothing is ranked again without need");
    }

    #[test]
    fn an_older_ranking_never_replaces_the_newer_one() {
        let mut runtime = Runtime {
            auto_context_asked: 2,
            ..Runtime::default()
        };
        assert!(runtime.apply_ranked_prior_context(1, None).is_none());
        assert_ne!(runtime.auto_context_done, 2, "a start still waits");
        assert!(runtime.apply_ranked_prior_context(2, None).is_some());
        assert_eq!(runtime.auto_context_done, 2);
    }

    #[test]
    fn switching_prepared_meetings_persists_and_restores_session_mode_with_free_copy() {
        let store = prepared_meetings::Store::open(None);
        let mut runtime = Runtime::default();
        let now = 1_796_000_000;

        // Scratch state before preparing any meeting.
        runtime.engine.update_notes("Scratch note.".into()).unwrap();
        runtime
            .engine
            .set_focus(vec!["Agree the launch plan for the newsletter".into()])
            .unwrap();
        runtime
            .engine
            .set_session_mode(SessionMode::Interview)
            .unwrap();

        let key_a = prepared_meetings::key("occ-a", now);
        let key_b = prepared_meetings::key("occ-b", now + 3_600);

        // Select Meeting A: saves scratch working copy and switches to defaults.
        let saved_a = store.get(&key_a, now).unwrap().unwrap_or_default();
        let copy_a = runtime
            .apply_selected_prepared(
                key_a.clone(),
                (now, now + 3_600),
                "Meeting A".into(),
                saved_a,
                true,
            )
            .unwrap();
        assert_eq!(copy_a.notes, "");
        assert!(copy_a.focus.is_empty());
        assert_eq!(copy_a.session_mode, SessionMode::Meeting);

        // Selecting alone leaves no saved entry or marker.
        assert_eq!(
            store.markers(std::slice::from_ref(&key_a), now).unwrap(),
            vec![prepared_meetings::Marker::default()]
        );

        // Set Session type -> Interview while Meeting A is prepared.
        runtime
            .engine
            .set_session_mode(SessionMode::Interview)
            .unwrap();
        let (k, entry) = runtime.prepared_entry_snapshot().unwrap();
        store.put(&k, entry, now).unwrap();
        assert_eq!(
            store.markers(&[key_a.clone(), key_b.clone()], now).unwrap(),
            vec![
                prepared_meetings::Marker {
                    notes: false,
                    focus: false,
                    session_mode: true,
                },
                prepared_meetings::Marker::default(),
            ]
        );

        // Switching to Meeting B restores Meeting default without losing A or scratch.
        let saved_b = store.get(&key_b, now).unwrap().unwrap_or_default();
        let copy_b = runtime
            .apply_selected_prepared(
                key_b.clone(),
                (now, now + 7_200),
                "Meeting B".into(),
                saved_b,
                true,
            )
            .unwrap();
        assert_eq!(copy_b.session_mode, SessionMode::Meeting);
        assert_eq!(copy_b.notes, "");

        // Switching back to Meeting A restores Interview.
        let saved_a = store.get(&key_a, now).unwrap().unwrap_or_default();
        let copy_a_again = runtime
            .apply_selected_prepared(
                key_a.clone(),
                (now, now + 3_600),
                "Meeting A".into(),
                saved_a,
                true,
            )
            .unwrap();
        assert_eq!(copy_a_again.session_mode, SessionMode::Interview);

        // Unselecting restores the original scratch working copy cleanly.
        let (restored, changed) = runtime.apply_unselect_prepared().unwrap();
        assert!(changed);
        assert_eq!(restored.notes, "Scratch note.");
        assert_eq!(
            restored.focus,
            vec!["Agree the launch plan for the newsletter"]
        );
        assert_eq!(restored.session_mode, SessionMode::Interview);

        // Reset scratch to Meeting, reselect Meeting A (Interview), start A, then start
        // a later non-prepared session: scratch Meeting is restored before capture starts.
        runtime
            .engine
            .set_session_mode(SessionMode::Meeting)
            .unwrap();
        let saved_a = store.get(&key_a, now).unwrap().unwrap_or_default();
        runtime
            .apply_selected_prepared(
                key_a.clone(),
                (now, now + 3_600),
                "Meeting A".into(),
                saved_a,
                true,
            )
            .unwrap();
        let ticket_a = runtime.begin_live_start().unwrap();
        runtime.install_live_start(&ticket_a).unwrap();
        let selected_a = runtime.prepared.take().unwrap();
        store.started(runtime.engine.history_session(), selected_a.key);
        assert_eq!(runtime.engine.state.session_mode, SessionMode::Interview);

        let _ = runtime.take_live_for_stop();
        runtime.engine.end();
        drop(ticket_a);

        // Next session without a prepared meeting restores scratch SessionMode::Meeting.
        let ticket_next = runtime.begin_live_start().unwrap();
        runtime.install_live_start(&ticket_next).unwrap();
        assert_eq!(runtime.engine.state.session_mode, SessionMode::Meeting);
        assert_eq!(runtime.engine.state.notes, "Scratch note.");
        assert_eq!(
            runtime.engine.state.focus,
            vec!["Agree the launch plan for the newsletter"]
        );
    }

    #[test]
    fn calendar_disconnect_clears_attendees_held_for_the_prepared_meeting_and_the_live_session() {
        use crate::speaker_name_suggestions::attendees::{
            clean_name, email_domain, Attendee, Roster,
        };
        let roster = || {
            Roster::classify(
                Some("northwind.example"),
                vec![
                    Attendee {
                        name: clean_name("Ada Park"),
                        domain: email_domain("ada.park@northwind.example"),
                        is_self: false,
                    },
                    Attendee {
                        name: clean_name("Cleo Ruiz"),
                        domain: email_domain("cleo.ruiz@contoso.example"),
                        is_self: false,
                    },
                ],
            )
        };
        let mut runtime = Runtime::default();
        let now = 1_796_000_000;
        let occ = r#"direct:["google","acct-fictional","primary","evt-privacy"]"#;
        let key = prepared_meetings::key(occ, now);
        runtime
            .apply_selected_prepared(
                key.clone(),
                (now, now + 3_600),
                "Fictional Design Review".into(),
                prepared_meetings::Entry::default(),
                true,
            )
            .unwrap();
        runtime.prepared_attendees = Some((key, roster()));
        runtime.engine.set_speaker_attendees(Some(roster()));
        assert!(runtime.engine.holds_speaker_attendees());

        // What `direct_calendar_disconnect` runs after the account goes.
        runtime.clear_attendee_data();
        assert!(runtime.prepared_attendees.is_none());
        assert!(!runtime.engine.holds_speaker_attendees());
        // The prepared meeting and its title are the person's notebook
        // content, not calendar data, and stay as they were.
        assert_eq!(
            runtime.engine.meeting_title(),
            Some("Fictional Design Review")
        );
        let state = serde_json::to_string(&runtime.engine.state).unwrap();
        for absent in [
            "Ada Park",
            "Cleo Ruiz",
            "northwind.example",
            "contoso.example",
        ] {
            assert!(!state.contains(absent), "the snapshot holds `{absent}`");
        }
    }

    /// The repeating-event fingerprint rides from selecting the prepared
    /// meeting to its save in memory only: `prepared-meetings.json` never
    /// holds it, another meeting or a continuation never inherits it, it is
    /// handed over once, and a new process (a crash before the save, then a
    /// recovery) has none.
    #[test]
    fn a_repeating_events_fingerprint_is_held_in_memory_from_select_to_save_and_never_written() {
        use crate::direct_calendar::{Provider, SeriesFingerprint};
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "talkqte-prepared-series-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let file = dir.join("prepared-meetings.json");
        let store = prepared_meetings::Store::open(Some(file.clone()));
        let now = prepared_meetings::now_s();
        let plan = SeriesFingerprint::of(
            Provider::Google,
            "acct-fictional",
            "primary",
            "evt-plan-fictional-repeating",
        );
        let select =
            |runtime: &mut Runtime, occurrence: &str, series: Option<&SeriesFingerprint>| {
                let key = prepared_meetings::key(occurrence, now);
                runtime
                    .apply_selected_prepared(
                        key.clone(),
                        (now, now + 3_600),
                        "Thursday planning".into(),
                        prepared_meetings::Entry::default(),
                        true,
                    )
                    .unwrap();
                if let Some(series) = series {
                    runtime.set_prepared_series(&key, series.clone());
                }
                key
            };
        let start = |runtime: &mut Runtime| {
            let ticket = runtime.begin_live_start().unwrap();
            runtime.install_live_start(&ticket).unwrap();
            runtime.prepared_started(Some(&store));
            let session = runtime.engine.history_session();
            let _ = runtime.take_live_for_stop();
            runtime.engine.end();
            session
        };

        let mut runtime = Runtime::default();
        let key = select(&mut runtime, "occ-1", Some(&plan));
        // Notes saved for the meeting: the file holds them and no fingerprint.
        runtime
            .engine
            .update_notes("Fictional agenda.".into())
            .unwrap();
        let (snap_key, snap_entry) = runtime.prepared_entry_snapshot().unwrap();
        store.put(&snap_key, snap_entry, now).unwrap();
        // A late answer for a meeting that is no longer the one prepared is dropped.
        runtime.set_prepared_series("some-other-key", plan.clone());
        assert_eq!(runtime.prepared.as_ref().unwrap().key, key);

        let session = start(&mut runtime);
        let on_disk = std::fs::read_to_string(&file).unwrap();
        assert!(on_disk.contains("Fictional agenda."));
        for secret in [plan.event(), plan.account(), "evt-plan-fictional-repeating"] {
            assert!(!on_disk.contains(secret));
        }
        // A crash before the save leaves nothing: the next launch reads the
        // same file and holds no fingerprint for a recovered meeting.
        let relaunched = prepared_meetings::Store::open(Some(file.clone()));
        assert_eq!(relaunched.take_series(session), None);
        // Only that session's save receives it, and only once.
        assert_eq!(store.take_series(session + 1), None);
        assert_eq!(store.take_series(session), Some(plan.clone()));
        assert_eq!(store.take_series(session), None);

        // A continuation updates the meeting it resumes. It is not another
        // saved occurrence, so its session carries nothing.
        let mut runtime = Runtime::default();
        select(&mut runtime, "occ-1", Some(&plan));
        let ticket = runtime.begin_live_start().unwrap();
        runtime.install_live_start(&ticket).unwrap();
        runtime
            .engine
            .state
            .transcript
            .push(crate::engine::Segment {
                end_ms: None,
                id: "t-first".into(),
                at_ms: 1_000,
                speaker: "Speaker".into(),
                speaker_id: None,
                text: "Fictional: the venue is booked.".into(),
            });
        runtime.engine.state.elapsed_ms = 30_000;
        let saved = runtime.engine.meeting_so_far(false).unwrap();
        let _ = runtime.take_live_for_stop();
        runtime.engine.end();
        let resumed = runtime
            .engine
            .resume_point(Some(("a".repeat(32), saved)), false)
            .unwrap();
        let mut runtime = Runtime::default();
        select(&mut runtime, "occ-1", Some(&plan));
        let ticket = runtime.begin_live_start().unwrap();
        runtime.install_live_start(&ticket).unwrap();
        runtime.engine.continue_meeting(resumed);
        assert!(runtime.engine.resumed_kept().is_some());
        runtime.prepared_started(Some(&store));
        assert_eq!(store.take_series(runtime.engine.history_session()), None);

        // Selecting another meeting replaces it: a one-off event carries none.
        let mut runtime = Runtime::default();
        select(&mut runtime, "occ-1", Some(&plan));
        select(&mut runtime, "one-off", None);
        let session = start(&mut runtime);
        assert_eq!(store.take_series(session), None);

        // The setting turned off, or that account disconnected, before Start
        // and after it. Another account's disconnect leaves it.
        let tag = plan.account().to_owned();
        for forget in [None, Some(tag.as_str())] {
            let mut runtime = Runtime::default();
            select(&mut runtime, "occ-1", Some(&plan));
            runtime.forget_prepared_series(Some("0123456789abcdef"));
            assert!(runtime.prepared.as_ref().unwrap().series.is_some());
            runtime.forget_prepared_series(forget);
            let session = start(&mut runtime);
            assert_eq!(store.take_series(session), None);

            let mut runtime = Runtime::default();
            select(&mut runtime, "occ-1", Some(&plan));
            let session = start(&mut runtime);
            store.forget_series(Some("0123456789abcdef"));
            store.forget_series(forget);
            assert_eq!(store.take_series(session), None);
        }

        // Delete all meetings and Reset settings clear the preparation.
        let mut runtime = Runtime::default();
        select(&mut runtime, "occ-1", Some(&plan));
        let session = start(&mut runtime);
        store.clear().unwrap();
        assert_eq!(store.take_series(session), None);

        // A crash between Start and the save: the next process holds nothing,
        // so a meeting kept from the recovery copy is never counted.
        let mut runtime = Runtime::default();
        select(&mut runtime, "occ-1", Some(&plan));
        let session = start(&mut runtime);
        let after_crash = prepared_meetings::Store::open(Some(file.clone()));
        assert_eq!(after_crash.take_series(session), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn prepared_attendees_stay_in_memory_never_write_to_prepared_meetings_json_and_clear_on_unselect(
    ) {
        use crate::speaker_name_suggestions::attendees::{
            clean_name, email_domain, Attendee, Roster,
        };
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "talkqte-prepared-attendee-privacy-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let file = dir.join("prepared-meetings.json");

        let store = prepared_meetings::Store::open(Some(file.clone()));
        let mut runtime = Runtime::default();
        let now = 1_796_000_000;
        let occ = r#"direct:["google","acct-fictional","primary","evt-privacy"]"#;
        let key = prepared_meetings::key(occ, now);

        runtime
            .apply_selected_prepared(
                key.clone(),
                (now, now + 3_600),
                "Fictional Design Review".into(),
                prepared_meetings::Entry::default(),
                true,
            )
            .unwrap();
        runtime
            .engine
            .update_notes("Fictional prep note.".into())
            .unwrap();
        runtime
            .engine
            .set_focus(vec!["Confirm rollout sequence".into()])
            .unwrap();
        runtime
            .engine
            .set_session_mode(SessionMode::Interview)
            .unwrap();

        // Populate in-memory attendee roster for this prepared meeting.
        let roster = Roster::classify(
            Some("northwind.example"),
            vec![
                Attendee {
                    name: clean_name("Ada Park"),
                    domain: email_domain("ada.park@northwind.example"),
                    is_self: false,
                },
                Attendee {
                    name: clean_name("Cleo Ruiz"),
                    domain: email_domain("cleo.ruiz@contoso.example"),
                    is_self: false,
                },
            ],
        );
        runtime.prepared_attendees = Some((key.clone(), roster));

        // Persist prepared entry snapshot to prepared-meetings.json.
        let (snap_key, snap_entry) = runtime.prepared_entry_snapshot().unwrap();
        store.put(&snap_key, snap_entry, now).unwrap();

        let disk_text = std::fs::read_to_string(&file).unwrap();
        assert!(disk_text.contains("Fictional prep note."));
        assert!(disk_text.contains("Confirm rollout sequence"));
        assert!(disk_text.contains("\"sessionMode\":\"interview\""));
        for forbidden in [
            "Ada Park",
            "Cleo Ruiz",
            "northwind.example",
            "contoso.example",
            "ada.park",
            "cleo.ruiz",
            "Fictional Design Review",
            "acct-fictional",
            "evt-privacy",
        ] {
            assert!(
                !disk_text.contains(forbidden),
                "prepared-meetings.json must never persist `{forbidden}`"
            );
        }

        // Unselecting clears in-memory attendees immediately.
        let (_, changed) = runtime.apply_unselect_prepared().unwrap();
        assert!(changed);
        assert!(runtime.prepared_attendees.is_none());

        // When allow_interview is false (e.g. lab mode), saved Interview degrades to Meeting.
        let saved = store.get(&key, now).unwrap().unwrap();
        let copy = runtime
            .apply_selected_prepared(
                key,
                (now, now + 3_600),
                "Fictional Design Review".into(),
                saved,
                false,
            )
            .unwrap();
        assert_eq!(copy.session_mode, SessionMode::Meeting);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn direct_calendar_disconnect_clears_attendees_side_offers_and_leaves_no_disk_or_cue_leak() {
        use crate::cue_evaluator::{Cancellation, Evaluator, Failure, Request, Worker};
        use crate::direct_calendar::{
            host::{Files, Host},
            oauth::{self, Registration, Response, Transport},
            tokens::{self, Tokens},
            Calendar, Error as CalError, Provider,
        };
        use crate::engine::{
            ConversationScope, LineOrigin, ProcessingLocation, ProcessorConfiguration,
            ProcessorDisclosure, Segment, SessionSources,
        };
        use crate::speaker_name_suggestions::attendees::{Roster, Side};
        use serde_json::{json, Value};
        use std::collections::{BTreeMap, VecDeque};
        use std::sync::{
            atomic::{AtomicBool, AtomicU64, Ordering},
            mpsc, Arc, Mutex,
        };
        use std::time::Duration;
        use zeroize::Zeroizing;

        #[derive(Default)]
        struct MemTokens(Mutex<BTreeMap<String, String>>);
        impl tokens::Store for Arc<MemTokens> {
            fn get(&self, id: &str) -> Result<Option<Zeroizing<String>>, CalError> {
                Ok(self.0.lock().unwrap().get(id).cloned().map(Zeroizing::new))
            }
            fn set(&self, id: &str, value: &str) -> Result<(), CalError> {
                self.0.lock().unwrap().insert(id.into(), value.into());
                Ok(())
            }
            fn delete(&self, id: &str) -> Result<(), CalError> {
                self.0.lock().unwrap().remove(id);
                Ok(())
            }
        }

        struct ScriptTransport {
            gets: Mutex<VecDeque<Value>>,
            on_revoke: Mutex<Option<Box<dyn FnMut() + Send>>>,
            revoke_seen: AtomicBool,
        }
        impl Transport for Arc<ScriptTransport> {
            fn get(&self, p: Provider, url: &str, _key: &str) -> Result<Response, CalError> {
                oauth::allowed_api(p, url)?;
                let body = self
                    .gets
                    .lock()
                    .unwrap()
                    .pop_front()
                    .ok_or(CalError::Network)?;
                Ok(Response {
                    status: 200,
                    body,
                    retry_after: None,
                })
            }
            fn get_in_timezone(
                &self,
                p: Provider,
                url: &str,
                key: &str,
                _zone: &str,
            ) -> Result<Response, CalError> {
                self.get(p, url, key)
            }
            fn post(
                &self,
                _p: Provider,
                url: &str,
                _pairs: &[(&str, &str)],
            ) -> Result<Response, CalError> {
                if url.ends_with("/revoke") {
                    self.revoke_seen.store(true, Ordering::SeqCst);
                    if let Some(hook) = self.on_revoke.lock().unwrap().as_mut() {
                        hook();
                    }
                    return Ok(Response {
                        status: 200,
                        body: Value::Null,
                        retry_after: None,
                    });
                }
                Err(CalError::Network)
            }
        }

        struct RecordingCue(mpsc::Sender<String>);
        impl Evaluator for RecordingCue {
            fn evaluate(
                &mut self,
                request: &Request,
                _c: &Cancellation,
            ) -> Result<String, Failure> {
                let _ = self.0.send(request.prompt_input()?);
                Ok(r#"{"action":"quiet"}"#.into())
            }
        }

        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!(
            "talkqte-cal-disconnect-e2e-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&root);
        let cal_dir = root.join("integrations").join("direct-calendars");
        let meetings_dir = root.join("meetings");
        let settings_path = root.join("settings.json");
        let prepared_path = root.join("prepared-meetings.json");

        let (settings_store, _) = settings::Store::open(Some(settings_path.clone()), false);
        settings_store.record(|s| s.speaker_sides_from_attendees = false);
        settings_store.record(|s| s.speaker_sides_from_attendees = true);
        let prepared_store = prepared_meetings::Store::open(Some(prepared_path.clone()));
        let history_store = meeting_history::Store::open(Some(meetings_dir.clone()), false);

        const PREPARE_AT: u64 = 1_795_910_400_000;
        let transport = Arc::new(ScriptTransport {
            gets: Mutex::new(VecDeque::from([
                json!({"items":[{"id":"fictional-calendar","summary":"Fictional planning","accessRole":"reader"}]}),
                json!({"items":[{"id":"evt-privacy-1","summary":"Fictional Quarterly Orchard Review","start":{"dateTime":"2026-11-29T10:00:00Z"},"end":{"dateTime":"2026-11-29T11:00:00Z"}}],"nextSyncToken":"t"}),
                json!({"id":"evt-privacy-1","attendees":[
                    {"email":"fictional.self@northwind.example","displayName":"Fictional Self","self":true},
                    {"email":"ada.park@northwind.example","displayName":"Ada Park"},
                    {"email":"cleo.ruiz@contoso.example","displayName":"Cleo Ruiz"}
                ]}),
            ])),
            on_revoke: Mutex::new(None),
            revoke_seen: AtomicBool::new(false),
        });
        let token_store = Arc::new(MemTokens::default());
        let reg = Registration::from_values(
            Provider::Google,
            Some("fictional-public-client"),
            Some("GOCSPX-fictional-secret-0000"),
        )
        .unwrap();
        let host = Host::new(
            Box::new(token_store.clone()),
            Box::new(Files(cal_dir.clone())),
            Box::new(transport.clone()),
            vec![reg],
        )
        .unwrap();

        let op = host.begin_connect(Provider::Google).unwrap();
        let tok = Tokens::parse(
            json!({"token_type":"Bearer","access_token":"fictional-access","refresh_token":"fictional-refresh","expires_in":3600}),
            None,
            PREPARE_AT,
        )
        .unwrap();
        host.finish_connect(
            &op,
            "fictional-sub",
            "fictional.self@northwind.example".into(),
            vec![Calendar {
                id: "fictional-calendar".into(),
                name: "Fictional planning".into(),
                selected: false,
            }],
            tok,
        )
        .unwrap();
        host.cancel_connect().unwrap();
        let account_id = host.status().unwrap().accounts[0].id.clone();
        host.select(&account_id, &["fictional-calendar".into()])
            .unwrap();
        host.sync(&account_id, PREPARE_AT).unwrap();

        let (own_domain, attendee_list) = host
            .attendees(
                &account_id,
                "fictional-calendar",
                "evt-privacy-1",
                PREPARE_AT,
            )
            .unwrap();
        let roster = Roster::classify(own_domain.as_deref(), attendee_list);

        let (cue_tx, cue_rx) = mpsc::channel();
        let worker = Worker::start(RecordingCue(cue_tx), Duration::from_secs(5)).unwrap();
        let processor = ProcessorConfiguration::new(
            "fictional".into(),
            1,
            "fixture-v1".into(),
            ProcessingLocation::OnDevice,
            "fictional-policy-v1".into(),
            ProcessorDisclosure::new(
                "Fictional worker".into(),
                "Fictional in-memory test only.".into(),
            )
            .unwrap(),
        )
        .unwrap();

        let runtime = Arc::new(Mutex::new(Runtime::default()));
        let occ = format!(
            r#"direct:["google","{}","fictional-calendar","evt-privacy-1"]"#,
            account_id
        );
        let key = prepared_meetings::key(&occ, 1_796_000_000);
        let session_id = {
            let mut rt = runtime.lock().unwrap();
            rt.apply_selected_prepared(
                key.clone(),
                (1_796_000_000, 1_796_003_600),
                "Fictional Quarterly Orchard Review".into(),
                prepared_meetings::Entry::default(),
                true,
            )
            .unwrap();
            rt.engine
                .update_notes("Own fictional notebook note.".into())
                .unwrap();
            let epoch = rt.attendee_clear_epoch();
            assert!(rt.install_prepared_attendees(key.clone(), roster.clone(), epoch, true));
            let (snap_key, snap_entry) = rt.prepared_entry_snapshot().unwrap();
            prepared_store
                .put(&snap_key, snap_entry, 1_796_000_000)
                .unwrap();

            rt.engine = Engine::live_with_evaluator(worker, processor);
            rt.engine
                .set_meeting_title(Some("Fictional Quarterly Orchard Review".into()));
            rt.engine
                .update_notes("Own fictional notebook note.".into())
                .unwrap();
            rt.engine.start().unwrap();
            rt.engine.set_speaker_attendees(Some(roster));
            rt.engine
                .set_sources(SessionSources::both(("Fictional Call", "fictional-call")));
            let review = rt
                .engine
                .review_processing(ConversationScope::NewSpeechOnly, &[])
                .unwrap();
            rt.engine.approve_processing(review).unwrap();
            rt.engine.advance(1_000);
            let live_session = rt.engine.session();
            let at_ms = rt.engine.state.elapsed_ms;
            rt.engine
                .ingest_from(
                    live_session,
                    LineOrigin::Application,
                    Segment {
                        end_ms: None,
                        id: "intro-ada".into(),
                        at_ms,
                        speaker: "Speaker".into(),
                        speaker_id: Some(1),
                        text: "My name is Ada.".into(),
                    },
                )
                .unwrap();
            let sid = rt.engine.state.session.clone();
            let proposals = rt.engine.speaker_name_proposals(&sid).unwrap();
            assert_eq!(proposals.len(), 1);
            assert_eq!(proposals[0].side, Some(Side::Ours));
            assert!(rt.engine.holds_speaker_attendees());
            assert!(rt.prepared_attendees.is_some());

            history_store
                .write_recovery(&meeting_history::Recovery {
                    title: rt.engine.meeting_title().map(str::to_string),
                    kept_id: None,
                    content: rt.engine.meeting_so_far(false).unwrap(),
                    recording: None,
                })
                .unwrap();
            sid
        };

        // Verify attendees and open side offers are ALREADY cleared before the
        // remote `/revoke` HTTP request completes.
        {
            let rt_check = runtime.clone();
            let sid_check = session_id.clone();
            *transport.on_revoke.lock().unwrap() = Some(Box::new(move || {
                let rt = rt_check.lock().unwrap();
                assert!(
                    rt.prepared_attendees.is_none(),
                    "prepared attendees must clear before remote revoke"
                );
                assert!(
                    !rt.engine.holds_speaker_attendees(),
                    "live session attendees must clear before remote revoke"
                );
                let proposals = rt.engine.speaker_name_proposals(&sid_check).unwrap();
                assert_eq!(
                    proposals[0].side, None,
                    "open speaker side offer must clear before remote revoke"
                );
            }));
        }

        let mut emitted = 0usize;
        let status = direct_calendar_commands::disconnect_account(
            &host,
            &account_id,
            |_status| emitted += 1,
            || runtime.lock().unwrap().clear_attendee_data(),
        )
        .unwrap();
        assert!(transport.revoke_seen.load(Ordering::SeqCst));
        assert!(emitted >= 2);
        assert!(status.accounts.is_empty());
        assert!(status.events.is_empty());
        assert!(token_store.0.lock().unwrap().is_empty());

        // After disconnect: open side offer is gone, respond_speaker_side is
        // refused, subsequent introductions receive no side suggestion, and
        // cue requests carry no attendee name or domain.
        let (state_json, cue_input) = {
            let mut rt = runtime.lock().unwrap();
            assert!(rt.prepared_attendees.is_none());
            assert!(!rt.engine.holds_speaker_attendees());
            let proposals = rt.engine.speaker_name_proposals(&session_id).unwrap();
            assert_eq!(proposals[0].side, None);
            assert_eq!(
                rt.engine
                    .respond_speaker_side(&session_id, &proposals[0].id)
                    .err()
                    .as_deref(),
                Some("This suggestion has no side to use.")
            );

            rt.engine.advance(2_000);
            let live_session = rt.engine.session();
            let at_ms = rt.engine.state.elapsed_ms;
            rt.engine
                .ingest_from(
                    live_session,
                    LineOrigin::Application,
                    Segment {
                        end_ms: None,
                        id: "intro-cleo".into(),
                        at_ms,
                        speaker: "Speaker".into(),
                        speaker_id: Some(2),
                        text: "My name is Cleo.".into(),
                    },
                )
                .unwrap();
            let after_cleo = rt.engine.speaker_name_proposals(&session_id).unwrap();
            let cleo = after_cleo.iter().find(|p| p.speaker_id == 2).unwrap();
            assert_eq!(cleo.side, None);

            rt.engine.advance(2_000);
            let at_ms = rt.engine.state.elapsed_ms;
            rt.engine
                .ingest_from(
                    live_session,
                    LineOrigin::Application,
                    Segment {
                        end_ms: None,
                        id: "q-1".into(),
                        at_ms,
                        speaker: "Speaker".into(),
                        speaker_id: Some(2),
                        text: "Who owns the fictional harvest checklist?".into(),
                    },
                )
                .unwrap();
            let cue_input = cue_rx
                .recv_timeout(Duration::from_secs(2))
                .expect("cue evaluator should receive the post-disconnect line");
            let state_json = serde_json::to_string(&rt.engine.state).unwrap();

            // Refresh recovery.json and then save the ended meeting to meetings/.
            history_store
                .write_recovery(&meeting_history::Recovery {
                    title: rt.engine.meeting_title().map(str::to_string),
                    kept_id: None,
                    content: rt.engine.meeting_so_far(false).unwrap(),
                    recording: None,
                })
                .unwrap();
            let recovery_before_save =
                std::fs::read_to_string(meetings_dir.join("recovery.json")).unwrap();
            for forbidden in [
                "Ada Park",
                "Cleo Ruiz",
                "northwind.example",
                "contoso.example",
                "ada.park",
                "cleo.ruiz",
            ] {
                assert!(
                    !recovery_before_save.contains(forbidden),
                    "recovery.json must not contain `{forbidden}`"
                );
            }

            rt.engine.end();
            history_store
                .keep(
                    "Fictional Quarterly Orchard Review",
                    rt.engine.keepable_meeting(false).unwrap(),
                )
                .unwrap();
            (state_json, cue_input)
        };

        let forbidden_attendees = [
            "Ada Park",
            "Cleo Ruiz",
            "northwind.example",
            "contoso.example",
            "ada.park",
            "cleo.ruiz",
        ];
        for forbidden in forbidden_attendees {
            assert!(
                !state_json.contains(forbidden),
                "session snapshot must not contain `{forbidden}`"
            );
            assert!(
                !cue_input.contains(forbidden),
                "cue request must not contain `{forbidden}`"
            );
        }

        // Check every persisted file under the data root: settings.json,
        // prepared-meetings.json, accounts.json, recovery.json (if any), and meetings/.
        let mut disk_files = vec![settings_path, prepared_path, cal_dir.join("accounts.json")];
        for entry in std::fs::read_dir(&meetings_dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_file() {
                disk_files.push(path);
            }
        }
        assert!(
            disk_files.len() >= 4,
            "expected settings, prepared-meetings, accounts, and at least one meeting file"
        );
        for path in disk_files {
            let content = std::fs::read_to_string(&path).unwrap();
            for forbidden in forbidden_attendees {
                assert!(
                    !content.contains(forbidden),
                    "{} must not contain `{forbidden}`",
                    path.display()
                );
            }
        }

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn disconnect_clears_attendees_on_revocation_or_store_failure_and_rejects_late_install() {
        use crate::direct_calendar::{
            host::{Disk, Host, Persistence},
            oauth::{Registration, Response, Transport},
            tokens::{self, Tokens},
            Calendar, Error as CalError, Provider,
        };
        use crate::speaker_name_suggestions::attendees::{
            clean_name, email_domain, Attendee, Roster,
        };
        use serde_json::{json, Value};
        use std::collections::BTreeMap;
        use std::sync::{
            atomic::{AtomicBool, Ordering},
            Arc, Mutex,
        };
        use zeroize::Zeroizing;

        #[derive(Default)]
        struct FallibleTokens {
            values: Mutex<BTreeMap<String, String>>,
            fail_delete: AtomicBool,
        }
        impl tokens::Store for Arc<FallibleTokens> {
            fn get(&self, id: &str) -> Result<Option<Zeroizing<String>>, CalError> {
                Ok(self
                    .values
                    .lock()
                    .unwrap()
                    .get(id)
                    .cloned()
                    .map(Zeroizing::new))
            }
            fn set(&self, id: &str, value: &str) -> Result<(), CalError> {
                self.values.lock().unwrap().insert(id.into(), value.into());
                Ok(())
            }
            fn delete(&self, id: &str) -> Result<(), CalError> {
                if self.fail_delete.load(Ordering::SeqCst) {
                    return Err(CalError::CredentialStore);
                }
                self.values.lock().unwrap().remove(id);
                Ok(())
            }
        }

        #[derive(Default)]
        struct MemDisk(Mutex<Disk>);
        impl Persistence for Arc<MemDisk> {
            fn load(&self) -> Result<Disk, CalError> {
                Ok(self.0.lock().unwrap().clone())
            }
            fn save(&self, d: &Disk) -> Result<(), CalError> {
                *self.0.lock().unwrap() = d.clone();
                Ok(())
            }
        }

        struct FailingRevoke;
        impl Transport for FailingRevoke {
            fn get(&self, _p: Provider, _url: &str, _key: &str) -> Result<Response, CalError> {
                Err(CalError::Network)
            }
            fn get_in_timezone(
                &self,
                _p: Provider,
                _url: &str,
                _key: &str,
                _zone: &str,
            ) -> Result<Response, CalError> {
                Err(CalError::Network)
            }
            fn post(
                &self,
                _p: Provider,
                _url: &str,
                _pairs: &[(&str, &str)],
            ) -> Result<Response, CalError> {
                Ok(Response {
                    status: 500,
                    body: Value::Null,
                    retry_after: None,
                })
            }
        }

        let make_roster = || {
            Roster::classify(
                Some("northwind.example"),
                vec![Attendee {
                    name: clean_name("Ada Park"),
                    domain: email_domain("ada.park@northwind.example"),
                    is_self: false,
                }],
            )
        };
        let reg = || {
            Registration::from_values(
                Provider::Google,
                Some("fictional-public-client"),
                Some("GOCSPX-fictional-secret-0000"),
            )
            .unwrap()
        };
        let connect_one = |host: &Host| {
            let op = host.begin_connect(Provider::Google).unwrap();
            let tok = Tokens::parse(
                json!({"token_type":"Bearer","access_token":"fictional-access","refresh_token":"fictional-refresh","expires_in":3600}),
                None,
                1_796_000_000_000,
            )
            .unwrap();
            host.finish_connect(
                &op,
                "fictional-sub",
                "fictional.self@northwind.example".into(),
                vec![Calendar {
                    id: "fictional-calendar".into(),
                    name: "Fictional planning".into(),
                    selected: true,
                }],
                tok,
            )
            .unwrap();
            host.cancel_connect().unwrap();
            host.status().unwrap().accounts[0].id.clone()
        };

        // Case 1: Remote revocation fails (HTTP 500), and a late attendee read
        // from before disconnect tries to install after disconnect finishes.
        let tokens = Arc::new(FallibleTokens::default());
        let host = Host::new(
            Box::new(tokens.clone()),
            Box::new(Arc::new(MemDisk::default())),
            Box::new(FailingRevoke),
            vec![reg()],
        )
        .unwrap();
        let account_id = connect_one(&host);

        let mut runtime = Runtime::default();
        let key = prepared_meetings::key(
            &format!(
                r#"direct:["google","{}","fictional-calendar","evt-1"]"#,
                account_id
            ),
            1_796_000_000,
        );
        runtime
            .apply_selected_prepared(
                key.clone(),
                (1_796_000_000, 1_796_003_600),
                "Fictional Review".into(),
                prepared_meetings::Entry::default(),
                true,
            )
            .unwrap();
        let epoch_before_disconnect = runtime.attendee_clear_epoch();
        runtime.prepared_attendees = Some((key.clone(), make_roster()));
        runtime.engine.set_speaker_attendees(Some(make_roster()));

        let err = direct_calendar_commands::disconnect_account(
            &host,
            &account_id,
            |_| {},
            || runtime.clear_attendee_data(),
        )
        .err()
        .expect("revocation failure should return an error");
        assert!(!err.is_empty());
        assert!(runtime.prepared_attendees.is_none());
        assert!(!runtime.engine.holds_speaker_attendees());

        // Even though the setting is still on and the same meeting stays
        // prepared, a late attendee read from before disconnect is rejected.
        assert!(!runtime.install_prepared_attendees(
            key.clone(),
            make_roster(),
            epoch_before_disconnect,
            true,
        ));
        assert!(runtime.prepared_attendees.is_none());

        // Case 2: Credential-store delete fails before the mid-disconnect
        // notify callback runs; attendees still clear fail-closed.
        let tokens2 = Arc::new(FallibleTokens::default());
        let host2 = Host::new(
            Box::new(tokens2.clone()),
            Box::new(Arc::new(MemDisk::default())),
            Box::new(FailingRevoke),
            vec![reg()],
        )
        .unwrap();
        let account_id2 = connect_one(&host2);
        tokens2.fail_delete.store(true, Ordering::SeqCst);

        runtime.prepared_attendees = Some((key, make_roster()));
        runtime.engine.set_speaker_attendees(Some(make_roster()));
        let err2 = direct_calendar_commands::disconnect_account(
            &host2,
            &account_id2,
            |_| {},
            || runtime.clear_attendee_data(),
        )
        .err()
        .expect("credential-store failure should return an error");
        assert!(!err2.is_empty());
        assert!(runtime.prepared_attendees.is_none());
        assert!(!runtime.engine.holds_speaker_attendees());
    }
}
