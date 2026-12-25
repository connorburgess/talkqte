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
        let before = h.series_account_tags();
        let r = h.connect(op, |url| open::that(url).map_err(|_| Error::Network), now);
        if let Some(store) = app.try_state::<crate::meeting_history::Store>() {
            crate::calendar_series_commands::account_connected(
                &store,
                &before,
                &h.series_account_tags(),
            );
        }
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
/// Runs account disconnect on `host`, clearing in-memory attendee data
/// (and, in the app, that account's repeating-event fingerprints)
/// immediately when local access is retired (before remote grant revocation
/// waits on the network) and again after `disconnect_notifying` returns so
/// early storage/credential-store failures still leave no attendees behind.
pub(crate) fn disconnect_account<FNotify, FClear>(
    host: &Host,
    account_id: &str,
    mut on_change: FNotify,
    mut clear_attendees: FClear,
) -> Result<Status, String>
where
    FNotify: FnMut(&Status),
    FClear: FnMut(),
{
    let r = host.disconnect_notifying(account_id, || {
        clear_attendees();
        if let Ok(status) = host.status() {
            on_change(&status);
        }
    });
    // Also clear when disconnect returned early before the mid-disconnect
    // notify callback ran (for example on a credential-store or storage error).
    clear_attendees();
    let status = host.status().map_err(message)?;
    on_change(&status);
    r.map_err(message)?;
    Ok(status)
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
        disconnect_account(
            &h,
            &account_id,
            |status| {
                let _ = app.emit_to("main", "direct-calendar:changed", status);
            },
            || {
                crate::clear_attendee_data(&app);
                // The account's repeating-event fingerprints go with it, at
                // the same two moments and whatever the disconnect returns.
                crate::calendar_series_commands::forget(&app, Some(&account_id));
            },
        )
    })
    .await
    .map_err(|_| message(Error::Network))?
}
/// The provider, account, calendar and event ids inside a direct agenda
/// occurrence key (`direct:` and a JSON array of four strings), or none.
pub(crate) fn direct_event_ref(occurrence_key: &str) -> Option<(Provider, String, String, String)> {
    let parts: Vec<String> = serde_json::from_str(occurrence_key.strip_prefix("direct:")?).ok()?;
    let [provider, account, calendar, event]: [String; 4] = parts.try_into().ok()?;
    let provider = match provider.as_str() {
        "google" => Provider::Google,
        "microsoft" => Provider::Microsoft,
        _ => return None,
    };
    (!account.is_empty() && !calendar.is_empty() && !event.is_empty())
        .then_some((provider, account, calendar, event))
}
/// The attendees of the one event a session is being prepared from, sorted
/// into sides by the account's own domain. Only Google events already synced
/// from a selected calendar; anything else, or any failure, reads nothing.
pub(crate) fn prepared_attendees(
    app: &tauri::AppHandle,
    occurrence_key: &str,
) -> Option<crate::speaker_name_suggestions::attendees::Roster> {
    let (provider, account, calendar, event) = direct_event_ref(occurrence_key)?;
    if provider != Provider::Google {
        return None;
    }
    let h = app.try_state::<Controller>()?.0.clone().ok()?;
    let (own, list) = h.attendees(&account, &calendar, &event, now()).ok()?;
    Some(crate::speaker_name_suggestions::attendees::Roster::classify(own.as_deref(), list))
}
/// The fingerprint of the repeating event the meeting being prepared is an
/// occurrence of: only a Google event already in a connected account's synced
/// copy, while the setting is on. Reads memory; makes no request.
pub(crate) fn prepared_series(
    app: &tauri::AppHandle,
    occurrence_key: &str,
) -> Option<crate::direct_calendar::SeriesFingerprint> {
    let (provider, account, calendar, event) = direct_event_ref(occurrence_key)?;
    let h = app.try_state::<Controller>()?.0.clone().ok()?;
    h.series_fingerprint(provider, &account, &calendar, &event)
}
/// Account tags of the Google accounts connected now; none while the setting
/// is off or no calendar host exists (a lab run).
pub(crate) fn series_account_tags(app: &tauri::AppHandle) -> Vec<String> {
    app.try_state::<Controller>()
        .and_then(|state| state.0.clone().ok())
        .map(|h| h.series_account_tags())
        .unwrap_or_default()
}
/// The same, or none when the calendar host could not be loaded: then which
/// accounts are connected is not known.
pub(crate) fn loaded_series_account_tags(app: &tauri::AppHandle) -> Option<Vec<String>> {
    let h = app.try_state::<Controller>()?.0.clone().ok()?;
    Some(h.series_account_tags())
}
/// Applies **Suggest a series for repeating meetings** to the sync.
pub(crate) fn set_series_hints(app: &tauri::AppHandle, on: bool) {
    if let Some(h) = app
        .try_state::<Controller>()
        .and_then(|state| state.0.clone().ok())
    {
        let _ = h.set_series_hints(on);
    }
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
/// Join: opens a synced meeting's own link in the default browser. The window
/// names the event, never a URL; the link is taken from the synced events and
/// checked again against the allowed meeting hosts before it is opened.
#[tauri::command]
pub(crate) fn open_meeting_link(
    window: tauri::WebviewWindow,
    state: tauri::State<Controller>,
    provider: Provider,
    account_id: String,
    calendar_id: String,
    event_id: String,
) -> Result<(), String> {
    main_only(&window)?;
    let status = host(&state)?.status().map_err(message)?;
    let url = joinable_link(
        &status.events,
        provider,
        &account_id,
        &calendar_id,
        &event_id,
    )
    .ok_or_else(|| "This meeting has no link TalkQTE can open.".to_string())?;
    open::that(url).map_err(|_| "The meeting link could not be opened.".to_string())
}
/// The event's meeting link, only if it still passes the host check.
pub(crate) fn joinable_link(
    events: &[crate::direct_calendar::Event],
    provider: Provider,
    account_id: &str,
    calendar_id: &str,
    event_id: &str,
) -> Option<String> {
    events
        .iter()
        .find(|e| {
            e.provider == provider
                && e.account_id == account_id
                && e.calendar_id == calendar_id
                && e.id == event_id
        })
        .and_then(|e| e.meeting_url.as_deref())
        .and_then(crate::direct_calendar::sync::meeting_url)
}

#[cfg(test)]
mod tests {
    use super::{direct_event_ref, joinable_link};
    #[test]
    fn only_well_formed_direct_keys_name_an_event() {
        assert_eq!(
            direct_event_ref(r#"direct:["google","acct-fictional","cal-1","evt-1"]"#),
            Some((
                Provider::Google,
                "acct-fictional".into(),
                "cal-1".into(),
                "evt-1".into()
            ))
        );
        for bad in [
            "0123abcd",
            r#"direct:["google","acct","cal"]"#,
            r#"direct:["apple","acct","cal","evt"]"#,
            r#"direct:["google","","cal","evt"]"#,
            "direct:not json",
        ] {
            assert!(direct_event_ref(bad).is_none(), "{bad}");
        }
    }
    use crate::direct_calendar::{Event, EventTime, Provider};

    fn event(id: &str, url: Option<&str>) -> Event {
        let at = |t: &str| EventTime::DateTime {
            date_time: t.into(),
        };
        Event {
            account_id: "acct-fictional".into(),
            provider: Provider::Google,
            calendar_id: "primary".into(),
            id: id.into(),
            title: "Fictional rota check-in".into(),
            start: at("2026-12-01T10:00:00Z"),
            end: at("2026-12-01T10:30:00Z"),
            meeting_url: url.map(Into::into),
            recurring_event_id: None,
        }
    }

    #[test]
    fn join_opens_only_the_named_events_own_allowed_link() {
        let events = vec![
            event("a", Some("https://meet.google.com/abc-defg-hij")),
            event("b", Some("https://example.com/not-a-meeting")),
            event("c", None),
        ];
        let join =
            |id: &str| joinable_link(&events, Provider::Google, "acct-fictional", "primary", id);
        assert_eq!(
            join("a").as_deref(),
            Some("https://meet.google.com/abc-defg-hij")
        );
        // A stored link that fails the host check, no link, or no such event.
        assert_eq!(join("b"), None);
        assert_eq!(join("c"), None);
        assert_eq!(join("missing"), None);
        assert_eq!(
            joinable_link(
                &events,
                Provider::Microsoft,
                "acct-fictional",
                "primary",
                "a"
            ),
            None
        );
    }
}
