//! Applies the saved settings at launch, records the person's changes, and
//! the notebook's commands for panel sizes and Reset settings.

use crate::{
    settings::{Panels, Settings, Status, Store},
    AppState,
};
use tauri::Manager;

fn main_only(window: &tauri::WebviewWindow) -> Result<(), String> {
    (window.label() == "main")
        .then_some(())
        .ok_or_else(|| "Only the notebook can change this.".into())
}

/// Puts `settings` into effect, all of them at once, under the runtime lock.
pub(crate) fn apply(runtime: &mut crate::Runtime, settings: &Settings) {
    crate::transcription::cloud::set_provider(settings.transcription_provider);
    crate::transcription::cloud::set_language(settings.transcription_language);
    // Checked when the file was read; a model no longer offered keeps the
    // default.
    if crate::meeting_notes::set_notes_model(settings.notes_model).is_err() {
        let _ = crate::meeting_notes::set_notes_model(crate::meeting_notes::DEFAULT_MODEL);
    }
    crate::llm_provider::apply_preferences(crate::llm_provider::Preferences {
        cue_provider: settings.cue_provider,
        cue_model_override: settings.cue_model_override.clone(),
        notes_model: settings.notes_model,
        notes_model_override: settings.notes_model_override.clone(),
        cue_running_list: settings.cue_running_list,
        live_list: settings.live_list,
        cue_utterances: settings.cue_utterances,
        cue_owner_date_rule: settings.cue_owner_date_rule,
    });
    let engine = &mut runtime.engine;
    engine.set_question_size(settings.question_size);
    engine.set_companion_position(settings.companion_position);
    engine.set_sensitivity(settings.sensitivity);
    engine.set_mention_cues(settings.mention_cues);
    engine.set_time_check(settings.time_check);
    engine.set_record_audio(settings.record_audio);
    // A previous session's Hide is not a launch preference, even when an
    // older settings file still contains floatingWindow=false.
    engine.set_overlay(true);
    if engine.set_user_name(settings.user_name.clone()).is_err() {
        let _ = engine.set_user_name(None);
    }
    let lab = crate::settings::lab_run();
    runtime.call_prompt.restore(
        settings.call_prompt_enabled && !lab,
        settings.call_prompt_auto_start && !lab,
        &settings.call_prompt_not_for,
    );
    runtime.calendar_agenda.restore(
        settings.calendar_agenda && cfg!(target_os = "macos") && !lab,
        settings.calendar_selected_ids.clone(),
    );
    let calendar_on = settings.calendar_prompts && !crate::settings::lab_run();
    runtime.calendar.set_enabled(calendar_on);
    if !calendar_on {
        runtime.pending_calendar_title = None;
        runtime.pending_calendar_window = None;
    }
}

/// Reads the settings file and applies it, before the first snapshot is
/// published. Development launch settings are applied after this, over it.
pub(crate) fn load(app: &tauri::AppHandle) {
    let (store, settings) = Store::for_app(app);
    if let Ok(mut runtime) = app.state::<AppState>().0.lock() {
        apply(&mut runtime, &settings);
    }
    crate::companion::restore_drag(
        app,
        settings
            .companion_dragged
            .map(|bar| crate::companion::Place {
                bar,
                display: settings.companion_dragged_display,
            }),
    );
    app.manage(store);
}

/// Saves a change the person made. Nothing happens before the store exists.
pub(crate) fn record(app: &tauri::AppHandle, change: impl FnOnce(&mut Settings)) {
    if let Some(store) = app.try_state::<Store>() {
        store.record(change);
    }
}

/// Saves the call-starting prompt's choices.
pub(crate) fn record_call_prompt(app: &tauri::AppHandle, watcher: &crate::call_prompt::Watcher) {
    let enabled = watcher.enabled();
    let auto_start = watcher.auto_start();
    let not_for = watcher.not_for_ids().to_vec();
    record(app, |settings| {
        settings.call_prompt_enabled = enabled;
        settings.call_prompt_auto_start = auto_start;
        settings.call_prompt_not_for = not_for;
    });
}

/// Saves the opt-in calendar pre-call prompt choice.
pub(crate) fn record_calendar_prompts(app: &tauri::AppHandle, enabled: bool) {
    record(app, |settings| {
        settings.calendar_prompts = enabled;
    });
}

/// Whether choices are being saved, and the last failure if any.
#[tauri::command]
pub(crate) fn settings_status(
    window: tauri::WebviewWindow,
    store: tauri::State<Store>,
) -> Result<Status, String> {
    main_only(&window)?;
    Ok(store.status())
}

#[tauri::command]
pub(crate) fn panel_sizes(
    window: tauri::WebviewWindow,
    store: tauri::State<Store>,
) -> Result<Panels, String> {
    main_only(&window)?;
    Ok(store.saved().panels)
}

/// Saves the notebook's panel sizes. A size outside the notebook's limits
/// is not kept.
#[tauri::command]
pub(crate) fn set_panel_sizes(
    window: tauri::WebviewWindow,
    store: tauri::State<Store>,
    panels: Panels,
) -> Result<Panels, String> {
    main_only(&window)?;
    let panels = panels.validated();
    store.record(|settings| settings.panels = panels);
    Ok(panels)
}

/// Whether a prepared calendar meeting's attendees suggest speaker sides.
#[tauri::command]
pub(crate) fn speaker_sides_from_attendees(
    window: tauri::WebviewWindow,
    store: tauri::State<Store>,
) -> Result<bool, String> {
    main_only(&window)?;
    Ok(store.saved().speaker_sides_from_attendees)
}

/// Turns attendee side suggestions on or off. Saved. Off also drops every
/// attendee already read, for the prepared meeting and the live session.
#[tauri::command]
pub(crate) fn set_speaker_sides_from_attendees(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    store: tauri::State<Store>,
    enabled: bool,
) -> Result<bool, String> {
    main_only(&window)?;
    store.record(|settings| settings.speaker_sides_from_attendees = enabled);
    if !enabled {
        crate::clear_attendee_data(&app);
    }
    Ok(store.saved().speaker_sides_from_attendees)
}

/// What Reset settings removes from disk: the settings file and the notes
/// and focus prepared for calendar meetings. Kept meetings, their recordings
/// and recovery file, integrations and Keychain items are not touched. What
/// an ended session's preparation alone still held is then stored nowhere.
pub(crate) fn reset_stored(
    store: &Store,
    prepared: Option<&crate::prepared_meetings::Store>,
    engine: &mut crate::engine::Engine,
) -> Result<(), String> {
    store.reset()?;
    engine.forget_prepared_text();
    match prepared {
        Some(prepared) => prepared.clear(),
        None => Ok(()),
    }
}

/// Deletes the settings file and returns every setting to its default.
/// Refused during a live session, whose language and choices are fixed.
#[tauri::command]
pub(crate) async fn reset_settings(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    store: tauri::State<'_, Store>,
) -> Result<(), String> {
    main_only(&window)?;
    {
        let mut runtime = state.0.lock().map_err(|_| "The notebook is unavailable.")?;
        if runtime.live_session_open() {
            return Err("Reset settings when no live session is running.".into());
        }
        reset_stored(
            &store,
            app.try_state::<crate::prepared_meetings::Store>()
                .as_deref(),
            &mut runtime.engine,
        )?;
        apply(&mut runtime, &Settings::default());
        crate::companion::reset_drag(&app);
        crate::publish(&app, &mut runtime);
    }
    crate::calendar_series_commands::after_reset(&app);
    crate::calendar_agenda_commands::emit_current(&app);
    crate::refresh_auto_prior_context(&app).await;
    crate::companion::refresh(&app);
    Ok(())
}

/// The menu bar and login choices, as Settings shows them. Open at login is
/// read from the system each time, never from the settings file.
#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Presence {
    /// This launch has a menu bar item to keep running in.
    menu_bar: bool,
    keep_running: bool,
    open_at_login: crate::login_item::Status,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

fn presence(
    app: &tauri::AppHandle,
    store: &Store,
    login: &crate::login_item::LoginItems,
    error: Option<String>,
) -> Presence {
    Presence {
        menu_bar: crate::menu_bar::has_item(app),
        keep_running: keeps_running(store),
        open_at_login: login.0.status(),
        error,
    }
}

#[tauri::command]
pub(crate) fn presence_settings(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    store: tauri::State<Store>,
    login: tauri::State<crate::login_item::LoginItems>,
) -> Result<Presence, String> {
    main_only(&window)?;
    Ok(presence(&app, &store, &login, None))
}

/// Whether closing the notebook leaves TalkQTE in the menu bar: the saved
/// choice (on by default), never in a lab run, whose launch describes the
/// whole run and has no call-starting offer to keep watching.
pub(crate) fn keeps_running(store: &Store) -> bool {
    store.saved().keep_running_in_menu_bar && !crate::settings::lab_run()
}

/// Whether closing the notebook leaves TalkQTE in the menu bar. Saved.
#[tauri::command]
pub(crate) fn set_keep_running_in_menu_bar(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    store: tauri::State<Store>,
    login: tauri::State<crate::login_item::LoginItems>,
    enabled: bool,
) -> Result<Presence, String> {
    main_only(&window)?;
    if enabled && !crate::menu_bar::has_item(&app) {
        return Err("TalkQTE has no menu bar item in this launch.".into());
    }
    store.record(|settings| settings.keep_running_in_menu_bar = enabled);
    Ok(presence(&app, &store, &login, None))
}

/// Turns Open at login on or off through the system, then reports what the
/// system says.
#[tauri::command]
pub(crate) fn set_open_at_login(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    store: tauri::State<Store>,
    login: tauri::State<crate::login_item::LoginItems>,
    enabled: bool,
) -> Result<Presence, String> {
    main_only(&window)?;
    let (_, error) = crate::login_item::change(login.0.as_ref(), enabled);
    Ok(presence(&app, &store, &login, error))
}

/// Opens System Settings at Login Items, where macOS asks for approval.
#[tauri::command]
pub(crate) fn open_login_items(
    window: tauri::WebviewWindow,
    login: tauri::State<crate::login_item::LoginItems>,
) -> Result<(), String> {
    main_only(&window)?;
    login.0.open_settings();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_saved_hidden_dock_does_not_hide_the_next_launch() {
        crate::test_isolation::run(
            "settings_commands::tests::saved_hidden_dock_child",
            &[("TALKQTE_TEST_DOCK_STARTUP", "1")],
            crate::settings::LAB_SETTINGS,
        );
    }

    #[test]
    #[ignore = "run in an isolated process with synthetic settings"]
    fn saved_hidden_dock_child() {
        assert_eq!(std::env::var("TALKQTE_TEST_DOCK_STARTUP").unwrap(), "1");
        let folder = std::env::current_dir().unwrap();
        assert!(folder
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("talkqte-isolated-"));
        let path = folder.join("synthetic-settings.json");
        let (store, _) = Store::open(Some(path.clone()), false);
        store.record(|settings| {
            settings.overlay_enabled = false;
            settings.cue_provider = crate::llm_provider::CueProvider::Gemini;
            settings.transcription_provider = crate::transcription::cloud::Provider::ElevenLabs;
        });
        let previous = std::fs::read(&path).unwrap();
        let (_, restored) = Store::open(Some(path.clone()), false);
        assert!(!restored.overlay_enabled, "read the legacy false value");

        let mut runtime = crate::Runtime::default();
        runtime.engine.set_overlay(false);
        apply(&mut runtime, &restored);
        assert!(runtime.engine.state.overlay_enabled);
        assert!(!runtime.engine.state.cues_paused);
        assert!(!runtime.engine.has_processing_permission());
        assert_eq!(crate::llm_provider::cue_provider(), restored.cue_provider);
        assert_eq!(
            crate::transcription::cloud::provider(),
            restored.transcription_provider
        );
        assert_eq!(
            std::fs::read(path).unwrap(),
            previous,
            "launch is read-only"
        );

        runtime.engine.set_overlay(false);
        store.record(|settings| settings.sensitivity = crate::engine::Sensitivity::Quiet);
        assert!(
            !runtime.engine.state.overlay_enabled,
            "unrelated writes do not Show"
        );
        let (_, after_write) = Store::open(Some(folder.join("synthetic-settings.json")), false);
        assert!(
            !after_write.overlay_enabled,
            "legacy value can remain on disk"
        );
        let mut next_launch = crate::Runtime::default();
        apply(&mut next_launch, &after_write);
        assert!(next_launch.engine.state.overlay_enabled);
        assert_eq!(
            next_launch.engine.state.sensitivity,
            crate::engine::Sensitivity::Quiet
        );
    }
}
