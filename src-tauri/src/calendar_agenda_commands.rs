//! Main-only agenda IPC. OS work never holds the session mutex; calendar events
//! are emitted only to main, never added to engine/companion snapshots.
use crate::{
    calendar::{CalendarSource, PermissionStatus},
    calendar_agenda::{self as agenda, Snapshot, Ticket},
    calendar_commands::CalendarBackend,
    AppState,
};
use std::time::{Duration, Instant};
use tauri::{Emitter, Manager};

/// Bounded cadence for background OS authorization checks while the agenda is
/// enabled. Explicit user actions (returning to the app, Check again, turning
/// on the agenda) always check immediately without waiting for this interval.
const AUTH_POLL: Duration = Duration::from_secs(3);

fn auth_poll_due(last_poll: Option<Instant>, now: Instant) -> bool {
    last_poll.is_none_or(|last| now.saturating_duration_since(last) >= AUTH_POLL)
}

fn main_only(window: &tauri::WebviewWindow) -> Result<(), String> {
    (window.label() == "main")
        .then_some(())
        .ok_or_else(|| "Only the notebook can use the agenda.".into())
}
fn supported() -> bool {
    cfg!(target_os = "macos") && !crate::settings::lab_run()
}
fn horizon() -> agenda::Horizon {
    let now = crate::calendar::now_epoch_secs();
    #[cfg(target_os = "macos")]
    {
        crate::calendar_agenda_macos::horizon(now, None)
            .unwrap_or_else(|| agenda::Horizon::utc(now))
    }
    #[cfg(not(target_os = "macos"))]
    {
        agenda::Horizon::utc(now)
    }
}
fn snapshot_fresh(app: &tauri::AppHandle) -> Result<Snapshot, String> {
    let state = app.state::<AppState>();
    snapshot_with(
        &state,
        supported(),
        || {
            app.state::<CalendarBackend>()
                .0
                .refresh_authorization_status()
        },
        horizon,
    )
}
fn clock_snapshot(app: &tauri::AppHandle) -> Result<Snapshot, String> {
    let state = app.state::<AppState>();
    clock_snapshot_with(&state, horizon)
}
fn clock_snapshot_with(
    state: &AppState,
    clock: impl FnOnce() -> agenda::Horizon,
) -> Result<Snapshot, String> {
    let revision = {
        let runtime = state.0.lock().map_err(|_| "The agenda is unavailable.")?;
        runtime.calendar_agenda.snapshot.revision
    };
    let clock = clock();
    let mut runtime = state.0.lock().map_err(|_| "The agenda is unavailable.")?;
    if runtime.calendar_agenda.snapshot.revision == revision {
        runtime.calendar_agenda.clock(clock);
    }
    let live = runtime.live_session_open();
    let prompts = runtime.calendar.enabled();
    Ok(runtime.calendar_agenda.view(Instant::now(), live, prompts))
}
fn view_snapshot(app: &tauri::AppHandle) -> Result<Snapshot, String> {
    let state = app.state::<AppState>();
    let mut runtime = state.0.lock().map_err(|_| "The agenda is unavailable.")?;
    let live = runtime.live_session_open();
    let prompts = runtime.calendar.enabled();
    Ok(runtime.calendar_agenda.view(Instant::now(), live, prompts))
}
/// Authorization and local-clock reads stay outside the session lock. The seam
/// permits held fictional reads without constructing a Tauri app or EventKit.
fn snapshot_with(
    state: &AppState,
    available: bool,
    authorization: impl FnOnce() -> PermissionStatus,
    clock: impl FnOnce() -> agenda::Horizon,
) -> Result<Snapshot, String> {
    let (enabled, revision) = {
        let runtime = state.0.lock().map_err(|_| "The agenda is unavailable.")?;
        (
            runtime.calendar_agenda.enabled(),
            runtime.calendar_agenda.snapshot.revision,
        )
    };
    let permission = if !available {
        PermissionStatus::Unavailable
    } else if enabled {
        authorization()
    } else {
        PermissionStatus::Off
    };
    let clock = clock();
    let mut runtime = state.0.lock().map_err(|_| "The agenda is unavailable.")?;
    // A newer enable, reset, filter, clock, permission or worker result wins
    // over this out-of-lock observation. Never retire its ticket or cache.
    if runtime.calendar_agenda.snapshot.revision == revision {
        runtime.calendar_agenda.clock(clock);
        let permission = if !available {
            PermissionStatus::Unavailable
        } else if runtime.calendar_agenda.enabled() {
            permission
        } else {
            PermissionStatus::Off
        };
        runtime.calendar_agenda.permission(permission);
    }
    let live = runtime.live_session_open();
    let prompts = runtime.calendar.enabled();
    Ok(runtime.calendar_agenda.view(Instant::now(), live, prompts))
}

fn emit(app: &tauri::AppHandle, snapshot: &Snapshot) {
    let _ = app.emit_to("main", "calendar:agenda-changed", snapshot);
}
pub(crate) fn emit_current(app: &tauri::AppHandle) {
    if let Ok(snapshot) = snapshot_fresh(app) {
        emit(app, &snapshot);
    }
}
fn begin(app: &tauri::AppHandle) -> Option<Ticket> {
    let state = app.state::<AppState>();
    let mut runtime = state.0.lock().ok()?;
    let live = runtime.live_session_open();
    runtime.calendar_agenda.begin(Instant::now(), live)
}
fn dispatch(app: &tauri::AppHandle) {
    if let Some(ticket) = begin(app) {
        if let Ok(snapshot) = view_snapshot(app) {
            emit(app, &snapshot);
        }
        let app = app.clone();
        tauri::async_runtime::spawn_blocking(move || worker(&app, ticket));
    }
}
fn read(
    backend: &dyn CalendarSource,
    ticket: &Ticket,
) -> (PermissionStatus, Result<agenda::Batch, agenda::ReadError>) {
    if ticket.cancelled() {
        return (PermissionStatus::Off, Err(agenda::ReadError::Cancelled));
    }
    let mut auth = backend.refresh_authorization_status();
    // An explicit request asks macOS whenever access is not confirmed: after
    // the person has decided, macOS answers without a prompt, so a switch
    // turned on in System Settings while TalkQTE runs applies without a
    // restart, even when EventKit still reports the old status.
    if matches!(auth, PermissionStatus::Off | PermissionStatus::Denied)
        && ticket.request_permission
        && !ticket.cancelled()
    {
        auth = backend.request_access();
    }
    if ticket.cancelled() {
        return (auth, Err(agenda::ReadError::Cancelled));
    }
    if auth != PermissionStatus::Connected {
        return (auth, Err(agenda::ReadError::Unavailable));
    }
    let result = backend.agenda(ticket);
    // Revocation during enumeration wins before accepting any projected fields.
    (backend.verify_authorization_after_read(), result)
}
fn worker(app: &tauri::AppHandle, mut ticket: Ticket) {
    loop {
        let (auth, result) = read(app.state::<CalendarBackend>().0.as_ref(), &ticket);
        let state = app.state::<AppState>();
        if let Ok(mut runtime) = state.0.lock() {
            runtime.calendar_agenda.finish(
                &ticket,
                auth,
                result,
                Instant::now(),
                crate::calendar::now_epoch_secs(),
            );
        }
        if let Ok(snapshot) = view_snapshot(app) {
            emit(app, &snapshot);
        }
        let Some(next) = begin(app) else {
            break;
        };
        ticket = next;
    }
}
#[tauri::command]
pub(crate) fn calendar_agenda(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
) -> Result<Snapshot, String> {
    main_only(&window)?;
    let value = snapshot_fresh(&app)?;
    emit(&app, &value);
    Ok(value)
}
#[tauri::command]
pub(crate) fn set_calendar_agenda(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    enabled: bool,
) -> Result<Snapshot, String> {
    main_only(&window)?;
    if !supported() {
        return snapshot_fresh(&app);
    }
    let enable_revision = {
        let state = app.state::<AppState>();
        let mut runtime = state.0.lock().map_err(|_| "The agenda is unavailable.")?;
        let revision = runtime.calendar_agenda.set_enabled(enabled);
        crate::settings_commands::record(&app, |settings| settings.calendar_agenda = enabled);
        revision
    };
    let _ = snapshot_fresh(&app)?;
    if enabled {
        app.state::<AppState>()
            .0
            .lock()
            .map_err(|_| "The agenda is unavailable.")?
            .calendar_agenda
            .request_for_enable(enable_revision, Instant::now());
        dispatch(&app);
    }
    let value = view_snapshot(&app)?;
    emit(&app, &value);
    Ok(value)
}
#[tauri::command]
pub(crate) fn set_included_calendars(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    ids: Vec<String>,
) -> Result<Snapshot, String> {
    main_only(&window)?;
    let ids = agenda::included_ids(ids).map_err(str::to_owned)?;
    if !supported() {
        return snapshot_fresh(&app);
    }
    {
        let state = app.state::<AppState>();
        let mut runtime = state.0.lock().map_err(|_| "The agenda is unavailable.")?;
        runtime.calendar_agenda.set_ids(ids.clone());
        crate::settings_commands::record(&app, |settings| {
            settings.calendar_selected_ids = Some(ids)
        });
        runtime.calendar_agenda.request(false, Instant::now());
    }
    let _ = snapshot_fresh(&app)?;
    dispatch(&app);
    let value = view_snapshot(&app)?;
    emit(&app, &value);
    Ok(value)
}
#[tauri::command]
pub(crate) fn refresh_calendar_agenda(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
) -> Result<Snapshot, String> {
    main_only(&window)?;
    let _ = snapshot_fresh(&app)?;
    app.state::<AppState>()
        .0
        .lock()
        .map_err(|_| "The agenda is unavailable.")?
        .calendar_agenda
        .request(false, Instant::now());
    dispatch(&app);
    let value = view_snapshot(&app)?;
    emit(&app, &value);
    Ok(value)
}
pub(crate) fn resume(app: &tauri::AppHandle) {
    let before_revision = app
        .state::<AppState>()
        .0
        .lock()
        .ok()
        .map(|runtime| runtime.calendar_agenda.snapshot.revision);
    let Ok(value) = snapshot_fresh(app) else {
        return;
    };
    if before_revision.is_some_and(|prev| prev != value.revision) {
        emit(app, &value);
    }
    if !value.agenda_enabled || value.paused_while_live {
        return;
    }
    if let Ok(mut runtime) = app.state::<AppState>().0.lock() {
        runtime.calendar_agenda.resume(Instant::now());
    }
    dispatch(app);
}
pub(crate) fn install(app: &tauri::AppHandle) {
    if !supported() {
        return;
    }
    let app = app.clone();
    let _ = std::thread::Builder::new()
        .name("talkqte-agenda".into())
        .spawn(move || {
            let mut published = 0;
            let mut last_auth_poll: Option<Instant> = None;
            loop {
                std::thread::sleep(std::time::Duration::from_millis(500));
                let state = app.state::<AppState>();
                if !state
                    .0
                    .lock()
                    .is_ok_and(|runtime| runtime.calendar_agenda.enabled())
                {
                    last_auth_poll = None;
                    continue;
                }
                let signal = app.state::<CalendarBackend>().0.agenda_change_version();
                let now = Instant::now();
                let observed = if auth_poll_due(last_auth_poll, now) {
                    last_auth_poll = Some(now);
                    snapshot_fresh(&app)
                } else {
                    clock_snapshot(&app)
                };
                if observed.is_err() {
                    continue;
                }
                if let Ok(mut runtime) = state.0.lock() {
                    let live = runtime.live_session_open();
                    runtime.calendar_agenda.tick(Instant::now(), live, signal);
                }
                dispatch(&app);
                if let Ok(value) = view_snapshot(&app) {
                    if value.revision != published {
                        emit(&app, &value);
                        published = value.revision;
                    }
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calendar::CalendarEvent;
    use std::sync::atomic::{AtomicUsize, Ordering};
    #[test]
    fn held_authorization_read_cannot_retire_a_newer_enabled_refresh() {
        use std::sync::{mpsc, Arc, Mutex};
        for auth in [PermissionStatus::Off, PermissionStatus::Denied] {
            for ready in [false, true] {
                let state = Arc::new(AppState(Mutex::new(crate::Runtime::default())));
                let old_clock = agenda::Horizon::utc(1_800_000_000);
                let new_clock = agenda::Horizon::utc(1_800_086_400);
                {
                    let mut runtime = state.0.lock().unwrap();
                    runtime.calendar_agenda.clock(old_clock.clone());
                    runtime.calendar_agenda.set_enabled(true);
                    runtime
                        .calendar_agenda
                        .permission(PermissionStatus::Connected);
                }
                let (entered, started) = mpsc::channel();
                let (release, held) = mpsc::channel();
                let reader_state = state.clone();
                let reader = std::thread::spawn(move || {
                    snapshot_with(
                        &reader_state,
                        true,
                        || {
                            entered.send(()).unwrap();
                            held.recv().unwrap();
                            auth
                        },
                        || old_clock,
                    )
                    .unwrap()
                });
                started
                    .recv_timeout(std::time::Duration::from_secs(2))
                    .unwrap();
                let (ticket, revision) = {
                    let mut runtime = state.0.lock().unwrap();
                    let a = &mut runtime.calendar_agenda;
                    a.set_enabled(false);
                    a.set_enabled(true);
                    a.clock(new_clock.clone());
                    a.permission(PermissionStatus::Connected);
                    a.request(true, Instant::now());
                    let ticket = a.begin(Instant::now(), false).unwrap();
                    if ready {
                        let batch = agenda::Batch {
                            calendars: vec![agenda::CalendarSummary {
                                id: "atlas".into(),
                                title: "Atlas".into(),
                                source_label: "On this Mac".into(),
                                included: true,
                            }],
                            ..Default::default()
                        };
                        a.finish(
                            &ticket,
                            PermissionStatus::Connected,
                            Ok(batch),
                            Instant::now(),
                            1_800_086_400,
                        );
                    }
                    let revision = a.view(Instant::now(), false, false).revision;
                    (ticket, revision)
                };
                release.send(()).unwrap();
                let value = reader.join().unwrap();
                assert_eq!(
                    value.permission,
                    PermissionStatus::Connected,
                    "held old authorization must not overwrite newer opt-in"
                );
                assert_eq!(
                    value.sync_state,
                    if ready {
                        agenda::SyncState::Ready
                    } else {
                        agenda::SyncState::Loading
                    }
                );
                assert_eq!(value.today_local_date, new_clock.today);
                assert_eq!(value.revision, revision);
                if ready {
                    assert_eq!(value.calendars.len(), 1);
                    assert!(value.last_updated_epoch_ms.is_some());
                }
                assert!(
                    !ticket.cancelled(),
                    "held old authorization must not cancel the newer worker"
                );
            }
        }
    }
    #[test]
    fn fresh_authorization_applies_but_off_and_unavailable_never_read_the_source() {
        use std::sync::Mutex;
        let state = AppState(Mutex::new(crate::Runtime::default()));
        let clock = || agenda::Horizon::utc(1_800_000_000);
        let off = snapshot_with(
            &state,
            true,
            || panic!("off agenda must not read authorization"),
            clock,
        )
        .unwrap();
        assert_eq!(off.permission, PermissionStatus::Off);
        state.0.lock().unwrap().calendar_agenda.set_enabled(true);
        let denied = snapshot_with(&state, true, || PermissionStatus::Denied, clock).unwrap();
        assert_eq!(denied.permission, PermissionStatus::Denied);
        let connected = snapshot_with(&state, true, || PermissionStatus::Connected, clock).unwrap();
        assert_eq!(connected.permission, PermissionStatus::Connected);
        let unavailable = snapshot_with(
            &state,
            false,
            || panic!("lab/nonmac must not read authorization"),
            clock,
        )
        .unwrap();
        assert_eq!(unavailable.permission, PermissionStatus::Unavailable);
        assert!(unavailable.calendars.is_empty());
    }
    struct Fake {
        calls: AtomicUsize,
        revoke: bool,
        cancel_on_permission: bool,
        ticket: Ticket,
    }
    impl CalendarSource for Fake {
        fn authorization_status(&self) -> PermissionStatus {
            if self.revoke && self.calls.load(Ordering::SeqCst) > 0 {
                PermissionStatus::Denied
            } else if self.cancel_on_permission {
                PermissionStatus::Off
            } else {
                PermissionStatus::Connected
            }
        }
        fn request_access(&self) -> PermissionStatus {
            // Simulate a permission dialog completing after the user disables.
            self.ticket.cancel_for_test();
            PermissionStatus::Connected
        }
        fn agenda(&self, _: &Ticket) -> Result<agenda::Batch, agenda::ReadError> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            Ok(agenda::Batch::default())
        }
        fn upcoming_events(&self, _: i64, _: i64) -> Vec<CalendarEvent> {
            panic!("agenda must not widen prompt scan")
        }
    }
    fn ticket() -> Ticket {
        let mut a = agenda::Agenda::default();
        a.set_enabled(true);
        a.request(true, Instant::now());
        a.begin(Instant::now(), false).unwrap()
    }
    #[test]
    fn late_permission_completion_never_queries_after_disable() {
        let t = ticket();
        let fake = Fake {
            calls: AtomicUsize::new(0),
            revoke: false,
            cancel_on_permission: true,
            ticket: t.clone(),
        };
        assert_eq!(read(&fake, &t).1.unwrap_err(), agenda::ReadError::Cancelled);
        assert_eq!(fake.calls.load(Ordering::SeqCst), 0);
    }
    #[test]
    fn authorization_is_rechecked_after_projection() {
        let t = ticket();
        let fake = Fake {
            calls: AtomicUsize::new(0),
            revoke: true,
            cancel_on_permission: false,
            ticket: t.clone(),
        };
        assert_eq!(read(&fake, &t).0, PermissionStatus::Denied);
        assert_eq!(fake.calls.load(Ordering::SeqCst), 1);
    }
    #[test]
    fn already_cancelled_work_never_touches_source() {
        struct NoReads;
        impl CalendarSource for NoReads {
            fn authorization_status(&self) -> PermissionStatus {
                panic!("authorization read")
            }
            fn request_access(&self) -> PermissionStatus {
                panic!("permission request")
            }
            fn upcoming_events(&self, _: i64, _: i64) -> Vec<CalendarEvent> {
                panic!("event read")
            }
        }
        let t = ticket();
        t.cancel_for_test();
        assert_eq!(
            read(&NoReads, &t).1.unwrap_err(),
            agenda::ReadError::Cancelled
        );
    }
    #[test]
    fn unresolved_permission_request_error_survives_snapshot_recheck() {
        use std::sync::Mutex;
        let state = AppState(Mutex::new(crate::Runtime::default()));
        let clock = || agenda::Horizon::utc(1_800_000_000);
        let next_day = || agenda::Horizon::utc(1_800_086_400);
        let now = Instant::now();
        let ticket = {
            let mut runtime = state.0.lock().unwrap();
            runtime.calendar_agenda.clock(clock());
            runtime.calendar_agenda.set_enabled(true);
            runtime.calendar_agenda.request(true, now);
            runtime.calendar_agenda.begin(now, false).unwrap()
        };
        {
            let mut runtime = state.0.lock().unwrap();
            runtime.calendar_agenda.finish(
                &ticket,
                PermissionStatus::Off,
                Err(agenda::ReadError::Unavailable),
                now,
                0,
            );
        }
        let observed = snapshot_with(&state, true, || PermissionStatus::Off, clock).unwrap();
        assert_eq!(observed.permission, PermissionStatus::Off);
        assert_eq!(observed.sync_state, agenda::SyncState::Idle);
        assert_eq!(
            observed.error.as_deref(),
            Some(agenda::PERMISSION_PROMPT_ERROR)
        );
        let after_rollover =
            snapshot_with(&state, true, || PermissionStatus::Off, next_day).unwrap();
        assert_eq!(after_rollover.permission, PermissionStatus::Off);
        assert_eq!(
            after_rollover.error.as_deref(),
            Some(agenda::PERMISSION_PROMPT_ERROR)
        );
    }
    #[test]
    fn returning_or_check_again_recognizes_existing_full_access_without_restart() {
        use std::sync::Mutex;
        struct GrantedNoPrompt {
            reads: AtomicUsize,
        }
        impl CalendarSource for GrantedNoPrompt {
            fn authorization_status(&self) -> PermissionStatus {
                PermissionStatus::Connected
            }
            fn request_access(&self) -> PermissionStatus {
                panic!("already-granted Full Access must not re-prompt macOS");
            }
            fn agenda(&self, ticket: &Ticket) -> Result<agenda::Batch, agenda::ReadError> {
                self.reads.fetch_add(1, Ordering::SeqCst);
                Ok(agenda::Batch {
                    calendars: vec![agenda::CalendarSummary {
                        id: "atlas".into(),
                        title: "Atlas".into(),
                        source_label: "On this Mac".into(),
                        included: true,
                    }],
                    events: vec![agenda::Event {
                        occurrence_key: agenda::Event::key(
                            "atlas",
                            "fictional-check-in",
                            ticket.horizon.start + 60,
                            None,
                        ),
                        title: "Fictional Check-in".into(),
                        calendar_id: "atlas".into(),
                        calendar_title: "Atlas".into(),
                        is_all_day: false,
                        local_date: ticket.horizon.today.clone(),
                        end_local_date: ticket.horizon.today.clone(),
                        start_epoch_s: ticket.horizon.start + 60,
                        end_epoch_s: ticket.horizon.start + 1860,
                        has_meeting_link: true,
                    }],
                    truncated: false,
                })
            }
            fn upcoming_events(&self, _: i64, _: i64) -> Vec<CalendarEvent> {
                Vec::new()
            }
        }

        for starting in [PermissionStatus::Off, PermissionStatus::Denied] {
            let state = AppState(Mutex::new(crate::Runtime::default()));
            let clock = || agenda::Horizon::utc(1_800_000_000);
            let now = Instant::now();
            {
                let mut runtime = state.0.lock().unwrap();
                runtime.calendar_agenda.clock(clock());
                runtime.calendar_agenda.set_enabled(true);
                if starting == PermissionStatus::Off {
                    runtime.calendar_agenda.request(true, now);
                    let ticket = runtime.calendar_agenda.begin(now, false).unwrap();
                    runtime.calendar_agenda.finish(
                        &ticket,
                        PermissionStatus::Off,
                        Err(agenda::ReadError::Unavailable),
                        now,
                        0,
                    );
                } else {
                    runtime.calendar_agenda.permission(PermissionStatus::Denied);
                }
            }

            let backend = GrantedNoPrompt {
                reads: AtomicUsize::new(0),
            };
            let refreshed = snapshot_with(
                &state,
                true,
                || backend.refresh_authorization_status(),
                clock,
            )
            .unwrap();
            assert_eq!(refreshed.permission, PermissionStatus::Connected);
            assert_eq!(refreshed.error, None);

            let ticket = {
                let mut runtime = state.0.lock().unwrap();
                runtime.calendar_agenda.resume(now);
                runtime.calendar_agenda.begin(now, false).unwrap()
            };
            assert!(!ticket.request_permission);
            let (auth, result) = read(&backend, &ticket);
            assert_eq!(auth, PermissionStatus::Connected);
            assert_eq!(backend.reads.load(Ordering::SeqCst), 1);
            let mut runtime = state.0.lock().unwrap();
            runtime
                .calendar_agenda
                .finish(&ticket, auth, result, now, 1_800_000_000);
            let view = runtime.calendar_agenda.view(now, false, false);
            assert_eq!(view.sync_state, agenda::SyncState::Ready);
            assert_eq!(view.events.len(), 1);
            assert_eq!(view.events[0].title, "Fictional Check-in");
        }
    }
    #[test]
    fn background_auth_poll_cadence_bounds_queries_while_clock_rollover_stays_live() {
        use std::sync::Mutex;
        let now = Instant::now();
        assert!(auth_poll_due(None, now));
        assert!(!auth_poll_due(Some(now), now + Duration::from_millis(500)));
        assert!(!auth_poll_due(Some(now), now + Duration::from_millis(2999)));
        assert!(auth_poll_due(Some(now), now + AUTH_POLL));

        let state = AppState(Mutex::new(crate::Runtime::default()));
        let day1 = || agenda::Horizon::utc(1_800_000_000);
        let day2 = || agenda::Horizon::utc(1_800_086_400);
        {
            let mut runtime = state.0.lock().unwrap();
            runtime.calendar_agenda.clock(day1());
            runtime.calendar_agenda.set_enabled(true);
            runtime.calendar_agenda.request(true, now);
            let ticket = runtime.calendar_agenda.begin(now, false).unwrap();
            runtime.calendar_agenda.finish(
                &ticket,
                PermissionStatus::Off,
                Err(agenda::ReadError::Unavailable),
                now,
                0,
            );
        }
        let rolled = clock_snapshot_with(&state, day2).unwrap();
        assert_eq!(rolled.today_local_date, day2().today);
        assert_eq!(rolled.permission, PermissionStatus::Off);
        assert_eq!(
            rolled.error.as_deref(),
            Some(agenda::PERMISSION_PROMPT_ERROR)
        );
    }
    #[test]
    fn post_projection_revocation_uses_fresh_verification_not_stale_cached_status() {
        use std::sync::Mutex;
        struct StaleCacheAfterRead {
            reads: AtomicUsize,
            fresh_verifications: AtomicUsize,
        }
        impl CalendarSource for StaleCacheAfterRead {
            fn authorization_status(&self) -> PermissionStatus {
                // Models a live EKDaemonConnection still returning cached Full Access
                // after revocation until the store handle is dropped.
                PermissionStatus::Connected
            }
            fn refresh_authorization_status(&self) -> PermissionStatus {
                if self.reads.load(Ordering::SeqCst) > 0 {
                    PermissionStatus::Denied
                } else {
                    PermissionStatus::Connected
                }
            }
            fn verify_authorization_after_read(&self) -> PermissionStatus {
                self.fresh_verifications.fetch_add(1, Ordering::SeqCst);
                PermissionStatus::Denied
            }
            fn request_access(&self) -> PermissionStatus {
                PermissionStatus::Denied
            }
            fn agenda(&self, ticket: &Ticket) -> Result<agenda::Batch, agenda::ReadError> {
                self.reads.fetch_add(1, Ordering::SeqCst);
                Ok(agenda::Batch {
                    calendars: vec![agenda::CalendarSummary {
                        id: "atlas".into(),
                        title: "Atlas".into(),
                        source_label: "On this Mac".into(),
                        included: true,
                    }],
                    events: vec![agenda::Event {
                        occurrence_key: agenda::Event::key(
                            "atlas",
                            "fictional-revoked-sync",
                            ticket.horizon.start + 60,
                            None,
                        ),
                        title: "Fictional Revoked Sync".into(),
                        calendar_id: "atlas".into(),
                        calendar_title: "Atlas".into(),
                        is_all_day: false,
                        local_date: ticket.horizon.today.clone(),
                        end_local_date: ticket.horizon.today.clone(),
                        start_epoch_s: ticket.horizon.start + 60,
                        end_epoch_s: ticket.horizon.start + 1860,
                        has_meeting_link: true,
                    }],
                    truncated: false,
                })
            }
            fn upcoming_events(&self, _: i64, _: i64) -> Vec<CalendarEvent> {
                Vec::new()
            }
        }

        let state = AppState(Mutex::new(crate::Runtime::default()));
        let now = Instant::now();
        let ticket = {
            let mut runtime = state.0.lock().unwrap();
            runtime
                .calendar_agenda
                .clock(agenda::Horizon::utc(1_800_000_000));
            runtime.calendar_agenda.set_enabled(true);
            runtime
                .calendar_agenda
                .permission(PermissionStatus::Connected);
            runtime.calendar_agenda.request(false, now);
            runtime.calendar_agenda.begin(now, false).unwrap()
        };
        let backend = StaleCacheAfterRead {
            reads: AtomicUsize::new(0),
            fresh_verifications: AtomicUsize::new(0),
        };
        let (auth, result) = read(&backend, &ticket);
        assert_eq!(backend.reads.load(Ordering::SeqCst), 1);
        assert_eq!(backend.fresh_verifications.load(Ordering::SeqCst), 1);
        assert_eq!(auth, PermissionStatus::Denied);

        let mut runtime = state.0.lock().unwrap();
        runtime
            .calendar_agenda
            .finish(&ticket, auth, result, now, 1_800_000_000);
        let view = runtime.calendar_agenda.view(now, false, false);
        assert_eq!(view.permission, PermissionStatus::Denied);
        assert!(view.events.is_empty());
        assert!(view.calendars.is_empty());
    }
}
