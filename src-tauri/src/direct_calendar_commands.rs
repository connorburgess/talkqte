//! Main-window-only direct-calendar IPC. No tokens, browser URLs or auth codes.
use crate::direct_calendar::{
    host::{Host, Status},
    Error, Provider,
};
use std::sync::Arc;
use tauri::{Emitter, Manager};
pub(crate) struct Controller(Result<Arc<Host>, Error>);
fn main_only(window: &tauri::WebviewWindow) -> Result<(), String> {
    if window.label() == "main" {
        Ok(())
    } else {
        Err("Direct calendar access is available only in the main window.".into())
    }
}
fn message(e: Error) -> String {
    e.message().into()
}
fn host(state: &Controller) -> Result<Arc<Host>, String> {
    state.0.clone().map_err(message)
}
fn changed(app: &tauri::AppHandle, h: &Host) -> Result<Status, String> {
    let status = h.status().map_err(message)?;
    let _ = app.emit_to("main", "direct-calendar:changed", &status);
    Ok(status)
}
pub(crate) fn manage(app: &tauri::App) {
    let result = if crate::settings::lab_run() {
        Err(Error::Missing)
    } else {
        app.path()
            .app_data_dir()
            .map_err(|_| Error::Storage)
            .and_then(|root| Host::system(&root.join("integrations").join("direct-calendars")))
    };
    if let Ok(host) = &result {
        let handle = app.handle().clone();
        let weak = Arc::downgrade(host);
        Host::spawn(host, move || {
            if let Some(host) = weak.upgrade() {
                let _ = changed(&handle, &host);
            }
        });
    }
    app.manage(Controller(result));
}
#[tauri::command]
pub(crate) fn direct_calendar_status(
    window: tauri::WebviewWindow,
    state: tauri::State<Controller>,
) -> Result<Status, String> {
    main_only(&window)?;
    host(&state)?.status().map_err(message)
}
#[tauri::command]
pub(crate) async fn direct_calendar_connect(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    state: tauri::State<'_, Controller>,
    provider: Provider,
) -> Result<Status, String> {
    main_only(&window)?;
    let h = host(&state)?;
    let op = h.begin_connect(provider).map_err(message)?;
    changed(&app, &h)?;
    tauri::async_runtime::spawn_blocking(move || {
        let r = h.connect(op, |url| open::that(url).map_err(|_| Error::Network), now);
        let status = changed(&app, &h)?;
        r.map_err(message)?;
        Ok(status)
    })
    .await
    .map_err(|_| message(Error::Network))?
}
#[tauri::command]
pub(crate) fn direct_calendar_cancel_connect(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    state: tauri::State<Controller>,
) -> Result<Status, String> {
    main_only(&window)?;
    let h = host(&state)?;
    h.cancel_connect().map_err(message)?;
    changed(&app, &h)
}
#[tauri::command]
pub(crate) fn direct_calendar_select(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    state: tauri::State<Controller>,
    account_id: String,
    calendar_ids: Vec<String>,
) -> Result<Status, String> {
    main_only(&window)?;
    let h = host(&state)?;
    h.select(&account_id, &calendar_ids).map_err(message)?;
    let status = changed(&app, &h)?;
    // Fetch the new selection now rather than at the next interval. A sync
    // already running, a rate limit or a disabled account simply skips this.
    let worker = h.clone();
    let handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _ = worker.sync_auto(&account_id, now());
        let _ = changed(&handle, &worker);
    });
    Ok(status)
}
#[tauri::command]
pub(crate) async fn direct_calendar_sync(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    state: tauri::State<'_, Controller>,
    account_id: String,
) -> Result<Status, String> {
    main_only(&window)?;
    let h = host(&state)?;
    tauri::async_runtime::spawn_blocking(move || {
        let r = h.sync(&account_id, now());
        let status = changed(&app, &h)?;
        r.map_err(message)?;
        Ok(status)
    })
    .await
    .map_err(|_| message(Error::Network))?
}
#[tauri::command]
pub(crate) async fn direct_calendar_disconnect(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    state: tauri::State<'_, Controller>,
    account_id: String,
) -> Result<Status, String> {
    main_only(&window)?;
    let h = host(&state)?;
    tauri::async_runtime::spawn_blocking(move || {
        let r = h.disconnect_notifying(&account_id, || {
            let _ = changed(&app, &h);
        });
        let status = changed(&app, &h)?;
        r.map_err(message)?;
        Ok(status)
    })
    .await
    .map_err(|_| message(Error::Network))?
}
fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis().try_into().unwrap_or(u64::MAX))
        .unwrap_or(0)
}

#[tauri::command]
pub(crate) fn direct_calendar_set_auto_sync(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    state: tauri::State<Controller>,
    account_id: String,
    enabled: bool,
) -> Result<Status, String> {
    main_only(&window)?;
    let h = host(&state)?;
    h.set_auto_sync(&account_id, enabled, now())
        .map_err(message)?;
    changed(&app, &h)
}
