//! The part of a live start before its session exists: whether it may start,
//! its keys, and the microphone and camera the person may be using for
//! dictation or a camera check. Nothing here opens a device.

use crate::{
    camera_check, camera_check_commands, dictation, engine,
    live_control::{self, StartTicket},
    AppState,
};
use std::time::{Duration, Instant};
use tauri::Manager;

/// What the start asked for.
#[derive(Default)]
pub(crate) struct Request {
    /// The application review the person approved to hear beside the
    /// microphone.
    pub application: Option<String>,
    pub title: Option<String>,
    pub resume: Option<live_control::ResumeRequest>,
    /// Only asks whether the start would be refused. The notebook does this
    /// before it ends its own dictation, whose last words it saves first.
    pub check_only: bool,
}

pub(crate) struct Admitted<T> {
    pub ticket: StartTicket,
    pub loaded: T,
    pub joining: Option<(crate::application_audio::Application, String)>,
    pub use_system_audio: bool,
}

/// Longest a start waits for the camera check and dictation to let go, the
/// last dictated words included (the provider has `dictation::FINISH_WAIT`).
#[cfg(not(test))]
const RELEASE_LIMIT: Duration = Duration::from_secs(8);
#[cfg(test)]
const RELEASE_LIMIT: Duration = Duration::from_secs(1);

/// Stops the camera check and dictation and waits for both, up to one limit
/// or until the person cancels. Their cleanup runs on its own, so a device
/// that never closes cannot keep the start gate; it stays theirs, and a later
/// start is refused here until it is released.
fn release<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    ticket: StartTicket,
) -> Result<StartTicket, String> {
    let deadline = Instant::now() + RELEASE_LIMIT;
    camera_check_commands::release_for_live_session(app)?;
    // A check of what Google Meet shows never runs beside a session.
    crate::meet_names_commands::cancel(app);
    dictation::release_for_live_session(app)?;
    loop {
        ticket.check_cancelled()?;
        let camera = app.state::<camera_check::Controller>().try_not_capturing() != Some(true);
        if !camera && !app.state::<dictation::Controller>().is_active() {
            return Ok(ticket);
        }
        if Instant::now() >= deadline {
            return Err(if camera {
                "Camera preview is still stopping. Wait a moment and try starting again."
            } else {
                "Dictation is still stopping. Wait a moment and try starting again."
            }
            .into());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Everything that can refuse a start, asked while the person's dictation or
/// camera check carries on. The start gate is held from the first check until
/// the ticket is dropped.
async fn check<R: tauri::Runtime, T: Send + 'static>(
    app: &tauri::AppHandle<R>,
    request: Request,
    load: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<Admitted<T>, String> {
    let state = app.state::<AppState>();
    let Request {
        application,
        title,
        resume,
        check_only: _,
    } = request;
    // The application under review, if the person chose one beside the
    // microphone. The session declares it, so its review names both.
    let joining = match application {
        None => None,
        Some(review) => Some(crate::application_source::reviewed(app, &review)?),
    };
    let explicit_title = title.map(|raw| {
        let trimmed = raw.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_string())
    });
    let (ticket, use_system_audio) = {
        let mut runtime = state.0.lock().map_err(|_| "The session is unavailable.")?;
        runtime.check_resume_origin(resume.as_ref())?;
        let ticket = runtime.begin_live_start()?;
        let has_joining = joining.is_some() || runtime.dev_join_application.is_some();
        let use_system_audio = crate::start_hears_system_audio() && !has_joining;
        let sources = if use_system_audio {
            engine::SessionSources::system_audio()
        } else {
            runtime.next_microphone_sources(joining.as_ref().map(|(app, _)| app))
        };
        (
            ticket
                .with_sources(sources)
                .with_meeting_title(explicit_title)
                .with_resume(resume),
            use_system_audio,
        )
    };
    let (ticket, loaded) = tauri::async_runtime::spawn_blocking(move || ticket.load(load))
        .await
        .map_err(|_| "Could not start the live session.")??;
    // Asked again: the notebook may have changed while the keys loaded.
    state
        .0
        .lock()
        .map_err(|_| "The session is unavailable.")?
        .check_admitted_start(&ticket)?;
    Ok(Admitted {
        ticket,
        loaded,
        joining,
        use_system_audio,
    })
}

/// Checks a start, then has the devices released for it, unless the request
/// only asks: then nothing changes and nothing is admitted. Dictation and the
/// camera check refuse to begin while the start gate is held, so nothing can
/// take a device again. A start fails after the checks only if a device is
/// not released in time, the person cancels, or capture itself cannot begin.
pub(crate) async fn admit<R: tauri::Runtime, T: Send + 'static>(
    app: &tauri::AppHandle<R>,
    request: Request,
    load: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<Option<Admitted<T>>, String> {
    let check_only = request.check_only;
    let checked = check(app, request, load).await?;
    if check_only {
        return Ok(None);
    }
    let releasing = app.clone();
    let ticket = checked.ticket;
    let ticket = tauri::async_runtime::spawn_blocking(move || release(&releasing, ticket))
        .await
        .map_err(|_| "Could not start the live session.")??;
    Ok(Some(Admitted { ticket, ..checked }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        camera_check_commands::tests as camera,
        dictation::tests::{Listening, Words},
        Runtime,
    };
    use std::sync::{mpsc, Mutex};
    use tauri::{test::MockRuntime, App};

    fn app_with(camera: camera_check::Controller) -> App<MockRuntime> {
        tauri::test::mock_builder()
            .manage(AppState(Mutex::new(Runtime::default())))
            .manage(dictation::Controller::default())
            .manage(camera)
            .build(tauri::test::mock_context(tauri::test::noop_assets()))
            .unwrap()
    }

    /// Whether a start would be refused, as the notebook asks.
    fn ask(app: &App<MockRuntime>) -> Result<(), String> {
        let request = Request {
            check_only: true,
            ..Request::default()
        };
        let asked = tauri::async_runtime::block_on(admit(app.handle(), request, || Ok(())));
        asked.map(|admitted| assert!(admitted.is_none()))
    }

    fn start(app: &App<MockRuntime>, request: Request) -> Result<Admitted<()>, String> {
        tauri::async_runtime::block_on(admit(app.handle(), request, || Ok(())))
            .map(|admitted| admitted.expect("a start is admitted or refused"))
    }

    /// Every way a start is refused before its session exists.
    fn refuse_each_way(app: &App<MockRuntime>, mut unchanged: impl FnMut(&str)) {
        let state = app.state::<AppState>();

        let stale_review = Request {
            application: Some("fictional-stale-review".into()),
            ..Request::default()
        };
        assert!(start(app, stale_review).is_err());
        unchanged("the reviewed application changed");

        let overtaken = Request {
            resume: Some(live_control::ResumeRequest {
                origin_session: state.0.lock().unwrap().engine.history_session() + 1,
                kept: None,
                include_application: false,
            }),
            ..Request::default()
        };
        assert!(start(app, overtaken).is_err());
        unchanged("another meeting overtook this Resume");

        let loading = state.0.lock().unwrap().begin_live_start().unwrap();
        assert!(start(app, Request::default()).is_err());
        unchanged("another start is loading");
        drop(loading);

        let keys = tauri::async_runtime::block_on(admit(app.handle(), Request::default(), || {
            Err::<(), _>("The key could not be read.".to_string())
        }));
        assert_eq!(keys.err().unwrap(), "The key could not be read.");
        unchanged("a key could not be read");

        let handle = app.handle().clone();
        let cancelled =
            tauri::async_runtime::block_on(admit(app.handle(), Request::default(), move || {
                let state = handle.state::<AppState>();
                state.0.lock().unwrap().live_start.cancel();
                Ok(())
            }));
        assert!(cancelled.is_err());
        unchanged("the person cancelled while keys loaded");

        state.0.lock().unwrap().engine.start().unwrap();
        assert!(start(app, Request::default()).is_err());
        unchanged("a session is already running");
    }

    #[test]
    fn a_refused_start_leaves_dictation_listening() {
        let app = app_with(camera::no_camera());
        let controller = microphone(&app);
        let dictating = Listening::begin(&microphone(&app));
        let before = controller.snapshot().unwrap();
        refuse_each_way(&app, |why| {
            assert_eq!(controller.snapshot().unwrap(), before, "{why}");
            assert!(!dictating.device_released(), "{why}");
        });
    }

    #[test]
    fn a_refused_start_leaves_the_camera_check_showing() {
        let (controller, stops) = camera::previewing();
        let app = app_with(controller.clone());
        let before = controller.snapshot();
        refuse_each_way(&app, |why| {
            assert_eq!(controller.snapshot(), before, "{why}");
            assert_eq!(stops.load(std::sync::atomic::Ordering::SeqCst), 0, "{why}");
        });
    }

    #[test]
    fn asking_whether_a_start_is_refused_changes_nothing() {
        let app = app_with(camera::no_camera());
        let controller = microphone(&app);
        let dictating = Listening::begin(&controller);
        let before = controller.snapshot().unwrap();
        ask(&app).unwrap();
        assert_eq!(controller.snapshot().unwrap(), before);
        assert!(!dictating.device_released());
        let state = app.state::<AppState>();
        assert!(!state.0.lock().unwrap().live_session_open());
        // The start that follows is checked again.
        state.0.lock().unwrap().engine.start().unwrap();
        assert!(ask(&app).is_err());
        assert!(start(&app, Request::default()).is_err());
        assert_eq!(controller.snapshot().unwrap(), before);

        let (camera, stops) = camera::previewing();
        let app = app_with(camera.clone());
        let before = camera.snapshot();
        ask(&app).unwrap();
        assert_eq!(camera.snapshot(), before);
        assert_eq!(stops.load(std::sync::atomic::Ordering::SeqCst), 0);
    }

    /// A start from the companion, which has no window to save the words.
    #[test]
    fn an_admitted_start_aborts_a_dictation_the_notebook_did_not_end() {
        let app = app_with(camera::no_camera());
        let controller = microphone(&app);
        let dictating = Listening::begin(&microphone(&app));
        let admitted = start(&app, Request::default()).unwrap();
        assert!(dictating.device_released());
        assert!(!controller.is_active());
        assert!(dictating.words().is_empty());
        assert!(app
            .state::<AppState>()
            .0
            .lock()
            .unwrap()
            .live_session_open());
        drop(admitted);
    }

    #[test]
    fn dictation_carries_on_while_keys_load() {
        let app = app_with(camera::no_camera());
        let controller = microphone(&app);
        let _dictating = Listening::begin(&microphone(&app));
        let loading = controller.clone();
        let admitted =
            tauri::async_runtime::block_on(admit(app.handle(), Request::default(), move || {
                Ok(loading.snapshot()?.status)
            }))
            .unwrap()
            .unwrap();
        assert_eq!(admitted.loaded, dictation::Status::Listening);
    }

    /// A stopped dictation can still be inside the call that opens its
    /// microphone; the session must not open it as well.
    #[test]
    fn a_start_waits_for_a_microphone_dictation_is_still_opening() {
        let app = app_with(camera::no_camera());
        let controller = microphone(&app);
        let opening = crate::dictation::tests::begin_opening(&controller);
        let (done, admitted) = mpsc::channel();
        let handle = app.handle().clone();
        std::thread::spawn(move || {
            let result =
                tauri::async_runtime::block_on(admit(&handle, Request::default(), || Ok(())));
            done.send(result.map(drop)).unwrap();
        });
        assert!(admitted.recv_timeout(Duration::from_millis(200)).is_err());
        drop(opening);
        assert_eq!(admitted.recv_timeout(Duration::from_secs(3)), Ok(Ok(())));
    }

    #[test]
    fn an_admitted_start_releases_the_camera_first() {
        let (controller, stops) = camera::previewing();
        let app = app_with(controller.clone());
        let _admitted = start(&app, Request::default()).unwrap();
        assert_eq!(controller.is_idle_for_live_admission(), Ok(true));
        assert_eq!(stops.load(std::sync::atomic::Ordering::SeqCst), 1);
    }

    #[test]
    fn an_admitted_start_stops_a_check_of_what_google_meet_shows() {
        use crate::meet_names_commands::Controller as MeetCheck;
        let app = app_with(camera::no_camera());
        app.manage(MeetCheck::idle());
        // Only asking whether a start would be refused stops nothing.
        ask(&app).unwrap();
        assert!(!app.state::<MeetCheck>().stop_asked());
        let _admitted = start(&app, Request::default()).unwrap();
        assert!(app.state::<MeetCheck>().stop_asked());
    }

    fn microphone(app: &App<MockRuntime>) -> dictation::Controller {
        app.state::<dictation::Controller>().inner().clone()
    }

    fn start_in_background(app: &App<MockRuntime>) -> mpsc::Receiver<Result<(), String>> {
        let (done, result) = mpsc::channel();
        let handle = app.handle().clone();
        std::thread::spawn(move || {
            let admitted =
                tauri::async_runtime::block_on(admit(&handle, Request::default(), || Ok(())));
            let _ = done.send(admitted.map(drop));
        });
        result
    }

    /// While `held`, starts end within the limit and leave the gate free, but
    /// none is admitted. Once released, a start works.
    fn starts_wait_for(app: &App<MockRuntime>, release: impl FnOnce(), still: &str) {
        let state = app.state::<AppState>();
        for _ in 0..2 {
            let result = start_in_background(app)
                .recv_timeout(RELEASE_LIMIT + Duration::from_secs(2))
                .expect("the start ends within its limit");
            assert!(result.unwrap_err().starts_with(still));
            assert!(!state.0.lock().unwrap().live_session_open());
        }
        release();
        let result = start_in_background(app).recv_timeout(Duration::from_secs(3));
        assert_eq!(result, Ok(Ok(())));
    }

    #[test]
    fn a_microphone_that_never_closes_frees_the_gate_but_admits_no_second_owner() {
        let app = app_with(camera::no_camera());
        let controller = microphone(&app);
        let words = Words::AtFinish(Duration::ZERO);
        let mut dictating = Listening::with(&microphone(&app), words);
        starts_wait_for(
            &app,
            || {
                assert!(controller.is_active());
                dictating.close();
            },
            "Dictation is still stopping.",
        );
    }

    #[test]
    fn a_camera_that_never_closes_frees_the_gate_but_admits_no_session() {
        let (controller, close) = camera::previewing_until();
        let app = app_with(controller);
        starts_wait_for(
            &app,
            || close.send(true).unwrap(),
            "Camera preview is still stopping.",
        );
    }

    /// A stop during the open reads Off, so status alone would let a check or
    /// another dictation take the microphone too.
    #[test]
    fn a_microphone_still_opening_after_a_failed_start_counts_as_held() {
        let app = app_with(camera::no_camera());
        let controller = microphone(&app);
        let opening = crate::dictation::tests::begin_opening(&controller);
        assert!(start(&app, Request::default()).is_err());
        assert_eq!(
            controller.snapshot().unwrap().status,
            dictation::Status::Off
        );
        assert!(controller.is_active());
        drop(opening);
        assert!(!controller.is_active());
    }

    #[test]
    fn a_late_close_is_waited_for() {
        let app = app_with(camera::no_camera());
        let words = Words::AtFinish(Duration::ZERO);
        let mut dictating = Listening::with(&microphone(&app), words);
        let admitted = start_in_background(&app);
        assert!(admitted.recv_timeout(Duration::from_millis(400)).is_err());
        dictating.close();
        assert_eq!(admitted.recv_timeout(Duration::from_secs(3)), Ok(Ok(())));
        assert!(dictating.device_released());
    }

    #[test]
    fn words_heard_while_a_stopped_microphone_closes_are_kept() {
        let app = app_with(camera::no_camera());
        let controller = microphone(&app);
        let mut dictating = Listening::with(&controller, Words::WhileClosing);
        dictating.stop(&controller);
        std::thread::sleep(dictation::DRAIN_EVERY * 3);
        dictating.close();
        start(&app, Request::default()).unwrap();
        assert_eq!(dictating.words(), ["Bring the ladder."]);
    }

    #[test]
    fn cancel_while_a_device_closes_ends_the_start_and_frees_the_gate() {
        let app = app_with(camera::no_camera());
        let words = Words::AtFinish(Duration::ZERO);
        let _dictating = Listening::with(&microphone(&app), words);
        let controller = microphone(&app);
        let admitted = start_in_background(&app);
        while controller.snapshot().unwrap().status != dictation::Status::Stopping {
            std::thread::sleep(Duration::from_millis(5));
        }
        let state = app.state::<AppState>();
        state.0.lock().unwrap().live_start.cancel();
        assert_eq!(
            admitted.recv_timeout(RELEASE_LIMIT / 2),
            Ok(Err("Live session start was cancelled.".into()))
        );
        assert!(!state.0.lock().unwrap().live_session_open());
    }

    #[test]
    fn a_start_waits_for_the_words_of_an_earlier_stop_dictating() {
        let app = app_with(camera::no_camera());
        let controller = microphone(&app);
        let words = Words::AtFinish(Duration::from_millis(400));
        let mut dictating = Listening::with(&microphone(&app), words);
        dictating.close();
        dictating.stop(&controller);
        start(&app, Request::default()).unwrap();
        assert_eq!(dictating.words(), ["Bring the ladder."]);
    }
}
