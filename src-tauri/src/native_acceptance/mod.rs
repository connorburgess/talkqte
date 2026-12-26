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

const SEED_MARKER: &str = "seed-only.v1";
const SEED_TITLE: &str = "Fictional Orchard bounded replay";
const SEED_FRAMES: usize = 512_000;
const SEED_CHUNK: usize = 1_024;
const SEED_MS: u64 = 32_000;
const SEED_BYTES: u64 = 2 * 1024 * 1024;
const SEED_DEADLINE: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
enum FixtureStep {
    #[default]
    Tick,
    SeedKnownTurn,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Access {
    Query,
    AudioRead,
    Maintenance,
    LiveMutation,
    ObserveWrite,
    Seed,
}

// Exhaustive over the SAME 28-command ACL. Unknown commands never become reads.
fn access(command: &str, seed: bool) -> Result<Access, String> {
    Ok(match command {
        "native_fixture_step" if seed => Access::Seed,
        "native_fixture_step"
        | "native_fixture_fault"
        | "native_fixture_issue"
        | "start_live_session"
        | "resume_live_session"
        | "stop_live_session"
        | "stop_capture"
        | "set_overlay"
        | "set_live_cues_paused"
        | "update_notes"
        | "review_processing_scope"
        | "approve_processing_scope"
        | "revoke_processing"
        | "set_after_session_keep"
        | "respond_to_end_prompt"
        | "keep_meeting_in_history"
        | "update_kept_session_meeting"
        | "answer_recovery"
        | "edit_kept_meeting_notes" => Access::LiveMutation,
        // Both have cached-state side effects despite being status/list APIs.
        "processing_snapshot" | "kept_meetings" => Access::Maintenance,
        "native_fixture_observe" => Access::ObserveWrite,
        "snapshot"
        | "meeting_history_status"
        | "settings_status"
        | "open_kept_meeting"
        | "kept_meeting_audio_parts"
        | "kept_meeting_missing_audio" => Access::Query,
        "kept_meeting_audio" => Access::AudioRead,
        _ => return Err("Unclassified isolated command refused.".into()),
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ReceiptMode {
    Fresh,
    ExistingLive,
    SeedOnly,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SeedPhase {
    Preparing,
    Ready,
    Failed,
}
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct SeedLog {
    opened: u8,
    writes: [u32; 2],
    write_failed: [bool; 2],
    finish_attempts: [u8; 2],
    finish_ok: [Option<bool>; 2],
    open_unknown: bool,
    panicked_cleanup_unknown: bool,
    recording_folder: Option<String>,
    meeting_id: Option<String>,
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct SeedOutcome {
    log: SeedLog,
    error: Option<String>,
    audit_error: Option<String>,
}
impl SeedOutcome {
    fn record_audit_failure(&mut self) {
        // Fixed one-slot diagnostic; never replaces the worker phase/error.
        self.audit_error = Some("Seed result root audit failed.".into());
    }
}
struct SeedControl {
    phase: SeedPhase,
    deadline: std::time::Instant,
    cancel: Arc<AtomicBool>,
    worker_started: bool,
    starting: bool, // owns marker/spawn/handle-publication until transfer or proven no child
    worker: Option<std::thread::JoinHandle<SeedOutcome>>,
    settling: bool,
    outcome: Option<SeedOutcome>,
    failure: Option<String>,
}
impl SeedControl {
    fn new() -> Self {
        Self {
            phase: SeedPhase::Preparing,
            deadline: std::time::Instant::now() + SEED_DEADLINE,
            cancel: Arc::new(AtomicBool::new(false)),
            worker_started: false,
            starting: false,
            worker: None,
            settling: false,
            outcome: None,
            failure: None,
        }
    }
    fn fail(&mut self, reason: &str) {
        if self.phase != SeedPhase::Ready {
            self.phase = SeedPhase::Failed;
            self.failure.get_or_insert_with(|| reason.to_owned());
            self.cancel.store(true, Ordering::Release);
        }
    }
    fn retained(&self) -> bool {
        self.starting || self.worker.is_some() || self.settling
    }
    fn start_worker(&mut self) {
        assert!(!self.worker_started && !self.retained());
        self.worker_started = true;
        self.starting = true;
    }
    fn no_child(&mut self, reason: &str) {
        // Only marker/pre-spawn refusal or spawn Err may use this path.
        assert!(self.starting && self.worker.is_none() && !self.settling);
        self.fail(reason);
        self.starting = false;
    }
    fn publish_worker(&mut self, worker: std::thread::JoinHandle<SeedOutcome>) {
        assert!(self.starting && self.worker.is_none() && !self.settling);
        // Same mode guard: install owned handle BEFORE releasing starting custody.
        self.worker = Some(worker);
        self.starting = false;
    }
    fn complete(&mut self, outcome: SeedOutcome, now: std::time::Instant) {
        if now >= self.deadline || self.cancel.load(Ordering::Acquire) {
            self.fail("Seed deadline/cancellation: native cleanup is not confirmed.");
        }
        if self.phase == SeedPhase::Preparing {
            if outcome.error.is_none() && outcome.audit_error.is_none() {
                self.phase = SeedPhase::Ready;
            } else {
                self.fail("Seed worker/final audit failed; retain the receipt and outcomes.");
            }
        }
        self.outcome = Some(outcome);
        self.settling = false;
    }
}
struct Admission {
    mode: ReceiptMode,
    fatal: bool,
    seed: Option<SeedControl>,
}
impl Admission {
    fn new(restored: bool) -> Self {
        Self {
            mode: if restored {
                ReceiptMode::ExistingLive
            } else {
                ReceiptMode::Fresh
            },
            fatal: false,
            seed: None,
        }
    }
    fn admit(&mut self, access: Access) -> Result<(), String> {
        if self.fatal {
            return Err("Receipt admission is terminal.".into());
        }
        match self.mode {
            ReceiptMode::Fresh => match access {
                Access::Query | Access::AudioRead => Ok(()),
                Access::Maintenance => {
                    Err("Choose a fixture mode before maintenance queries.".into())
                }
                Access::Seed => {
                    self.mode = ReceiptMode::SeedOnly;
                    self.seed = Some(SeedControl::new());
                    Ok(())
                }
                _ => {
                    // Irreversible BEFORE handler/async dispatch, even if it later fails/no-ops.
                    self.mode = ReceiptMode::ExistingLive;
                    Ok(())
                }
            },
            ReceiptMode::ExistingLive => {
                if access == Access::Seed {
                    Err("A live/mutation receipt can never become a seed receipt.".into())
                } else {
                    Ok(())
                }
            }
            ReceiptMode::SeedOnly => {
                let seed = self.seed.as_ref().ok_or("Seed owner unavailable.")?;
                if seed.phase == SeedPhase::Preparing || seed.retained() {
                    return Err("Seed worker is preparing/retained; no handler admitted.".into());
                }
                match access {
                    Access::Query | Access::ObserveWrite => Ok(()),
                    Access::Maintenance | Access::AudioRead if seed.phase == SeedPhase::Ready => {
                        Ok(())
                    }
                    _ => Err("Seed-only receipt forbids this mutation/repeated seed.".into()),
                }
            }
        }
    }
}

#[derive(Clone)]
struct SeedGate {
    cancel: Arc<AtomicBool>,
    deadline: std::time::Instant,
}
impl SeedGate {
    fn work(&self) -> Result<(), String> {
        if self.cancel.load(Ordering::Acquire) || std::time::Instant::now() >= self.deadline {
            self.cancel.store(true, Ordering::Release);
            Err("Seed work cancelled/deadline exceeded; cleanup still owed.".into())
        } else {
            Ok(())
        }
    }
}

fn seed_resume_refused(root: &Path) -> io::Result<()> {
    match fs::symlink_metadata(root.join(SEED_MARKER)) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
        Ok(_) => Err(io::Error::other(
            "seed receipt resume refused BEFORE Store cleanup",
        )),
    }
}
fn seed_marker(root: &Path, id: &str) -> io::Result<()> {
    use std::{io::Write, os::unix::fs::OpenOptionsExt};
    let mut file = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(root.join(SEED_MARKER))?;
    file.write_all(format!("seed-only-v1:{id}\n").as_bytes())?;
    file.sync_all()?;
    fs::File::open(root)?.sync_all()
}
fn seed_budget(dir: &Path) -> Result<(), String> {
    let mut bytes = 0u64;
    for track in [
        crate::audio_recording::Track::Microphone,
        crate::audio_recording::Track::Call,
    ] {
        match fs::symlink_metadata(dir.join(track.file())) {
            Ok(m) if m.is_file() && !m.file_type().is_symlink() => {
                bytes = bytes.checked_add(m.len()).ok_or("Seed byte overflow.")?;
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            _ => return Err("Unexpected seed track type/read failure.".into()),
        }
    }
    if bytes > SEED_BYTES {
        Err("Seed output exceeds its fixed two-MiB cap.".into())
    } else {
        Ok(())
    }
}
fn seed_samples(at: usize, lane: usize, samples: &mut [f32]) {
    for (i, v) in samples.iter_mut().enumerate() {
        let frame = at + i;
        let marker = (25 * 16_000..27 * 16_000).contains(&frame);
        let amplitude = if marker { 0.07 } else { 0.03 };
        let frequency = if lane == 0 { 220.0 } else { 330.0 };
        *v = ((frame as f32) * std::f32::consts::TAU * frequency / 16_000.0).sin() * amplitude;
    }
}
fn seed_lane(
    factory: &crate::audio_recording::OpenEncoder,
    dir: &Path,
    lane: usize,
    gate: &SeedGate,
    log: &mut SeedLog,
) -> Result<(), String> {
    use crate::audio_recording::Track;
    gate.work()?;
    let track = if lane == 0 {
        Track::Microphone
    } else {
        Track::Call
    };
    let mut encoder = match factory(&dir.join(track.file())) {
        Ok(e) => e,
        Err(_) => {
            log.open_unknown = true;
            return Err("Encoder open failed; partial native cleanup is unknown.".into());
        }
    };
    log.opened += 1;
    // Successful open reserves exactly ONE consuming finish on THIS worker.
    // It survives cancellation/deadline/write Err; it is not new work admission.
    let mut problem = None;
    let mut samples = [0.0; SEED_CHUNK];
    for at in (0..SEED_FRAMES).step_by(SEED_CHUNK) {
        if let Err(e) = gate.work() {
            problem = Some(e);
            break;
        }
        seed_samples(at, lane, &mut samples);
        log.writes[lane] += 1;
        if encoder.write(&samples).is_err() {
            log.write_failed[lane] = true;
            problem = Some("Seed write failed.".into());
            break;
        }
        if let Err(e) = seed_budget(dir) {
            problem = Some(e);
            break;
        }
    }
    log.finish_attempts[lane] += 1;
    let closed = encoder.finish().is_ok(); // consumes Box once, never retried/dropped again here
    log.finish_ok[lane] = Some(closed);
    if !closed {
        return Err(problem.unwrap_or_else(|| "Encoder finish uncertain.".into()));
    }
    if let Some(e) = problem {
        return Err(e);
    }
    gate.work()?;
    seed_budget(dir)
}
fn seed_tracks(
    factory: &crate::audio_recording::OpenEncoder,
    dir: &Path,
    gate: &SeedGate,
    log: &mut SeedLog,
) -> Result<(), String> {
    seed_lane(factory, dir, 0, gate, log)?;
    seed_lane(factory, dir, 1, gate, log)
}
fn known_content() -> meeting_history::Content {
    use meeting_history::{Content, Label, Line, Sources};
    use std::collections::BTreeMap;
    Content {
        recording_ids: Vec::new(),
        transcript_cut: None,
        cue_outcomes: None,
        cue_outcome_history: None,
        started_at_ms: 1_000,
        duration_ms: SEED_MS,
        sources: Sources::Both,
        application: None,
        transcribed_by: None,
        transcript: vec![
            Line {
                at_ms: 10_000,
                end_ms: Some(20_000),
                label: Some(Label::Them),
                echo: false,
                marked: false,
                speaker_id: Some(0),
                text: "The fictional gate review continues.".into(),
            },
            Line {
                at_ms: 20_000,
                end_ms: Some(28_000),
                label: Some(Label::Them),
                echo: false,
                marked: false,
                speaker_id: Some(0),
                text: "The fictional final segment reaches its reported end.".into(),
            },
        ],
        speaker_names: BTreeMap::new(),
        speaker_merges: BTreeMap::new(),
        notes: "Synthetic checklist: inspect the fictional east gate.".into(),
        focus: vec![],
        cues: vec![],
        meeting_notes: None,
        meeting_notes_edit: None,
        meeting_notes_original_retained: false,
        meeting_notes_generation: None,
        ended_automatically: None,
        microphone: None,
        gaps: vec![],
        live_list: None,
        questions_asked: None,
        notes_revision: None,
        commitments: Vec::new(),
        screens: Vec::new(),
    }
}
fn generate_seed(app: &tauri::AppHandle, gate: &SeedGate, log: &mut SeedLog) -> Result<(), String> {
    use crate::audio_recording::{Manifest, Track, TrackInfo, SAMPLE_RATE};
    use std::collections::BTreeMap;
    gate.work()?;
    let host = app.state::<Host>();
    host.audit().map_err(|_| "Seed root audit failed.")?;
    let store = app.state::<meeting_history::Store>();
    gate.work()?;
    let dir = store
        .new_recording_dir()
        .map_err(|_| "Seed recording allocation failed.")?;
    log.recording_folder = dir.file_name().map(|n| n.to_string_lossy().into_owned());
    let factory = crate::audio_recording::encoder().ok_or("Existing encoder unavailable.")?;
    seed_tracks(&factory, &dir, gate, log)?;
    gate.work()?;
    let manifest = Manifest {
        version: 1,
        format: "aac-adts".into(),
        sample_rate: SAMPLE_RATE,
        channels: 1,
        offset_ms: 0,
        tracks: BTreeMap::from([Track::Microphone, Track::Call].map(|t| {
            (
                t,
                TrackInfo {
                    file: t.file().into(),
                    duration_ms: SEED_MS,
                },
            )
        })),
    };
    manifest
        .write(&dir)
        .map_err(|_| "Seed manifest write failed.")?;
    gate.work()?;
    let kept = store
        .keep(SEED_TITLE, known_content())
        .map_err(|_| "Seed primary publication failed.")?;
    log.meeting_id = Some(kept.id.clone());
    gate.work()?;
    // DIRECT Store API: never lifecycle attach/discard or rollback deletion on error.
    store
        .attach_audio(&kept.id, &dir, 0)
        .map_err(|_| "Seed attachment failed; preserve all paths.")?;
    gate.work()?;
    host.audit()
        .map_err(|_| "Seed final root audit failed.".to_string())
}

struct Host {
    root: PathBuf,
    _lease: fs::File,
    id: String,
    next: AtomicU64,
    closing: Arc<AtomicBool>,
    admission: Mutex<Admission>,
}
impl Host {
    fn mode(&self) -> std::sync::MutexGuard<'_, Admission> {
        match self.admission.lock() {
            Ok(g) => g,
            Err(p) => {
                let mut g = p.into_inner();
                g.fatal = true;
                if let Some(seed) = &mut g.seed {
                    seed.fail("Seed owner lock poisoned.");
                }
                g
            }
        }
    }
    fn admit(&self, app: &tauri::AppHandle, access: Access) -> Result<(), String> {
        // No filesystem scan while preparation/retained native work is active.
        {
            let mode = self.mode();
            if mode.fatal {
                return Err("Receipt admission is terminal.".into());
            }
            if mode
                .seed
                .as_ref()
                .is_some_and(|s| s.phase == SeedPhase::Preparing || s.retained())
            {
                return Err("Seed is preparing/retained; handler not admitted.".into());
            }
        }
        self.audit()
            .map_err(|_| "Fixture isolation/budget check failed.")?;
        let state = app.state::<AppState>();
        let runtime = state
            .0
            .lock()
            .map_err(|_| "Synthetic runtime unavailable.")?;
        self.assert_runtime(&runtime)?; // cheap check only, no disk I/O
                                        // Whenever BOTH locks are needed the order is Runtime -> mode.
        self.mode().admit(access)
        // Locks dropped BEFORE generated handler/async Store/window work.
    }
    fn fail_seed(&self, reason: &str) {
        // Mode-only terminal latch never acquires Runtime afterward.
        if let Some(seed) = &mut self.mode().seed {
            seed.fail(reason);
        }
    }
    fn seed_busy_or_failed(&self) -> bool {
        let m = self.mode();
        m.seed
            .as_ref()
            .is_some_and(|s| s.phase != SeedPhase::Ready || s.retained())
    }
    fn existing_live(&self) -> bool {
        let m = self.mode();
        m.mode == ReceiptMode::ExistingLive && !m.fatal
    }
    fn seed_report(&self) -> serde_json::Value {
        let m = self.mode();
        serde_json::json!({
            "mode":format!("{:?}",m.mode), "terminal":m.fatal,
            "seed":m.seed.as_ref().map(|s| serde_json::json!({
                "phase":format!("{:?}",s.phase), "workerRetained":s.retained(),
                "failure":s.failure, "outcome":s.outcome,
                "inputFramesPerTrack":SEED_FRAMES, "declaredDurationMs":SEED_MS,
                "actualDecodedExtentVerified":false,
            }))
        })
    }
    fn begin_seed(&self, app: &tauri::AppHandle) -> Result<(), String> {
        self.audit().map_err(|_| "Seed root audit failed.")?;
        let gate = {
            let state = app.state::<AppState>();
            let runtime = state
                .0
                .lock()
                .map_err(|_| "Synthetic runtime unavailable.")?;
            self.assert_runtime(&runtime)?;
            if runtime.engine.state.status == engine::Status::Running || runtime.live.is_some() {
                return Err("Known-turn seed requires a fresh idle receipt.".into());
            }
            let mut m = self.mode();
            if m.fatal || m.mode != ReceiptMode::SeedOnly {
                return Err("Seed was not exclusively admitted.".into());
            }
            let s = m.seed.as_mut().ok_or("Seed reservation missing.")?;
            if s.phase != SeedPhase::Preparing || s.worker_started {
                return Err("Seed is one-shot.".into());
            }
            s.start_worker();
            SeedGate {
                cancel: s.cancel.clone(),
                deadline: s.deadline,
            }
        };
        // Permanent marker precedes FIRST recording allocation/encoder action.
        if seed_marker(&self.root, &self.id).is_err() {
            self.mode()
                .seed
                .as_mut()
                .expect("permanent seed reservation")
                .no_child("Seed marker failed; no recording/encoder action admitted.");
            return Err("Seed marker failed; retain the receipt.".into());
        }
        if let Err(error) = gate.work() {
            self.mode()
                .seed
                .as_mut()
                .expect("permanent seed reservation")
                .no_child("Seed cancelled before worker construction.");
            return Err(error);
        }
        let app = app.clone();
        let worker = std::thread::Builder::new()
            .name("synthetic-known-turn".into())
            .spawn(move || {
                let mut log = SeedLog::default();
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    generate_seed(&app, &gate, &mut log)
                }));
                let error = match result {
                    Ok(r) => r.err(),
                    Err(_) => {
                        log.panicked_cleanup_unknown = true;
                        Some("Seed panic; implicit native cleanup unverified.".into())
                    }
                };
                SeedOutcome {
                    log,
                    error,
                    audit_error: None,
                }
            });
        match worker {
            Ok(worker) => {
                // Unique admitted handler, worker_started set before spawn;
                // no other path installs/replaces a worker. Even timeout/poison
                // retains THIS handle instead of detaching its owned context.
                self.mode()
                    .seed
                    .as_mut()
                    .expect("permanent seed reservation")
                    .publish_worker(worker);
                Ok(())
            }
            Err(_) => {
                self.mode()
                    .seed
                    .as_mut()
                    .expect("permanent seed reservation")
                    .no_child("Seed worker construction failed.");
                Err("Seed worker construction failed; retain marker/receipt.".into())
            }
        }
    }
    fn poll_seed(&self, app: &tauri::AppHandle) {
        let finished = {
            let mut m = self.mode();
            let Some(s) = &mut m.seed else {
                return;
            };
            if s.phase == SeedPhase::Preparing && std::time::Instant::now() >= s.deadline {
                s.fail("Seed timeout; worker/native cleanup not confirmed.");
            }
            if s.worker.as_ref().is_some_and(|h| h.is_finished()) {
                s.settling = true;
                s.worker.take()
            } else {
                None
            }
        };
        let Some(worker) = finished else {
            return;
        };
        // No Runtime/mode/Store guard across join or filesystem audit. The
        // finished worker/handle is still owned HERE; not a native-close fence.
        let mut outcome = worker.join().unwrap_or_else(|_| SeedOutcome {
            log: SeedLog {
                panicked_cleanup_unknown: true,
                ..Default::default()
            },
            error: Some("Seed worker join failed; native cleanup unknown.".into()),
            audit_error: None,
        });
        if self.audit().is_err() {
            outcome.record_audit_failure();
        }
        let state = app.state::<AppState>();
        // Poison never restores permission; recovery here only retains result.
        let runtime = state.0.lock();
        let runtime_ok = runtime
            .as_ref()
            .is_ok_and(|r| self.assert_runtime(r).is_ok());
        let mut mode = self.mode();
        if let Some(s) = &mut mode.seed {
            if !runtime_ok {
                s.fail("Synthetic runtime unavailable at seed completion.");
            }
            s.complete(outcome, std::time::Instant::now());
        }
        // Only state publication under guards. UI/resolver work happens later.
    }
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
            // Validated receipt, BEFORE Store/manage/launch cleanup.
            seed_resume_refused(&root)?;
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
            admission: Mutex::new(Admission::new(restore)),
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
        // Caller audits outside Runtime/mode locks; this check does no I/O.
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
    host.audit()
        .map_err(|_| "Fixture isolation/budget check failed.")?;
    let session = {
        let state = app.state::<AppState>();
        let mut runtime = state
            .0
            .lock()
            .map_err(|_| "Synthetic runtime unavailable.")?;
        host.assert_runtime(&runtime)?;
        if !host.existing_live() {
            return Err("Seed/fresh receipt cannot Start or Resume.".into());
        }
        let ticket = runtime
            .begin_live_start()?
            .with_meeting_title(Some(Some(TITLE.into())))
            .with_resume(resume);
        let session = runtime.install_acceptance_start(&ticket, engine()?)?;
        app.state::<meeting_history::Store>()
            .begin_capture(&runtime.engine);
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

struct SeedAwait {
    app: tauri::AppHandle,
}
impl Drop for SeedAwait {
    fn drop(&mut self) {
        self.app
            .state::<Host>()
            .fail_seed("Seed waiter cancelled/returned before Ready.");
    }
}
fn wait_seed(app: &tauri::AppHandle) -> Result<(), String> {
    loop {
        let host = app.state::<Host>();
        host.poll_seed(app);
        {
            let m = host.mode();
            let seed = m.seed.as_ref().ok_or("Seed owner missing.")?;
            match seed.phase {
                SeedPhase::Ready => return Ok(()),
                SeedPhase::Failed => {
                    return Err(seed
                        .failure
                        .clone()
                        .unwrap_or_else(|| "Seed failed.".into()))
                }
                SeedPhase::Preparing => {}
            }
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}
#[tauri::command]
async fn native_fixture_step(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    mode: Option<FixtureStep>,
) -> Result<(), String> {
    main_only(&window)?;
    if mode.unwrap_or_default() == FixtureStep::SeedKnownTurn {
        let _waiter = SeedAwait { app: app.clone() };
        app.state::<Host>().begin_seed(&app)?;
        tauri::async_runtime::spawn_blocking(move || wait_seed(&app))
            .await
            .map_err(|_| "Seed waiter failed; worker remains owned.")?
    } else {
        tick_fixture(&app)
    }
}
fn tick_fixture(app: &tauri::AppHandle) -> Result<(), String> {
    let host = app.state::<Host>();
    host.audit()
        .map_err(|_| "Fixture isolation/budget check failed.")?;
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
    host.audit()
        .map_err(|_| "Fixture isolation/budget check failed.")?;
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
        let audio = crate::recording_lifecycle::recovered_audio_in(
            crate::recording_lifecycle::state(),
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
        host.audit()
            .map_err(|_| "Fixture isolation/budget check failed.")?;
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
    let report = serde_json::json!({"fixtureId":id,"build":crate::build_info::build_info(),"composition":["e40bad605200af94ced582d12a94f64766917616","baad1a36a6b68b229a73d7da6ff241d83999c477","0393919cf3ecf4ece5eaf5ef182ba08ff5b21ad0","f527de8f4069d16d8c0b2f4c697613283ef87418"],"receiptMode":app.state::<Host>().seed_report(),"session":session,"registered":registered,"permission":permission,"outcomes":counts,"nativeCue":probe.map(|(visible,focused)|serde_json::json!({"visible":visible,"focused":focused})),"faultCompleted":completed,"faultArmed":armed,"cleanupFailed":fatal,"files":files});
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
    let seed = if command == "native_fixture_step" {
        let object = body.as_object().ok_or("Fixture step object required.")?;
        if object.keys().any(|k| k != "mode") {
            return Err("Only the fixed step selector is accepted.".into());
        }
        match object.get("mode") {
            None | Some(serde_json::Value::Null) => false,
            Some(serde_json::Value::String(v)) if v == "tick" => false,
            Some(serde_json::Value::String(v)) if v == "seedKnownTurn" => true,
            _ => return Err("Unknown fixed fixture step.".into()),
        }
    } else {
        false
    };
    host.admit(app, access(command, seed)?)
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
    let handler: fn(tauri::ipc::Invoke) -> bool = tauri::generate_handler![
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
        crate::meeting_history_commands::kept_meeting_missing_audio,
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
                    let host = handle.state::<Host>();
                    host.poll_seed(&handle);
                    if !host.existing_live() {
                        continue;
                    }
                    if host.audit().is_err() {
                        host.mode().fatal = true;
                        break;
                    }
                    let state = handle.state::<AppState>();
                    if let Ok(mut runtime) = state.0.lock() {
                        if host.assert_runtime(&runtime).is_err() {
                            host.mode().fatal = true;
                            break;
                        }
                        runtime.sync();
                        crate::publish(&handle, &mut runtime);
                    };
                }
            });
            Ok(())
        })
        .build(crate::application_context())
        .expect("isolated native acceptance host");
    app.run(move |app, event| {
        if let tauri::RunEvent::ExitRequested { api, .. } = &event {
            if app.state::<Host>().seed_busy_or_failed() {
                // No implicit detach/cleanup on normal exit of an uncertain seed.
                // Exact-process termination remains a separately approved action.
                api.prevent_exit();
            }
        }
        if matches!(event, tauri::RunEvent::Exit) {
            closing.store(true, Ordering::Release);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gate() -> SeedGate {
        SeedGate {
            cancel: Arc::new(AtomicBool::new(false)),
            deadline: std::time::Instant::now() + Duration::from_secs(60),
        }
    }
    fn success() -> SeedOutcome {
        SeedOutcome {
            log: SeedLog::default(),
            error: None,
            audit_error: None,
        }
    }
    fn ready() -> Admission {
        let mut admission = Admission::new(false);
        admission.admit(Access::Seed).unwrap();
        admission
            .seed
            .as_mut()
            .unwrap()
            .complete(success(), std::time::Instant::now());
        admission
    }

    #[test]
    fn every_acl_command_is_classified_without_expansion() {
        assert_eq!(manifest::COMMANDS.len(), 29);
        for command in manifest::COMMANDS {
            assert!(access(command, false).is_ok(), "{command}");
        }
        assert!(access("provider_keys_status", false).is_err());
        assert_eq!(access("native_fixture_step", true).unwrap(), Access::Seed);
    }
    #[test]
    fn every_accepted_mutator_permanently_excludes_seed_even_without_handler_success() {
        for command in manifest::COMMANDS {
            let class = access(command, false).unwrap();
            if !matches!(class, Access::LiveMutation | Access::ObserveWrite) {
                continue;
            }
            let mut a = Admission::new(false);
            a.admit(class).unwrap(); // The handler can now fail/no-op: no rollback API exists.
            assert_eq!(a.mode, ReceiptMode::ExistingLive, "{command}");
            assert!(a.admit(Access::Seed).is_err(), "{command}");
        }
    }
    #[test]
    fn fresh_queries_do_not_choose_mode_but_maintenance_is_not_admitted() {
        let mut a = Admission::new(false);
        a.admit(Access::Query).unwrap();
        a.admit(Access::AudioRead).unwrap();
        assert!(a.admit(Access::Maintenance).is_err());
        assert_eq!(a.mode, ReceiptMode::Fresh);
        a.admit(Access::Seed).unwrap();
    }
    #[test]
    fn restored_receipt_cannot_seed_or_reset_mode() {
        let mut a = Admission::new(true);
        assert!(a.admit(Access::Seed).is_err());
        a.admit(Access::LiveMutation).unwrap();
        assert_eq!(a.mode, ReceiptMode::ExistingLive);
    }
    #[test]
    fn preparing_refuses_every_handler_including_second_seed_and_start() {
        let mut a = Admission::new(false);
        a.admit(Access::Seed).unwrap();
        for class in [
            Access::Query,
            Access::AudioRead,
            Access::Maintenance,
            Access::LiveMutation,
            Access::ObserveWrite,
            Access::Seed,
        ] {
            assert!(a.admit(class).is_err());
        }
    }
    #[test]
    fn ready_allows_inspection_and_audio_but_no_product_mutation_or_second_start() {
        let mut a = ready();
        for command in manifest::COMMANDS {
            let class = access(command, false).unwrap();
            assert_eq!(
                a.admit(class).is_ok(),
                !matches!(class, Access::LiveMutation),
                "{command}"
            );
        }
        assert!(a.admit(Access::Seed).is_err());
        assert!(a
            .admit(access("start_live_session", false).unwrap())
            .is_err());
    }
    #[test]
    fn settled_failure_only_allows_diagnostics_not_audio_or_maintenance() {
        let mut a = Admission::new(false);
        a.admit(Access::Seed).unwrap();
        a.seed.as_mut().unwrap().fail("write failed");
        a.admit(Access::Query).unwrap();
        a.admit(Access::ObserveWrite).unwrap();
        for class in [
            Access::AudioRead,
            Access::Maintenance,
            Access::LiveMutation,
            Access::Seed,
        ] {
            assert!(a.admit(class).is_err());
        }
    }
    #[test]
    fn timeout_retains_settling_owner_and_late_success_cannot_publish_ready() {
        let mut a = Admission::new(false);
        a.admit(Access::Seed).unwrap();
        let s = a.seed.as_mut().unwrap();
        s.settling = true; // The poller owns the finished JoinHandle outside locks.
        s.fail("timeout");
        assert!(s.retained());
        assert!(a.admit(Access::Query).is_err());
        let s = a.seed.as_mut().unwrap();
        s.complete(success(), std::time::Instant::now());
        assert_eq!(s.phase, SeedPhase::Failed);
        assert!(!s.retained());
        assert!(s.outcome.is_some());
    }
    #[test]
    fn failed_during_handle_publication_keeps_ownership_and_refuses_every_handler() {
        let mut admission = Admission::new(false);
        admission.admit(Access::Seed).unwrap();
        admission.seed.as_mut().unwrap().start_worker();
        let (entered, observed) = std::sync::mpsc::channel();
        let (release, resume) = std::sync::mpsc::channel();
        let completions = Arc::new(AtomicU64::new(0));
        let completed = completions.clone();
        // The creator owns the returned handle locally, intentionally holding
        // publication after the child has entered, as can happen in begin_seed.
        let worker = std::thread::spawn(move || {
            entered.send(()).unwrap();
            resume.recv_timeout(Duration::from_secs(5)).unwrap();
            completed.fetch_add(1, Ordering::Relaxed);
            success()
        });
        observed.recv_timeout(Duration::from_secs(5)).unwrap();
        let seed = admission.seed.as_mut().unwrap();
        assert!(seed.starting && seed.worker.is_none());
        seed.fail("timeout/poison before handle publication");
        assert!(seed.retained());
        for class in [
            Access::Query,
            Access::AudioRead,
            Access::Maintenance,
            Access::LiveMutation,
            Access::ObserveWrite,
            Access::Seed,
        ] {
            assert!(admission.admit(class).is_err(), "{class:?}");
        }
        let seed = admission.seed.as_mut().unwrap();
        seed.publish_worker(worker);
        assert!(!seed.starting && seed.worker.is_some() && seed.retained());
        release.send(()).unwrap();
        // Own fake is released: one transfer to settling, one consuming join.
        seed.settling = true;
        let worker = seed.worker.take().unwrap();
        assert!(seed.retained());
        let outcome = worker.join().unwrap();
        seed.complete(outcome, std::time::Instant::now());
        assert_eq!(completions.load(Ordering::Relaxed), 1);
        assert_eq!(seed.phase, SeedPhase::Failed);
        assert!(!seed.retained());
        assert!(seed.worker_started); // no reset or second construction
    }
    #[test]
    fn proven_no_child_failure_releases_starting_custody_without_resetting_failure() {
        let mut seed = SeedControl::new();
        seed.start_worker();
        assert!(seed.retained());
        seed.no_child("spawn Err: no child exists");
        assert!(!seed.retained());
        assert!(seed.worker_started);
        assert_eq!(seed.phase, SeedPhase::Failed);
    }
    #[test]
    fn final_audit_failure_preserves_primary_worker_error_and_phase_log() {
        let mut seed = SeedControl::new();
        let mut outcome = SeedOutcome {
            log: SeedLog {
                write_failed: [true, false],
                finish_ok: [Some(false), None],
                ..Default::default()
            },
            error: Some("Seed write failed.".into()),
            audit_error: None,
        };
        outcome.record_audit_failure();
        outcome.record_audit_failure(); // bounded one-slot, not an appended chain
        seed.complete(outcome, std::time::Instant::now());
        assert_eq!(seed.phase, SeedPhase::Failed);
        let outcome = seed.outcome.unwrap();
        assert_eq!(outcome.error.as_deref(), Some("Seed write failed."));
        assert_eq!(
            outcome.audit_error.as_deref(),
            Some("Seed result root audit failed.")
        );
        assert_eq!(outcome.log.write_failed, [true, false]);
        assert_eq!(outcome.log.finish_ok, [Some(false), None]);
    }
    #[test]
    fn audit_failure_alone_cannot_promote_successful_worker_to_ready() {
        let mut seed = SeedControl::new();
        let mut outcome = success();
        outcome.record_audit_failure();
        seed.complete(outcome, std::time::Instant::now());
        assert_eq!(seed.phase, SeedPhase::Failed);
        let outcome = seed.outcome.unwrap();
        assert!(outcome.error.is_none());
        assert!(outcome.audit_error.is_some());
    }
    #[test]
    fn expired_success_is_failed_and_fatal_never_reopens_admission() {
        let mut a = ready();
        let s = a.seed.as_mut().unwrap();
        s.phase = SeedPhase::Preparing;
        s.deadline = std::time::Instant::now();
        s.complete(success(), std::time::Instant::now());
        assert_eq!(s.phase, SeedPhase::Failed);
        a.fatal = true;
        assert!(a.admit(Access::Query).is_err());
    }
    #[test]
    fn admission_order_linearizes_seed_versus_already_accepted_mutator() {
        let state = Arc::new(Mutex::new(Admission::new(false)));
        let (accepted, wait) = std::sync::mpsc::channel();
        let (release, resume) = std::sync::mpsc::channel();
        let other = state.clone();
        let worker = std::thread::spawn(move || {
            other.lock().unwrap().admit(Access::LiveMutation).unwrap();
            accepted.send(()).unwrap();
            resume.recv_timeout(Duration::from_secs(5)).unwrap();
            // Simulate a previously admitted async handler completing later.
        });
        wait.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(state.lock().unwrap().admit(Access::Seed).is_err());
        release.send(()).unwrap();
        worker.join().unwrap();
        assert_eq!(state.lock().unwrap().mode, ReceiptMode::ExistingLive);
    }

    #[derive(Default)]
    struct Calls {
        opens: usize,
        writes: usize,
        finishes: usize,
        drops: usize,
    }
    struct FakeEncoder {
        calls: Arc<Mutex<Calls>>,
        cancel: Arc<AtomicBool>,
        write_error: bool,
        finish_error: bool,
        cancel_on_write: bool,
    }
    impl Drop for FakeEncoder {
        fn drop(&mut self) {
            self.calls.lock().unwrap().drops += 1;
        }
    }
    impl crate::audio_recording::Encoder for FakeEncoder {
        fn write(&mut self, samples: &[f32]) -> Result<(), String> {
            assert_eq!(samples.len(), SEED_CHUNK);
            assert!(samples.iter().all(|v| v.is_finite() && v.abs() <= 0.071));
            self.calls.lock().unwrap().writes += 1;
            if self.cancel_on_write {
                self.cancel.store(true, Ordering::Release);
            }
            if self.write_error {
                Err("fictional write refusal".into())
            } else {
                Ok(())
            }
        }
        fn finish(self: Box<Self>) -> Result<(), String> {
            self.calls.lock().unwrap().finishes += 1;
            if self.finish_error {
                Err("fictional uncertain close".into())
            } else {
                Ok(())
            }
        }
    }
    struct Folder(PathBuf);
    impl Folder {
        fn new() -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let path = std::env::temp_dir().join(format!(
                "talkqte-seed-unit-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }
    impl Drop for Folder {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }
    fn fake(
        gate: &SeedGate,
        open_error: bool,
        write_error: bool,
        finish_error: bool,
        cancel_on_write: bool,
    ) -> (crate::audio_recording::OpenEncoder, Arc<Mutex<Calls>>) {
        let calls = Arc::new(Mutex::new(Calls::default()));
        let counts = calls.clone();
        let cancel = gate.cancel.clone();
        (
            Arc::new(move |_| {
                {
                    let mut c = counts.lock().unwrap();
                    assert_eq!(c.opens, c.finishes, "next lane opened before prior finish");
                    c.opens += 1;
                }
                if open_error {
                    return Err("fictional partial open".into());
                }
                Ok(Box::new(FakeEncoder {
                    calls: counts.clone(),
                    cancel: cancel.clone(),
                    write_error,
                    finish_error,
                    cancel_on_write,
                }))
            }),
            calls,
        )
    }
    #[test]
    fn two_lanes_are_bounded_and_finished_once_each() {
        let folder = Folder::new();
        let gate = gate();
        let (factory, calls) = fake(&gate, false, false, false, false);
        let mut log = SeedLog::default();
        seed_tracks(&factory, &folder.0, &gate, &mut log).unwrap();
        let calls = calls.lock().unwrap();
        assert_eq!(
            (calls.opens, calls.writes, calls.finishes, calls.drops),
            (2, 1000, 2, 2)
        );
        assert_eq!(log.writes, [500, 500]);
        assert_eq!(log.finish_attempts, [1, 1]);
        assert_eq!(log.finish_ok, [Some(true), Some(true)]);
    }
    #[test]
    fn returned_write_error_still_finishes_once_and_prevents_second_lane() {
        let folder = Folder::new();
        let gate = gate();
        let (factory, calls) = fake(&gate, false, true, false, false);
        let mut log = SeedLog::default();
        assert!(seed_tracks(&factory, &folder.0, &gate, &mut log).is_err());
        let c = calls.lock().unwrap();
        assert_eq!((c.opens, c.writes, c.finishes, c.drops), (1, 1, 1, 1));
        assert_eq!(log.write_failed, [true, false]);
        assert_eq!(log.finish_attempts, [1, 0]);
    }
    #[test]
    fn finish_error_is_terminal_without_retry_or_second_open() {
        let folder = Folder::new();
        let gate = gate();
        let (factory, calls) = fake(&gate, false, false, true, false);
        let mut log = SeedLog::default();
        assert!(seed_tracks(&factory, &folder.0, &gate, &mut log).is_err());
        let c = calls.lock().unwrap();
        assert_eq!((c.opens, c.writes, c.finishes, c.drops), (1, 500, 1, 1));
        assert_eq!(log.finish_ok, [Some(false), None]);
    }
    #[test]
    fn ambiguous_open_never_invents_finish_or_second_lane() {
        let folder = Folder::new();
        let gate = gate();
        let (factory, calls) = fake(&gate, true, false, false, false);
        let mut log = SeedLog::default();
        assert!(seed_tracks(&factory, &folder.0, &gate, &mut log).is_err());
        let c = calls.lock().unwrap();
        assert_eq!((c.opens, c.writes, c.finishes, c.drops), (1, 0, 0, 0));
        assert!(log.open_unknown);
    }
    #[test]
    fn cancellation_during_admitted_write_keeps_only_reserved_finish() {
        let folder = Folder::new();
        let gate = gate();
        let (factory, calls) = fake(&gate, false, false, false, true);
        let mut log = SeedLog::default();
        assert!(seed_tracks(&factory, &folder.0, &gate, &mut log).is_err());
        let c = calls.lock().unwrap();
        assert_eq!((c.opens, c.writes, c.finishes, c.drops), (1, 1, 1, 1));
        assert_eq!(log.finish_attempts, [1, 0]);
    }
    #[test]
    fn held_write_timeout_retains_worker_then_performs_reserved_finish_without_ready() {
        struct Held {
            entered: std::sync::mpsc::Sender<()>,
            release: std::sync::mpsc::Receiver<()>,
            calls: Arc<Mutex<Calls>>,
        }
        impl crate::audio_recording::Encoder for Held {
            fn write(&mut self, _: &[f32]) -> Result<(), String> {
                self.calls.lock().unwrap().writes += 1;
                self.entered.send(()).unwrap();
                self.release.recv_timeout(Duration::from_secs(5)).unwrap();
                Ok(())
            }
            fn finish(self: Box<Self>) -> Result<(), String> {
                self.calls.lock().unwrap().finishes += 1;
                Ok(())
            }
        }
        let folder = Folder::new();
        let mut seed = SeedControl::new();
        seed.worker_started = true;
        let gate = SeedGate {
            cancel: seed.cancel.clone(),
            deadline: seed.deadline,
        };
        let (entered, observed) = std::sync::mpsc::channel();
        let (release, resume) = std::sync::mpsc::channel();
        let resume = Mutex::new(Some(resume));
        let calls = Arc::new(Mutex::new(Calls::default()));
        let counts = calls.clone();
        let factory: crate::audio_recording::OpenEncoder = Arc::new(move |_| {
            counts.lock().unwrap().opens += 1;
            Ok(Box::new(Held {
                entered: entered.clone(),
                release: resume.lock().unwrap().take().unwrap(),
                calls: counts.clone(),
            }))
        });
        let path = folder.0.clone();
        seed.worker = Some(std::thread::spawn(move || {
            let mut log = SeedLog::default();
            let error = seed_tracks(&factory, &path, &gate, &mut log).err();
            SeedOutcome {
                log,
                error,
                audit_error: None,
            }
        }));
        observed.recv_timeout(Duration::from_secs(5)).unwrap();
        seed.fail("timeout while admitted write remains held");
        assert!(seed.retained());
        assert!(!seed.worker.as_ref().unwrap().is_finished());
        assert_eq!(calls.lock().unwrap().finishes, 0);
        release.send(()).unwrap();
        // Test-only wait after releasing its own fake API; production poll only
        // takes a handle after is_finished, never blocks on an active SDK call.
        let outcome = seed.worker.take().unwrap().join().unwrap();
        seed.complete(outcome, std::time::Instant::now());
        assert_eq!(seed.phase, SeedPhase::Failed);
        assert_eq!(calls.lock().unwrap().opens, 1);
        assert_eq!(calls.lock().unwrap().writes, 1);
        assert_eq!(calls.lock().unwrap().finishes, 1);
        assert_eq!(seed.outcome.unwrap().log.finish_attempts, [1, 0]);
    }
    #[test]
    fn pre_cancelled_worker_never_opens() {
        let folder = Folder::new();
        let gate = gate();
        gate.cancel.store(true, Ordering::Release);
        let (factory, calls) = fake(&gate, false, false, false, false);
        assert!(seed_tracks(&factory, &folder.0, &gate, &mut SeedLog::default()).is_err());
        assert_eq!(calls.lock().unwrap().opens, 0);
    }
    #[test]
    fn checked_byte_cap_prevents_finish_success_from_admitting_second_lane() {
        let folder = Folder::new();
        let file = fs::File::create(
            folder
                .0
                .join(crate::audio_recording::Track::Microphone.file()),
        )
        .unwrap();
        file.set_len(SEED_BYTES + 1).unwrap();
        let gate = gate();
        let (factory, calls) = fake(&gate, false, false, false, false);
        let mut log = SeedLog::default();
        assert!(seed_tracks(&factory, &folder.0, &gate, &mut log).is_err());
        let c = calls.lock().unwrap();
        assert_eq!((c.opens, c.writes, c.finishes), (1, 1, 1));
        assert_eq!(log.finish_ok, [Some(true), None]);
    }
    #[test]
    fn unexpected_track_symlink_is_not_a_successful_budget_check() {
        let folder = Folder::new();
        std::os::unix::fs::symlink(
            "missing-fictional-target",
            folder.0.join(crate::audio_recording::Track::Call.file()),
        )
        .unwrap();
        assert!(seed_budget(&folder.0).is_err());
    }
    #[test]
    fn fixed_marker_is_one_shot_and_blocks_resume_without_touching_receipt_files() {
        let folder = Folder::new();
        seed_resume_refused(&folder.0).unwrap();
        fs::write(folder.0.join("evidence"), b"fictional retained evidence").unwrap();
        seed_marker(&folder.0, "00000000000000000000000000000001").unwrap();
        let marker = fs::read(folder.0.join(SEED_MARKER)).unwrap();
        assert!(seed_marker(&folder.0, "00000000000000000000000000000001").is_err());
        assert!(seed_resume_refused(&folder.0).is_err());
        assert_eq!(fs::read(folder.0.join(SEED_MARKER)).unwrap(), marker);
        assert_eq!(
            fs::read(folder.0.join("evidence")).unwrap(),
            b"fictional retained evidence"
        );
    }
    #[test]
    fn symlink_marker_also_refuses_resume() {
        let folder = Folder::new();
        std::os::unix::fs::symlink("missing-fictional-target", folder.0.join(SEED_MARKER)).unwrap();
        assert!(seed_resume_refused(&folder.0).is_err());
    }
    #[test]
    fn known_content_is_both_and_exact_grouped_ten_to_twenty_eight() {
        let content = known_content();
        assert_eq!(content.sources, meeting_history::Sources::Both);
        assert_eq!(content.duration_ms, 32_000);
        assert_eq!(
            content
                .transcript
                .iter()
                .map(|l| (l.at_ms, l.end_ms, l.speaker_id, l.label))
                .collect::<Vec<_>>(),
            vec![
                (
                    10_000,
                    Some(20_000),
                    Some(0),
                    Some(meeting_history::Label::Them)
                ),
                (
                    20_000,
                    Some(28_000),
                    Some(0),
                    Some(meeting_history::Label::Them)
                )
            ]
        );
        assert!(content.cue_outcome_history.is_none());
        assert!(content.gaps.is_empty());
    }
}
