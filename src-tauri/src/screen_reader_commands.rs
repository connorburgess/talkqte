//! The setting for reading the meeting window's text (`screen_reader`), and
//! the one place that asks macOS for access. For the notebook window only.
//!
//! - `screen_reading_status` asks macOS nothing that could show a dialog.
//! - `allow_screen_reading` is the person's **Allow** in Settings: it stores
//!   the choice, then asks macOS if it has not granted access yet.
//! - `set_screen_reading` is the switch. It never asks macOS.
//! - `open_screen_reading_settings` opens macOS's page for the permission,
//!   from the person's own press.
//! - `stop_screen_reading` turns reading off for the rest of one session.
//!
//! A grant that macOS already holds, for example for an application's audio,
//! turns nothing on: without the person's choice nothing is read.

use crate::{settings::Store, AppState};
use serde::Serialize;
use tauri::Manager;

const ONLY_NOTEBOOK: &str = "Only the notebook can change this.";
const LAB_RUN: &str = "Lab runs do not read the screen.";
const SESSION_OPEN: &str = "Not during a live session. Stop the live session first.";
#[cfg(any(target_os = "macos", windows))]
const MICROPHONE_BUSY: &str = "Stop the microphone check first.";
const UNAVAILABLE: &str = "The notebook is unavailable.";
const NOT_OPENED: &str = "Could not open System Settings.";
const OTHER_SESSION: &str = "That session has ended.";

/// macOS's Screen Recording access, as this process has it.
pub(crate) trait Grant: Send + Sync {
    fn supported(&self) -> bool;
    /// Never shows a dialog.
    fn granted(&self) -> bool;
    /// May show macOS's dialog. Only `allow_screen_reading` calls it.
    fn request(&self);
    /// Opens the permission's page in System Settings. False if it can't.
    fn open_settings(&self) -> bool;
}

pub(crate) struct ScreenAccess(pub(crate) Box<dyn Grant>);

impl ScreenAccess {
    pub(crate) fn for_app() -> Self {
        #[cfg(target_os = "macos")]
        return Self(Box::new(crate::screen_reader_macos::Access));
        #[cfg(not(target_os = "macos"))]
        Self(Box::new(crate::screen_reader::system::Access))
    }
}

/// Whether macOS allows reading now. It can't say if a missing grant was
/// refused or never asked for, nor if the request showed a dialog: one report
/// has macOS 27.3 beta 2 show none. So Settings always offers the page in
/// System Settings, and nothing opens it by itself, over a dialog. A new grant
/// can need TalkQTE to be reopened.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum ScreenAccessState {
    Granted,
    NotGranted,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ScreenReadingSetup {
    supported: bool,
    access: ScreenAccessState,
    /// The person's choice; none until they made one.
    on: Option<bool>,
}

fn setup(access: &ScreenAccess, store: &Store) -> ScreenReadingSetup {
    let supported = access.0.supported();
    ScreenReadingSetup {
        supported,
        access: if supported && access.0.granted() {
            ScreenAccessState::Granted
        } else {
            ScreenAccessState::NotGranted
        },
        on: store.saved().screen_reading,
    }
}

fn require(label: &str) -> Result<(), String> {
    if label != "main" {
        return Err(ONLY_NOTEBOOK.into());
    }
    if crate::settings::lab_run() {
        return Err(LAB_RUN.into());
    }
    Ok(())
}

#[tauri::command]
pub(crate) fn screen_reading_status<R: tauri::Runtime>(
    window: tauri::WebviewWindow<R>,
    access: tauri::State<'_, ScreenAccess>,
    store: tauri::State<'_, Store>,
) -> Result<ScreenReadingSetup, String> {
    require(window.label())?;
    Ok(setup(&access, &store))
}

#[tauri::command]
pub(crate) async fn allow_screen_reading<R: tauri::Runtime>(
    window: tauri::WebviewWindow<R>,
    app: tauri::AppHandle<R>,
) -> Result<ScreenReadingSetup, String> {
    require(window.label())?;
    // Off the main thread: macOS may take its time to answer.
    tauri::async_runtime::spawn_blocking(move || {
        let access = app.state::<ScreenAccess>();
        let store = app.state::<Store>();
        if !access.0.supported() {
            return Ok(setup(&access, &store));
        }
        #[cfg(any(target_os = "macos", windows))]
        if app
            .state::<crate::microphone::Controller>()
            .try_not_capturing()
            != Some(true)
        {
            return Err(MICROPHONE_BUSY.into());
        }
        let granted = access.0.granted();
        // Last, so that little can come between this and macOS's dialog. A
        // session that starts in that moment, or while the dialog is open, is
        // not held up for it.
        let state = app.state::<AppState>();
        if state.0.lock().map_err(|_| UNAVAILABLE)?.live_session_open() {
            return Err(SESSION_OPEN.into());
        }
        store.record(|settings| settings.screen_reading = Some(true));
        if !granted {
            access.0.request();
        }
        Ok(setup(&access, &store))
    })
    .await
    .map_err(|_| UNAVAILABLE.to_string())?
}

#[tauri::command]
pub(crate) fn open_screen_reading_settings<R: tauri::Runtime>(
    window: tauri::WebviewWindow<R>,
    access: tauri::State<'_, ScreenAccess>,
) -> Result<(), String> {
    require(window.label())?;
    if access.0.supported() && !access.0.open_settings() {
        return Err(NOT_OPENED.into());
    }
    Ok(())
}

#[tauri::command]
pub(crate) fn set_screen_reading<R: tauri::Runtime>(
    window: tauri::WebviewWindow<R>,
    state: tauri::State<'_, AppState>,
    access: tauri::State<'_, ScreenAccess>,
    store: tauri::State<'_, Store>,
    on: bool,
) -> Result<ScreenReadingSetup, String> {
    require(window.label())?;
    if access.0.supported() {
        store.record(|settings| settings.screen_reading = Some(on));
        if !on {
            stop(&state, None)?;
        }
    }
    Ok(setup(&access, &store))
}

#[tauri::command]
pub(crate) fn stop_screen_reading<R: tauri::Runtime>(
    window: tauri::WebviewWindow<R>,
    state: tauri::State<'_, AppState>,
    session: String,
) -> Result<(), String> {
    require(window.label())?;
    stop(&state, Some(&session))
}

/// Ends reading in the running session, which must be `session` if given.
/// The app's next tick, within 200 ms, tells both windows.
fn stop(state: &AppState, session: Option<&str>) -> Result<(), String> {
    let mut runtime = state.0.lock().map_err(|_| UNAVAILABLE)?;
    if session.is_some_and(|session| runtime.engine.state.session != session) {
        return Err(OTHER_SESSION.into());
    }
    runtime.stop_screen_reading();
    Ok(())
}

// Through Tauri's mock runtime and the generated permissions (Cargo.toml).
#[cfg(all(test, any(target_os = "macos", windows)))]
#[path = "screen_reader/command_tests.rs"]
mod tests;
