//! Main-window-only Fireflies setup and metadata IPC. No record bodies or model grants.
use crate::{
    fireflies::{DateWindow, Selection},
    fireflies_host::{self, Error, Host, Listing, Status},
    integration_catalog::Scope,
};
use std::sync::Arc;
use tauri::{Emitter, Manager};
use zeroize::Zeroizing;

pub(crate) struct Controller(Result<Arc<Host>, Error>);
fn main_only(window: &tauri::WebviewWindow) -> Result<(), String> {
    allowed(window.label()).map_err(message)
}
fn allowed(label: &str) -> Result<(), Error> {
    if label == "main" {
        Ok(())
    } else {
        Err(Error::Unavailable)
    }
}
fn message(e: Error) -> String {
    e.message().into()
}
fn host(state: &Controller) -> Result<Arc<Host>, String> {
    state.0.clone().map_err(message)
}
fn changed(app: &tauri::AppHandle, status: Status) -> Status {
    let _ = app.emit_to("main", "fireflies:status_changed", &status);
    let _ = app.emit_to("main", "fireflies:catalog_changed", ());
    status
}
pub(crate) fn manage(app: &tauri::App) {
    let result = if crate::settings::lab_run() {
        Err(Error::Unavailable)
    } else {
        app.path()
            .app_data_dir()
            .map_err(|_| Error::Storage)
            .and_then(|root| {
                Host::open(
                    root.join("integrations").join("fireflies"),
                    Box::new(fireflies_host::SystemKeyStore),
                    Box::new(fireflies_host::NetworkFactory),
                )
            })
            .map(Arc::new)
    };
    if let Ok(host) = &result {
        let handle = app.handle().clone();
        Host::spawn(host, move |status| {
            changed(&handle, status);
        });
    }
    app.manage(Controller(result));
}
#[tauri::command]
pub(crate) fn fireflies_status(
    window: tauri::WebviewWindow,
    state: tauri::State<Controller>,
) -> Result<Status, String> {
    main_only(&window)?;
    host(&state)?.status().map_err(message)
}
#[tauri::command]
pub(crate) async fn fireflies_connect(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    state: tauri::State<'_, Controller>,
    api_key: Option<String>,
    selection: Selection,
    date_window: DateWindow,
) -> Result<Status, String> {
    let key = api_key.map(Zeroizing::new);
    main_only(&window)?;
    let host = host(&state)?;
    let generation = host.generation().map_err(message)?;
    tauri::async_runtime::spawn_blocking(move || {
        let result = host.connect(
            generation,
            key,
            selection,
            date_window,
            fireflies_host::now_ms(),
        );
        let status = changed(&app, host.status().map_err(message)?);
        result.map_err(message)?;
        Ok(status)
    })
    .await
    .map_err(|_| message(Error::Unavailable))?
}
#[tauri::command]
pub(crate) fn fireflies_set_auto_sync(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    state: tauri::State<Controller>,
    enabled: bool,
) -> Result<Status, String> {
    main_only(&window)?;
    let host = host(&state)?;
    if enabled {
        host.start(true, fireflies_host::now_ms())
    } else {
        host.pause()
    }
    .map_err(message)?;
    Ok(changed(&app, host.status().map_err(message)?))
}
#[tauri::command]
pub(crate) fn fireflies_sync_now(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    state: tauri::State<Controller>,
) -> Result<Status, String> {
    main_only(&window)?;
    let host = host(&state)?;
    host.start(false, fireflies_host::now_ms())
        .map_err(message)?;
    Ok(changed(&app, host.status().map_err(message)?))
}
#[tauri::command]
pub(crate) fn fireflies_pause_sync(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    state: tauri::State<Controller>,
) -> Result<Status, String> {
    main_only(&window)?;
    let host = host(&state)?;
    host.pause().map_err(message)?;
    Ok(changed(&app, host.status().map_err(message)?))
}
#[tauri::command]
pub(crate) async fn fireflies_disconnect(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    state: tauri::State<'_, Controller>,
) -> Result<Status, String> {
    main_only(&window)?;
    let host = host(&state)?;
    let generation = host.retire_connection().map_err(message)?;
    changed(&app, host.status().map_err(message)?);
    tauri::async_runtime::spawn_blocking(move || {
        let result = host.forget_key(generation);
        let status = changed(&app, host.status().map_err(message)?);
        result.map_err(message)?;
        Ok(status)
    })
    .await
    .map_err(|_| message(Error::Unavailable))?
}
#[tauri::command]
pub(crate) fn fireflies_catalog_list(
    window: tauri::WebviewWindow,
    state: tauri::State<Controller>,
    scope: Scope,
    offset: u32,
    limit: u32,
    snapshot: Option<u64>,
) -> Result<Listing, String> {
    main_only(&window)?;
    host(&state)?
        .list(&scope, offset, limit, snapshot)
        .map_err(message)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_main_can_reach_archive_or_credentials() {
        assert_eq!(allowed("main"), Ok(()));
        for label in ["cue", "companion", "dock", "overlay", "", "main-other"] {
            assert_eq!(allowed(label), Err(Error::Unavailable));
        }
    }
}
