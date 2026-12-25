//! A series suggested by the calendar: the notebook's commands.
//!
//! After a session prepared from a repeating Google Calendar event is saved,
//! its saved meeting is counted under that event's fingerprint. Once two are,
//! the ended session and those meetings in Meetings offer, once, to link
//! them. Nothing links without a press, nothing is asked while a session
//! runs, and a title is never compared.
//!
//! Lock order: the calendar is read first and its lock released; the session
//! lock and then the history lock follow, never one inside the calendar's.
//! The page receives saved-meeting IDs, dates and a series name only.
use crate::{
    direct_calendar::SeriesFingerprint,
    meeting_history::{CalendarSeriesOffer, MeetingRef, Series, Store},
    settings::Store as SettingsStore,
    AppState,
};
use serde::Serialize;
use std::sync::Mutex;
use tauri::{Emitter, Manager};

/// The meeting the session's save added to a series after an earlier yes,
/// with that series: memory only, for the ended session's "Added to" line.
#[derive(Default)]
pub(crate) struct Joined(Mutex<Option<(String, String)>>);

impl Joined {
    pub(crate) fn clear(&self) {
        if let Ok(mut joined) = self.0.lock() {
            *joined = None;
        }
    }
}

/// What the page shows for one saved meeting: an offer, the line after an
/// earlier yes, or neither.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct View {
    #[serde(skip_serializing_if = "Option::is_none")]
    offer: Option<CalendarSeriesOffer>,
    #[serde(skip_serializing_if = "Option::is_none")]
    joined: Option<Series>,
}

fn main_only(window: &tauri::WebviewWindow) -> Result<(), String> {
    (window.label() == "main")
        .then_some(())
        .ok_or_else(|| "Only the notebook can use kept meetings.".into())
}

pub(crate) fn setting_on(app: &tauri::AppHandle) -> bool {
    app.try_state::<SettingsStore>()
        .is_some_and(|store| store.saved().suggest_calendar_series)
}

/// The session's saved meeting was written: if the session started from an
/// occurrence of a repeating event, counts the meeting under that event, or
/// adds it to the series an earlier yes made. Returns whether the list of
/// meetings changed. A failure counts nothing and is not reported: the
/// meeting is saved either way and can be linked by hand.
pub(crate) fn record_saved(
    store: &Store,
    joined: &Joined,
    fingerprint: Option<SeriesFingerprint>,
    connected: &[String],
    meeting_id: &str,
) -> bool {
    let Some(fingerprint) = fingerprint else {
        return false;
    };
    // The account was disconnected, or the setting turned off, since Start.
    if !connected.iter().any(|tag| tag == fingerprint.account()) {
        return false;
    }
    match store.record_calendar_occurrence(&fingerprint, meeting_id) {
        Ok(Some(series)) => {
            if let Ok(mut joined) = joined.0.lock() {
                *joined = Some((meeting_id.to_owned(), series.id));
            }
            true
        }
        Ok(None) => true,
        Err(_) => false,
    }
}

/// `record_saved` for the running app, after a session's meeting is kept.
pub(crate) fn session_kept(app: &tauri::AppHandle, session: u64, meeting_id: &str) {
    let fingerprint = app
        .try_state::<crate::prepared_meetings::Store>()
        .and_then(|prepared| prepared.take_series(session));
    if fingerprint.is_none() || !setting_on(app) {
        return;
    }
    let connected = crate::direct_calendar_commands::series_account_tags(app);
    let (Some(store), Some(joined)) = (app.try_state::<Store>(), app.try_state::<Joined>()) else {
        return;
    };
    if record_saved(&store, &joined, fingerprint, &connected, meeting_id) {
        let _ = app.emit_to("main", "meeting-history:changed", ());
    }
}

/// What to show for `meeting_id`. Nothing while a session is starting,
/// running or paused, whatever page asks.
pub(crate) fn view(
    store: &Store,
    joined: &Joined,
    live: bool,
    connected: &[String],
    meeting_id: &str,
    after_stop: bool,
) -> View {
    if live {
        return View::default();
    }
    let offer = store
        .calendar_series_offer(meeting_id, after_stop, connected)
        .ok()
        .flatten();
    // The line after an earlier yes belongs to the ended session, and only
    // while that series still holds the meeting.
    let joined = after_stop
        .then(|| joined.0.lock().ok()?.clone())
        .flatten()
        .filter(|(meeting, _)| meeting == meeting_id)
        .and_then(|(_, series_id)| {
            store
                .list_series()
                .ok()?
                .series
                .into_iter()
                .find(|s| s.id == series_id && s.meeting_ids.iter().any(|id| id == meeting_id))
        });
    View { offer, joined }
}

fn live(app: &tauri::AppHandle) -> bool {
    app.state::<AppState>()
        .0
        .lock()
        .map(|runtime| runtime.live_session_open())
        .unwrap_or(true)
}

async fn blocking<T: Send + 'static>(
    app: &tauri::AppHandle,
    work: impl FnOnce(&Store, &Joined) -> T + Send + 'static,
) -> Result<T, String> {
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        work(&app.state::<Store>(), &app.state::<Joined>())
    })
    .await
    .map_err(|_| "Kept meetings are unavailable.".to_string())
}

#[tauri::command]
pub(crate) async fn calendar_series_state(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    meeting_id: String,
    after_stop: bool,
) -> Result<View, String> {
    main_only(&window)?;
    let connected = crate::direct_calendar_commands::series_account_tags(&app);
    let live = live(&app);
    blocking(&app, move |store, joined| {
        view(store, joined, live, &connected, &meeting_id, after_stop)
    })
    .await
}

/// **Link meetings** or **Add to series**. `members` and `series_id` are what
/// the offer showed; anything that changed since refuses the press.
#[tauri::command]
pub(crate) async fn accept_calendar_series(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    meeting_id: String,
    members: Vec<MeetingRef>,
    series_id: Option<String>,
) -> Result<Series, String> {
    main_only(&window)?;
    let connected = crate::direct_calendar_commands::series_account_tags(&app);
    if live(&app) {
        return Err(crate::meeting_history::Error::CalendarSeriesStale
            .message()
            .into());
    }
    let series = blocking(&app, move |store, _| {
        store.accept_calendar_series(&meeting_id, &members, series_id.as_deref(), &connected)
    })
    .await?
    .map_err(|error| error.message().to_string())?;
    let _ = app.emit_to("main", "meeting-history:changed", ());
    Ok(series)
}

/// **Not a series**.
#[tauri::command]
pub(crate) async fn decline_calendar_series(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    meeting_id: String,
) -> Result<(), String> {
    main_only(&window)?;
    blocking(&app, move |store, _| {
        store.decline_calendar_series(&meeting_id)
    })
    .await?
    .map_err(|error| error.message().to_string())?;
    let _ = app.emit_to("main", "meeting-history:changed", ());
    Ok(())
}

/// Removes what is held for one calendar account (it was disconnected), or
/// for every account (`None`: the setting was turned off): the fingerprint
/// of a prepared meeting or a started session, and the records in the list
/// of meetings. If that write fails the records stay in the file, unused:
/// no offer is made for an account that is not connected, and the next
/// launch removes them.
pub(crate) fn forget(app: &tauri::AppHandle, account_id: Option<&str>) {
    let tag = account_id.map(SeriesFingerprint::account_tag);
    crate::forget_calendar_series(app, tag.as_deref());
    if let Some(store) = app.try_state::<Store>() {
        let _ = match &tag {
            Some(tag) => store.remove_calendar_series_account(tag),
            None => store.clear_calendar_series(),
        };
    }
    if tag.is_none() {
        if let Some(joined) = app.try_state::<Joined>() {
            joined.clear();
        }
    }
    let _ = app.emit_to("main", "meeting-history:changed", ());
}

/// At launch, before anything is shown: applies the saved setting to the
/// calendar sync and removes records of accounts no longer connected (all of
/// them while the setting is off).
pub(crate) fn at_launch(app: &tauri::AppHandle) {
    crate::direct_calendar_commands::set_series_hints(app, setting_on(app));
    let connected = crate::direct_calendar_commands::series_account_tags(app);
    if let Some(store) = app.try_state::<Store>() {
        let _ = store.retain_calendar_series_accounts(&connected);
    }
}

/// Whether TalkQTE offers to link meetings from the same repeating event.
#[tauri::command]
pub(crate) fn suggest_calendar_series(
    window: tauri::WebviewWindow,
    store: tauri::State<SettingsStore>,
) -> Result<bool, String> {
    main_only(&window)?;
    Ok(store.saved().suggest_calendar_series)
}

/// Turns the suggestion on or off. Saved. Off stops asking the calendar which
/// repeating event an event belongs to and removes every fingerprint, in
/// memory and in the list of meetings.
#[tauri::command]
pub(crate) fn set_suggest_calendar_series(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    store: tauri::State<SettingsStore>,
    enabled: bool,
) -> Result<bool, String> {
    main_only(&window)?;
    store.record(|settings| settings.suggest_calendar_series = enabled);
    crate::direct_calendar_commands::set_series_hints(&app, enabled);
    if !enabled {
        forget(&app, None);
    }
    Ok(store.saved().suggest_calendar_series)
}
