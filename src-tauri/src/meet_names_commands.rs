//! Settings → Check what Google Meet shows. Three commands, for the notebook
//! window only (`capabilities/main.json`; the companion has none of them):
//!
//! - `meet_names_check` runs one check (`meet_names::check`) when the person
//!   presses the button, on a worker.
//! - `meet_names_request_access` asks macOS to show its Accessibility
//!   request, when the person presses that button.
//! - `cancel_meet_names_check` stops a running check.
//!
//! None of them runs in a lab run or while a live session is starting,
//! running or finishing, so macOS never asks for a permission during a
//! meeting and a reading never runs beside capture. A live start that begins
//! during a check cancels it. One check runs at a time. Nothing is stored,
//! logged or sent; the only event carries which step the check is on.

use crate::meet_names::check::{self, Access, Outcome, Phase};
use crate::AppState;
use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tauri::{Emitter, Manager};

pub(crate) const EVENT_PHASE: &str = "meet-names-check:phase";

const ONLY_NOTEBOOK: &str = "Only the notebook can check what Google Meet shows.";
const LAB_RUN: &str = "Lab runs do not read other apps.";
const SESSION_OPEN: &str =
    "Not during a live session. Stop the live session, or check before you start one.";
const BUSY: &str = "A check is already running.";

type Runner = dyn Fn(&str, &AtomicBool, &dyn Fn(Phase)) -> Outcome + Send + Sync;
type Requester = dyn Fn() -> Access + Send + Sync;

struct Inner {
    busy: AtomicBool,
    cancel: AtomicBool,
    runner: Box<Runner>,
    requester: Box<Requester>,
}

/// The check's only state: whether one is running, and its stop flag.
#[derive(Clone)]
pub(crate) struct Controller(Arc<Inner>);

/// Marks the check finished when dropped, however it ended.
struct Running(Arc<Inner>);

impl Drop for Running {
    fn drop(&mut self) {
        self.0.busy.store(false, Ordering::Release);
    }
}

impl Controller {
    pub(crate) fn new(runner: Box<Runner>, requester: Box<Requester>) -> Self {
        Controller(Arc::new(Inner {
            busy: AtomicBool::new(false),
            cancel: AtomicBool::new(false),
            runner,
            requester,
        }))
    }

    /// The platform's reader: macOS's, or none.
    pub(crate) fn for_app() -> Self {
        #[cfg(target_os = "macos")]
        {
            use crate::meet_names_macos::{request_access, System};
            Self::new(
                Box::new(|name, cancel, phase| {
                    check::run(&System, name, check::PAUSE, cancel, phase)
                }),
                Box::new(request_access),
            )
        }
        #[cfg(not(target_os = "macos"))]
        {
            Self::new(
                Box::new(|_, _, _| Outcome::Unavailable),
                Box::new(|| Access::Unavailable),
            )
        }
    }

    fn begin(&self) -> Result<Running, String> {
        if self.0.busy.swap(true, Ordering::AcqRel) {
            return Err(BUSY.into());
        }
        self.0.cancel.store(false, Ordering::Release);
        Ok(Running(self.0.clone()))
    }

    /// Stops a running check; does nothing otherwise.
    pub(crate) fn cancel(&self) {
        self.0.cancel.store(true, Ordering::Release);
    }
}

/// Stops a running check without waiting. Called when a live start is
/// admitted and when the notebook window goes away.
pub(crate) fn cancel<R: tauri::Runtime>(app: &tauri::AppHandle<R>) {
    if let Some(controller) = app.try_state::<Controller>() {
        controller.cancel();
    }
}

fn require_main(label: &str) -> Result<(), String> {
    if label != "main" {
        return Err(ONLY_NOTEBOOK.into());
    }
    Ok(())
}

/// Not in a lab run, and not while a live session is starting, running or
/// finishing.
fn require_quiet(state: &AppState) -> Result<(), String> {
    if crate::settings::lab_run() {
        return Err(LAB_RUN.into());
    }
    let open = state
        .0
        .lock()
        .map_err(|_| "The notebook is unavailable.")?
        .live_session_open();
    if open {
        return Err(SESSION_OPEN.into());
    }
    Ok(())
}

#[tauri::command]
pub(crate) async fn meet_names_check<R: tauri::Runtime>(
    window: tauri::WebviewWindow<R>,
    app: tauri::AppHandle<R>,
    state: tauri::State<'_, AppState>,
    controller: tauri::State<'_, Controller>,
    name: String,
) -> Result<Outcome, String> {
    require_main(window.label())?;
    let name = check::clean_name(&name)?;
    require_quiet(&state)?;
    let running = controller.begin()?;
    // Asked again now that the stop flag is fresh: a live start admitted
    // from here on sets it.
    require_quiet(&state)?;
    tauri::async_runtime::spawn_blocking(move || {
        let inner = running.0.clone();
        let outcome = (inner.runner)(&name, &inner.cancel, &|phase| {
            let _ = app.emit_to("main", EVENT_PHASE, phase);
        });
        drop(running);
        outcome
    })
    .await
    .map_err(|_| "The check could not finish. Try again.".to_string())
}

/// What the Accessibility permission is after asking.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum AccessReply {
    /// Already allowed; macOS showed nothing.
    Granted,
    /// Not allowed yet; macOS was asked to show its request.
    Asked,
    Unavailable,
}

#[tauri::command]
pub(crate) fn meet_names_request_access<R: tauri::Runtime>(
    window: tauri::WebviewWindow<R>,
    state: tauri::State<'_, AppState>,
    controller: tauri::State<'_, Controller>,
) -> Result<AccessReply, String> {
    require_main(window.label())?;
    require_quiet(&state)?;
    Ok(match (controller.0.requester)() {
        Access::Granted => AccessReply::Granted,
        Access::NotGranted => AccessReply::Asked,
        Access::Unavailable => AccessReply::Unavailable,
    })
}

#[tauri::command]
pub(crate) fn cancel_meet_names_check<R: tauri::Runtime>(
    window: tauri::WebviewWindow<R>,
    controller: tauri::State<'_, Controller>,
) -> Result<(), String> {
    require_main(window.label())?;
    controller.cancel();
    Ok(())
}

// Through Tauri's mock runtime and the generated permissions, which the
// test builds have on macOS and Windows (see Cargo.toml).
#[cfg(all(test, any(target_os = "macos", windows)))]
mod tests {
    use super::*;
    use crate::meet_names::check::tests::{talking_then_quiet, Chrome, MARKER};
    use crate::Runtime;
    use std::sync::atomic::AtomicUsize;
    use std::sync::Mutex;
    use std::time::Duration;
    use tauri::test::MockRuntime;

    type Window = tauri::WebviewWindow<MockRuntime>;

    struct Calls {
        runs: AtomicUsize,
        requests: AtomicUsize,
    }

    /// The real command handlers behind the generated production
    /// permissions, with a fictional Chrome.
    fn app(
        chrome: Chrome,
        pause: Duration,
    ) -> (tauri::App<MockRuntime>, Arc<Calls>, Window, Window) {
        let calls = Arc::new(Calls {
            runs: AtomicUsize::new(0),
            requests: AtomicUsize::new(0),
        });
        let (ran, asked) = (calls.clone(), calls.clone());
        let access = chrome.access;
        let controller = Controller::new(
            Box::new(move |name, cancel, phase| {
                ran.runs.fetch_add(1, Ordering::Relaxed);
                check::run(&chrome, name, pause, cancel, phase)
            }),
            Box::new(move || {
                asked.requests.fetch_add(1, Ordering::Relaxed);
                access
            }),
        );
        let mut context = crate::application_context();
        context.config_mut().app.windows.clear();
        let app = tauri::test::mock_builder()
            .manage(AppState(Mutex::new(Runtime::default())))
            .manage(controller)
            .invoke_handler(tauri::generate_handler![
                meet_names_check,
                meet_names_request_access,
                cancel_meet_names_check
            ])
            .build(context)
            .unwrap();
        let main = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
            .build()
            .unwrap();
        let cue = tauri::WebviewWindowBuilder::new(&app, "cue", Default::default())
            .build()
            .unwrap();
        (app, calls, main, cue)
    }

    fn invoke(
        window: &Window,
        command: &str,
        body: serde_json::Value,
    ) -> Result<serde_json::Value, String> {
        tauri::test::get_ipc_response(
            window,
            tauri::webview::InvokeRequest {
                cmd: command.into(),
                callback: tauri::ipc::CallbackFn(0),
                error: tauri::ipc::CallbackFn(1),
                url: "http://127.0.0.1:1420".parse().unwrap(),
                body: tauri::ipc::InvokeBody::Json(body),
                headers: Default::default(),
                invoke_key: tauri::test::INVOKE_KEY.into(),
            },
        )
        .map(|reply| reply.deserialize::<serde_json::Value>().unwrap())
        .map_err(|error| error.to_string())
    }

    fn check_for(window: &Window, name: &str) -> Result<serde_json::Value, String> {
        invoke(
            window,
            "meet_names_check",
            serde_json::json!({ "name": name }),
        )
    }

    const COMMANDS: [&str; 3] = [
        "meet_names_check",
        "meet_names_request_access",
        "cancel_meet_names_check",
    ];

    #[test]
    fn the_notebook_may_check_and_the_companion_may_reach_none_of_it() {
        let (_app, calls, main, cue) = app(talking_then_quiet(), Duration::from_millis(5));
        for command in COMMANDS {
            let denied =
                invoke(&cue, command, serde_json::json!({ "name": "Ada Park" })).unwrap_err();
            assert!(denied.contains("not allowed"), "{command}: {denied}");
        }
        assert_eq!(calls.runs.load(Ordering::Relaxed), 0);
        assert_eq!(calls.requests.load(Ordering::Relaxed), 0);

        let found = check_for(&main, "Ada Park").unwrap();
        assert_eq!(found["outcome"], "read");
        assert_eq!(found["name"]["first"], 3);
        assert_eq!(calls.runs.load(Ordering::Relaxed), 1);
        assert!(!found.to_string().contains(MARKER));
        assert_eq!(
            invoke(&main, "meet_names_request_access", serde_json::json!({})).unwrap(),
            "granted"
        );
        invoke(&main, "cancel_meet_names_check", serde_json::json!({})).unwrap();
    }

    #[test]
    fn the_window_label_is_checked_again_inside_each_command() {
        assert!(require_main("main").is_ok());
        for label in ["cue", "settings", "", "main-2"] {
            assert_eq!(require_main(label).unwrap_err(), ONLY_NOTEBOOK);
        }
    }

    #[test]
    fn building_the_app_and_opening_its_windows_reads_and_asks_nothing() {
        let (_app, calls, _main, _cue) = app(talking_then_quiet(), Duration::from_millis(5));
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(calls.runs.load(Ordering::Relaxed), 0);
        assert_eq!(calls.requests.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn without_the_permission_the_check_reads_nothing_and_does_not_ask_macos() {
        let chrome = Chrome {
            access: Access::NotGranted,
            ..talking_then_quiet()
        };
        let (_app, calls, main, _cue) = app(chrome, Duration::from_millis(5));
        assert_eq!(
            check_for(&main, "Ada Park").unwrap()["outcome"],
            "permissionNeeded"
        );
        // Only the separate button asks macOS.
        assert_eq!(calls.requests.load(Ordering::Relaxed), 0);
        assert_eq!(
            invoke(&main, "meet_names_request_access", serde_json::json!({})).unwrap(),
            "asked"
        );
        assert_eq!(calls.requests.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn a_bad_name_is_refused_before_anything_runs() {
        let (_app, calls, main, _cue) = app(talking_then_quiet(), Duration::from_millis(5));
        for name in ["", "   ", &"a".repeat(81)] {
            assert!(check_for(&main, name).unwrap_err().contains("Enter a name"));
        }
        assert_eq!(calls.runs.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn neither_a_check_nor_a_permission_request_runs_while_a_live_session_is_starting() {
        let (app, calls, main, _cue) = app(talking_then_quiet(), Duration::from_millis(5));
        let ticket = app
            .state::<AppState>()
            .0
            .lock()
            .unwrap()
            .begin_live_start()
            .unwrap();
        assert!(check_for(&main, "Ada Park")
            .unwrap_err()
            .contains(SESSION_OPEN));
        assert!(
            invoke(&main, "meet_names_request_access", serde_json::json!({}))
                .unwrap_err()
                .contains(SESSION_OPEN)
        );
        assert_eq!(calls.runs.load(Ordering::Relaxed), 0);
        assert_eq!(calls.requests.load(Ordering::Relaxed), 0);
        drop(ticket);
        assert_eq!(check_for(&main, "Ada Park").unwrap()["outcome"], "read");
    }

    #[test]
    fn a_live_start_admitted_during_a_check_stops_it_and_a_second_check_waits_its_turn() {
        // The pause is long: only cancelling can end this check in time.
        let (app, _calls, main, _cue) = app(talking_then_quiet(), Duration::from_secs(60));
        let first = {
            let main = main.clone();
            std::thread::spawn(move || check_for(&main, "Ada Park"))
        };
        let controller = app.state::<Controller>().inner().clone();
        let started = std::time::Instant::now();
        while !controller.0.busy.load(Ordering::Acquire) {
            assert!(started.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(check_for(&main, "Ada Park").unwrap_err().contains(BUSY));
        // What `live_admission` does once a start holds the gate.
        cancel(app.handle());
        assert_eq!(first.join().unwrap().unwrap()["outcome"], "cancelled");
        assert!(started.elapsed() < Duration::from_secs(10));
        assert!(!controller.0.busy.load(Ordering::Acquire));
    }

    /// Run in a child process whose home, app-data and temporary folders are
    /// one empty folder (`test_isolation`). `TALKQTE_TEST_MEET_ACCESS=denied`
    /// makes the fictional Mac refuse, so no reading happens.
    #[test]
    #[ignore = "run through test_isolation by the test below"]
    fn isolated_check() {
        let reads = std::env::var("TALKQTE_TEST_MEET_ACCESS").as_deref() != Ok("denied");
        let chrome = Chrome {
            access: if reads {
                Access::Granted
            } else {
                Access::NotGranted
            },
            ..talking_then_quiet()
        };
        let (_app, _calls, main, _cue) = app(chrome, Duration::from_millis(5));
        let found = check_for(&main, "Ada Park").unwrap();
        assert_eq!(
            found["outcome"],
            if reads { "read" } else { "permissionNeeded" }
        );
    }

    #[test]
    fn a_reading_leaves_no_file_and_prints_nothing_from_the_window() {
        let path = "meet_names_commands::tests::isolated_check";
        let without =
            crate::test_isolation::run(path, &[("TALKQTE_TEST_MEET_ACCESS", "denied")], &[]);
        let with = crate::test_isolation::run(path, &[], &[]);
        let sorted = |mut names: Vec<std::ffi::OsString>| {
            names.sort();
            names
        };
        assert_eq!(sorted(with.left), sorted(without.left));
        for text in [MARKER, "Ada Park", "Ben Ortiz", "Reload", "abc-defg-hij"] {
            assert!(!with.printed.contains(text), "{text} was printed");
        }
    }
}
