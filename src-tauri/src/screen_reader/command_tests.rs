//! The five commands behind the generated production permissions, with a
//! made-up macOS that counts how often it is asked.
use super::*;
use crate::{
    screen_reader::{
        tests::{in_a_call, Desk, Mac, QUICK},
        ScreenReading,
    },
    settings::Settings,
    Runtime,
};
use serde_json::{json, Value};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc, Mutex,
};
use tauri::test::MockRuntime;

type Window = tauri::WebviewWindow<MockRuntime>;

struct Setup {
    app: tauri::App<MockRuntime>,
    main: Window,
    cue: Window,
    requests: Arc<AtomicUsize>,
    opened: Arc<AtomicUsize>,
}

fn build(granted: bool, supported: bool) -> Setup {
    with(Mac {
        supported,
        ..Mac::new(granted)
    })
}

fn with(mac: Mac) -> Setup {
    let (requests, opened) = (mac.requests.clone(), mac.opened.clone());
    let mut context = crate::application_context();
    context.config_mut().app.windows.clear();
    let app = tauri::test::mock_builder()
        .manage(AppState(Mutex::new(Runtime::default())))
        .manage(crate::microphone::Controller::default())
        .manage(ScreenAccess(Box::new(mac)))
        .manage(Store::open(None, false).0)
        .invoke_handler(tauri::generate_handler![
            screen_reading_status,
            allow_screen_reading,
            set_screen_reading,
            open_screen_reading_settings,
            stop_screen_reading
        ])
        .build(context)
        .unwrap();
    let window = |label| {
        tauri::WebviewWindowBuilder::new(&app, label, Default::default())
            .build()
            .unwrap()
    };
    let (main, cue) = (window("main"), window("cue"));
    Setup {
        app,
        main,
        cue,
        requests,
        opened,
    }
}

fn invoke(window: &Window, command: &str, body: Value) -> Result<Value, String> {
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
    .map(|reply| reply.deserialize::<Value>().unwrap())
    .map_err(|error| error.as_str().map_or(error.to_string(), str::to_string))
}

const CALLS: [(&str, &str); 5] = [
    ("screen_reading_status", "{}"),
    ("allow_screen_reading", "{}"),
    ("set_screen_reading", r#"{"on":true}"#),
    ("open_screen_reading_settings", "{}"),
    ("stop_screen_reading", r#"{"session":"0"}"#),
];

impl Setup {
    fn call(&self, command: &str, body: Value) -> Result<Value, String> {
        invoke(&self.main, command, body)
    }
    fn asked(&self) -> usize {
        self.requests.load(Ordering::SeqCst)
    }
    fn opened(&self) -> usize {
        self.opened.load(Ordering::SeqCst)
    }
    fn on(&self) -> Option<bool> {
        self.app.state::<Store>().saved().screen_reading
    }
    /// A running session with a reader on a made-up desk.
    fn session(&self) -> (String, Arc<Desk>) {
        let state = self.app.state::<AppState>();
        let mut runtime = state.0.lock().unwrap();
        let ticket = runtime.begin_live_start().unwrap();
        let session = runtime.install_live_start(&ticket).unwrap();
        in_a_call(&mut runtime);
        let desk = Desk::meeting();
        let theirs = desk.clone();
        runtime.begin_screen_reading(session, true, true, QUICK, move |_| theirs);
        (runtime.engine.state.session.clone(), desk)
    }
    fn reading(&self) -> Option<ScreenReading> {
        let state = self.app.state::<AppState>();
        let runtime = state.0.lock().unwrap();
        runtime.engine.state.screen_reading
    }
}

#[test]
fn the_companion_is_refused_each_command_and_changes_nothing() {
    let setup = build(false, true);
    for (command, body) in CALLS {
        let body = serde_json::from_str(body).unwrap();
        let denied = invoke(&setup.cue, command, body).unwrap_err();
        assert!(denied.contains("not allowed"), "{command}: {denied}");
    }
    // And by the commands themselves, if its permissions ever listed them.
    let (app, cue) = (&setup.app, &setup.cue);
    let refused = [
        screen_reading_status(cue.clone(), app.state(), app.state()).map(drop),
        tauri::async_runtime::block_on(allow_screen_reading(cue.clone(), app.handle().clone()))
            .map(drop),
        set_screen_reading(cue.clone(), app.state(), app.state(), app.state(), true).map(drop),
        open_screen_reading_settings(cue.clone(), app.state()),
        stop_screen_reading(cue.clone(), app.state(), "0".into()),
    ];
    assert_eq!(refused, [(); 5].map(|()| Err(ONLY_NOTEBOOK.to_string())));
    assert_eq!((setup.asked(), setup.opened(), setup.on()), (0, 0, None));
}

#[test]
fn only_allow_asks_macos_and_a_grant_held_already_is_not_asked_for() {
    let setup = build(false, true);
    let none = json!({"supported": true, "access": "notGranted", "on": null});
    assert_eq!(setup.call("screen_reading_status", json!({})), Ok(none));
    let on = json!({"supported": true, "access": "notGranted", "on": true});
    let set = |on: bool| setup.call("set_screen_reading", json!({ "on": on }));
    assert_eq!(set(true), Ok(on.clone()));
    assert_eq!(set(false).unwrap()["on"], false);
    assert_eq!(setup.asked(), 0);
    assert_eq!(setup.call("allow_screen_reading", json!({})), Ok(on));
    assert_eq!((setup.asked(), setup.on()), (1, Some(true)));

    // macOS gave it for something else: that alone turns nothing on.
    let setup = build(true, true);
    let status = setup.call("screen_reading_status", json!({})).unwrap();
    assert_eq!(
        status,
        json!({"supported": true, "access": "granted", "on": null})
    );
    let allowed = setup.call("allow_screen_reading", json!({})).unwrap();
    assert_eq!(allowed["on"], true);
    assert_eq!(setup.asked(), 0);
}

#[test]
fn system_settings_opens_from_its_own_press_and_never_with_allow() {
    // macOS gave nothing, whether or not it showed a dialog.
    let setup = build(false, true);
    let allowed = setup.call("allow_screen_reading", json!({})).unwrap();
    assert_eq!(allowed["access"], "notGranted");
    assert_eq!((setup.asked(), setup.opened()), (1, 0));
    let open = |setup: &Setup| setup.call("open_screen_reading_settings", json!({}));
    assert_eq!(open(&setup), Ok(Value::Null));
    assert_eq!((setup.asked(), setup.opened()), (1, 1));

    let setup = with(Mac {
        opens: false,
        ..Mac::new(false)
    });
    assert_eq!(open(&setup), Err(NOT_OPENED.into()));
    assert_eq!((setup.asked(), setup.on()), (0, None));
}

#[test]
fn allow_is_refused_during_a_session_or_a_microphone_check() {
    let setup = build(false, true);
    let allow = || setup.call("allow_screen_reading", json!({}));
    let ticket = {
        let state = setup.app.state::<AppState>();
        let mut runtime = state.0.lock().unwrap();
        runtime.begin_live_start().unwrap()
    };
    assert_eq!(allow(), Err(SESSION_OPEN.into()), "while it starts");
    drop(ticket);
    setup
        .app
        .state::<crate::microphone::Controller>()
        .opening_for_test();
    assert_eq!(allow(), Err(MICROPHONE_BUSY.into()));
    assert_eq!((setup.asked(), setup.on()), (0, None));
}

#[test]
fn a_session_that_starts_while_allow_asks_for_the_grant_gets_no_dialog() {
    let app = std::sync::OnceLock::<tauri::AppHandle<MockRuntime>>::new();
    let app = Arc::new(app);
    let theirs = app.clone();
    let mac = Mac::new(false);
    *mac.meanwhile.lock().unwrap() = Some(Box::new(move || {
        let state = theirs.get().unwrap().state::<AppState>();
        let mut runtime = state.0.lock().unwrap();
        std::mem::forget(runtime.begin_live_start().unwrap());
    }));
    let setup = with(mac);
    assert!(app.set(setup.app.handle().clone()).is_ok());
    let allowed = setup.call("allow_screen_reading", json!({}));
    assert_eq!(allowed, Err(SESSION_OPEN.into()));
    assert_eq!((setup.asked(), setup.on()), (0, None));
}

#[test]
fn turn_off_is_for_the_running_session_and_leaves_the_setting() {
    let setup = build(true, true);
    setup
        .call("set_screen_reading", json!({"on": true}))
        .unwrap();
    let (session, _desk) = setup.session();
    let stop = |session: &str| setup.call("stop_screen_reading", json!({ "session": session }));
    assert_eq!(stop("0"), Err(OTHER_SESSION.into()));
    assert_eq!(setup.reading(), Some(ScreenReading::Looking));
    stop(&session).unwrap();
    assert_eq!(setup.reading(), Some(ScreenReading::Stopped));
    assert_eq!(setup.on(), Some(true));
    // The switch applies from the next session.
    setup
        .call("set_screen_reading", json!({"on": true}))
        .unwrap();
    assert_eq!(setup.reading(), Some(ScreenReading::Stopped));
}

#[test]
fn the_switch_turned_off_also_ends_reading_in_the_running_session() {
    let setup = build(true, true);
    let (session, _desk) = setup.session();
    setup
        .call("set_screen_reading", json!({"on": false}))
        .unwrap();
    assert_eq!(setup.reading(), Some(ScreenReading::Stopped));
    assert_eq!(setup.on(), Some(false));
    // In a session that never read, there is nothing to say.
    let state = setup.app.state::<AppState>();
    let mut runtime = state.0.lock().unwrap();
    runtime.engine.end();
    drop(runtime);
    setup
        .call("stop_screen_reading", json!({ "session": session }))
        .unwrap();
    assert_eq!(setup.reading(), None);
}

#[test]
fn where_there_is_no_reader_nothing_is_stored_or_asked() {
    let setup = build(false, false);
    let none = json!({"supported": false, "access": "notGranted", "on": null});
    for (command, body) in &CALLS[..3] {
        let body = serde_json::from_str(body).unwrap();
        assert_eq!(setup.call(command, body), Ok(none.clone()), "{command}");
    }
    let opened = setup.call("open_screen_reading_settings", json!({}));
    assert_eq!(opened, Ok(Value::Null));
    assert_eq!((setup.asked(), setup.opened(), setup.on()), (0, 0, None));
}

#[test]
#[ignore = "run through test_isolation by the test below"]
fn isolated_lab_run() {
    let setup = build(false, true);
    for (command, body) in CALLS {
        let body = serde_json::from_str(body).unwrap();
        assert_eq!(setup.call(command, body), Err(LAB_RUN.into()), "{command}");
    }
    assert_eq!((setup.asked(), setup.opened(), setup.on()), (0, 0, None));
}

// Lab runs exist in debug builds only (`settings::lab_run`).
#[cfg(debug_assertions)]
#[test]
fn a_lab_run_is_refused_each_command() {
    crate::test_isolation::run(
        "screen_reader_commands::tests::isolated_lab_run",
        &[("TALKQTE_DEV_LAB_RUN_ID", "fictional-lab-run")],
        &[],
    );
}

#[test]
fn the_choice_is_kept_in_the_file_only_once_made_and_reset_removes_it() {
    let folder = std::env::temp_dir().join(format!("talkqte-screen-key-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let file = folder.join("settings.json");
    let key = || {
        let bytes = std::fs::read(&file).unwrap();
        serde_json::from_slice::<Value>(&bytes).unwrap()["screenReading"].clone()
    };
    let (store, _) = Store::open(Some(file.clone()), false);
    store.record(|settings| settings.time_check = false);
    assert!(!std::fs::read_to_string(&file)
        .unwrap()
        .contains("screenReading"));
    store.record(|settings| settings.screen_reading = Some(true));
    assert_eq!(key(), true);
    let (store, saved) = Store::open(Some(file.clone()), false);
    assert_eq!(saved.screen_reading, Some(true));
    store.record(|settings| settings.screen_reading = Some(false));
    assert_eq!(key(), false);
    store.reset().unwrap();
    store.record(|settings| settings.time_check = false);
    assert_eq!(key(), Value::Null);
    assert_eq!(store.saved().screen_reading, None);
    // Damaged is the same as never chosen.
    let damaged = br#"{"version": 1, "screenReading": "yes"}"#;
    assert_eq!(crate::settings::parse(damaged), Settings::default());
    std::fs::remove_dir_all(&folder).unwrap();
}
