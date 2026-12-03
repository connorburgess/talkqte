//! Debug-only synthetic Wry composition. No ordinary application setup.
//! This module is a review candidate, not an authorization to build or launch.
use crate::{engine, meeting_history, settings, AppState, Runtime};
use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};
use tauri::Manager;

const PREFIX: &str = "talkqte-native-acceptance-";
const TITLE: &str = "Fictional Orchard planning";
const MAX_FILES: usize = 512;
const MAX_BYTES: u64 = 64 * 1024 * 1024;

struct Host {
    root: PathBuf,
    _lease: fs::File,
    id: String,
    next: AtomicU64,
    closing: Arc<AtomicBool>,
}
impl Host {
    fn create() -> io::Result<Self> {
        // No inherited lab/config/source/token/provider environment is accepted.
        // No arbitrary file/path argument, profile lookup or owner-store copy.
        for (key, _) in std::env::vars_os() {
            if key.to_string_lossy().starts_with("TALKQTE_") {
                return Err(io::Error::other("inherited TalkQTE configuration refused"));
            }
        }
        let executable = std::env::current_exe()?.canonicalize()?;
        let bundled = executable.parent().is_some_and(|p| {
            p.file_name().is_some_and(|n| n == "MacOS")
                && p.parent().is_some_and(|p| {
                    p.file_name().is_some_and(|n| n == "Contents")
                        && p.parent().is_some_and(|p| {
                            p.file_name()
                                .is_some_and(|n| n == "TalkQTE Synthetic Acceptance.app")
                        })
                })
        });
        if !bundled {
            return Err(io::Error::other(
                "unbundled host launch refused; review sandboxed artifact first",
            ));
        }
        let args: Vec<_> = std::env::args().skip(1).collect();
        let (id, restore) = match args.as_slice() {
            [] => {
                let mut bytes = [0u8; 16];
                getrandom::fill(&mut bytes)
                    .map_err(|_| io::Error::other("fixture identity unavailable"))?;
                (
                    bytes.iter().map(|b| format!("{b:02x}")).collect::<String>(),
                    false,
                )
            }
            [flag, id] if flag == "--resume-fixture" && meeting_history::valid_id(id) => {
                (id.clone(), true)
            }
            _ => {
                return Err(io::Error::other(
                    "only a receipt's --resume-fixture ID is accepted",
                ))
            }
        };
        let parent = std::env::temp_dir().canonicalize()?;
        let root = parent.join(format!("{PREFIX}{id}"));
        if restore {
            let meta = fs::symlink_metadata(&root)?;
            if meta.file_type().is_symlink() || !meta.is_dir() {
                return Err(io::Error::other("invalid fixture directory"));
            }
            if fs::symlink_metadata(root.join("receipt"))?
                .file_type()
                .is_symlink()
            {
                return Err(io::Error::other("symlink fixture receipt refused"));
            }
            if fs::read_to_string(root.join("receipt"))? != format!("native-acceptance-v1:{id}\n") {
                return Err(io::Error::other("fixture receipt mismatch"));
            }
        } else {
            use std::os::unix::fs::DirBuilderExt;
            let mut builder = fs::DirBuilder::new();
            builder.mode(0o700).create(&root)?;
            use std::io::Write;
            use std::os::unix::fs::OpenOptionsExt;
            let mut receipt = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(root.join("receipt"))?;
            receipt.write_all(format!("native-acceptance-v1:{id}\n").as_bytes())?;
            receipt.sync_all()?;
            settings::write(
                &root.join("settings.json"),
                &settings::Settings {
                    overlay_enabled: false,
                    record_audio: true,
                    after_session_keep: settings::AfterSessionKeep::Ask,
                    call_prompt_enabled: false,
                    call_prompt_auto_start: false,
                    calendar_prompts: false,
                    calendar_agenda: false,
                    ..Default::default()
                },
            )?;
        }
        use std::os::{fd::AsRawFd, unix::fs::OpenOptionsExt};
        let lease = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(root.join("lease"))?;
        // SAFETY: a live owned file descriptor, nonblocking exclusive advisory
        // lock. Crash/process exit releases it; no stale-PID deletion protocol.
        if unsafe { libc::flock(lease.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
            return Err(io::Error::last_os_error());
        }
        let host = Self {
            root,
            _lease: lease,
            id,
            next: AtomicU64::new(0),
            closing: Arc::new(AtomicBool::new(false)),
        };
        host.audit()?;
        Ok(host)
    }
    fn audit(&self) -> io::Result<()> {
        fn walk(root: &Path, path: &Path, files: &mut usize, bytes: &mut u64) -> io::Result<()> {
            let meta = match fs::symlink_metadata(path) {
                Ok(meta) => meta,
                Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
                Err(e) => return Err(e),
            };
            let canonical = match path.canonicalize() {
                Ok(path) => path,
                Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
                Err(e) => return Err(e),
            };
            if meta.file_type().is_symlink() || !canonical.starts_with(root) {
                return Err(io::Error::other("fixture path escaped or became a symlink"));
            }
            *files += 1;
            *bytes = bytes.saturating_add(meta.len());
            if *files > MAX_FILES || *bytes > MAX_BYTES {
                return Err(io::Error::other("fixture budget exceeded"));
            }
            if meta.is_dir() {
                for entry in fs::read_dir(path)? {
                    walk(root, &entry?.path(), files, bytes)?;
                }
            } else if !meta.is_file() {
                return Err(io::Error::other("fixture contains nonregular file"));
            }
            Ok(())
        }
        let root = self.root.canonicalize()?;
        walk(&root, &self.root, &mut 0, &mut 0)
    }
    fn assert_runtime(&self, runtime: &Runtime) -> Result<(), String> {
        self.audit()
            .map_err(|_| "Fixture isolation/budget check failed.")?;
        if self.closing.load(Ordering::Acquire)
            || runtime.live.as_ref().is_some_and(|l| {
                l.microphone.is_some() || l.runner.is_some() || l.system_audio.is_some()
            })
            || runtime.live_source.is_some()
            || runtime.source_session.is_some()
            || runtime.live_budget.is_some()
            || runtime.granola.is_some()
            || runtime.granola_sign_in.is_some()
        {
            return Err("Unexpected external resource in synthetic runtime.".into());
        }
        if FAULT
            .lock()
            .map_err(|_| "Fixture fault state unavailable.")?
            .fatal
        {
            return Err("Fixture cleanup failed; do not Stop/attach.".into());
        }
        Ok(())
    }
}

struct Fictional;
impl crate::cue_evaluator::Evaluator for Fictional {
    fn evaluate(
        &mut self,
        request: &crate::cue_evaluator::Request,
        cancel: &crate::cue_evaluator::Cancellation,
    ) -> Result<String, crate::cue_evaluator::Failure> {
        // No request/response logging, network client, transport or credential.
        let _ = cancel;
        Ok(serde_json::json!({"action":"quiet","cue":null,"sourceIds":request.sources().first().map(|s|vec![s.id.clone()]).unwrap_or_default()}).to_string())
    }
}
fn engine() -> Result<engine::Engine, String> {
    let worker = crate::cue_evaluator::Worker::start(Fictional, Duration::from_secs(5))
        .map_err(|_| "Fictional worker unavailable.")?;
    let disclosure = engine::ProcessorDisclosure::new(
        "Fictional in-process worker".into(),
        "Synthetic fixture only; no network or credentials.".into(),
    )
    .map_err(|_| "Fixture disclosure invalid.")?;
    let processor = engine::ProcessorConfiguration::new(
        "native-acceptance-fictional".into(),
        1,
        "fixed-quiet-v1".into(),
        engine::ProcessingLocation::OnDevice,
        "synthetic-v1".into(),
        disclosure,
    )
    .map_err(|_| "Fixture processor invalid.")?;
    Ok(engine::Engine::live_with_evaluator(worker, processor))
}

/// Called by the SAME start_live_session_with boundary reached by the actual
/// Start/Resume IPC handlers. No readiness/device/provider constructor runs.
pub(super) fn start(
    app: &tauri::AppHandle,
    resume: Option<crate::live_control::ResumeRequest>,
) -> Result<(), String> {
    let host = app.state::<Host>();
    let session = {
        let state = app.state::<AppState>();
        let mut runtime = state
            .0
            .lock()
            .map_err(|_| "Synthetic runtime unavailable.")?;
        host.assert_runtime(&runtime)?;
        let ticket = runtime
            .begin_live_start()?
            .with_meeting_title(Some(Some(TITLE.into())))
            .with_resume(resume);
        let session = runtime.install_acceptance_start(&ticket, engine()?)?;
        crate::publish(app, &mut runtime);
        session
    };
    crate::recording_lifecycle::start(app, session);
    crate::companion::refresh(app);
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Phase {
    Checkpoint,
    Final,
    Primary,
}
#[derive(Default)]
struct Fault {
    armed: Option<(PathBuf, Phase)>,
    completed: Option<Phase>,
    fatal: bool,
}
static FAULT: Mutex<Fault> = Mutex::new(Fault {
    armed: None,
    completed: None,
    fatal: false,
});

/// Worker-only disk hook. The production open fails against a real temporary
/// directory obstruction, which is removed BEFORE the worker sees the error.
/// Initial manifest writes are never faulted. Checkpoints remain five seconds.
pub(crate) fn manifest_write(
    dir: &Path,
    finalizing: bool,
    write: impl FnOnce() -> io::Result<()>,
) -> io::Result<()> {
    let phase = if finalizing {
        Phase::Final
    } else {
        Phase::Checkpoint
    };
    let armed = {
        let mut fault = FAULT.lock().expect("synthetic fault mutex poisoned");
        if fault
            .armed
            .as_ref()
            .is_some_and(|(d, p)| d == dir && *p == phase)
        {
            fault.armed.take()
        } else {
            None
        }
    };
    let Some((dir, _)) = armed else {
        return write();
    };
    refuse(&dir.join("audio.tmp"), phase, write)
}

fn refuse<T>(
    obstacle: &Path,
    phase: Phase,
    operation: impl FnOnce() -> io::Result<T>,
) -> io::Result<T> {
    if fs::create_dir(obstacle).is_err() {
        if let Ok(mut fault) = FAULT.lock() {
            fault.fatal = true;
        }
        panic!("synthetic metadata fault could not be armed");
    }
    let result = operation();
    if fs::remove_dir(obstacle).is_err() {
        if let Ok(mut fault) = FAULT.lock() {
            fault.fatal = true;
        }
        panic!("synthetic metadata obstruction cleanup failed");
    }
    if result.is_ok() {
        if let Ok(mut fault) = FAULT.lock() {
            fault.fatal = true;
        }
        panic!("synthetic metadata refusal did not exercise the real write");
    }
    if let Ok(mut fault) = FAULT.lock() {
        fault.completed = Some(phase);
    }
    result
}

pub(crate) fn primary_open<T>(
    destination: &Path,
    temporary: &Path,
    open: impl FnOnce() -> io::Result<T>,
) -> io::Result<T> {
    let armed = {
        let mut fault = FAULT.lock().expect("synthetic fault mutex poisoned");
        if fault
            .armed
            .as_ref()
            .is_some_and(|(p, phase)| p == destination && *phase == Phase::Primary)
        {
            fault.armed.take().is_some()
        } else {
            false
        }
    };
    if armed {
        refuse(temporary, Phase::Primary, open)
    } else {
        open()
    }
}

fn main_only(window: &tauri::WebviewWindow) -> Result<(), String> {
    (window.label() == "main")
        .then_some(())
        .ok_or("Fixture commands are notebook-only.".into())
}

#[tauri::command]
fn native_fixture_step(window: tauri::WebviewWindow, app: tauri::AppHandle) -> Result<(), String> {
    main_only(&window)?;
    let host = app.state::<Host>();
    let (session, at) = {
        let state = app.state::<AppState>();
        let mut runtime = state
            .0
            .lock()
            .map_err(|_| "Synthetic runtime unavailable.")?;
        host.assert_runtime(&runtime)?;
        if runtime.engine.state.status != engine::Status::Running {
            return Err("Start a synthetic session first.".into());
        }
        let n = host.next.fetch_add(1, Ordering::Relaxed);
        if n >= 240 {
            return Err("Synthetic feed limit reached; restart with a fresh fixture.".into());
        }
        runtime.sync();
        let at = runtime.engine.state.elapsed_ms;
        let session = runtime.engine.session();
        runtime.engine.ingest(
            session,
            engine::Segment {
                id: format!("fictional-{n}"),
                at_ms: at,
                speaker: "Speaker".into(),
                speaker_id: None,
                text: if n % 2 == 0 {
                    "We will inspect the fictional east gate."
                } else {
                    "The fictional follow-up remains on Friday."
                }
                .into(),
                end_ms: None,
            },
        )?;
        crate::publish(&app, &mut runtime);
        (session, at)
    };
    if let Some(tee) = crate::audio_recording::tee_for(session) {
        let samples: Vec<f32> = (0..8_000)
            .map(|i| ((i as f32) * std::f32::consts::TAU * 220.0 / 16_000.0).sin() * 0.05)
            .collect();
        tee.send(crate::audio_recording::Track::Microphone, at, &samples);
    }
    crate::meeting_history_commands::acceptance_checkpoint(&app);
    Ok(())
}

#[tauri::command]
fn native_fixture_fault(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    phase: Phase,
    id: Option<String>,
) -> Result<(), String> {
    main_only(&window)?;
    let host = app.state::<Host>();
    let state = app.state::<AppState>();
    let runtime = state
        .0
        .lock()
        .map_err(|_| "Synthetic runtime unavailable.")?;
    host.assert_runtime(&runtime)?;
    let target = if phase == Phase::Primary {
        let id = id.ok_or("A synthetic saved meeting ID is required.")?;
        app.state::<meeting_history::Store>()
            .open_meeting(&id)
            .map_err(|_| "Synthetic saved meeting not found.")?;
        host.root.join("meetings").join(id).join("meeting.json")
    } else {
        if id.is_some() {
            return Err("Recording faults do not accept a saved target.".into());
        }
        let session = runtime.engine.session();
        let audio = crate::recording_lifecycle::recovered_audio(
            session,
            runtime.engine.meeting_offset_ms(),
        )
        .ok_or("No synthetic recording to fault.")?;
        let dir = app
            .state::<meeting_history::Store>()
            .recording_dir(&audio.folder)
            .ok_or("Invalid synthetic recording identity.")?;
        if dir.join("audio.tmp").exists() {
            return Err("Recording fault path unavailable.".into());
        }
        dir
    };
    if !target
        .canonicalize()
        .map_err(|_| "Fixture target missing.")?
        .starts_with(&host.root)
    {
        return Err("Fault target escaped fixture.".into());
    }
    let mut fault = FAULT.lock().map_err(|_| "Fixture fault unavailable.")?;
    if fault.armed.is_some() {
        return Err("A one-shot fault is already armed.".into());
    }
    fault.armed = Some((target, phase));
    fault.completed = None;
    Ok(())
}

#[tauri::command]
fn native_fixture_issue(window: tauri::WebviewWindow, app: tauri::AppHandle) -> Result<(), String> {
    main_only(&window)?;
    crate::meeting_history_commands::acceptance_issue(&app)
}

fn inventory(root: &Path) -> io::Result<Vec<serde_json::Value>> {
    use sha2::{Digest, Sha256};
    use std::io::Read;
    fn walk(root: &Path, path: &Path, rows: &mut Vec<serde_json::Value>) -> io::Result<()> {
        let meta = match fs::symlink_metadata(path) {
            Ok(m) => m,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e),
        };
        if meta.file_type().is_symlink() {
            return Err(io::Error::other("fixture inventory symlink refused"));
        }
        if meta.is_dir() {
            for e in fs::read_dir(path)? {
                walk(root, &e?.path(), rows)?;
            }
        } else if meta.is_file() && path.file_name().is_none_or(|n| n != "observations.ndjson") {
            if rows.len() >= MAX_FILES || meta.len() > 16 * 1024 * 1024 {
                return Err(io::Error::other("inventory limit"));
            }
            let mut file = fs::File::open(path)?;
            let mut hash = Sha256::new();
            let mut buf = [0u8; 65536];
            loop {
                let count = file.read(&mut buf)?;
                if count == 0 {
                    break;
                }
                hash.update(&buf[..count]);
            }
            rows.push(serde_json::json!({"relative":path.strip_prefix(root).map_err(io::Error::other)?.to_string_lossy(),"bytes":meta.len(),"sha256":format!("{:x}",hash.finalize()),"manifest":if path.file_name().is_some_and(|n|n=="audio.json") {path.parent().and_then(crate::audio_recording::Manifest::read)} else {None}}));
        }
        Ok(())
    }
    let mut rows = Vec::new();
    walk(root, root, &mut rows)?;
    rows.sort_by_key(|v| v["relative"].as_str().unwrap_or_default().to_owned());
    Ok(rows)
}

#[tauri::command]
async fn native_fixture_observe(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
) -> Result<serde_json::Value, String> {
    main_only(&window)?;
    let (id, session, registered, permission, counts) = {
        let host = app.state::<Host>();
        let state = app.state::<AppState>();
        let runtime = state
            .0
            .lock()
            .map_err(|_| "Synthetic runtime unavailable.")?;
        host.assert_runtime(&runtime)?;
        (
            host.id.clone(),
            runtime.engine.session(),
            runtime.engine.cue_outcomes().registered,
            runtime.engine.has_processing_permission(),
            runtime.engine.cue_outcomes(),
        )
    };
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    let handle = app.clone();
    app.run_on_main_thread(move || {
        let probe = handle.get_webview_window("cue").map(|w| {
            (
                w.is_visible().unwrap_or(false),
                w.is_focused().unwrap_or(false),
            )
        });
        let _ = tx.send(probe);
    })
    .map_err(|_| "Native window probe unavailable.")?;
    let probe =
        tauri::async_runtime::spawn_blocking(move || rx.recv_timeout(Duration::from_secs(5)))
            .await
            .map_err(|_| "Native probe worker failed.")?
            .map_err(|_| "Native probe did not complete.")?;
    let (completed, armed, fatal) = {
        let fault = FAULT.lock().map_err(|_| "Fixture fault unavailable.")?;
        (fault.completed, fault.armed.is_some(), fault.fatal)
    };
    let root = app.state::<Host>().root.clone();
    let files = tauri::async_runtime::spawn_blocking(move || inventory(&root))
        .await
        .map_err(|_| "Inventory worker failed.")?
        .map_err(|_| "Fixture inventory failed.")?;
    let report = serde_json::json!({"fixtureId":id,"build":crate::build_info::build_info(),"composition":["8c0f607b0c3a44e160e46e0282b59bb286e2f734","550a34dc734651568a9b1cda736536a8873a487e","9d29f8b2ed35a24da2d529083b99db09ad12f640"],"session":session,"registered":registered,"permission":permission,"outcomes":counts,"nativeCue":probe.map(|(visible,focused)|serde_json::json!({"visible":visible,"focused":focused})),"faultCompleted":completed,"faultArmed":armed,"cleanupFailed":fatal,"files":files});
    let root = app.state::<Host>().root.clone();
    let bytes = serde_json::to_vec(&report).map_err(|_| "Evidence serialization failed.")?;
    tauri::async_runtime::spawn_blocking(move || -> io::Result<()> {
        use std::{io::Write, os::unix::fs::OpenOptionsExt};
        let path = root.join("observations.ndjson");
        if fs::metadata(&path).is_ok_and(|m| m.len() > 1024 * 1024) || bytes.len() > 64 * 1024 {
            return Err(io::Error::other("evidence limit"));
        }
        let mut file = fs::OpenOptions::new()
            .append(true)
            .create(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(path)?;
        file.write_all(&bytes)?;
        file.write_all(b"\n")?;
        file.sync_all()
    })
    .await
    .map_err(|_| "Evidence worker failed.")?
    .map_err(|_| "Evidence could not be retained.")?;
    Ok(report)
}

#[path = "../../native_acceptance_manifest.rs"]
mod manifest;

fn guard_invoke(invoke: &tauri::ipc::Invoke<tauri::Wry>) -> Result<(), String> {
    let command = invoke.message.command();
    if !manifest::COMMANDS.contains(&command) {
        return Err("Command absent from isolated host allowlist.".into());
    }
    let body = match invoke.message.payload() {
        tauri::ipc::InvokeBody::Json(v) => v,
        _ => return Err("Raw fixture payloads refused.".into()),
    };
    if command == "update_notes"
        && body.get("notes").and_then(|v| v.as_str())
            != Some("Synthetic checklist: inspect the fictional east gate.")
    {
        return Err("Only fixed fictional notes accepted.".into());
    }
    if command == "edit_kept_meeting_notes"
        && body
            .get("edit")
            .is_some_and(|v| !v.is_null() && v.as_str() != Some("Fictional saved edit."))
    {
        return Err("Only fixed fictional saved edits accepted.".into());
    }
    if [
        "stop_capture",
        "stop_live_session",
        "respond_to_end_prompt",
        "keep_meeting_in_history",
    ]
    .contains(&command)
        && FAULT
            .lock()
            .map_err(|_| "Fixture fault unavailable.")?
            .armed
            .as_ref()
            .is_some_and(|(_, p)| *p == Phase::Checkpoint)
    {
        return Err("Await the armed checkpoint refusal before Stop/Keep.".into());
    }
    let view = invoke.message.webview_ref();
    if view.label() != "main"
        && !(view.label() == "cue"
            && [
                "snapshot",
                "set_overlay",
                "set_live_cues_paused",
                "respond_to_end_prompt",
            ]
            .contains(&command))
    {
        return Err("Command/window absent from isolated host allowlist.".into());
    }
    let app = view.app_handle();
    let host = app
        .try_state::<Host>()
        .ok_or("Isolated host is not initialized.")?;
    let state = app
        .try_state::<AppState>()
        .ok_or("Isolated runtime is not initialized.")?;
    let runtime = state
        .0
        .lock()
        .map_err(|_| "Synthetic runtime unavailable.")?;
    host.assert_runtime(&runtime)
}

pub(super) fn run() {
    let host = Host::create().expect("isolated fixture initialization refused");
    let (settings, saved) = settings::Store::open(Some(host.root.join("settings.json")), false);
    let store = meeting_history::Store::open(Some(host.root.join("meetings")), false);
    let mut runtime = Runtime::default();
    crate::settings_commands::apply(&mut runtime, &saved);
    host.assert_runtime(&runtime)
        .expect("synthetic runtime invariant");
    let closing = host.closing.clone();
    let handler = tauri::generate_handler![
        native_fixture_step,
        native_fixture_fault,
        native_fixture_observe,
        native_fixture_issue,
        crate::snapshot,
        crate::processing_snapshot,
        crate::start_live_session,
        crate::resume_live_session,
        crate::stop_live_session,
        crate::capture_control::stop_capture,
        crate::set_overlay,
        crate::set_live_cues_paused,
        crate::update_notes,
        crate::processing_commands::review_processing_scope,
        crate::processing_commands::approve_processing_scope,
        crate::processing_commands::revoke_processing,
        crate::meeting_history_commands::meeting_history_status,
        crate::meeting_history_commands::set_after_session_keep,
        crate::meeting_history_commands::respond_to_end_prompt,
        crate::meeting_history_commands::keep_meeting_in_history,
        crate::meeting_history_commands::update_kept_session_meeting,
        crate::meeting_history_commands::answer_recovery,
        crate::meeting_history_commands::kept_meetings,
        crate::meeting_history_commands::open_kept_meeting,
        crate::meeting_history_commands::kept_meeting_audio_parts,
        crate::meeting_history_commands::kept_meeting_audio,
        crate::meeting_history_commands::edit_kept_meeting_notes,
        crate::settings_commands::settings_status,
    ];
    let app = tauri::Builder::default()
        // No plugins, menus, permission/capture/device enumeration, keychain,
        // update service, calendar backend or ordinary manage/setup functions.
        .manage(host)
        .manage(settings)
        .manage(store)
        .manage(AppState(Mutex::new(runtime)))
        .manage(crate::microphone::Controller::default())
        .manage(crate::companion::WindowState::default())
        .manage(crate::menu_bar::Shown::default())
        .manage(crate::meeting_qa::SavedQuestions::default())
        .invoke_handler(move |invoke| {
            if let Err(reason) = guard_invoke(&invoke) {
                invoke.resolver.reject(reason);
                return true;
            }
            handler(invoke)
        })
        .setup(|app| {
            crate::meeting_history_commands::manage_acceptance(app.handle());
            for label in ["main", "cue"] {
                let url = if label == "main" {
                    "index.html"
                } else {
                    "index.html?window=cue"
                };
                let mut builder = tauri::WebviewWindowBuilder::new(
                    app,
                    label,
                    tauri::WebviewUrl::App(url.into()),
                )
                .incognito(true)
                .title("SYNTHETIC ACCEPTANCE — no devices or providers")
                .on_navigation(|url| url.scheme() == "tauri" && url.host_str() == Some("localhost"))
                .on_new_window(|_, _| tauri::webview::NewWindowResponse::Deny);
                if label == "cue" {
                    builder = builder
                        .inner_size(320.0, 76.0)
                        .visible(false)
                        .focusable(false)
                        .focused(false)
                        .always_on_top(true)
                        .skip_taskbar(true)
                        .resizable(false)
                        .decorations(true)
                        .title_bar_style(tauri::TitleBarStyle::Overlay)
                        .hidden_title(true);
                } else {
                    builder = builder
                        .inner_size(1320.0, 880.0)
                        .initialization_script(include_str!("driver.js"));
                }
                builder.build()?;
            }
            crate::companion_macos::hide_controls(app)?;
            crate::companion::refresh(app.handle());
            // Same runtime clock and publication route, no native watcher or
            // ordinary lifecycle timer (which could start external services).
            let handle = app.handle().clone();
            let closing = app.state::<Host>().closing.clone();
            std::thread::spawn(move || {
                while !closing.load(Ordering::Acquire) {
                    std::thread::sleep(Duration::from_millis(200));
                    let state = handle.state::<AppState>();
                    if let Ok(mut runtime) = state.0.lock() {
                        if handle.state::<Host>().assert_runtime(&runtime).is_err() {
                            break;
                        }
                        runtime.sync();
                        crate::publish(&handle, &mut runtime);
                    }
                }
            });
            Ok(())
        })
        .build(crate::application_context())
        .expect("isolated native acceptance host");
    app.run(move |_, event| {
        if matches!(event, tauri::RunEvent::Exit) {
            closing.store(true, Ordering::Release);
        }
    });
}
