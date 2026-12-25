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
    /// Run once between a check taking its turn and its second look at the
    /// session, so a test can put a live start exactly there.
    #[cfg(test)]
    after_begin: std::sync::Mutex<Option<Box<dyn FnOnce() + Send>>>,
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
            #[cfg(test)]
            after_begin: std::sync::Mutex::new(None),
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

    /// A controller that reads nothing, for tests of what stops a check.
    #[cfg(test)]
    pub(crate) fn idle() -> Self {
        Self::new(
            Box::new(|_, _, _| Outcome::Unavailable),
            Box::new(|| Access::Unavailable),
        )
    }

    /// Whether a running check has been told to stop.
    #[cfg(test)]
    pub(crate) fn stop_asked(&self) -> bool {
        self.0.cancel.load(Ordering::Acquire)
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
    #[cfg(test)]
    if let Some(then) = controller.0.after_begin.lock().unwrap().take() {
        then();
    }
    // Asked again now that the stop flag is fresh: a live start admitted
    // before this point may have set the flag too early to stop this check,
    // and one admitted after it sets the fresh flag.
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

    /// The commands themselves, called as Tauri would call them if the
    /// companion's permissions ever listed them by mistake.
    #[test]
    fn each_command_refuses_a_window_that_is_not_the_notebook_by_itself() {
        let (app, calls, _main, cue) = app(talking_then_quiet(), Duration::from_millis(5));
        let checked = tauri::async_runtime::block_on(meet_names_check(
            cue.clone(),
            app.handle().clone(),
            app.state::<AppState>(),
            app.state::<Controller>(),
            "Ada Park".into(),
        ));
        assert_eq!(checked.unwrap_err(), ONLY_NOTEBOOK);
        assert_eq!(calls.runs.load(Ordering::Relaxed), 0);

        let asked = meet_names_request_access(
            cue.clone(),
            app.state::<AppState>(),
            app.state::<Controller>(),
        );
        assert_eq!(asked.unwrap_err(), ONLY_NOTEBOOK);
        assert_eq!(calls.requests.load(Ordering::Relaxed), 0);

        let stopped = cancel_meet_names_check(cue, app.state::<Controller>());
        assert_eq!(stopped.unwrap_err(), ONLY_NOTEBOOK);
        assert!(!app.state::<Controller>().stop_asked());
    }

    /// A live start can be admitted after the check's first look at the
    /// session and before its stop flag is fresh. The second look catches
    /// it.
    #[test]
    fn a_live_start_admitted_while_a_check_takes_its_turn_refuses_the_check() {
        let (app, calls, main, _cue) = app(talking_then_quiet(), Duration::from_millis(5));
        let ticket = Arc::new(Mutex::new(None));
        let (handle, held) = (app.handle().clone(), ticket.clone());
        let controller = app.state::<Controller>().inner().clone();
        *controller.0.after_begin.lock().unwrap() = Some(Box::new(move || {
            let state = handle.state::<AppState>();
            let start = state.0.lock().unwrap().begin_live_start().unwrap();
            *held.lock().unwrap() = Some(start);
        }));
        assert!(check_for(&main, "Ada Park")
            .unwrap_err()
            .contains(SESSION_OPEN));
        assert!(ticket.lock().unwrap().is_some());
        assert_eq!(calls.runs.load(Ordering::Relaxed), 0);
        // The refused check gave its turn back.
        assert!(!controller.0.busy.load(Ordering::Acquire));
        ticket.lock().unwrap().take();
        assert_eq!(check_for(&main, "Ada Park").unwrap()["outcome"], "read");
    }

    /// Closing or hiding the notebook and quitting all call
    /// `stop_local_checks`. The closures that call it only run in the real
    /// app, so the second half checks that each of them still names it.
    #[test]
    fn the_notebook_going_away_or_the_app_quitting_stops_a_check() {
        let app = tauri::test::mock_builder()
            .manage(Controller::idle())
            .build(tauri::test::mock_context(tauri::test::noop_assets()))
            .unwrap();
        assert!(!app.state::<Controller>().stop_asked());
        crate::stop_local_checks(app.handle());
        assert!(app.state::<Controller>().stop_asked());

        let source = include_str!("lib.rs");
        for event in [
            "tauri::WindowEvent::CloseRequested { api, .. } = event",
            "tauri::WindowEvent::Destroyed)",
            "tauri::RunEvent::ExitRequested { .. } | tauri::RunEvent::Exit",
        ] {
            let at = source.find(event).unwrap_or_else(|| panic!("{event}"));
            let after: String = source[at..].chars().take(600).collect();
            assert!(after.contains("stop_local_checks("), "{event}");
        }
        let hide = include_str!("menu_bar.rs");
        let at = hide
            .find("pub fn hide_notebook(app: &AppHandle) {")
            .unwrap();
        assert!(hide[at..at + 120].contains("crate::stop_local_checks(app);"));
    }

    /// Run in a child process that has a lab run's variable set.
    #[test]
    #[ignore = "run through test_isolation by the test below"]
    fn isolated_lab_run() {
        let (_app, calls, main, _cue) = app(talking_then_quiet(), Duration::from_millis(5));
        assert!(check_for(&main, "Ada Park").unwrap_err().contains(LAB_RUN));
        assert!(
            invoke(&main, "meet_names_request_access", serde_json::json!({}))
                .unwrap_err()
                .contains(LAB_RUN)
        );
        assert_eq!(calls.runs.load(Ordering::Relaxed), 0);
        assert_eq!(calls.requests.load(Ordering::Relaxed), 0);
    }

    // Lab runs exist in debug builds only (`settings::lab_run`).
    #[cfg(debug_assertions)]
    #[test]
    fn a_lab_run_neither_reads_another_app_nor_asks_for_the_permission() {
        crate::test_isolation::run(
            "meet_names_commands::tests::isolated_lab_run",
            &[("TALKQTE_DEV_LAB_RUN_ID", "fictional-lab-run")],
            &[],
        );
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
        // Every file under the child's only folder, with a digest of its
        // contents, for the parent to compare.
        println!("TREE {}", tree(&std::env::temp_dir()));
    }

    /// Paths and content digests of everything under `folder`, sorted.
    fn tree(folder: &std::path::Path) -> String {
        use sha2::{Digest, Sha256};
        fn walk(folder: &std::path::Path, root: &std::path::Path, out: &mut Vec<String>) {
            for entry in std::fs::read_dir(folder).unwrap().flatten() {
                let path = entry.path();
                let name = path.strip_prefix(root).unwrap().display().to_string();
                if path.is_dir() {
                    out.push(format!("{name}/"));
                    walk(&path, root, out);
                } else {
                    let bytes = std::fs::read(&path).unwrap_or_default();
                    let digest = Sha256::digest(&bytes);
                    out.push(format!("{name}={digest:x}"));
                }
            }
        }
        let mut out = Vec::new();
        walk(folder, folder, &mut out);
        out.sort();
        out.join("|")
    }

    #[test]
    fn a_reading_leaves_no_file_and_prints_nothing_from_the_window() {
        let path = "meet_names_commands::tests::isolated_check";
        let without =
            crate::test_isolation::run(path, &[("TALKQTE_TEST_MEET_ACCESS", "denied")], &[]);
        let with = crate::test_isolation::run(path, &[], &[]);
        // Whole trees, file contents included, not only the top folder's
        // names.
        let tree = |printed: &str| {
            let line = printed.lines().find_map(|line| line.split("TREE ").nth(1));
            line.expect("the child printed its tree").to_string()
        };
        assert_eq!(tree(&with.printed), tree(&without.printed));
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
