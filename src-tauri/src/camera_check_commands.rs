//! Main-window-only Tauri IPC and native lifecycle watchdog for the optional
//! Settings camera preview.
//!
//! Lock ordering invariant: `AppState` is always acquired BEFORE
//! `camera_check::Controller` whenever both are needed (`AppState` ->
//! `camera_check`). Native blocking teardown and AVFoundation calls always run
//! outside both locks. Poisoned mutexes fail closed.

use crate::{
    camera_check::{
        self, CleanupWork, Controller, Frame, FrameSink, Snapshot, StartWork, StopTarget,
        WATCHDOG_POLL,
    },
    AppState,
};
use std::{sync::Arc, time::Instant};
use tauri::{Emitter, Manager};

const EVENT_CHANGED: &str = "camera-check:changed";

fn main_only(window: &tauri::WebviewWindow) -> Result<(), String> {
    (window.label() == "main")
        .then_some(())
        .ok_or_else(|| "Only the notebook window can use camera preview.".into())
}

fn emit_changed<R: tauri::Runtime>(app: &tauri::AppHandle<R>, snapshot: &Snapshot) {
    let _ = app.emit_to("main", EVENT_CHANGED, snapshot);
}

fn mic_or_dictation_busy(
    mic_busy: &impl Fn() -> bool,
    dictation_busy: &impl Fn() -> bool,
) -> Option<&'static str> {
    if mic_busy() {
        return Some("Stop the microphone check before starting camera preview.");
    }
    if dictation_busy() {
        return Some("Stop note dictation before starting camera preview.");
    }
    None
}

/// Atomic pre-call camera start admission under strict `AppState` ->
/// `camera_check` lock order, failing closed on poisoned `AppState` and
/// re-checking concurrent mic/dictation after reservation before any worker is
/// spawned.
pub(crate) fn admit_camera_start(
    state: &AppState,
    controller: &Controller,
    mic_busy: impl Fn() -> bool,
    dictation_busy: impl Fn() -> bool,
    device_id: Option<String>,
    request_id: Option<String>,
    now: Instant,
) -> Result<(Snapshot, Option<StartWork>), String> {
    let (snap, work) = {
        let runtime = state
            .0
            .lock()
            .map_err(|_| "The session is unavailable.".to_string())?;
        let pre_call_busy = if runtime.live_session_open() {
            Some("Stop the active live session before starting camera preview.")
        } else {
            mic_or_dictation_busy(&mic_busy, &dictation_busy)
        };
        controller.begin_start(device_id, request_id, pre_call_busy, now)?
    };
    if let Some(work) = work {
        // Post-reserve check closes races with mic/dictation starts that do
        // not hold `AppState` while flipping their own active flags.
        if let Some(reason) = mic_or_dictation_busy(&mic_busy, &dictation_busy) {
            let refused = controller.cancel_unstarted_reservation(work.generation, reason);
            return Ok((refused, None));
        }
        return Ok((snap, Some(work)));
    }
    Ok((snap, None))
}

pub(crate) struct SelectRequest<'a> {
    pub preview_id: &'a str,
    pub device_id: &'a str,
    pub request_id: Option<String>,
}

/// Atomic pre-call camera device-switch admission under `AppState` ->
/// `camera_check` lock order, failing closed on poisoned `AppState`.
pub(crate) fn admit_camera_select(
    state: &AppState,
    controller: &Controller,
    mic_busy: impl Fn() -> bool,
    dictation_busy: impl Fn() -> bool,
    request: SelectRequest<'_>,
    now: Instant,
) -> Result<(Snapshot, Option<StartWork>), String> {
    let runtime = state
        .0
        .lock()
        .map_err(|_| "The session is unavailable.".to_string())?;
    let pre_call_busy = if runtime.live_session_open() {
        Some("Stop the active live session before starting camera preview.")
    } else {
        mic_or_dictation_busy(&mic_busy, &dictation_busy)
    };
    controller.begin_select_device(
        request.preview_id,
        request.device_id,
        request.request_id,
        pre_call_busy,
        now,
    )
}

struct TauriFrameSink {
    app: tauri::AppHandle,
    controller: Controller,
    generation: u64,
}

impl FrameSink for TauriFrameSink {
    fn on_frame(&self, width: u32, height: u32, jpeg: &[u8]) {
        self.controller
            .ingest_frame(self.generation, width, height, jpeg, Instant::now());
    }

    fn on_disconnected(&self) {
        if let Some((snap, cleanup)) =
            self.controller
                .report_runtime_fault(self.generation, true, None)
        {
            emit_changed(&self.app, &snap);
            if let Some(work) = cleanup {
                spawn_cleanup(self.app.clone(), self.controller.clone(), work);
            }
        }
    }

    fn on_runtime_error(&self, message: String) {
        if let Some((snap, cleanup)) =
            self.controller
                .report_runtime_fault(self.generation, false, Some(message))
        {
            emit_changed(&self.app, &snap);
            if let Some(work) = cleanup {
                spawn_cleanup(self.app.clone(), self.controller.clone(), work);
            }
        }
    }
}

fn spawn_start(app: tauri::AppHandle, controller: Controller, work: StartWork) {
    tauri::async_runtime::spawn_blocking(move || {
        let sink_app = app.clone();
        let sink_ctrl = controller.clone();
        let emitted = camera_check::execute_start_work(&controller, work, move |generation| {
            Arc::new(TauriFrameSink {
                app: sink_app,
                controller: sink_ctrl,
                generation,
            })
        });
        for snap in emitted {
            emit_changed(&app, &snap);
        }
    });
}

fn spawn_cleanup<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    controller: Controller,
    work: CleanupWork,
) {
    tauri::async_runtime::spawn_blocking(move || {
        if let Some(snap) = camera_check::execute_cleanup_work(&controller, work) {
            emit_changed(&app, &snap);
        }
    });
}

#[tauri::command]
pub(crate) fn camera_check_snapshot(
    window: tauri::WebviewWindow,
    controller: tauri::State<Controller>,
) -> Result<Snapshot, String> {
    main_only(&window)?;
    Ok(controller.snapshot())
}

#[tauri::command]
pub(crate) fn camera_check_start(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    controller: tauri::State<Controller>,
    device_id: Option<String>,
    request_id: Option<String>,
) -> Result<Snapshot, String> {
    main_only(&window)?;
    let (snap, work) = admit_camera_start(
        &app.state::<AppState>(),
        controller.inner(),
        || app.state::<crate::microphone::Controller>().is_busy(),
        || app.state::<crate::dictation::Controller>().is_active(),
        device_id,
        request_id,
        Instant::now(),
    )?;
    emit_changed(&app, &snap);
    if let Some(work) = work {
        spawn_start(app, controller.inner().clone(), work);
    }
    Ok(snap)
}

#[tauri::command]
pub(crate) fn camera_check_select_device(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    controller: tauri::State<Controller>,
    preview_id: String,
    device_id: String,
    request_id: Option<String>,
) -> Result<Snapshot, String> {
    main_only(&window)?;
    let (snap, work) = admit_camera_select(
        &app.state::<AppState>(),
        controller.inner(),
        || app.state::<crate::microphone::Controller>().is_busy(),
        || app.state::<crate::dictation::Controller>().is_active(),
        SelectRequest {
            preview_id: &preview_id,
            device_id: &device_id,
            request_id,
        },
        Instant::now(),
    )?;
    emit_changed(&app, &snap);
    if let Some(work) = work {
        spawn_start(app, controller.inner().clone(), work);
    }
    Ok(snap)
}

#[tauri::command]
pub(crate) fn camera_check_stop(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    controller: tauri::State<Controller>,
    preview_id: Option<String>,
    request_id: Option<String>,
) -> Result<Snapshot, String> {
    main_only(&window)?;
    let (snap, cleanup) = controller.request_stop(StopTarget::Exact {
        preview_id,
        request_id,
    })?;
    emit_changed(&app, &snap);
    if let Some(work) = cleanup {
        spawn_cleanup(app, controller.inner().clone(), work);
    }
    Ok(snap)
}

#[tauri::command]
pub(crate) fn camera_check_frame(
    window: tauri::WebviewWindow,
    controller: tauri::State<Controller>,
    preview_id: String,
    after_seq: u64,
) -> Result<Option<Frame>, String> {
    main_only(&window)?;
    Ok(controller.pull_frame(&preview_id, after_seq, Instant::now()))
}

#[tauri::command]
pub(crate) fn camera_check_heartbeat(
    window: tauri::WebviewWindow,
    controller: tauri::State<Controller>,
    preview_id: Option<String>,
    request_id: Option<String>,
) -> Result<bool, String> {
    main_only(&window)?;
    Ok(controller.heartbeat(preview_id.as_deref(), request_id.as_deref(), Instant::now()))
}

#[tauri::command]
pub(crate) fn open_camera_settings(window: tauri::WebviewWindow) -> Result<(), String> {
    main_only(&window)?;
    #[cfg(target_os = "macos")]
    {
        open::that("x-apple.systempreferences:com.apple.preference.security?Privacy_Camera")
            .map_err(|_| "Could not open System Settings.".to_string())?;
    }
    Ok(())
}

/// Asks any active camera preview to stop. Returns at once: the camera is
/// released when `Controller::try_not_capturing` says so. Call only once a
/// live start holds the start gate, which keeps a new preview from being
/// admitted.
pub(crate) fn release_for_live_session<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
) -> Result<(), String> {
    let controller = app.state::<Controller>().inner().clone();
    if controller.try_not_capturing() == Some(true) {
        return Ok(());
    }
    let (snap, cleanup) = controller.request_stop(StopTarget::Lifecycle)?;
    emit_changed(app, &snap);
    if let Some(work) = cleanup {
        spawn_cleanup(app.clone(), controller, work);
    }
    Ok(())
}

/// Nonblocking lifecycle stop for window close/hide/minimize and app exit.
pub(crate) fn stop_on_lifecycle<R: tauri::Runtime>(app: &tauri::AppHandle<R>) {
    let Some(controller) = app.try_state::<Controller>() else {
        return;
    };
    if controller.try_not_capturing() == Some(true) {
        return;
    }
    let ctrl = controller.inner().clone();
    if let Ok((snap, cleanup)) = ctrl.request_stop(StopTarget::Lifecycle) {
        emit_changed(app, &snap);
        if let Some(work) = cleanup {
            spawn_cleanup(app.clone(), ctrl, work);
        }
    }
}

/// Bounded native watchdog (500 ms poll) protecting against hidden/minimized
/// main windows, lost/reloaded frontends (10 s lease), and 15 min cap.
pub(crate) fn install(app: &tauri::AppHandle) {
    let app = app.clone();
    let _ = std::thread::Builder::new()
        .name("talkqte-camera-watch".into())
        .spawn(move || loop {
            std::thread::sleep(WATCHDOG_POLL);
            let Some(controller) = app.try_state::<Controller>() else {
                continue;
            };
            let Some(observed_generation) = controller.observe_active_generation() else {
                continue;
            };
            let window_visible = app.get_webview_window("main").is_some_and(|main| {
                main.is_visible().unwrap_or(false) && !main.is_minimized().unwrap_or(false)
            });
            if let Some((snap, cleanup)) = controller.poll_lifecycle_for_generation(
                observed_generation,
                Instant::now(),
                window_visible,
            ) {
                emit_changed(&app, &snap);
                if let Some(work) = cleanup {
                    spawn_cleanup(app.clone(), controller.inner().clone(), work);
                }
            }
        });
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::camera_check::{
        ActiveStream, CameraBackend, CleanupOutcome, NativeDevice, OpenError, Permission, State,
    };
    use std::sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc, Mutex,
    };
    use std::time::Duration;

    struct CountingStream {
        stops: Arc<AtomicUsize>,
        drain_gate: Option<(mpsc::Sender<()>, Mutex<mpsc::Receiver<bool>>)>,
    }
    impl ActiveStream for CountingStream {
        fn stop(self: Box<Self>) -> CleanupOutcome {
            if let Some((entered, release)) = &self.drain_gate {
                let _ = entered.send(());
                let confirmed = release.lock().unwrap().recv().unwrap_or(false);
                if !confirmed {
                    return CleanupOutcome::Unconfirmed(self);
                }
            }
            self.stops.fetch_add(1, Ordering::SeqCst);
            CleanupOutcome::Released
        }
    }

    struct TestCameraBackend {
        stops: Arc<AtomicUsize>,
        drain_gate: Mutex<Option<(mpsc::Sender<()>, mpsc::Receiver<bool>)>>,
    }
    impl TestCameraBackend {
        fn new(stops: Arc<AtomicUsize>) -> Arc<Self> {
            Arc::new(Self {
                stops,
                drain_gate: Mutex::new(None),
            })
        }
    }
    impl CameraBackend for TestCameraBackend {
        fn supported(&self) -> bool {
            true
        }
        fn request_permission(&self) -> Permission {
            Permission::Granted
        }
        fn list_devices(&self) -> Vec<NativeDevice> {
            vec![NativeDevice {
                native_id: "uid-1".into(),
                label: "Fictional Camera".into(),
                is_default: true,
            }]
        }
        fn open(
            &self,
            _: Option<&str>,
            _: Arc<dyn FrameSink>,
        ) -> Result<(NativeDevice, Box<dyn ActiveStream>), OpenError> {
            let drain_gate = self
                .drain_gate
                .lock()
                .unwrap()
                .take()
                .map(|(tx, rx)| (tx, Mutex::new(rx)));
            Ok((
                NativeDevice {
                    native_id: "uid-1".into(),
                    label: "Fictional Camera".into(),
                    is_default: true,
                },
                Box::new(CountingStream {
                    stops: Arc::clone(&self.stops),
                    drain_gate,
                }),
            ))
        }
    }

    struct NoopSink;
    impl FrameSink for NoopSink {
        fn on_frame(&self, _: u32, _: u32, _: &[u8]) {}
        fn on_disconnected(&self) {}
        fn on_runtime_error(&self, _: String) {}
    }

    /// A camera check showing its preview, on a fictional camera. Returns its
    /// controller and the count of released cameras.
    pub(crate) fn previewing() -> (Controller, Arc<AtomicUsize>) {
        let stops = Arc::new(AtomicUsize::new(0));
        let controller = Controller::new(TestCameraBackend::new(Arc::clone(&stops)));
        let (_, work) = controller
            .begin_start(None, None, None, Instant::now())
            .unwrap();
        camera_check::execute_start_work(&controller, work.unwrap(), |_| Arc::new(NoopSink));
        assert_eq!(controller.snapshot().state, State::Previewing);
        (controller, stops)
    }

    /// As `previewing`, on a camera that closes only once told to.
    pub(crate) fn previewing_until() -> (Controller, mpsc::Sender<bool>) {
        let backend = TestCameraBackend::new(Arc::default());
        let (entered, _) = mpsc::channel();
        let (close, closing) = mpsc::channel();
        *backend.drain_gate.lock().unwrap() = Some((entered, closing));
        let controller = Controller::new(backend);
        let (_, work) = controller
            .begin_start(None, None, None, Instant::now())
            .unwrap();
        camera_check::execute_start_work(&controller, work.unwrap(), |_| Arc::new(NoopSink));
        (controller, close)
    }

    /// No camera check, and no camera hardware behind it.
    pub(crate) fn no_camera() -> Controller {
        Controller::new(TestCameraBackend::new(Arc::default()))
    }

    #[test]
    fn poisoned_app_state_fails_closed_for_camera_start_and_select() {
        use std::panic::{catch_unwind, AssertUnwindSafe};
        let state = AppState(Mutex::new(crate::Runtime::default()));
        let _ = catch_unwind(AssertUnwindSafe(|| {
            let _guard = state.0.lock().unwrap();
            panic!("simulated runtime poison");
        }));
        let ctrl = Controller::new(TestCameraBackend::new(Arc::new(AtomicUsize::new(0))));
        assert!(admit_camera_start(
            &state,
            &ctrl,
            || false,
            || false,
            None,
            Some("req-poison".into()),
            Instant::now(),
        )
        .is_err());
        assert!(admit_camera_select(
            &state,
            &ctrl,
            || false,
            || false,
            SelectRequest {
                preview_id: "cam-1-1",
                device_id: "cam-1",
                request_id: None,
            },
            Instant::now(),
        )
        .is_err());
        assert_eq!(ctrl.try_not_capturing(), Some(true));
    }

    #[test]
    fn concurrent_camera_start_and_live_start_never_both_admit_in_either_order() {
        let stops = Arc::new(AtomicUsize::new(0));
        let ctrl = Controller::new(TestCameraBackend::new(Arc::clone(&stops)));
        let state = Arc::new(AppState(Mutex::new(crate::Runtime::default())));

        // Order 1: live start holds `AppState` and reserves `begin_live_start()`
        // after confirming `is_idle_for_live_admission() == Ok(true)`; a
        // concurrent `admit_camera_start` waiting on `AppState` MUST refuse
        // with `State::Busy` and never open hardware.
        let (live_locked_tx, live_locked_rx) = mpsc::channel();
        let (live_release_tx, live_release_rx) = mpsc::channel();
        let s1 = Arc::clone(&state);
        let c1 = ctrl.clone();
        let live_thread = std::thread::spawn(move || {
            let mut runtime = s1.0.lock().unwrap();
            assert_eq!(c1.is_idle_for_live_admission(), Ok(true));
            let ticket = runtime.begin_live_start().unwrap();
            live_locked_tx.send(()).unwrap();
            live_release_rx.recv().unwrap();
            drop(runtime);
            ticket
        });
        live_locked_rx.recv_timeout(Duration::from_secs(2)).unwrap();

        let s2 = Arc::clone(&state);
        let c2 = ctrl.clone();
        let cam_thread = std::thread::spawn(move || {
            admit_camera_start(
                &s2,
                &c2,
                || false,
                || false,
                None,
                Some("req-vs-live".into()),
                Instant::now(),
            )
            .unwrap()
        });
        live_release_tx.send(()).unwrap();
        let _live_ticket = live_thread.join().unwrap();
        let (cam_snap, cam_work) = cam_thread.join().unwrap();
        assert_eq!(cam_snap.state, State::Busy);
        assert!(cam_work.is_none());
        assert_eq!(ctrl.try_not_capturing(), Some(true));

        // Order 2: camera start wins `AppState` -> `camera_check` first, even
        // after an earlier `stop_for_live_session` saw idle; live admission
        // sees `is_idle_for_live_admission() == Ok(false)`, drops `AppState`,
        // retires/releases camera off-lock, and ONLY THEN acquires live start.
        let state2 = Arc::new(AppState(Mutex::new(crate::Runtime::default())));
        let ctrl2 = Controller::new(TestCameraBackend::new(Arc::clone(&stops)));
        let (snap_cam, work_cam) = admit_camera_start(
            &state2,
            &ctrl2,
            || false,
            || false,
            None,
            Some("req-cam-first".into()),
            Instant::now(),
        )
        .unwrap();
        assert_eq!(snap_cam.state, State::Starting);
        camera_check::execute_start_work(&ctrl2, work_cam.unwrap(), |_| Arc::new(NoopSink));
        assert_eq!(ctrl2.snapshot().state, State::Previewing);

        // Live admission under AppState sees camera is active -> refuses to
        // reserve until retired off-lock.
        {
            let runtime = state2.0.lock().unwrap();
            assert_eq!(ctrl2.is_idle_for_live_admission(), Ok(false));
            assert!(!runtime.live_session_open());
        }
        // Retire camera off-lock.
        let (_, cleanup) = ctrl2.request_stop(StopTarget::Lifecycle).unwrap();
        camera_check::execute_cleanup_work(&ctrl2, cleanup.unwrap());
        assert_eq!(stops.load(Ordering::SeqCst), 1);

        // Now live admission succeeds atomically under AppState -> camera_check.
        let _ticket2 = {
            let mut runtime = state2.0.lock().unwrap();
            assert_eq!(ctrl2.is_idle_for_live_admission(), Ok(true));
            runtime.begin_live_start().unwrap()
        };
        // Subsequent camera start is refused cleanly.
        let (after_live, after_work) = admit_camera_start(
            &state2,
            &ctrl2,
            || false,
            || false,
            None,
            Some("req-after-live".into()),
            Instant::now(),
        )
        .unwrap();
        assert_eq!(after_live.state, State::Busy);
        assert!(after_work.is_none());
    }

    #[test]
    fn post_reserve_recheck_refuses_camera_when_mic_starts_concurrently() {
        let state = AppState(Mutex::new(crate::Runtime::default()));
        let ctrl = Controller::new(TestCameraBackend::new(Arc::new(AtomicUsize::new(0))));
        let mic_flipped = AtomicBool::new(false);
        let calls = AtomicUsize::new(0);
        let (snap, work) = admit_camera_start(
            &state,
            &ctrl,
            || {
                // Returns false on pre-check, flips to true on post-reserve recheck.
                if calls.fetch_add(1, Ordering::SeqCst) == 0 {
                    false
                } else {
                    mic_flipped.store(true, Ordering::SeqCst);
                    true
                }
            },
            || false,
            None,
            Some("req-mic-race".into()),
            Instant::now(),
        )
        .unwrap();
        assert!(mic_flipped.load(Ordering::SeqCst));
        assert_eq!(snap.state, State::Busy);
        assert!(work.is_none());
        assert_eq!(ctrl.try_not_capturing(), Some(true));
    }

    #[test]
    fn live_admission_and_new_camera_start_wait_on_held_drain_then_complete_after_ack() {
        let stops = Arc::new(AtomicUsize::new(0));
        let backend = TestCameraBackend::new(Arc::clone(&stops));
        let (drain_entered_tx, drain_entered_rx) = mpsc::channel();
        let (drain_ack_tx, drain_ack_rx) = mpsc::channel();
        *backend.drain_gate.lock().unwrap() = Some((drain_entered_tx, drain_ack_rx));

        let state = Arc::new(AppState(Mutex::new(crate::Runtime::default())));
        let ctrl = Controller::new(backend);

        let (_, work) = admit_camera_start(
            &state,
            &ctrl,
            || false,
            || false,
            None,
            Some("req-drain-live".into()),
            Instant::now(),
        )
        .unwrap();
        camera_check::execute_start_work(&ctrl, work.unwrap(), |_| Arc::new(NoopSink));
        assert_eq!(ctrl.snapshot().state, State::Previewing);

        let (stopping, cleanup) = ctrl.request_stop(StopTarget::Lifecycle).unwrap();
        assert_eq!(stopping.state, State::Stopping);

        let cleanup_ctrl = ctrl.clone();
        let cleanup_thread = std::thread::spawn(move || {
            camera_check::execute_cleanup_work(&cleanup_ctrl, cleanup.unwrap())
        });
        drain_entered_rx
            .recv_timeout(Duration::from_secs(2))
            .unwrap();

        // While drain is held: live admission under AppState sees camera busy,
        // and a new camera start is refused.
        {
            let _runtime = state.0.lock().unwrap();
            assert_eq!(ctrl.is_idle_for_live_admission(), Ok(false));
        }
        assert!(admit_camera_start(
            &state,
            &ctrl,
            || false,
            || false,
            None,
            Some("req-during-held-drain".into()),
            Instant::now(),
        )
        .is_err());

        // Spawn live waiter that blocks on `wait_released` and then admits under
        // `AppState -> camera_check` lock order once released.
        let (live_admitted_tx, live_admitted_rx) = mpsc::channel();
        let wait_ctrl = ctrl.clone();
        let wait_state = Arc::clone(&state);
        let live_waiter = std::thread::spawn(move || {
            assert!(wait_ctrl.wait_released(Duration::from_secs(2)));
            let mut runtime = wait_state.0.lock().unwrap();
            assert_eq!(wait_ctrl.is_idle_for_live_admission(), Ok(true));
            let ticket = runtime.begin_live_start().unwrap();
            let _ = live_admitted_tx.send(());
            ticket
        });

        // Live waiter must still be waiting while drain is held.
        assert!(live_admitted_rx
            .recv_timeout(Duration::from_millis(50))
            .is_err());

        // Acknowledge drain -> cleanup emits Off and live admission unblocks.
        drain_ack_tx.send(true).unwrap();
        let done = cleanup_thread.join().unwrap().unwrap();
        assert_eq!(done.state, State::Off);
        live_admitted_rx
            .recv_timeout(Duration::from_secs(2))
            .unwrap();
        let _ticket = live_waiter.join().unwrap();
        assert_eq!(stops.load(Ordering::SeqCst), 1);
    }
}
