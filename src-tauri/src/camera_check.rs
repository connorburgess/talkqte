//! Opt-in, local-only pre-call camera preview controller for Settings.
//!
//! Rust owns camera authorization, device enumeration, session lifecycle,
//! frame bounds, and hardware release. Nothing touches camera hardware or
//! triggers macOS TCC on Settings mount (`snapshot()` is pure in-memory).
//! Frames are video-only, bounded (<= 640x480, <= 64 KiB JPEG / <= 88 KiB
//! data URL, <= 15 fps), kept in a single pull-based latest-frame slot (never
//! queued over push events), and never recorded, written to disk, persisted,
//! logged, or sent to any network/model/transcript/cue path.

use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Condvar, Mutex,
    },
    time::{Duration, Instant},
};

pub const MAX_FRAME_WIDTH: u32 = 640;
pub const MAX_FRAME_HEIGHT: u32 = 480;
pub const MAX_JPEG_BYTES: usize = 64 * 1024;
/// 23-byte `"data:image/jpeg;base64,"` prefix + ceil(65_536 / 3) * 4 (87_384) = 87_407 bytes.
pub const MAX_DATA_URL_BYTES: usize = 88 * 1024;
pub const MIN_FRAME_INTERVAL: Duration = Duration::from_millis(66);
pub const MAX_DEVICES: usize = 24;
pub const MAX_DEVICE_LABEL_CHARS: usize = 120;
pub const MAX_REQUEST_ID_CHARS: usize = 64;
/// Non-forgetting retired requestId cap per controller lifetime. Entries are
/// never silently evicted; reaching capacity fails closed for new requestIds.
pub const MAX_RETIRED_REQUEST_IDS: usize = 1024;
/// Evidence-based lease bound: frontend pulls frames or sends a scoped
/// heartbeat every <= 3 s while the Settings camera-check pane is visibly open.
/// If the frontend is hidden, reloaded, or lost without calling Stop, the
/// native watchdog detects lease expiry within WATCHDOG_POLL + LEASE_TTL and
/// transitions through `stopping` until actual hardware cleanup completes.
pub const LEASE_TTL: Duration = Duration::from_secs(10);
pub const MAX_PREVIEW_DURATION: Duration = Duration::from_secs(15 * 60);
pub const WATCHDOG_POLL: Duration = Duration::from_millis(500);

const DATA_URL_PREFIX: &str = "data:image/jpeg;base64,";
const UNAVAILABLE_NON_MAC: &str = "Local camera preview is available on macOS only.";
const UNAVAILABLE_LAB: &str = "Local camera preview is unavailable in lab runs.";
const DENIED_MESSAGE: &str = concat!(
    "Camera permission is off. ",
    crate::platform::allow_in_privacy_settings!(camera),
    ", then try again."
);
const MISSING_MESSAGE: &str = concat!(
    "No camera was found on ",
    crate::platform::this_device!(),
    ". Connect a camera and try again."
);
const BUSY_HARDWARE_MESSAGE: &str =
    "The selected camera is currently busy or unavailable. Try another camera or try again.";
const DISCONNECTED_MESSAGE: &str =
    "The active camera was disconnected. Select another camera or start preview again.";

static NEXT_CONTROLLER_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum State {
    Off,
    Starting,
    Previewing,
    Stopping,
    Denied,
    Missing,
    Busy,
    Disconnected,
    Unavailable,
    Error,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceInfo {
    /// Session-scoped opaque identifier (`"cam-1"`, ...). Native hardware UIDs
    /// remain in Rust memory and never cross IPC.
    pub id: String,
    pub label: String,
    pub is_default: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub revision: u64,
    pub controller_id: u64,
    pub preview_id: Option<String>,
    pub request_id: Option<String>,
    pub state: State,
    pub devices: Vec<DeviceInfo>,
    pub selected_device_id: Option<String>,
    pub active_device_label: Option<String>,
    pub mirrored: bool,
    pub can_start: bool,
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Frame {
    pub preview_id: String,
    pub seq: u64,
    pub width: u32,
    pub height: u32,
    pub mime: String,
    pub jpeg_bytes: usize,
    pub data_url: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeDevice {
    pub native_id: String,
    pub label: String,
    pub is_default: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Permission {
    Granted,
    Denied,
    Unavailable,
}

pub enum CleanupOutcome {
    /// Hardware teardown and serial callback-queue drain completed.
    Released,
    /// Callback-queue drain was not acknowledged; caller MUST retain ownership
    /// of the stream (do not drop it) and keep the `Stopping`/admission fence
    /// closed.
    Unconfirmed(Box<dyn ActiveStream>),
}

pub enum OpenError {
    Denied,
    Missing,
    Busy,
    Unavailable(String),
    Failed(String),
    /// A post-attach open failure could not confirm callback-queue drain; the
    /// controller must quarantine the stream and hold `Stopping`.
    UnconfirmedCleanup(Box<dyn ActiveStream>),
}

pub trait ActiveStream: Send {
    fn stop(self: Box<Self>) -> CleanupOutcome;
}

pub trait FrameSink: Send + Sync {
    fn on_frame(&self, width: u32, height: u32, jpeg: &[u8]);
    fn on_disconnected(&self);
    fn on_runtime_error(&self, message: String);
}

pub trait CameraBackend: Send + Sync {
    fn supported(&self) -> bool;
    fn unavailable_reason(&self) -> Option<&'static str> {
        None
    }
    /// Called only after an explicit user Start, never on snapshot/mount.
    fn request_permission(&self) -> Permission;
    /// Called only after permission is Granted.
    fn list_devices(&self) -> Vec<NativeDevice>;
    /// Opens a video-only capture stream for `native_device_id` (or default).
    fn open(
        &self,
        native_device_id: Option<&str>,
        sink: Arc<dyn FrameSink>,
    ) -> Result<(NativeDevice, Box<dyn ActiveStream>), OpenError>;
}

pub struct UnavailableBackend {
    reason: &'static str,
}

impl UnavailableBackend {
    pub fn new(reason: &'static str) -> Self {
        Self { reason }
    }
}

impl CameraBackend for UnavailableBackend {
    fn supported(&self) -> bool {
        false
    }
    fn unavailable_reason(&self) -> Option<&'static str> {
        Some(self.reason)
    }
    fn request_permission(&self) -> Permission {
        Permission::Unavailable
    }
    fn list_devices(&self) -> Vec<NativeDevice> {
        Vec::new()
    }
    fn open(
        &self,
        _: Option<&str>,
        _: Arc<dyn FrameSink>,
    ) -> Result<(NativeDevice, Box<dyn ActiveStream>), OpenError> {
        Err(OpenError::Unavailable(self.reason.into()))
    }
}

pub fn for_app() -> Arc<dyn CameraBackend> {
    if crate::settings::lab_run() {
        return Arc::new(UnavailableBackend::new(UNAVAILABLE_LAB));
    }
    #[cfg(target_os = "macos")]
    {
        Arc::new(crate::camera_check_macos::MacCameraBackend::new())
    }
    #[cfg(not(target_os = "macos"))]
    {
        Arc::new(UnavailableBackend::new(UNAVAILABLE_NON_MAC))
    }
}

pub fn sanitize_label(raw: &str) -> String {
    let filtered: String = raw
        .chars()
        .filter(|c| {
            (!c.is_control() || c.is_whitespace())
                && !matches!(
                    c,
                    '\u{202A}'..='\u{202E}'
                        | '\u{2066}'..='\u{2069}'
                        | '\u{200E}'
                        | '\u{200F}'
                        | '\u{061C}'
                )
        })
        .collect();
    let normalized = filtered.split_whitespace().collect::<Vec<_>>().join(" ");
    let count = normalized.chars().count();
    if count <= MAX_DEVICE_LABEL_CHARS {
        return normalized;
    }
    let mut truncated: String = normalized
        .chars()
        .take(MAX_DEVICE_LABEL_CHARS.saturating_sub(1))
        .collect();
    truncated = truncated.trim_end().to_string();
    truncated.push('…');
    truncated
}

pub fn validate_request_id(raw: Option<String>) -> Result<Option<String>, String> {
    let Some(value) = raw else {
        return Ok(None);
    };
    let trimmed = value.trim();
    if trimmed.is_empty()
        || trimmed.len() > MAX_REQUEST_ID_CHARS
        || !trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    {
        return Err("Invalid camera preview request identifier.".into());
    }
    Ok(Some(trimmed.to_string()))
}

fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    let mut i = 0;
    while i + 3 <= input.len() {
        let n = ((input[i] as u32) << 16) | ((input[i + 1] as u32) << 8) | (input[i + 2] as u32);
        out.push(TABLE[((n >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 6) & 0x3f) as usize] as char);
        out.push(TABLE[(n & 0x3f) as usize] as char);
        i += 3;
    }
    let rem = input.len() - i;
    if rem == 1 {
        let n = (input[i] as u32) << 16;
        out.push(TABLE[((n >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3f) as usize] as char);
        out.push('=');
        out.push('=');
    } else if rem == 2 {
        let n = ((input[i] as u32) << 16) | ((input[i + 1] as u32) << 8);
        out.push(TABLE[((n >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 6) & 0x3f) as usize] as char);
        out.push('=');
    }
    out
}

/// Validates actual frame dimensions, JPEG byte cap, and encoded data-URL cap
/// before storing a frame in the single latest-frame slot.
pub fn encode_validated_frame(
    preview_id: &str,
    seq: u64,
    width: u32,
    height: u32,
    jpeg: &[u8],
) -> Option<Frame> {
    if width == 0 || height == 0 || width > MAX_FRAME_WIDTH || height > MAX_FRAME_HEIGHT {
        return None;
    }
    if jpeg.is_empty() || jpeg.len() > MAX_JPEG_BYTES {
        return None;
    }
    let encoded = encode_base64(jpeg);
    let mut data_url = String::with_capacity(DATA_URL_PREFIX.len() + encoded.len());
    data_url.push_str(DATA_URL_PREFIX);
    data_url.push_str(&encoded);
    if data_url.len() > MAX_DATA_URL_BYTES {
        return None;
    }
    Some(Frame {
        preview_id: preview_id.to_string(),
        seq,
        width,
        height,
        mime: "image/jpeg".into(),
        jpeg_bytes: jpeg.len(),
        data_url,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StopTarget {
    /// UI stop must name an exact previewId and/or requestId nonce.
    Exact {
        preview_id: Option<String>,
        request_id: Option<String>,
    },
    /// Native lifecycle stop (window close/hide/minimize, lease expiry, app
    /// exit, live session start).
    Lifecycle,
}

pub type StartOutcome = Result<(Vec<NativeDevice>, NativeDevice, Box<dyn ActiveStream>), OpenError>;

pub struct StartWork {
    pub generation: u64,
    pub native_device_id: Option<String>,
    pub old_stream: Option<Box<dyn ActiveStream>>,
}

pub struct CleanupWork {
    pub stream: Option<Box<dyn ActiveStream>>,
    pub final_state: State,
    pub error: Option<String>,
}

struct Inner {
    revision: u64,
    next_generation: u64,
    state: State,
    active_generation: u64,
    active_preview_id: Option<String>,
    active_request_id: Option<String>,
    active_stream: Option<Box<dyn ActiveStream>>,
    /// Streams whose callback-queue drain could not be confirmed. Kept owned
    /// here so native delegate/CI resources are never dropped un-drained and
    /// `is_busy_hw()` stays fenced.
    quarantined_streams: Vec<Box<dyn ActiveStream>>,
    in_flight_start: Option<u64>,
    cleanup_in_flight: bool,
    device_map: Vec<(DeviceInfo, String)>,
    selected_device_id: Option<String>,
    active_device_label: Option<String>,
    error: Option<String>,
    latest_frame: Option<Frame>,
    frame_seq: u64,
    last_frame_at: Option<Instant>,
    started_at: Option<Instant>,
    lease_expires_at: Option<Instant>,
    retired_request_ids: HashSet<String>,
    retired_request_ids_saturated: bool,
}

impl Inner {
    fn new(supported: bool, unavailable_reason: Option<&'static str>) -> Self {
        Self {
            revision: 1,
            next_generation: 0,
            state: if supported {
                State::Off
            } else {
                State::Unavailable
            },
            active_generation: 0,
            active_preview_id: None,
            active_request_id: None,
            active_stream: None,
            quarantined_streams: Vec::new(),
            in_flight_start: None,
            cleanup_in_flight: false,
            device_map: Vec::new(),
            selected_device_id: None,
            active_device_label: None,
            error: if supported {
                None
            } else {
                unavailable_reason.map(str::to_owned)
            },
            latest_frame: None,
            frame_seq: 0,
            last_frame_at: None,
            started_at: None,
            lease_expires_at: None,
            retired_request_ids: HashSet::new(),
            retired_request_ids_saturated: false,
        }
    }

    fn is_busy_hw(&self) -> bool {
        self.cleanup_in_flight
            || !self.quarantined_streams.is_empty()
            || self.in_flight_start.is_some()
            || self.active_stream.is_some()
            || matches!(
                self.state,
                State::Starting | State::Previewing | State::Stopping
            )
    }

    fn can_start(&self, supported: bool) -> bool {
        supported && !self.is_busy_hw() && self.state != State::Unavailable
    }

    fn snapshot(&self, controller_id: u64, supported: bool) -> Snapshot {
        Snapshot {
            revision: self.revision,
            controller_id,
            preview_id: self.active_preview_id.clone(),
            request_id: self.active_request_id.clone(),
            state: self.state,
            devices: self.device_map.iter().map(|(d, _)| d.clone()).collect(),
            selected_device_id: self.selected_device_id.clone(),
            active_device_label: self.active_device_label.clone(),
            mirrored: true,
            can_start: self.can_start(supported),
            error: self.error.clone(),
        }
    }

    fn bump_revision(&mut self) {
        self.revision = self.revision.saturating_add(1);
    }

    fn retire_request_id(&mut self, nonce: String) {
        if self.retired_request_ids.contains(&nonce) {
            return;
        }
        if self.retired_request_ids.len() >= MAX_RETIRED_REQUEST_IDS {
            // Never evict an older cancelled/retired nonce: fail closed for any
            // future requestId-bearing starts for the remainder of this lifetime.
            self.retired_request_ids_saturated = true;
            return;
        }
        self.retired_request_ids.insert(nonce);
    }

    fn is_request_id_retired(&self, nonce: &str) -> bool {
        self.retired_request_ids.contains(nonce)
    }

    fn reserve_request_id(&mut self, nonce: Option<&str>) -> Result<(), String> {
        let Some(nonce) = nonce else {
            return Ok(());
        };
        if self.retired_request_ids_saturated {
            return Err(
                "Camera preview session limit reached. Reopen TalkQTE to start another preview."
                    .into(),
            );
        }
        if self.retired_request_ids.len() >= MAX_RETIRED_REQUEST_IDS {
            self.retired_request_ids_saturated = true;
            return Err(
                "Camera preview session limit reached. Reopen TalkQTE to start another preview."
                    .into(),
            );
        }
        self.retired_request_ids.insert(nonce.to_string());
        Ok(())
    }

    fn matches_identity(&self, preview_id: Option<&str>, request_id: Option<&str>) -> bool {
        if !matches!(self.state, State::Starting | State::Previewing) {
            return false;
        }
        let preview_matches =
            preview_id.is_some() && self.active_preview_id.as_deref() == preview_id;
        let request_matches =
            request_id.is_some() && self.active_request_id.as_deref() == request_id;
        match (preview_id, request_id) {
            (Some(_), Some(_)) => preview_matches && request_matches,
            (Some(_), None) => preview_matches,
            (None, Some(_)) => request_matches,
            (None, None) => false,
        }
    }

    fn clear_active_session_fields(&mut self, clear_devices: bool) {
        self.active_generation = 0;
        self.active_preview_id = None;
        self.active_request_id = None;
        self.active_device_label = None;
        self.latest_frame = None;
        self.frame_seq = 0;
        self.last_frame_at = None;
        self.started_at = None;
        self.lease_expires_at = None;
        if clear_devices {
            self.device_map.clear();
            self.selected_device_id = None;
        }
    }

    fn populate_devices(&mut self, native_devices: Vec<NativeDevice>) {
        self.device_map.clear();
        for (idx, device) in native_devices.into_iter().take(MAX_DEVICES).enumerate() {
            let label = sanitize_label(&device.label);
            let label = if label.is_empty() {
                format!("Camera {}", idx + 1)
            } else {
                label
            };
            let info = DeviceInfo {
                id: format!("cam-{}", idx + 1),
                label,
                is_default: device.is_default,
            };
            self.device_map.push((info, device.native_id));
        }
    }

    fn native_id_for_opaque(&self, opaque_id: &str) -> Option<String> {
        self.device_map
            .iter()
            .find(|(info, _)| info.id == opaque_id)
            .map(|(_, native)| native.clone())
    }

    fn opaque_id_for_native(&self, native_id: &str) -> Option<String> {
        self.device_map
            .iter()
            .find(|(_, native)| native == native_id)
            .map(|(info, _)| info.id.clone())
    }
}

#[derive(Clone)]
pub struct Controller {
    controller_id: u64,
    backend: Arc<dyn CameraBackend>,
    active_flag: Arc<AtomicBool>,
    inner: Arc<Mutex<Inner>>,
    released_cv: Arc<Condvar>,
}

impl Controller {
    pub fn new(backend: Arc<dyn CameraBackend>) -> Self {
        let controller_id = NEXT_CONTROLLER_ID.fetch_add(1, Ordering::Relaxed);
        let supported = backend.supported();
        let reason = backend.unavailable_reason();
        Self {
            controller_id,
            backend,
            active_flag: Arc::new(AtomicBool::new(false)),
            inner: Arc::new(Mutex::new(Inner::new(supported, reason))),
            released_cv: Arc::new(Condvar::new()),
        }
    }

    pub fn for_app() -> Self {
        Self::new(for_app())
    }

    pub fn backend(&self) -> Arc<dyn CameraBackend> {
        Arc::clone(&self.backend)
    }

    /// Lock-free check for call-detection polling: returns `Some(true)` only
    /// when no camera preview is starting, active, or cleaning up.
    pub fn try_not_capturing(&self) -> Option<bool> {
        if self.inner.is_poisoned() {
            return None;
        }
        Some(!self.active_flag.load(Ordering::Acquire))
    }

    /// Checked under `AppState` -> `camera_check` lock order before live-session
    /// admission. Fails closed if the controller mutex is poisoned.
    pub fn is_idle_for_live_admission(&self) -> Result<bool, &'static str> {
        let inner = self
            .inner
            .lock()
            .map_err(|_| "Camera preview is unavailable.")?;
        Ok(!inner.is_busy_hw())
    }

    /// Cancels a synchronously reserved start before any worker is spawned
    /// (used when a post-reserve check sees concurrent mic/dictation capture).
    pub fn cancel_unstarted_reservation(&self, generation: u64, busy_reason: &str) -> Snapshot {
        let Ok(mut inner) = self.inner.lock() else {
            return self.snapshot();
        };
        let supported = self.backend.supported();
        if inner.active_generation == generation && inner.state == State::Starting {
            if inner.in_flight_start == Some(generation) {
                inner.in_flight_start = None;
            }
            inner.state = State::Busy;
            inner.error = Some(busy_reason.to_string());
            inner.clear_active_session_fields(false);
            inner.bump_revision();
            self.sync_active_flag(&inner);
            self.released_cv.notify_all();
        }
        inner.snapshot(self.controller_id, supported)
    }

    fn sync_active_flag(&self, inner: &Inner) {
        self.active_flag
            .store(inner.is_busy_hw(), Ordering::Release);
    }

    /// Pure in-memory read. Never enumerates cameras or triggers macOS TCC.
    pub fn snapshot(&self) -> Snapshot {
        let Ok(inner) = self.inner.lock() else {
            return Snapshot {
                revision: 0,
                controller_id: self.controller_id,
                preview_id: None,
                request_id: None,
                state: State::Error,
                devices: Vec::new(),
                selected_device_id: None,
                active_device_label: None,
                mirrored: true,
                can_start: false,
                error: Some("Camera preview is unavailable.".into()),
            };
        };
        inner.snapshot(self.controller_id, self.backend.supported())
    }

    /// Synchronously reserves an immutable preview identity before spawning
    /// any permission or capture worker, or refuses cleanly when unavailable,
    /// pre-call busy, or already cancelled by `request_id`.
    pub fn begin_start(
        &self,
        device_id: Option<String>,
        request_id: Option<String>,
        pre_call_busy_reason: Option<&str>,
        now: Instant,
    ) -> Result<(Snapshot, Option<StartWork>), String> {
        let request_id = validate_request_id(request_id)?;
        let mut inner = self
            .inner
            .lock()
            .map_err(|_| "Camera preview is unavailable.".to_string())?;
        let supported = self.backend.supported();
        if !supported {
            return Ok((inner.snapshot(self.controller_id, false), None));
        }
        if let Some(ref nonce) = request_id {
            if inner.is_request_id_retired(nonce) {
                return Ok((inner.snapshot(self.controller_id, supported), None));
            }
            if inner.retired_request_ids_saturated {
                return Err(
                    "Camera preview session limit reached. Reopen TalkQTE to start another preview."
                        .into(),
                );
            }
        }
        if let Some(reason) = pre_call_busy_reason {
            if !inner.is_busy_hw() {
                inner.state = State::Busy;
                inner.error = Some(reason.to_string());
                inner.clear_active_session_fields(false);
                inner.bump_revision();
            }
            return Ok((inner.snapshot(self.controller_id, supported), None));
        }
        if inner.is_busy_hw() {
            return Err(
                "Camera preview is already starting, active, or stopping. Wait a moment or stop the current preview first."
                    .into(),
            );
        }
        let native_device_id = match device_id.as_deref() {
            Some(opaque) => Some(
                inner
                    .native_id_for_opaque(opaque)
                    .ok_or_else(|| "Selected camera is not available.".to_string())?,
            ),
            None => None,
        };
        inner.reserve_request_id(request_id.as_deref())?;
        inner.next_generation = inner.next_generation.saturating_add(1);
        let generation = inner.next_generation;
        let preview_id = format!("cam-{}-{generation}", self.controller_id);
        inner.active_generation = generation;
        inner.active_preview_id = Some(preview_id.clone());
        inner.active_request_id = request_id;
        inner.in_flight_start = Some(generation);
        inner.state = State::Starting;
        inner.selected_device_id = device_id;
        inner.active_device_label = None;
        inner.error = None;
        inner.latest_frame = None;
        inner.frame_seq = 0;
        inner.last_frame_at = None;
        inner.started_at = Some(now);
        inner.lease_expires_at = Some(now + LEASE_TTL);
        inner.bump_revision();
        self.sync_active_flag(&inner);
        let snap = inner.snapshot(self.controller_id, supported);
        Ok((
            snap,
            Some(StartWork {
                generation,
                native_device_id,
                old_stream: None,
            }),
        ))
    }

    /// Switches camera for an exact active `preview_id`. A delayed switch from
    /// an older preview is rejected without affecting a newer preview.
    pub fn begin_select_device(
        &self,
        preview_id: &str,
        device_id: &str,
        request_id: Option<String>,
        pre_call_busy_reason: Option<&str>,
        now: Instant,
    ) -> Result<(Snapshot, Option<StartWork>), String> {
        let request_id = validate_request_id(request_id)?;
        let mut inner = self
            .inner
            .lock()
            .map_err(|_| "Camera preview is unavailable.".to_string())?;
        let supported = self.backend.supported();
        if !supported {
            return Err(self
                .backend
                .unavailable_reason()
                .unwrap_or(UNAVAILABLE_NON_MAC)
                .into());
        }
        if inner.active_preview_id.as_deref() != Some(preview_id)
            || inner.state != State::Previewing
            || inner.cleanup_in_flight
            || inner.in_flight_start.is_some()
        {
            return Err("That camera preview is no longer active.".into());
        }
        if let Some(reason) = pre_call_busy_reason {
            return Err(reason.to_string());
        }
        if let Some(ref nonce) = request_id {
            if inner.is_request_id_retired(nonce) {
                return Ok((inner.snapshot(self.controller_id, supported), None));
            }
            if inner.retired_request_ids_saturated {
                return Err(
                    "Camera preview session limit reached. Reopen TalkQTE to start another preview."
                        .into(),
                );
            }
        }
        let native_device_id = inner
            .native_id_for_opaque(device_id)
            .ok_or_else(|| "Selected camera is not available.".to_string())?;
        inner.reserve_request_id(request_id.as_deref())?;
        let old_stream = inner.active_stream.take();
        inner.next_generation = inner.next_generation.saturating_add(1);
        let generation = inner.next_generation;
        let next_preview_id = format!("cam-{}-{generation}", self.controller_id);
        inner.active_generation = generation;
        inner.active_preview_id = Some(next_preview_id.clone());
        inner.active_request_id = request_id;
        inner.in_flight_start = Some(generation);
        inner.state = State::Starting;
        inner.selected_device_id = Some(device_id.to_string());
        inner.active_device_label = None;
        inner.error = None;
        inner.latest_frame = None;
        inner.frame_seq = 0;
        inner.last_frame_at = None;
        inner.started_at = Some(now);
        inner.lease_expires_at = Some(now + LEASE_TTL);
        inner.bump_revision();
        self.sync_active_flag(&inner);
        let snap = inner.snapshot(self.controller_id, supported);
        Ok((
            snap,
            Some(StartWork {
                generation,
                native_device_id: Some(native_device_id),
                old_stream,
            }),
        ))
    }

    pub fn is_generation_current(&self, generation: u64) -> bool {
        self.inner.lock().is_ok_and(|inner| {
            inner.active_generation == generation && inner.state == State::Starting
        })
    }

    /// Commits the outcome of a blocking start/switch worker. If the preview
    /// was cancelled while permission or `open()` was in flight, returns the
    /// opened stream so the caller drops/stops it off-lock without ever
    /// entering `Previewing` or accepting frames.
    pub fn finish_start(
        &self,
        generation: u64,
        outcome: StartOutcome,
        now: Instant,
    ) -> (Option<Snapshot>, Option<Box<dyn ActiveStream>>) {
        let Ok(mut inner) = self.inner.lock() else {
            return match outcome {
                Ok((_, _, stream)) => (None, Some(stream)),
                Err(OpenError::UnconfirmedCleanup(stream)) => {
                    // Never drop an un-drained stream when the controller mutex is poisoned.
                    std::mem::forget(stream);
                    (None, None)
                }
                Err(_) => (None, None),
            };
        };
        let supported = self.backend.supported();
        if inner.in_flight_start == Some(generation) {
            inner.in_flight_start = None;
        }
        let still_current = inner.active_generation == generation && inner.state == State::Starting;
        if !still_current {
            match outcome {
                Ok((_, _, stream)) => {
                    inner.cleanup_in_flight = true;
                    self.sync_active_flag(&inner);
                    return (None, Some(stream));
                }
                Err(OpenError::UnconfirmedCleanup(stream)) => {
                    inner.quarantined_streams.push(stream);
                    inner.cleanup_in_flight = true;
                    inner.state = State::Stopping;
                    inner.error = Some(
                        "Camera teardown is still waiting for macOS to release the camera.".into(),
                    );
                    inner.clear_active_session_fields(false);
                    inner.bump_revision();
                    self.sync_active_flag(&inner);
                    return (Some(inner.snapshot(self.controller_id, supported)), None);
                }
                Err(_) => {
                    // If Stop was waiting for this in-flight start and no separate
                    // stream cleanup is running, finalize Stopping -> Off now.
                    if inner.state == State::Stopping
                        && !inner.cleanup_in_flight
                        && inner.quarantined_streams.is_empty()
                        && inner.active_stream.is_none()
                        && inner.in_flight_start.is_none()
                    {
                        inner.state = State::Off;
                        inner.clear_active_session_fields(true);
                        inner.error = None;
                        inner.bump_revision();
                        self.sync_active_flag(&inner);
                        self.released_cv.notify_all();
                        return (Some(inner.snapshot(self.controller_id, supported)), None);
                    }
                    return (None, None);
                }
            }
        }

        match outcome {
            Ok((devices, active_device, stream)) => {
                inner.populate_devices(devices);
                let selected = inner.opaque_id_for_native(&active_device.native_id);
                let label = sanitize_label(&active_device.label);
                inner.selected_device_id = selected;
                inner.active_device_label = Some(if label.is_empty() {
                    "Camera".into()
                } else {
                    label
                });
                inner.active_stream = Some(stream);
                inner.state = State::Previewing;
                inner.error = None;
                inner.lease_expires_at = Some(now + LEASE_TTL);
                inner.bump_revision();
                self.sync_active_flag(&inner);
                (Some(inner.snapshot(self.controller_id, supported)), None)
            }
            Err(OpenError::UnconfirmedCleanup(stream)) => {
                inner.quarantined_streams.push(stream);
                inner.cleanup_in_flight = true;
                inner.state = State::Stopping;
                inner.error = Some(
                    "Camera teardown is still waiting for macOS to release the camera.".into(),
                );
                inner.clear_active_session_fields(false);
                inner.bump_revision();
                self.sync_active_flag(&inner);
                (Some(inner.snapshot(self.controller_id, supported)), None)
            }
            Err(err) => {
                let (state, message, clear_devices) = match err {
                    OpenError::Denied => (State::Denied, Some(DENIED_MESSAGE.into()), true),
                    OpenError::Missing => (State::Missing, Some(MISSING_MESSAGE.into()), true),
                    OpenError::Busy => (State::Busy, Some(BUSY_HARDWARE_MESSAGE.into()), false),
                    OpenError::Unavailable(msg) => (State::Unavailable, Some(msg), true),
                    OpenError::Failed(msg) => (State::Error, Some(msg), false),
                    OpenError::UnconfirmedCleanup(_) => unreachable!(),
                };
                inner.state = state;
                inner.error = message;
                inner.clear_active_session_fields(clear_devices);
                inner.bump_revision();
                self.sync_active_flag(&inner);
                self.released_cv.notify_all();
                (Some(inner.snapshot(self.controller_id, supported)), None)
            }
        }
    }

    /// Requests Stop for either an exact UI identity (`StopTarget::Exact`) or
    /// native lifecycle shutdown (`StopTarget::Lifecycle`).
    pub fn request_stop(
        &self,
        target: StopTarget,
    ) -> Result<(Snapshot, Option<CleanupWork>), String> {
        let mut inner = self
            .inner
            .lock()
            .map_err(|_| "Camera preview is unavailable.".to_string())?;
        let supported = self.backend.supported();

        match target {
            StopTarget::Exact {
                preview_id,
                request_id,
            } => {
                let request_id = validate_request_id(request_id)?;
                if preview_id.is_none() && request_id.is_none() {
                    return Err("Stop requires previewId or requestId.".into());
                }
                let matched = inner.matches_identity(preview_id.as_deref(), request_id.as_deref());
                // Always retire the supplied requestId permanently (never evicted,
                // never deleted on first rejection) so delayed or duplicate starts
                // carrying this nonce can never be admitted later.
                if let Some(nonce) = request_id {
                    inner.retire_request_id(nonce);
                }
                if !matched {
                    return Ok((inner.snapshot(self.controller_id, supported), None));
                }
            }
            StopTarget::Lifecycle => {
                if !matches!(inner.state, State::Starting | State::Previewing) {
                    return Ok((inner.snapshot(self.controller_id, supported), None));
                }
            }
        }

        Ok(self.retire_active_locked(&mut inner, supported))
    }

    fn retire_active_locked(
        &self,
        inner: &mut Inner,
        supported: bool,
    ) -> (Snapshot, Option<CleanupWork>) {
        let stream = inner.active_stream.take();
        inner.active_generation = 0;
        inner.latest_frame = None;
        inner.frame_seq = 0;
        inner.last_frame_at = None;
        inner.lease_expires_at = None;
        inner.started_at = None;
        inner.error = None;

        if stream.is_some() {
            inner.state = State::Stopping;
            inner.cleanup_in_flight = true;
            inner.bump_revision();
            self.sync_active_flag(inner);
            let snap = inner.snapshot(self.controller_id, supported);
            (
                snap,
                Some(CleanupWork {
                    stream,
                    final_state: State::Off,
                    error: None,
                }),
            )
        } else if inner.in_flight_start.is_some() {
            // A start worker is still running (held permission/open). Stay in
            // `Stopping` with `can_start = false` until that worker observes
            // cancellation and completes teardown.
            inner.state = State::Stopping;
            inner.bump_revision();
            self.sync_active_flag(inner);
            (inner.snapshot(self.controller_id, supported), None)
        } else {
            inner.state = State::Off;
            inner.clear_active_session_fields(true);
            inner.bump_revision();
            self.sync_active_flag(inner);
            self.released_cv.notify_all();
            (inner.snapshot(self.controller_id, supported), None)
        }
    }

    /// Marks hardware teardown complete after `stream.stop()` confirms drain
    /// acknowledgement off-lock.
    pub fn finish_cleanup(&self, final_state: State, error: Option<String>) -> Option<Snapshot> {
        let Ok(mut inner) = self.inner.lock() else {
            return None;
        };
        let supported = self.backend.supported();
        if !inner.quarantined_streams.is_empty() {
            inner.cleanup_in_flight = true;
            inner.state = State::Stopping;
            self.sync_active_flag(&inner);
            return None;
        }
        inner.cleanup_in_flight = false;
        if inner.active_stream.is_none() && inner.in_flight_start.is_none() {
            inner.state = final_state;
            inner.error = error;
            inner.clear_active_session_fields(matches!(
                final_state,
                State::Off | State::Denied | State::Unavailable
            ));
            inner.bump_revision();
            self.sync_active_flag(&inner);
            self.released_cv.notify_all();
            return Some(inner.snapshot(self.controller_id, supported));
        }
        self.sync_active_flag(&inner);
        None
    }

    /// Retains ownership of a stream whose callback-queue drain was not
    /// acknowledged, keeping `Stopping` (`canStart = false`) and the
    /// live-admission fence closed instead of publishing `Off` or dropping
    /// native delegate/CoreImage resources un-drained.
    pub fn quarantine_unreleased(
        &self,
        stream: Box<dyn ActiveStream>,
        error: Option<String>,
    ) -> Option<Snapshot> {
        let Ok(mut inner) = self.inner.lock() else {
            // Do not drop an un-drained stream if the mutex is poisoned.
            std::mem::forget(stream);
            return None;
        };
        let supported = self.backend.supported();
        inner.quarantined_streams.push(stream);
        inner.cleanup_in_flight = true;
        inner.in_flight_start = None;
        inner.state = State::Stopping;
        inner.error = error.or_else(|| {
            Some("Camera teardown is still waiting for macOS to release the camera.".into())
        });
        inner.clear_active_session_fields(false);
        inner.bump_revision();
        self.sync_active_flag(&inner);
        Some(inner.snapshot(self.controller_id, supported))
    }

    /// Handles a runtime camera disconnect or session error from generation
    /// `generation`. Ignores callbacks from any obsolete generation.
    pub fn report_runtime_fault(
        &self,
        generation: u64,
        disconnected: bool,
        message: Option<String>,
    ) -> Option<(Snapshot, Option<CleanupWork>)> {
        let Ok(mut inner) = self.inner.lock() else {
            return None;
        };
        if inner.active_generation != generation
            || !matches!(inner.state, State::Starting | State::Previewing)
        {
            return None;
        }
        let supported = self.backend.supported();
        let stream = inner.active_stream.take();
        let final_state = if disconnected {
            State::Disconnected
        } else {
            State::Error
        };
        let error = Some(message.unwrap_or_else(|| {
            if disconnected {
                DISCONNECTED_MESSAGE.into()
            } else {
                "Camera preview stopped unexpectedly. Try again.".into()
            }
        }));
        inner.active_generation = 0;
        inner.latest_frame = None;
        inner.frame_seq = 0;
        inner.last_frame_at = None;
        inner.lease_expires_at = None;
        inner.started_at = None;

        if stream.is_some() {
            inner.state = State::Stopping;
            inner.cleanup_in_flight = true;
            inner.error = error.clone();
            inner.bump_revision();
            self.sync_active_flag(&inner);
            let snap = inner.snapshot(self.controller_id, supported);
            Some((
                snap,
                Some(CleanupWork {
                    stream,
                    final_state,
                    error,
                }),
            ))
        } else {
            inner.state = final_state;
            inner.error = error;
            inner.clear_active_session_fields(false);
            inner.bump_revision();
            self.sync_active_flag(&inner);
            self.released_cv.notify_all();
            Some((inner.snapshot(self.controller_id, supported), None))
        }
    }

    /// Ingests one encoded JPEG frame into the single latest-frame slot.
    /// Drops frames from obsolete generations, frames arriving while not
    /// `Previewing`, frames faster than `MIN_FRAME_INTERVAL`, or frames
    /// exceeding dimension/JPEG/data-URL caps.
    pub fn ingest_frame(
        &self,
        generation: u64,
        width: u32,
        height: u32,
        jpeg: &[u8],
        now: Instant,
    ) -> bool {
        let Ok(mut inner) = self.inner.lock() else {
            return false;
        };
        if inner.active_generation != generation || inner.state != State::Previewing {
            return false;
        }
        if inner
            .last_frame_at
            .is_some_and(|prev| now.saturating_duration_since(prev) < MIN_FRAME_INTERVAL)
        {
            return false;
        }
        let Some(preview_id) = inner.active_preview_id.as_deref() else {
            return false;
        };
        let next_seq = inner.frame_seq.saturating_add(1);
        let Some(frame) = encode_validated_frame(preview_id, next_seq, width, height, jpeg) else {
            return false;
        };
        inner.frame_seq = next_seq;
        inner.last_frame_at = Some(now);
        inner.latest_frame = Some(frame);
        true
    }

    /// Pull-based latest-frame read for the `main` webview. Returns `None` if
    /// `preview_id` does not match the active preview or no frame newer than
    /// `after_seq` is available. Matching pulls also renew the preview lease.
    pub fn pull_frame(&self, preview_id: &str, after_seq: u64, now: Instant) -> Option<Frame> {
        let mut inner = self.inner.lock().ok()?;
        if inner.state != State::Previewing
            || inner.active_preview_id.as_deref() != Some(preview_id)
        {
            return None;
        }
        inner.lease_expires_at = Some(now + LEASE_TTL);
        inner
            .latest_frame
            .as_ref()
            .filter(|frame| frame.seq > after_seq && frame.preview_id == preview_id)
            .cloned()
    }

    /// Scoped heartbeat renewing the preview lease only when `preview_id` or
    /// `request_id` matches the active preview.
    pub fn heartbeat(
        &self,
        preview_id: Option<&str>,
        request_id: Option<&str>,
        now: Instant,
    ) -> bool {
        let Ok(mut inner) = self.inner.lock() else {
            return false;
        };
        if !inner.matches_identity(preview_id, request_id) {
            return false;
        }
        inner.lease_expires_at = Some(now + LEASE_TTL);
        true
    }

    /// Returns the active generation when a preview is starting or previewing,
    /// so the native watchdog can bind its off-lock window visibility read to
    /// that exact preview identity before retiring it atomically.
    pub fn observe_active_generation(&self) -> Option<u64> {
        let inner = self.inner.lock().ok()?;
        if matches!(inner.state, State::Starting | State::Previewing) && inner.active_generation > 0
        {
            Some(inner.active_generation)
        } else {
            None
        }
    }

    /// Periodic watchdog check bound to `observed_generation`. Evaluates
    /// visibility, lease expiry, and hard duration cap AND retires the exact
    /// observed preview atomically under ONE controller lock acquisition.
    /// If the observed preview already ended and a newer preview started while
    /// the watchdog was checking visibility, this is a strict no-op.
    pub fn poll_lifecycle_for_generation(
        &self,
        observed_generation: u64,
        now: Instant,
        window_visible: bool,
    ) -> Option<(Snapshot, Option<CleanupWork>)> {
        let mut inner = self.inner.lock().ok()?;
        if inner.active_generation != observed_generation
            || !matches!(inner.state, State::Starting | State::Previewing)
        {
            return None;
        }
        let should_stop = !window_visible
            || inner.lease_expires_at.is_some_and(|exp| now >= exp)
            || inner.started_at.is_some_and(|started| {
                now.saturating_duration_since(started) >= MAX_PREVIEW_DURATION
            });
        if !should_stop {
            return None;
        }
        let supported = self.backend.supported();
        Some(self.retire_active_locked(&mut inner, supported))
    }

    /// Atomic single-lock watchdog check for tests or callers that already
    /// hold a current `window_visible` observation.
    #[cfg(test)]
    pub fn poll_lifecycle(
        &self,
        now: Instant,
        window_visible: bool,
    ) -> Option<(Snapshot, Option<CleanupWork>)> {
        let mut inner = self.inner.lock().ok()?;
        if !matches!(inner.state, State::Starting | State::Previewing) {
            return None;
        }
        let should_stop = !window_visible
            || inner.lease_expires_at.is_some_and(|exp| now >= exp)
            || inner.started_at.is_some_and(|started| {
                now.saturating_duration_since(started) >= MAX_PREVIEW_DURATION
            });
        if !should_stop {
            return None;
        }
        let supported = self.backend.supported();
        Some(self.retire_active_locked(&mut inner, supported))
    }

    /// Waits up to `timeout` for active hardware/start cleanup to finish.
    pub fn wait_released(&self, timeout: Duration) -> bool {
        let Ok(mut inner) = self.inner.lock() else {
            return false;
        };
        let deadline = Instant::now() + timeout;
        while inner.is_busy_hw() {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return false;
            }
            let Ok((guard, _)) = self.released_cv.wait_timeout(inner, remaining) else {
                return false;
            };
            inner = guard;
        }
        true
    }
}

/// Runs the blocking portion of a start or camera switch off the controller
/// lock, honoring cancellation before and after permission and `open()`.
pub fn execute_start_work(
    controller: &Controller,
    work: StartWork,
    sink_factory: impl FnOnce(u64) -> Arc<dyn FrameSink>,
) -> Vec<Snapshot> {
    let mut emitted = Vec::new();
    // Always stop and drain the previous stream BEFORE opening the next device on switch.
    if let Some(old_stream) = work.old_stream {
        match old_stream.stop() {
            CleanupOutcome::Released => {}
            CleanupOutcome::Unconfirmed(retained) => {
                if let Some(snap) = controller.quarantine_unreleased(
                    retained,
                    Some(
                        "Camera teardown is still waiting for macOS to release the previous camera."
                            .into(),
                    ),
                ) {
                    emitted.push(snap);
                }
                return emitted;
            }
        }
    }
    if !controller.is_generation_current(work.generation) {
        let (snap, _) = controller.finish_start(
            work.generation,
            Err(OpenError::Failed("Cancelled.".into())),
            Instant::now(),
        );
        if let Some(snap) = snap {
            emitted.push(snap);
        }
        return emitted;
    }

    let backend = controller.backend();
    match backend.request_permission() {
        Permission::Granted => {}
        Permission::Denied => {
            let (snap, _) =
                controller.finish_start(work.generation, Err(OpenError::Denied), Instant::now());
            if let Some(snap) = snap {
                emitted.push(snap);
            }
            return emitted;
        }
        Permission::Unavailable => {
            let reason = backend
                .unavailable_reason()
                .unwrap_or(UNAVAILABLE_NON_MAC)
                .to_string();
            let (snap, _) = controller.finish_start(
                work.generation,
                Err(OpenError::Unavailable(reason)),
                Instant::now(),
            );
            if let Some(snap) = snap {
                emitted.push(snap);
            }
            return emitted;
        }
    }

    if !controller.is_generation_current(work.generation) {
        let (snap, _) = controller.finish_start(
            work.generation,
            Err(OpenError::Failed("Cancelled.".into())),
            Instant::now(),
        );
        if let Some(snap) = snap {
            emitted.push(snap);
        }
        return emitted;
    }

    let devices = backend.list_devices();
    if devices.is_empty() {
        let (snap, _) =
            controller.finish_start(work.generation, Err(OpenError::Missing), Instant::now());
        if let Some(snap) = snap {
            emitted.push(snap);
        }
        return emitted;
    }

    if !controller.is_generation_current(work.generation) {
        let (snap, _) = controller.finish_start(
            work.generation,
            Err(OpenError::Failed("Cancelled.".into())),
            Instant::now(),
        );
        if let Some(snap) = snap {
            emitted.push(snap);
        }
        return emitted;
    }

    let sink = sink_factory(work.generation);
    let opened = backend.open(work.native_device_id.as_deref(), sink);
    let outcome = opened.map(|(active, stream)| (devices, active, stream));
    let (snap, orphaned) = controller.finish_start(work.generation, outcome, Instant::now());
    if let Some(snap) = snap {
        emitted.push(snap);
    }
    if let Some(orphaned_stream) = orphaned {
        // Cancelled while `open()` was in flight: stop and drain hardware
        // off-lock before finishing Stopping -> Off so no camera leaks.
        match orphaned_stream.stop() {
            CleanupOutcome::Released => {
                if let Some(done) = controller.finish_cleanup(State::Off, None) {
                    emitted.push(done);
                }
            }
            CleanupOutcome::Unconfirmed(retained) => {
                if let Some(snap) = controller.quarantine_unreleased(retained, None) {
                    emitted.push(snap);
                }
            }
        }
    }
    emitted
}

pub fn execute_cleanup_work(controller: &Controller, work: CleanupWork) -> Option<Snapshot> {
    if let Some(stream) = work.stream {
        match stream.stop() {
            CleanupOutcome::Released => controller.finish_cleanup(work.final_state, work.error),
            CleanupOutcome::Unconfirmed(retained) => {
                controller.quarantine_unreleased(retained, work.error)
            }
        }
    } else {
        controller.finish_cleanup(work.final_state, work.error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{
        atomic::{AtomicUsize, Ordering as AtomicOrdering},
        mpsc,
    };

    struct ResourceDropCounter(Arc<AtomicUsize>);
    impl Drop for ResourceDropCounter {
        fn drop(&mut self) {
            self.0.fetch_add(1, AtomicOrdering::SeqCst);
        }
    }

    struct TestStream {
        stops: Arc<AtomicUsize>,
        block_stop: Option<(mpsc::Sender<()>, Mutex<mpsc::Receiver<()>>)>,
        confirm_drain: bool,
        _resource: ResourceDropCounter,
    }

    impl ActiveStream for TestStream {
        fn stop(self: Box<Self>) -> CleanupOutcome {
            if let Some((entered, release)) = &self.block_stop {
                let _ = entered.send(());
                let _ = release.lock().unwrap().recv();
            }
            if !self.confirm_drain {
                return CleanupOutcome::Unconfirmed(self);
            }
            self.stops.fetch_add(1, AtomicOrdering::SeqCst);
            CleanupOutcome::Released
        }
    }

    struct FakeBackend {
        permission: Mutex<Permission>,
        devices: Mutex<Vec<NativeDevice>>,
        permission_calls: AtomicUsize,
        list_calls: AtomicUsize,
        open_calls: AtomicUsize,
        stop_calls: Arc<AtomicUsize>,
        resource_drops: Arc<AtomicUsize>,
        confirm_drain: AtomicBool,
        opened_native_ids: Mutex<Vec<Option<String>>>,
        open_gate: Mutex<Option<(mpsc::Sender<()>, mpsc::Receiver<()>)>>,
        permission_gate: Mutex<Option<(mpsc::Sender<()>, mpsc::Receiver<()>)>>,
        stop_gate: Mutex<Option<(mpsc::Sender<()>, mpsc::Receiver<()>)>>,
        last_sink: Mutex<Option<Arc<dyn FrameSink>>>,
    }

    impl FakeBackend {
        fn new() -> Arc<Self> {
            Arc::new(Self {
                permission: Mutex::new(Permission::Granted),
                devices: Mutex::new(vec![
                    NativeDevice {
                        native_id: "uid-built-in".into(),
                        label: "Fictional Built-in Camera".into(),
                        is_default: true,
                    },
                    NativeDevice {
                        native_id: "uid-usb-desk".into(),
                        label: "Fictional Desk Webcam".into(),
                        is_default: false,
                    },
                ]),
                permission_calls: AtomicUsize::new(0),
                list_calls: AtomicUsize::new(0),
                open_calls: AtomicUsize::new(0),
                stop_calls: Arc::new(AtomicUsize::new(0)),
                resource_drops: Arc::new(AtomicUsize::new(0)),
                confirm_drain: AtomicBool::new(true),
                opened_native_ids: Mutex::new(Vec::new()),
                open_gate: Mutex::new(None),
                permission_gate: Mutex::new(None),
                stop_gate: Mutex::new(None),
                last_sink: Mutex::new(None),
            })
        }
    }

    impl CameraBackend for FakeBackend {
        fn supported(&self) -> bool {
            true
        }
        fn request_permission(&self) -> Permission {
            self.permission_calls.fetch_add(1, AtomicOrdering::SeqCst);
            if let Some((tx, rx)) = self.permission_gate.lock().unwrap().take() {
                tx.send(()).unwrap();
                rx.recv().unwrap();
            }
            *self.permission.lock().unwrap()
        }
        fn list_devices(&self) -> Vec<NativeDevice> {
            self.list_calls.fetch_add(1, AtomicOrdering::SeqCst);
            self.devices.lock().unwrap().clone()
        }
        fn open(
            &self,
            native_device_id: Option<&str>,
            sink: Arc<dyn FrameSink>,
        ) -> Result<(NativeDevice, Box<dyn ActiveStream>), OpenError> {
            self.open_calls.fetch_add(1, AtomicOrdering::SeqCst);
            self.opened_native_ids
                .lock()
                .unwrap()
                .push(native_device_id.map(str::to_owned));
            *self.last_sink.lock().unwrap() = Some(sink);
            if let Some((tx, rx)) = self.open_gate.lock().unwrap().take() {
                tx.send(()).unwrap();
                rx.recv().unwrap();
            }
            let devices = self.devices.lock().unwrap();
            let chosen = match native_device_id {
                Some(id) => devices
                    .iter()
                    .find(|d| d.native_id == id)
                    .cloned()
                    .ok_or(OpenError::Missing)?,
                None => devices.first().cloned().ok_or(OpenError::Missing)?,
            };
            let block_stop = self
                .stop_gate
                .lock()
                .unwrap()
                .take()
                .map(|(tx, rx)| (tx, Mutex::new(rx)));
            Ok((
                chosen,
                Box::new(TestStream {
                    stops: Arc::clone(&self.stop_calls),
                    block_stop,
                    confirm_drain: self.confirm_drain.load(AtomicOrdering::SeqCst),
                    _resource: ResourceDropCounter(Arc::clone(&self.resource_drops)),
                }),
            ))
        }
    }

    struct ControllerSink {
        controller: Controller,
        generation: u64,
    }

    impl FrameSink for ControllerSink {
        fn on_frame(&self, width: u32, height: u32, jpeg: &[u8]) {
            self.controller
                .ingest_frame(self.generation, width, height, jpeg, Instant::now());
        }
        fn on_disconnected(&self) {
            if let Some((_, Some(cleanup))) =
                self.controller
                    .report_runtime_fault(self.generation, true, None)
            {
                execute_cleanup_work(&self.controller, cleanup);
            }
        }
        fn on_runtime_error(&self, message: String) {
            if let Some((_, Some(cleanup))) =
                self.controller
                    .report_runtime_fault(self.generation, false, Some(message))
            {
                execute_cleanup_work(&self.controller, cleanup);
            }
        }
    }

    fn run_start(controller: &Controller, work: StartWork) -> Vec<Snapshot> {
        let ctrl = controller.clone();
        execute_start_work(controller, work, move |generation| {
            Arc::new(ControllerSink {
                controller: ctrl,
                generation,
            })
        })
    }

    #[test]
    fn snapshot_never_enumerates_or_requests_permission_on_mount() {
        let backend = FakeBackend::new();
        let ctrl = Controller::new(backend.clone());
        let snap = ctrl.snapshot();
        assert_eq!(snap.state, State::Off);
        assert!(snap.can_start);
        assert!(snap.devices.is_empty());
        assert_eq!(snap.preview_id, None);
        assert_eq!(backend.permission_calls.load(AtomicOrdering::SeqCst), 0);
        assert_eq!(backend.list_calls.load(AtomicOrdering::SeqCst), 0);
        assert_eq!(backend.open_calls.load(AtomicOrdering::SeqCst), 0);
        assert_eq!(ctrl.try_not_capturing(), Some(true));
    }

    #[test]
    fn unavailable_backend_reports_explicit_unsupported_state_without_hardware() {
        let ctrl = Controller::new(Arc::new(UnavailableBackend::new(UNAVAILABLE_NON_MAC)));
        let snap = ctrl.snapshot();
        assert_eq!(snap.state, State::Unavailable);
        assert!(!snap.can_start);
        assert_eq!(snap.error.as_deref(), Some(UNAVAILABLE_NON_MAC));
        let (after_start, work) = ctrl
            .begin_start(None, Some("req-1".into()), None, Instant::now())
            .unwrap();
        assert_eq!(after_start.state, State::Unavailable);
        assert!(work.is_none());
    }

    #[test]
    fn pre_call_only_refuses_start_when_live_mic_or_dictation_is_active() {
        let backend = FakeBackend::new();
        let ctrl = Controller::new(backend.clone());
        let (snap, work) = ctrl
            .begin_start(
                None,
                Some("req-live".into()),
                Some("Stop the active live session before starting camera preview."),
                Instant::now(),
            )
            .unwrap();
        assert_eq!(snap.state, State::Busy);
        assert!(snap.can_start);
        assert!(work.is_none());
        assert_eq!(backend.permission_calls.load(AtomicOrdering::SeqCst), 0);
        assert_eq!(backend.open_calls.load(AtomicOrdering::SeqCst), 0);
    }

    #[test]
    fn frame_validation_enforces_dimensions_jpeg_cap_data_url_cap_and_single_latest_slot() {
        let backend = FakeBackend::new();
        let ctrl = Controller::new(backend);
        let t0 = Instant::now();
        let (starting, work) = ctrl
            .begin_start(None, Some("req-f".into()), None, t0)
            .unwrap();
        let preview_id = starting.preview_id.clone().unwrap();
        let work = work.unwrap();
        let generation = work.generation;
        run_start(&ctrl, work);

        // Oversized dimensions or oversized JPEG are rejected.
        assert!(!ctrl.ingest_frame(generation, 641, 480, &[1, 2, 3], t0));
        assert!(!ctrl.ingest_frame(generation, 640, 481, &[1, 2, 3], t0));
        assert!(!ctrl.ingest_frame(generation, 0, 360, &[1, 2, 3], t0));
        let too_big = vec![0xAB; MAX_JPEG_BYTES + 1];
        assert!(!ctrl.ingest_frame(generation, 640, 480, &too_big, t0));
        assert!(ctrl.pull_frame(&preview_id, 0, t0).is_none());

        // Exact 64 KiB JPEG passes both JPEG cap and 88 KiB dataUrl cap.
        let max_valid = vec![0xCD; MAX_JPEG_BYTES];
        assert!(ctrl.ingest_frame(generation, 640, 480, &max_valid, t0));
        let frame1 = ctrl.pull_frame(&preview_id, 0, t0).unwrap();
        assert_eq!(frame1.seq, 1);
        assert_eq!(frame1.jpeg_bytes, MAX_JPEG_BYTES);
        assert!(frame1.data_url.starts_with(DATA_URL_PREFIX));
        assert!(frame1.data_url.len() <= MAX_DATA_URL_BYTES);

        // Throttle drops frames arriving faster than 66 ms.
        assert!(!ctrl.ingest_frame(
            generation,
            640,
            480,
            &[1, 2, 3],
            t0 + Duration::from_millis(30),
        ));
        assert!(ctrl.pull_frame(&preview_id, 1, t0).is_none());

        // Two frames arriving without a pull overwrite the single slot (no queue).
        let t1 = t0 + Duration::from_millis(70);
        let t2 = t1 + Duration::from_millis(70);
        assert!(ctrl.ingest_frame(generation, 320, 240, &[9, 9, 9], t1));
        assert!(ctrl.ingest_frame(generation, 320, 240, &[7, 7, 7, 7], t2));
        let latest = ctrl.pull_frame(&preview_id, 1, t2).unwrap();
        assert_eq!(latest.seq, 3);
        assert_eq!(latest.jpeg_bytes, 4);

        // Wrong previewId gets None and cannot pull frames.
        assert!(ctrl.pull_frame("cam-999-999", 0, t2).is_none());
    }

    #[test]
    fn held_start_cancelled_by_request_id_before_permission_or_open_never_leaks_or_emits() {
        // Case A: lost start reply + late permission grant after hidden/stop.
        let backend = FakeBackend::new();
        let (perm_entered_tx, perm_entered_rx) = mpsc::channel();
        let (perm_release_tx, perm_release_rx) = mpsc::channel();
        *backend.permission_gate.lock().unwrap() = Some((perm_entered_tx, perm_release_rx));

        let ctrl = Controller::new(backend.clone());
        let (_lost_reply, work) = ctrl
            .begin_start(None, Some("nonce-lost-reply".into()), None, Instant::now())
            .unwrap();
        let worker_ctrl = ctrl.clone();
        let worker = std::thread::spawn(move || run_start(&worker_ctrl, work.unwrap()));

        perm_entered_rx
            .recv_timeout(Duration::from_secs(2))
            .unwrap();

        // UI cancels using ONLY its client requestId nonce (no previewId needed).
        let (stopping, cleanup) = ctrl
            .request_stop(StopTarget::Exact {
                preview_id: None,
                request_id: Some("nonce-lost-reply".into()),
            })
            .unwrap();
        assert_eq!(stopping.state, State::Stopping);
        assert!(!stopping.can_start);
        assert!(cleanup.is_none());

        // Late permission grant arrives -> worker sees cancelled generation,
        // never opens camera, and transitions Stopping -> Off.
        perm_release_tx.send(()).unwrap();
        let emitted = worker.join().unwrap();
        assert_eq!(emitted.last().unwrap().state, State::Off);
        assert_eq!(ctrl.snapshot().state, State::Off);
        assert!(ctrl.snapshot().can_start);
        assert_eq!(backend.open_calls.load(AtomicOrdering::SeqCst), 0);

        // Case B: cancelled while `open()` itself is blocked -> opened stream
        // is immediately stopped off-lock, never leaked, zero frames accepted.
        let (open_entered_tx, open_entered_rx) = mpsc::channel();
        let (open_release_tx, open_release_rx) = mpsc::channel();
        *backend.open_gate.lock().unwrap() = Some((open_entered_tx, open_release_rx));

        let (starting_b, work_b) = ctrl
            .begin_start(None, Some("nonce-open-cancel".into()), None, Instant::now())
            .unwrap();
        let pid_b = starting_b.preview_id.unwrap();
        let worker_ctrl_b = ctrl.clone();
        let worker_b = std::thread::spawn(move || run_start(&worker_ctrl_b, work_b.unwrap()));

        open_entered_rx
            .recv_timeout(Duration::from_secs(2))
            .unwrap();
        let (stopping_b, _) = ctrl
            .request_stop(StopTarget::Exact {
                preview_id: Some(pid_b.clone()),
                request_id: None,
            })
            .unwrap();
        assert_eq!(stopping_b.state, State::Stopping);

        open_release_tx.send(()).unwrap();
        worker_b.join().unwrap();
        assert_eq!(backend.stop_calls.load(AtomicOrdering::SeqCst), 1);
        assert_eq!(ctrl.snapshot().state, State::Off);
        assert!(ctrl.pull_frame(&pid_b, 0, Instant::now()).is_none());
    }

    #[test]
    fn stop_before_out_of_order_start_cancels_matching_request_id() {
        let backend = FakeBackend::new();
        let ctrl = Controller::new(backend.clone());
        let (snap, cleanup) = ctrl
            .request_stop(StopTarget::Exact {
                preview_id: None,
                request_id: Some("req-early-stop".into()),
            })
            .unwrap();
        assert_eq!(snap.state, State::Off);
        assert!(cleanup.is_none());

        let (after_start, work) = ctrl
            .begin_start(None, Some("req-early-stop".into()), None, Instant::now())
            .unwrap();
        assert_eq!(after_start.state, State::Off);
        assert!(work.is_none());
        assert_eq!(backend.permission_calls.load(AtomicOrdering::SeqCst), 0);
    }

    #[test]
    fn old_stop_heartbeat_and_select_cannot_affect_reopened_preview() {
        let backend = FakeBackend::new();
        let ctrl = Controller::new(backend.clone());
        let t0 = Instant::now();

        // Start preview 1 and stop it cleanly.
        let (s1, w1) = ctrl
            .begin_start(None, Some("req-1".into()), None, t0)
            .unwrap();
        let pid1 = s1.preview_id.unwrap();
        run_start(&ctrl, w1.unwrap());
        let (_, c1) = ctrl
            .request_stop(StopTarget::Exact {
                preview_id: Some(pid1.clone()),
                request_id: None,
            })
            .unwrap();
        execute_cleanup_work(&ctrl, c1.unwrap());
        assert_eq!(ctrl.snapshot().state, State::Off);

        // Reopen preview 2.
        let (s2, w2) = ctrl
            .begin_start(
                None,
                Some("req-2".into()),
                None,
                t0 + Duration::from_secs(1),
            )
            .unwrap();
        let pid2 = s2.preview_id.unwrap();
        assert_ne!(pid1, pid2);
        run_start(&ctrl, w2.unwrap());
        assert_eq!(ctrl.snapshot().state, State::Previewing);

        // Delayed stop from preview 1 (by previewId or requestId) is a no-op!
        let (after_old_stop, old_cleanup) = ctrl
            .request_stop(StopTarget::Exact {
                preview_id: Some(pid1.clone()),
                request_id: None,
            })
            .unwrap();
        assert_eq!(after_old_stop.state, State::Previewing);
        assert_eq!(after_old_stop.preview_id.as_deref(), Some(pid2.as_str()));
        assert!(old_cleanup.is_none());

        let (after_old_req, old_cleanup2) = ctrl
            .request_stop(StopTarget::Exact {
                preview_id: None,
                request_id: Some("req-1".into()),
            })
            .unwrap();
        assert_eq!(after_old_req.state, State::Previewing);
        assert!(old_cleanup2.is_none());

        // Delayed select_device from preview 1 is rejected!
        assert!(ctrl
            .begin_select_device(&pid1, "cam-2", None, None, t0 + Duration::from_secs(2))
            .is_err());

        // Delayed heartbeat from preview 1 returns false and does NOT renew preview 2's lease!
        assert!(!ctrl.heartbeat(Some(&pid1), None, t0 + Duration::from_secs(9)));
        assert!(!ctrl.heartbeat(None, Some("req-1"), t0 + Duration::from_secs(9)));

        // Preview 2's lease expires on schedule despite stale heartbeats from preview 1.
        let expired = ctrl.poll_lifecycle(t0 + Duration::from_secs(12), true);
        assert!(expired.is_some());
        let (stopping, c2) = expired.unwrap();
        assert_eq!(stopping.state, State::Stopping);
        execute_cleanup_work(&ctrl, c2.unwrap());
        assert_eq!(ctrl.snapshot().state, State::Off);
    }

    #[test]
    fn device_switch_stops_old_stream_first_and_rejects_old_frames() {
        let backend = FakeBackend::new();
        let ctrl = Controller::new(backend.clone());
        let t0 = Instant::now();

        let (s1, w1) = ctrl.begin_start(None, None, None, t0).unwrap();
        let pid1 = s1.preview_id.unwrap();
        let w1 = w1.unwrap();
        let gen1 = w1.generation;
        run_start(&ctrl, w1);
        let devices = ctrl.snapshot().devices;
        assert_eq!(devices.len(), 2);
        assert_eq!(devices[0].id, "cam-1");
        assert_eq!(devices[1].id, "cam-2");

        let (s2, w2) = ctrl
            .begin_select_device(&pid1, "cam-2", Some("req-sw".into()), None, t0)
            .unwrap();
        let pid2 = s2.preview_id.unwrap();
        assert_ne!(pid1, pid2);
        assert_eq!(s2.state, State::Starting);
        let w2 = w2.unwrap();
        let gen2 = w2.generation;
        assert!(w2.old_stream.is_some());
        run_start(&ctrl, w2);

        // Old stream was stopped before opening the second camera.
        assert_eq!(backend.stop_calls.load(AtomicOrdering::SeqCst), 1);
        assert_eq!(
            backend.opened_native_ids.lock().unwrap().as_slice(),
            &[None, Some("uid-usb-desk".to_string())]
        );

        // Late frame from old generation is rejected; new generation frame succeeds.
        assert!(!ctrl.ingest_frame(gen1, 640, 480, &[1, 2, 3], t0));
        assert!(ctrl.ingest_frame(gen2, 640, 480, &[4, 5, 6], t0));
        assert!(ctrl.pull_frame(&pid1, 0, t0).is_none());
        let frame = ctrl.pull_frame(&pid2, 0, t0).unwrap();
        assert_eq!(frame.preview_id, pid2);
        assert_eq!(frame.seq, 1);
    }

    #[test]
    fn stopping_remains_visible_and_blocks_restart_until_actual_cleanup_completes() {
        let backend = FakeBackend::new();
        let (stop_entered_tx, stop_entered_rx) = mpsc::channel();
        let (stop_release_tx, stop_release_rx) = mpsc::channel();
        *backend.stop_gate.lock().unwrap() = Some((stop_entered_tx, stop_release_rx));

        let ctrl = Controller::new(backend);
        let (s1, w1) = ctrl.begin_start(None, None, None, Instant::now()).unwrap();
        let pid1 = s1.preview_id.unwrap();
        run_start(&ctrl, w1.unwrap());

        let (stopping, cleanup) = ctrl
            .request_stop(StopTarget::Exact {
                preview_id: Some(pid1),
                request_id: None,
            })
            .unwrap();
        assert_eq!(stopping.state, State::Stopping);
        assert!(!stopping.can_start);
        assert_eq!(ctrl.try_not_capturing(), Some(false));

        let worker_ctrl = ctrl.clone();
        let cleanup_thread =
            std::thread::spawn(move || execute_cleanup_work(&worker_ctrl, cleanup.unwrap()));
        stop_entered_rx
            .recv_timeout(Duration::from_secs(2))
            .unwrap();

        // Restart is refused while hardware teardown is still in flight.
        assert!(ctrl
            .begin_start(None, Some("req-during-stop".into()), None, Instant::now())
            .is_err());

        stop_release_tx.send(()).unwrap();
        let done = cleanup_thread.join().unwrap().unwrap();
        assert_eq!(done.state, State::Off);
        assert!(done.can_start);
        assert_eq!(ctrl.try_not_capturing(), Some(true));
    }

    #[test]
    fn watchdog_stops_on_hidden_window_and_runtime_disconnect_cleans_up() {
        let backend = FakeBackend::new();
        let ctrl = Controller::new(backend.clone());
        let t0 = Instant::now();

        let (_s1, w1) = ctrl.begin_start(None, None, None, t0).unwrap();
        run_start(&ctrl, w1.unwrap());
        assert_eq!(ctrl.snapshot().state, State::Previewing);

        // Window hidden stops preview through Stopping -> Off.
        let (stopping, cleanup) = ctrl.poll_lifecycle(t0, false).unwrap();
        assert_eq!(stopping.state, State::Stopping);
        let done = execute_cleanup_work(&ctrl, cleanup.unwrap()).unwrap();
        assert_eq!(done.state, State::Off);
        assert_eq!(backend.stop_calls.load(AtomicOrdering::SeqCst), 1);

        // Runtime disconnect during a second session cleans up and reports Disconnected.
        let (_s2, w2) = ctrl.begin_start(None, None, None, t0).unwrap();
        run_start(&ctrl, w2.unwrap());
        let sink = backend.last_sink.lock().unwrap().clone().unwrap();
        sink.on_disconnected();
        assert_eq!(ctrl.snapshot().state, State::Disconnected);
        assert!(ctrl.snapshot().can_start);
        assert_eq!(backend.stop_calls.load(AtomicOrdering::SeqCst), 2);
    }

    #[test]
    fn held_oldest_start_survives_65_cancels_and_duplicate_delivery_stays_rejected() {
        let backend = FakeBackend::new();
        let ctrl = Controller::new(backend.clone());
        let t0 = Instant::now();

        // Cancel the oldest requestId first, then issue 65 more distinct cancels.
        ctrl.request_stop(StopTarget::Exact {
            preview_id: None,
            request_id: Some("req-oldest".into()),
        })
        .unwrap();
        for idx in 1..=65 {
            ctrl.request_stop(StopTarget::Exact {
                preview_id: None,
                request_id: Some(format!("req-later-{idx}")),
            })
            .unwrap();
        }

        // First delayed delivery of `req-oldest` is rejected (never evicted).
        let (first, work1) = ctrl
            .begin_start(None, Some("req-oldest".into()), None, t0)
            .unwrap();
        assert_eq!(first.state, State::Off);
        assert!(work1.is_none());

        // Duplicate deliveries after the first rejection STILL stay rejected
        // (tombstone is never consumed/deleted).
        for _ in 0..2 {
            let (dup, work_dup) = ctrl
                .begin_start(None, Some("req-oldest".into()), None, t0)
                .unwrap();
            assert_eq!(dup.state, State::Off);
            assert!(work_dup.is_none());
        }
        assert_eq!(backend.permission_calls.load(AtomicOrdering::SeqCst), 0);
        assert_eq!(backend.open_calls.load(AtomicOrdering::SeqCst), 0);
    }

    #[test]
    fn retired_request_id_capacity_fails_closed_instead_of_evicting() {
        let backend = FakeBackend::new();
        let ctrl = Controller::new(backend.clone());
        let t0 = Instant::now();

        for idx in 0..MAX_RETIRED_REQUEST_IDS {
            ctrl.request_stop(StopTarget::Exact {
                preview_id: None,
                request_id: Some(format!("cap-{idx}")),
            })
            .unwrap();
        }
        // Overflowing cancel saturates the table instead of evicting `cap-0`.
        ctrl.request_stop(StopTarget::Exact {
            preview_id: None,
            request_id: Some("cap-overflow".into()),
        })
        .unwrap();

        // Oldest cancelled nonce is still remembered and rejected cleanly.
        let (oldest, work_oldest) = ctrl
            .begin_start(None, Some("cap-0".into()), None, t0)
            .unwrap();
        assert_eq!(oldest.state, State::Off);
        assert!(work_oldest.is_none());

        // Overflowed / unseen nonces fail closed rather than ever admitting a
        // potentially cancelled request.
        assert!(ctrl
            .begin_start(None, Some("cap-overflow".into()), None, t0)
            .is_err());
        assert!(ctrl
            .begin_start(None, Some("cap-unseen".into()), None, t0)
            .is_err());
        assert_eq!(backend.open_calls.load(AtomicOrdering::SeqCst), 0);
    }

    #[test]
    fn stale_watchdog_observation_for_preview_a_cannot_stop_reopened_preview_b() {
        let backend = FakeBackend::new();
        let ctrl = Controller::new(backend.clone());
        let t0 = Instant::now();

        // Start preview A and let the watchdog observe its generation before
        // checking window visibility / expiry.
        let (snap_a, work_a) = ctrl
            .begin_start(None, Some("req-watch-a".into()), None, t0)
            .unwrap();
        let pid_a = snap_a.preview_id.unwrap();
        run_start(&ctrl, work_a.unwrap());
        let observed_a = ctrl.observe_active_generation().unwrap();

        // Preview A stops normally and Preview B starts on a visible window.
        let (_, cleanup_a) = ctrl
            .request_stop(StopTarget::Exact {
                preview_id: Some(pid_a),
                request_id: None,
            })
            .unwrap();
        execute_cleanup_work(&ctrl, cleanup_a.unwrap());
        assert_eq!(backend.stop_calls.load(AtomicOrdering::SeqCst), 1);

        let t1 = t0 + Duration::from_secs(20);
        let (snap_b, work_b) = ctrl
            .begin_start(None, Some("req-watch-b".into()), None, t1)
            .unwrap();
        let pid_b = snap_b.preview_id.unwrap();
        run_start(&ctrl, work_b.unwrap());
        let observed_b = ctrl.observe_active_generation().unwrap();
        assert_ne!(observed_a, observed_b);

        // Stale watchdog decision captured for Preview A (hidden + expired)
        // MUST NOT stop Preview B.
        assert!(ctrl
            .poll_lifecycle_for_generation(observed_a, t1 + Duration::from_secs(30), false)
            .is_none());
        assert_eq!(ctrl.snapshot().state, State::Previewing);
        assert_eq!(ctrl.snapshot().preview_id.as_deref(), Some(pid_b.as_str()));
        assert_eq!(backend.stop_calls.load(AtomicOrdering::SeqCst), 1);

        // A fresh observation bound to Preview B when B's lease expires DOES
        // retire Preview B atomically through Stopping -> Off.
        let (stopping_b, cleanup_b) = ctrl
            .poll_lifecycle_for_generation(
                observed_b,
                t1 + LEASE_TTL + Duration::from_secs(1),
                true,
            )
            .unwrap();
        assert_eq!(stopping_b.state, State::Stopping);
        let done_b = execute_cleanup_work(&ctrl, cleanup_b.unwrap()).unwrap();
        assert_eq!(done_b.state, State::Off);
        assert_eq!(backend.stop_calls.load(AtomicOrdering::SeqCst), 2);
    }

    #[test]
    fn held_drain_blocks_off_new_preview_and_live_admission_until_acknowledged() {
        let backend = FakeBackend::new();
        let (drain_entered_tx, drain_entered_rx) = mpsc::channel();
        let (drain_ack_tx, drain_ack_rx) = mpsc::channel();
        *backend.stop_gate.lock().unwrap() = Some((drain_entered_tx, drain_ack_rx));

        let ctrl = Controller::new(backend.clone());
        let (s1, w1) = ctrl
            .begin_start(None, Some("req-drain-1".into()), None, Instant::now())
            .unwrap();
        let pid1 = s1.preview_id.unwrap();
        run_start(&ctrl, w1.unwrap());

        let (stopping, cleanup) = ctrl
            .request_stop(StopTarget::Exact {
                preview_id: Some(pid1),
                request_id: None,
            })
            .unwrap();
        assert_eq!(stopping.state, State::Stopping);
        assert!(!stopping.can_start);

        let worker_ctrl = ctrl.clone();
        let cleanup_thread =
            std::thread::spawn(move || execute_cleanup_work(&worker_ctrl, cleanup.unwrap()));
        drain_entered_rx
            .recv_timeout(Duration::from_secs(2))
            .unwrap();

        // While callback-queue drain is held:
        // - State remains Stopping (NOT Off), canStart is false
        // - Stream resources have NOT been dropped
        // - Live admission fence is closed and wait_released does NOT return true
        // - New camera preview start is refused
        assert_eq!(ctrl.snapshot().state, State::Stopping);
        assert!(!ctrl.snapshot().can_start);
        assert_eq!(backend.resource_drops.load(AtomicOrdering::SeqCst), 0);
        assert_eq!(ctrl.try_not_capturing(), Some(false));
        assert_eq!(ctrl.is_idle_for_live_admission(), Ok(false));
        assert!(!ctrl.wait_released(Duration::from_millis(40)));
        assert!(ctrl
            .begin_start(None, Some("req-during-drain".into()), None, Instant::now())
            .is_err());

        // Deliver drain acknowledgement -> cleanup finishes, resources drop,
        // Off publishes, live admission opens, and a new preview can start.
        drain_ack_tx.send(()).unwrap();
        let done = cleanup_thread.join().unwrap().unwrap();
        assert_eq!(done.state, State::Off);
        assert!(done.can_start);
        assert_eq!(backend.stop_calls.load(AtomicOrdering::SeqCst), 1);
        assert_eq!(backend.resource_drops.load(AtomicOrdering::SeqCst), 1);
        assert_eq!(ctrl.try_not_capturing(), Some(true));
        assert_eq!(ctrl.is_idle_for_live_admission(), Ok(true));
        assert!(ctrl.wait_released(Duration::from_millis(50)));

        let (s2, w2) = ctrl
            .begin_start(None, Some("req-after-drain".into()), None, Instant::now())
            .unwrap();
        assert_eq!(s2.state, State::Starting);
        assert!(w2.is_some());
    }

    #[test]
    fn unconfirmed_drain_retains_stream_and_keeps_stopping_and_admission_fence_closed() {
        let backend = FakeBackend::new();
        backend.confirm_drain.store(false, AtomicOrdering::SeqCst);

        let ctrl = Controller::new(backend.clone());
        let (s1, w1) = ctrl
            .begin_start(None, Some("req-unconfirmed".into()), None, Instant::now())
            .unwrap();
        let pid1 = s1.preview_id.unwrap();
        run_start(&ctrl, w1.unwrap());

        let (_, cleanup) = ctrl
            .request_stop(StopTarget::Exact {
                preview_id: Some(pid1),
                request_id: None,
            })
            .unwrap();
        let outcome = execute_cleanup_work(&ctrl, cleanup.unwrap()).unwrap();
        // Never publishes Off, never drops the un-drained stream, and keeps
        // both new previews and live-session admission fenced closed.
        assert_eq!(outcome.state, State::Stopping);
        assert!(!outcome.can_start);
        assert_eq!(backend.resource_drops.load(AtomicOrdering::SeqCst), 0);
        assert_eq!(ctrl.snapshot().state, State::Stopping);
        assert_eq!(ctrl.try_not_capturing(), Some(false));
        assert_eq!(ctrl.is_idle_for_live_admission(), Ok(false));
        assert!(!ctrl.wait_released(Duration::from_millis(30)));
        assert!(ctrl
            .begin_start(
                None,
                Some("req-after-unconfirmed".into()),
                None,
                Instant::now()
            )
            .is_err());
    }

    #[test]
    fn poisoned_inner_preserves_unconfirmed_cleanup_stream_without_dropping_or_admitting() {
        use std::panic::{catch_unwind, AssertUnwindSafe};

        let backend = FakeBackend::new();
        let ctrl = Controller::new(backend);
        let _ = catch_unwind(AssertUnwindSafe(|| {
            let _guard = ctrl.inner.lock().unwrap();
            panic!("simulated camera controller poison");
        }));

        let resource_drops = Arc::new(AtomicUsize::new(0));
        let unconfirmed_stream: Box<dyn ActiveStream> = Box::new(TestStream {
            stops: Arc::new(AtomicUsize::new(0)),
            block_stop: None,
            confirm_drain: false,
            _resource: ResourceDropCounter(Arc::clone(&resource_drops)),
        });

        let (snap, orphaned) = ctrl.finish_start(
            1,
            Err(OpenError::UnconfirmedCleanup(unconfirmed_stream)),
            Instant::now(),
        );
        assert!(snap.is_none());
        assert!(orphaned.is_none());
        // Un-drained stream resources MUST NOT be dropped on poisoned inner.
        assert_eq!(resource_drops.load(AtomicOrdering::SeqCst), 0);
        // Both camera preview start and live-session admission fail closed.
        assert_eq!(ctrl.try_not_capturing(), None);
        assert!(ctrl.is_idle_for_live_admission().is_err());
        assert!(ctrl
            .begin_start(None, Some("req-after-poison".into()), None, Instant::now())
            .is_err());
    }
}
