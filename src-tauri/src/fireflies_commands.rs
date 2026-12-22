//! Main-window-only Fireflies setup, metadata, explicit summary-read and
//! local-archive deletion IPC.
//! A body read returns one selected record's bounded stored summary to main only;
//! it is never emitted as an event, logged, or granted to a cue provider.
use crate::{
    fireflies::{DateWindow, Selection},
    fireflies_host::{self, BodyRead, BodyReadRequest, Error, Host, Listing, Status},
    integration_catalog::Scope,
};
use serde::Serialize;
use std::sync::Arc;
use tauri::{Emitter, Manager};
use zeroize::Zeroizing;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
struct CatalogChanged<'a> {
    lifetime: &'a str,
    revision: u64,
}
fn catalog_changed(status: &Status) -> CatalogChanged<'_> {
    CatalogChanged {
        lifetime: &status.lifetime,
        revision: status.revision,
    }
}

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
    let receipt = catalog_changed(&status);
    let _ = app.emit_to("main", "fireflies:status_changed", &status);
    let _ = app.emit_to("main", "fireflies:catalog_changed", receipt);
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
/// A little over one Fireflies request's own timeout, so a cancelled page or
/// setup always settles within it.
const RELEASE_WAIT: std::time::Duration = std::time::Duration::from_secs(35);
/// Before an update restart; false means the restart must wait. Blocking.
pub(crate) fn release_for_restart<R: tauri::Runtime>(app: &tauri::AppHandle<R>) -> bool {
    match app.try_state::<Controller>().as_deref() {
        Some(Controller(Ok(host))) => host.release_for_restart(RELEASE_WAIT),
        _ => true,
    }
}
pub(crate) fn reclaim_after_deferred_restart<R: tauri::Runtime>(app: &tauri::AppHandle<R>) {
    if let Some(Controller(Ok(host))) = app.try_state::<Controller>().as_deref() {
        host.reclaim_after_deferred_restart();
        if let Ok(status) = host.status() {
            let _ = app.emit_to("main", "fireflies:status_changed", &status);
            let _ = app.emit_to(
                "main",
                "fireflies:catalog_changed",
                catalog_changed(&status),
            );
        }
    }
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
        let (result, status) = host
            .connect_status(
                generation,
                key,
                selection,
                date_window,
                fireflies_host::now_ms(),
            )
            .map_err(message)?;
        let status = changed(&app, status);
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
    let status = if enabled {
        host.start_status(true, fireflies_host::now_ms())
    } else {
        host.pause_status()
    }
    .map_err(message)?;
    Ok(changed(&app, status))
}
#[tauri::command]
pub(crate) fn fireflies_sync_now(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    state: tauri::State<Controller>,
) -> Result<Status, String> {
    main_only(&window)?;
    let host = host(&state)?;
    let status = host
        .start_status(false, fireflies_host::now_ms())
        .map_err(message)?;
    Ok(changed(&app, status))
}
#[tauri::command]
pub(crate) fn fireflies_pause_sync(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    state: tauri::State<Controller>,
) -> Result<Status, String> {
    main_only(&window)?;
    let host = host(&state)?;
    let status = host.pause_status().map_err(message)?;
    Ok(changed(&app, status))
}
#[tauri::command]
pub(crate) async fn fireflies_disconnect(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    state: tauri::State<'_, Controller>,
) -> Result<Status, String> {
    main_only(&window)?;
    let host = host(&state)?;
    let (generation, retired) = host.retire_connection_status().map_err(message)?;
    changed(&app, retired);
    tauri::async_runtime::spawn_blocking(move || {
        let (result, status) = host.forget_key_status(generation).map_err(message)?;
        let status = changed(&app, status);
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
/// Explicit, person-confirmed deletion of every locally stored Fireflies
/// meeting. Stops scanning first; keeps the connection and the saved key.
/// A partial deletion is reported as an error with the kinds left behind in
/// the emitted status, never as success.
#[tauri::command]
pub(crate) async fn fireflies_delete_local_archive(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    state: tauri::State<'_, Controller>,
) -> Result<Status, String> {
    main_only(&window)?;
    let host = host(&state)?;
    tauri::async_runtime::spawn_blocking(move || {
        let (result, status) = host.delete_archive_status().map_err(message)?;
        let status = changed(&app, status);
        result.map_err(message)?;
        Ok(status)
    })
    .await
    .map_err(|_| message(Error::Unavailable))?
}
/// Explicit, person-confirmed read of one retained record's stored summary.
/// Local archive only: no network, credential or revision change. Errors are
/// the fixed host messages and never contain record text.
#[tauri::command]
pub(crate) async fn fireflies_body_read(
    window: tauri::WebviewWindow,
    state: tauri::State<'_, Controller>,
    request: BodyReadRequest,
) -> Result<BodyRead, String> {
    main_only(&window)?;
    let host = host(&state)?;
    tauri::async_runtime::spawn_blocking(move || host.read_body(request).map_err(message))
        .await
        .map_err(|_| message(Error::Unavailable))?
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::fireflies_host::KeyState;

    #[test]
    fn only_main_can_reach_archive_or_credentials() {
        assert_eq!(allowed("main"), Ok(()));
        for label in ["cue", "companion", "dock", "overlay", "", "main-other"] {
            assert_eq!(allowed(label), Err(Error::Unavailable));
        }
    }

    #[test]
    fn catalog_changed_derives_exact_version_metadata_from_captured_status() {
        let status = Status {
            lifetime: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef".into(),
            revision: 42,
            backend_activated: true,
            key_state: KeyState::Saved,
            key_store_kind: "fictional",
            credential_verified: true,
            scope: Some(Scope {
                provider: "fireflies".into(),
                account_id: "fictional-account".into(),
                workspace_id: "fictional-account".into(),
                access_scope: "ownedMeetings:last30CreationDays".into(),
            }),
            access_scope: Some("ownedMeetings:last30CreationDays".into()),
            auto_sync_opt_in: false,
            status: None,
            error: None,
            retry_not_before_ms: 0,
            body_read_fence: 0,
            delete_failures: vec![],
        };
        let receipt = catalog_changed(&status);
        assert_eq!(receipt.lifetime, status.lifetime);
        assert_eq!(receipt.revision, status.revision);
        let value = serde_json::to_value(receipt).unwrap();
        assert_eq!(
            value,
            serde_json::json!({
                "lifetime": status.lifetime,
                "revision": 42,
            })
        );
        let json = serde_json::to_string(&receipt).unwrap();
        assert!(!json.contains("fictional-account"));
    }
}
