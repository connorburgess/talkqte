//! "A call seems to be starting": a quiet offer to start a live session, or
//! opt-in automatic start when a known call application or browser uses the
//! microphone, plus macOS meeting-end detection while a live session is running.
//!
//! Signals read on macOS without extra permissions:
//! - whether another process has a microphone running (Core Audio Process Object
//!   List on macOS 14.2+ for exact process bundle identifiers even in the
//!   background, falling back to the default input device's "running
//!   somewhere" property on macOS 14.0–14.1 or when unavailable),
//! - whether a camera device is active (CoreMediaIO "device is running
//!   somewhere", catching instant meeting preview screens even while muted),
//! - which application is frontmost (`NSWorkspace.frontmostApplication`).
//!
//! TalkQTE's own process identifier and bundle identifiers (`app.talkqte.*` and
//! `com.talkqte.*`) are ignored so TalkQTE never triggers on itself. When a call
//! signal settles (1.5 s when a known meeting app or browser is identified, 3 s
//! for generic microphone-only use), no TalkQTE session or microphone check
//! runs, and the prompt (on by default) or auto-start (off by default) is
//! enabled, TalkQTE either offers in the companion to start a session (1-click
//! Start) or, if auto-start is opted in and a known meeting app or browser
//! itself holds an active call microphone, as the process list names it, with
//! keys configured, starts a live session immediately and shows
//! `Live` in the companion bar. Stop is in the notebook. A known app that is only in front
//! while another process holds the microphone (a virtual machine, a recorder),
//! a holder that cannot be named (macOS 14.0–14.1, no bundle identifier) and a
//! camera-only preview/green-room screen only ever show the floating offer
//! card.
//!
//! While a live session is running on macOS, TalkQTE tracks when a known call
//! application or browser was active (mic or camera). When both camera and
//! non-TalkQTE active mic processes subsequently go inactive for
//! `CALL_END_GRACE`, TalkQTE surfaces a compact "Call ended" dock prompt with
//! "Stop & save" and "Keep recording" actions.
//!
//! Nothing is read while both prompt and auto-start are off and no live session
//! is running. What is read is only local metadata: whether the microphone or
//! camera is in use and which app is using it or in front — never audio, video
//! frames, or screen content, and it stays on this Mac. With screen
//! reading on, `screen_reader` looks for the meeting's window among these
//! applications'. The settings and the applications not to ask about are kept
//! in the settings file (`settings.rs`), the latter as bundle identifiers only.

use serde::Serialize;
use std::time::{Duration, Instant};

/// How long generic microphone-only activity must settle before the offer, so a
/// brief dictation or a sound check does not raise it.
pub const SETTLE: Duration = Duration::from_secs(3);
/// Snappier settle when a known meeting app or browser is identified (mic or
/// camera preview), so instant meetings offer right at the preview screen.
pub const PREVIEW_SETTLE: Duration = Duration::from_millis(1500);
/// The offer goes away by itself after this long.
pub const SHOWN_FOR: Duration = Duration::from_secs(45);
/// How often the macOS adapter reads the signals while the prompt is on.
pub const POLL: Duration = Duration::from_millis(500);
/// After Not now, or an offer left to go away by itself, the same
/// application is not offered again for this long, so one call that briefly
/// releases the microphone (muting, a device change) is asked about once.
pub const QUIET_FOR: Duration = Duration::from_secs(20 * 60);
/// How long both camera and non-TalkQTE active mic processes must stay
/// inactive after a known call app/browser was active before surfacing the
/// "Call ended" dock prompt, avoiding false triggers on brief mute/unmute.
pub const CALL_END_GRACE: Duration = Duration::from_secs(12);
/// How long an unanswered "Call ended" prompt stays before TalkQTE stops and
/// requests a local save, unless device activity resumes or the user
/// chooses "Keep recording".
pub const CALL_END_AUTO_SAVE: Duration = Duration::from_secs(45);
/// The backstop that does not depend on the call detector: a live session in
/// which no final transcript line has arrived from either source for this long
/// shows a separate prompt, whatever the microphone and camera look like.
pub const NO_SPEECH_PROMPT: Duration = Duration::from_secs(10 * 60);
/// Stop and request a save if this prompt remains unanswered for this long.
/// A new final line clears it. Stalled transcription can let the timer expire
/// while people are still speaking.
pub const AUTO_SAVE_AFTER_PROMPT: Duration = Duration::from_secs(5 * 60);

/// An application identified by macOS metadata (frontmost or active-mic
/// process). Metadata only.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frontmost {
    pub bundle_id: String,
    pub name: String,
}

/// What the signals were at one read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Signals {
    /// Another process has a microphone input running.
    pub microphone_in_use: bool,
    /// A camera device is running somewhere (CoreMediaIO metadata).
    pub camera_in_use: bool,
    /// Non-self processes actively running audio input (Core Audio Process
    /// Object List on macOS 14.2+), if available.
    pub active_mic_apps: Vec<Frontmost>,
    /// The frontmost application, as macOS names it.
    pub frontmost: Option<Frontmost>,
}

/// How an application relates to a call.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    /// A meeting application: its audio is the other side of the call.
    Meeting,
    /// A browser: it may hold a call (Google Meet, for example), but TalkQTE
    /// cannot tell a call from any other page without more permission, and
    /// capturing a browser's audio is unproven.
    Browser,
}

/// Bundle identifiers of applications offered as the call's other side.
const MEETING: &[&str] = &[
    "us.zoom.xos",
    "com.microsoft.teams2",
    "com.microsoft.teams",
    "com.apple.FaceTime",
    "com.cisco.webexmeetingsapp",
    "Cisco-Systems.Spark",
    "com.tinyspeck.slackmacgap",
    "com.hnc.Discord",
    "net.whatsapp.WhatsApp",
    "ru.keepcoder.Telegram",
    "org.whispersystems.signal-desktop",
    "app.tuple.app",
    "com.amazon.Amazon-Chime",
    "com.ringcentral.glip",
    "com.logmein.goto",
    "co.around.Around",
    "com.loom.desktop",
];
const BROWSERS: &[&str] = &[
    "com.google.Chrome",
    "com.apple.Safari",
    "company.thebrowser.Browser",
    "org.mozilla.firefox",
    "com.microsoft.edgemac",
    "com.brave.Browser",
    "com.vivaldi.Vivaldi",
    "com.operasoftware.Opera",
    "app.zen-browser.zen",
    "company.thebrowser.dia",
];

/// How Settings names a known application after a restart, when only its
/// bundle identifier was kept.
pub fn known_name(bundle_id: &str) -> Option<&'static str> {
    Some(match bundle_id {
        "us.zoom.xos" => "Zoom",
        "com.microsoft.teams2" | "com.microsoft.teams" => "Microsoft Teams",
        "com.apple.FaceTime" => "FaceTime",
        "com.cisco.webexmeetingsapp" | "Cisco-Systems.Spark" => "Webex",
        "com.tinyspeck.slackmacgap" => "Slack",
        "com.hnc.Discord" => "Discord",
        "net.whatsapp.WhatsApp" => "WhatsApp",
        "ru.keepcoder.Telegram" => "Telegram",
        "org.whispersystems.signal-desktop" => "Signal",
        "app.tuple.app" => "Tuple",
        "com.amazon.Amazon-Chime" => "Amazon Chime",
        "com.ringcentral.glip" => "RingCentral",
        "com.logmein.goto" => "GoTo",
        "co.around.Around" => "Around",
        "com.loom.desktop" => "Loom",
        "com.google.Chrome" => "Google Chrome",
        "com.apple.Safari" => "Safari",
        "company.thebrowser.Browser" => "Arc",
        "org.mozilla.firefox" => "Firefox",
        "com.microsoft.edgemac" => "Microsoft Edge",
        "com.brave.Browser" => "Brave",
        "com.vivaldi.Vivaldi" => "Vivaldi",
        "com.operasoftware.Opera" => "Opera",
        "app.zen-browser.zen" => "Zen",
        "company.thebrowser.dia" => "Dia",
        _ => return None,
    })
}

pub fn kind(bundle_id: &str) -> Option<Kind> {
    if MEETING.contains(&bundle_id) {
        Some(Kind::Meeting)
    } else if BROWSERS.contains(&bundle_id) {
        Some(Kind::Browser)
    } else {
        None
    }
}

pub(crate) fn is_self_bundle(bundle_id: &str) -> bool {
    bundle_id == "com.talkqte.desktop"
        || bundle_id.starts_with("com.talkqte.")
        || bundle_id.starts_with("app.talkqte.")
}

#[cfg(any(target_os = "macos", test))]
fn is_self_process(pid: Option<u32>, bundle_id: Option<&str>, self_pid: u32) -> bool {
    pid == Some(self_pid) || bundle_id.is_some_and(is_self_bundle)
}

/// Maps helper subprocess bundle identifiers (such as
/// `com.google.Chrome.helper`) back to their known parent application when the
/// parent is a known meeting app or browser.
fn canonical_bundle_id(bundle_id: &str) -> &str {
    if kind(bundle_id).is_some() {
        return bundle_id;
    }
    MEETING
        .iter()
        .chain(BROWSERS)
        .copied()
        .find(|known| {
            bundle_id
                .strip_prefix(known)
                .is_some_and(|rest| rest.starts_with('.'))
        })
        .unwrap_or(bundle_id)
}

#[cfg(any(target_os = "macos", test))]
#[derive(Clone, Debug, PartialEq, Eq)]
struct ProcessAudioState {
    pid: Option<u32>,
    bundle_id: Option<String>,
    name: Option<String>,
    running_input: bool,
}

#[cfg(any(target_os = "macos", test))]
#[derive(Clone, Debug, PartialEq, Eq)]
struct ClassifiedProcesses {
    /// `Some(true)` if a non-self process has active audio input;
    /// `Some(false)` if only TalkQTE itself has active audio input;
    /// `None` if no process reported active audio input.
    other_mic_in_use: Option<bool>,
    active_mic_apps: Vec<Frontmost>,
}

#[cfg(any(target_os = "macos", test))]
fn classify_mic_processes(processes: &[ProcessAudioState], self_pid: u32) -> ClassifiedProcesses {
    let mut self_running = false;
    let mut other_running = false;
    let mut active_mic_apps: Vec<Frontmost> = Vec::new();

    for proc in processes {
        if !proc.running_input {
            continue;
        }
        if is_self_process(proc.pid, proc.bundle_id.as_deref(), self_pid) {
            self_running = true;
            continue;
        }
        other_running = true;
        let Some(raw_bundle) = proc.bundle_id.as_deref().filter(|id| !id.is_empty()) else {
            continue;
        };
        let canonical = canonical_bundle_id(raw_bundle);
        if active_mic_apps
            .iter()
            .any(|existing| existing.bundle_id == canonical)
        {
            continue;
        }
        let name = if let Some(known) = known_name(canonical) {
            known.to_string()
        } else if canonical == raw_bundle {
            proc.name
                .as_deref()
                .filter(|name| !name.is_empty())
                .unwrap_or(canonical)
                .to_string()
        } else {
            canonical.to_string()
        };
        active_mic_apps.push(Frontmost {
            bundle_id: canonical.to_string(),
            name,
        });
    }

    let other_mic_in_use = if other_running {
        Some(true)
    } else if self_running {
        Some(false)
    } else {
        None
    };

    ClassifiedProcesses {
        other_mic_in_use,
        active_mic_apps,
    }
}

fn other_mic_active(signals: &Signals) -> bool {
    signals.microphone_in_use
        || signals
            .active_mic_apps
            .iter()
            .any(|app| !is_self_bundle(&app.bundle_id))
}

/// The known meeting app or browser that itself holds an active microphone
/// input now (even in the background), preferring a meeting app, then the
/// one in front. `None` when no process list names one: on macOS 14.0–14.1,
/// when only an unknown process (a virtual machine, a recorder) or a process
/// without a bundle identifier holds the microphone, or for a camera-only
/// preview.
fn mic_holder(signals: &Signals) -> Option<(Frontmost, Kind)> {
    {
        let frontmost_id = signals
            .frontmost
            .as_ref()
            .map(|app| canonical_bundle_id(&app.bundle_id));
        let mut best: Option<(Frontmost, Kind, bool)> = None;
        for app in &signals.active_mic_apps {
            if is_self_bundle(&app.bundle_id) {
                continue;
            }
            let canonical = canonical_bundle_id(&app.bundle_id);
            let Some(app_kind) = kind(canonical) else {
                continue;
            };
            let is_front = frontmost_id == Some(canonical);
            let candidate = Frontmost {
                bundle_id: canonical.to_string(),
                name: if canonical == app.bundle_id {
                    app.name.clone()
                } else {
                    known_name(canonical).unwrap_or(canonical).to_string()
                },
            };
            let better = match &best {
                None => true,
                Some((_, best_kind, best_front)) => {
                    (app_kind == Kind::Meeting && *best_kind != Kind::Meeting)
                        || (app_kind == *best_kind && is_front && !*best_front)
                }
            };
            if better {
                best = Some((candidate, app_kind, is_front));
            }
        }
        best.map(|(app, app_kind, _)| (app, app_kind))
    }
}

fn resolve_candidate(signals: &Signals) -> Option<(Frontmost, Kind)> {
    // 1. When the microphone is in use, prefer a known meeting app or browser
    // actively holding audio input (even if it is running in the background).
    if other_mic_active(signals) {
        if let Some(holder) = mic_holder(signals) {
            return Some(holder);
        }
    }

    // 2. Fallback (macOS 14.0–14.1 without Process Object List, camera-only
    // preview screens with muted mic, or apps like FaceTime/Safari whose audio
    // runs in a system daemon): check the frontmost application.
    signals.frontmost.as_ref().and_then(|app| {
        if is_self_bundle(&app.bundle_id) {
            return None;
        }
        let canonical = canonical_bundle_id(&app.bundle_id);
        let app_kind = kind(canonical)?;
        Some((
            Frontmost {
                bundle_id: canonical.to_string(),
                name: app.name.clone(),
            },
            app_kind,
        ))
    })
}

/// The offer the companion shows. Metadata only.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Prompt {
    /// The application to preselect beside the microphone, if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub application: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<Kind>,
    /// Identifies this offer, so a late answer to an earlier one is ignored.
    pub id: u64,
}

/// The application the notebook chooses once it is listed, matched by
/// bundle identifier. Sent to the notebook only.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preselect {
    pub name: String,
    pub bundle_id: String,
}

/// The person's choices, as Settings shows them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    /// Offer in the dock when a call seems to start. On by default.
    pub enabled: bool,
    /// Start a live session automatically when a known meeting app or browser
    /// uses the microphone for `PREVIEW_SETTLE`. Off by default.
    pub auto_start: bool,
    /// Applications the person said not to ask about, by name.
    pub not_for: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            enabled: true,
            auto_start: false,
            not_for: Vec::new(),
        }
    }
}

/// An automatic session start triggered for a known meeting app or browser.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AutoStart {
    pub bundle_id: String,
    pub application: String,
    pub kind: Kind,
}

/// Companion stop prompt for inactive call devices or missing final lines.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CallEndPrompt {
    /// Identifies this prompt, so a late answer to an earlier one is ignored.
    pub id: u64,
    /// What raised it: the call looked over, or final lines stopped arriving.
    pub reason: CallEndReason,
    /// Initial timeout rounded up to whole minutes, not a countdown.
    pub auto_save_minutes: u64,
    /// Meetings cannot be saved in this launch, so the card must not offer
    /// it. Set for the companion only (`companion_snapshot`).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub cannot_save: bool,
}

/// Why a [`CallEndPrompt`] is showing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum CallEndReason {
    /// The call application's microphone and camera went inactive.
    CallEnded,
    /// No final transcript line from either source for [`NO_SPEECH_PROMPT`].
    NoSpeech,
}

/// Result of telling the tracker the final transcript line count.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SpeechObservation {
    /// The prompt appeared or was withdrawn.
    pub changed: bool,
    /// The prompt went unanswered: stop and save now.
    pub auto_save: bool,
    /// Which prompt caused `auto_save`, if any.
    pub auto_save_reason: Option<CallEndReason>,
}

/// Whole minutes, rounded up, for the prompt's "stops by itself" line.
fn minutes_until(left: Duration) -> u64 {
    left.as_secs().div_ceil(60).max(1)
}

/// An answer from the companion to a `CallEndPrompt`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CallEndAnswer {
    /// Stop the live session and keep/save it if non-empty.
    StopAndSave,
    /// Dismiss the prompt and keep recording.
    KeepRecording,
}

/// Result of answering a `CallEndPrompt`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CallEndOutcome {
    pub changed: bool,
    pub stop_and_save: bool,
}

/// Result of one observation of the signals.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Observation {
    pub prompt_changed: bool,
    pub auto_start: Option<AutoStart>,
    pub call_end_changed: bool,
}

/// An answer from the companion.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Answer {
    /// Open the notebook's start, with the offer's sources chosen.
    Start,
    /// Not now.
    Dismiss,
    /// Never offer for this offer's application.
    NotForThisApp,
    /// Turn the prompt off.
    DontAskAgain,
}

#[derive(Default)]
struct LiveCallTracker {
    session: Option<u64>,
    known_call_seen: bool,
    needs_settle_to_arm: bool,
    arming_since: Option<Instant>,
    inactive_since: Option<Instant>,
    prompt: Option<CallEndPrompt>,
    /// When the prompt on screen appeared.
    prompt_at: Option<Instant>,
    next_id: u64,
    /// The session's count of final transcript lines at the last look, and
    /// when that count last grew (or the session was first seen, or Keep
    /// recording was pressed). Lines only: never their words.
    lines_heard: Option<u64>,
    last_speech: Option<Instant>,
    /// Keep recording restarts the quiet count at the next look.
    restart_quiet: bool,
    /// The applications this session's call is in, for the screen reader.
    call: crate::screen_reader::window::Call,
}

impl LiveCallTracker {
    fn clear(&mut self) -> bool {
        self.session = None;
        self.known_call_seen = false;
        self.needs_settle_to_arm = false;
        self.arming_since = None;
        self.inactive_since = None;
        self.prompt_at = None;
        self.lines_heard = None;
        self.last_speech = None;
        self.restart_quiet = false;
        self.call = Default::default();
        self.prompt.take().is_some()
    }

    /// Notes which known call apps and browsers hold the microphone now, and
    /// did before. macOS doesn't name every holder (Safari's sound runs in a
    /// helper; macOS 14.0 and 14.1 name none). An app in front stands in for
    /// it only if its window's title will say by itself that it is a call.
    fn note_call(&mut self, signals: &Signals) {
        let known = |app: &Frontmost| {
            let bundle = canonical_bundle_id(&app.bundle_id);
            (!is_self_bundle(bundle) && kind(bundle).is_some()).then(|| bundle.to_string())
        };
        self.call.holding = signals.active_mic_apps.iter().filter_map(known).collect();
        let in_front = signals
            .frontmost
            .as_ref()
            .filter(|_| self.call.holding.is_empty())
            .filter(|_| signals.camera_in_use || other_mic_active(signals))
            .and_then(known)
            .filter(|bundle| crate::screen_reader::window::named_by_title(bundle));
        for bundle in self.call.holding.iter().cloned().chain(in_front) {
            if !self.call.known.contains(&bundle) {
                self.call.known.push(bundle);
            }
        }
    }

    fn raise(&mut self, reason: CallEndReason, now: Instant) {
        let left = match reason {
            CallEndReason::CallEnded => CALL_END_AUTO_SAVE,
            CallEndReason::NoSpeech => {
                let quiet = self
                    .last_speech
                    .map_or(Duration::ZERO, |at| now.saturating_duration_since(at));
                AUTO_SAVE_AFTER_PROMPT.max(NO_SPEECH_PROMPT.saturating_sub(quiet))
            }
        };
        self.next_id += 1;
        self.prompt = Some(CallEndPrompt {
            id: self.next_id,
            reason,
            auto_save_minutes: minutes_until(left),
            cannot_save: false,
        });
        self.prompt_at = Some(now);
    }

    /// Withdraw the prompt. After a Call ended prompt the detector re-arms
    /// only on a fresh call, as after Keep recording.
    fn withdraw(&mut self) -> bool {
        self.prompt_at = None;
        let Some(prompt) = self.prompt.take() else {
            return false;
        };
        if prompt.reason == CallEndReason::CallEnded {
            self.known_call_seen = false;
            self.needs_settle_to_arm = true;
            self.arming_since = None;
            self.inactive_since = None;
        }
        true
    }

    /// A new final line clears only the missing-lines prompt. A trailing
    /// line cannot cancel the separate device inactivity deadline.
    fn observe_speech(
        &mut self,
        session_id: u64,
        lines_heard: u64,
        now: Instant,
    ) -> SpeechObservation {
        let mut out = SpeechObservation::default();
        if self.session != Some(session_id) {
            out.changed |= self.clear();
            self.session = Some(session_id);
        }
        let spoke = self.lines_heard.is_some_and(|seen| lines_heard > seen);
        if self.lines_heard.is_none() || spoke || self.restart_quiet {
            self.last_speech = Some(now);
            self.restart_quiet = false;
        }
        self.lines_heard = Some(lines_heard);
        if spoke {
            if self
                .prompt
                .as_ref()
                .is_some_and(|prompt| prompt.reason == CallEndReason::NoSpeech)
            {
                out.changed |= self.withdraw();
                return out;
            }
            if self.prompt.is_none() {
                return out;
            }
        }
        let quiet = self
            .last_speech
            .map_or(Duration::ZERO, |at| now.saturating_duration_since(at));
        match (
            self.prompt.as_ref().map(|prompt| prompt.reason),
            self.prompt_at,
        ) {
            (Some(CallEndReason::CallEnded), Some(at))
                if now.saturating_duration_since(at) >= CALL_END_AUTO_SAVE =>
            {
                out.auto_save = true;
                out.auto_save_reason = Some(CallEndReason::CallEnded);
                out.changed |= self.clear();
            }
            (Some(CallEndReason::NoSpeech), Some(at))
                if now.saturating_duration_since(at) >= AUTO_SAVE_AFTER_PROMPT
                    && quiet >= NO_SPEECH_PROMPT =>
            {
                out.auto_save = true;
                out.auto_save_reason = Some(CallEndReason::NoSpeech);
                out.changed |= self.clear();
            }
            (None, _) if quiet >= NO_SPEECH_PROMPT => {
                self.raise(CallEndReason::NoSpeech, now);
                out.changed = true;
            }
            _ => {}
        }
        out
    }

    fn observe(&mut self, session_id: u64, signals: &Signals, now: Instant) -> bool {
        let mut changed = false;
        if self.session != Some(session_id) {
            changed |= self.clear();
            self.session = Some(session_id);
        }
        self.note_call(signals);
        let other_mic = other_mic_active(signals);
        let media_active = signals.camera_in_use || other_mic;
        let known_call_now = media_active && resolve_candidate(signals).is_some();

        if !self.known_call_seen {
            if known_call_now {
                if self.needs_settle_to_arm {
                    let since = *self.arming_since.get_or_insert(now);
                    if now.saturating_duration_since(since) >= PREVIEW_SETTLE {
                        self.known_call_seen = true;
                        self.needs_settle_to_arm = false;
                        self.arming_since = None;
                    }
                } else {
                    self.known_call_seen = true;
                    self.arming_since = None;
                }
            } else {
                self.arming_since = None;
            }
            return changed;
        }

        if media_active {
            self.inactive_since = None;
            // The call is back. A no-speech prompt is not the detector's to
            // withdraw: only a final line or an answer ends that one.
            if self
                .prompt
                .as_ref()
                .is_some_and(|prompt| prompt.reason == CallEndReason::CallEnded)
            {
                self.prompt = None;
                self.prompt_at = None;
                changed = true;
            }
            return changed;
        }

        let since = *self.inactive_since.get_or_insert(now);
        if self.prompt.is_none() && now.saturating_duration_since(since) >= CALL_END_GRACE {
            self.raise(CallEndReason::CallEnded, now);
            changed = true;
        }
        changed
    }

    fn answer(&mut self, id: u64, answer: CallEndAnswer) -> CallEndOutcome {
        let Some(_) = self.prompt.take_if(|prompt| prompt.id == id) else {
            return CallEndOutcome::default();
        };
        self.prompt_at = None;
        match answer {
            CallEndAnswer::StopAndSave => {
                self.clear();
                CallEndOutcome {
                    changed: true,
                    stop_and_save: true,
                }
            }
            CallEndAnswer::KeepRecording => {
                self.restart_quiet = true;
                self.known_call_seen = false;
                self.needs_settle_to_arm = true;
                self.arming_since = None;
                self.inactive_since = None;
                CallEndOutcome {
                    changed: true,
                    stop_and_save: false,
                }
            }
        }
    }
}

#[derive(Default)]
pub struct Watcher {
    settings: Settings,
    /// Bundle identifiers behind `settings.not_for`.
    not_for_ids: Vec<String>,
    /// When the current spell of call activity (mic or known-app camera
    /// preview) began.
    in_use_since: Option<Instant>,
    /// When a non-TalkQTE call microphone became active during this spell.
    /// Camera-only previews keep this `None` and never trigger `auto_start`.
    mic_in_use_since: Option<Instant>,
    /// Known meeting app or browser identified during the current spell,
    /// retained across brief frontmost switches during preview settle.
    pending_candidate: Option<(Frontmost, Kind)>,
    /// This spell already triggered/consumed its mic decision (or TalkQTE
    /// itself was listening), preventing repeat auto-starts or offers.
    spent: bool,
    /// This spell already showed or skipped its floating offer card.
    offer_spent: bool,
    prompt: Option<(Prompt, Instant, Option<String>)>,
    next_id: u64,
    /// Until when each application (by bundle identifier; `None` for an
    /// unknown one) is not offered again.
    quiet: Vec<(Option<String>, Instant)>,
    live_tracker: LiveCallTracker,
}

impl Watcher {
    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// Whether the adapter should read the signals at all.
    pub fn enabled(&self) -> bool {
        self.settings.enabled
    }

    /// Whether auto-start when a call begins is enabled.
    pub fn auto_start(&self) -> bool {
        self.settings.auto_start
    }

    /// Whether either the dock offer or auto-start needs signal polling.
    pub fn watching(&self) -> bool {
        self.settings.enabled || self.settings.auto_start
    }

    fn reset_spell(&mut self) {
        self.in_use_since = None;
        self.mic_in_use_since = None;
        self.pending_candidate = None;
        self.spent = false;
        self.offer_spent = false;
    }

    /// Turn the prompt on or off. Off clears any offer and what was seen
    /// when auto-start is also off.
    pub fn set_enabled(&mut self, enabled: bool) -> bool {
        let changed = self.settings.enabled != enabled;
        self.settings.enabled = enabled;
        if !enabled {
            if !self.settings.auto_start {
                self.reset_spell();
            }
            return self.clear() || changed;
        }
        changed
    }

    /// Turn automatic start on or off.
    pub fn set_auto_start(&mut self, auto_start: bool) -> bool {
        let changed = self.settings.auto_start != auto_start;
        self.settings.auto_start = auto_start;
        if !self.watching() {
            self.reset_spell();
            return self.clear() || changed;
        }
        changed
    }

    /// Bundle identifiers of the applications not to ask about, as saved.
    pub fn not_for_ids(&self) -> &[String] {
        &self.not_for_ids
    }

    /// Restores saved choices at launch, or the defaults on a reset. Only
    /// known applications are kept, named as Settings names them.
    pub fn restore(&mut self, enabled: bool, auto_start: bool, not_for_ids: &[String]) {
        self.set_enabled(enabled);
        self.set_auto_start(auto_start);
        self.clear_not_for();
        for bundle in not_for_ids {
            if let Some(name) = known_name(bundle) {
                if !self.not_for_ids.contains(bundle) {
                    self.not_for_ids.push(bundle.clone());
                    self.settings.not_for.push(name.to_string());
                }
            }
        }
    }

    /// Forget the applications the person said not to ask about.
    pub fn clear_not_for(&mut self) {
        self.settings.not_for.clear();
        self.not_for_ids.clear();
    }

    pub fn prompt(&self) -> Option<&Prompt> {
        self.prompt.as_ref().map(|(prompt, _, _)| prompt)
    }

    pub fn call_end_prompt(&self) -> Option<&CallEndPrompt> {
        self.live_tracker.prompt.as_ref()
    }

    /// The applications the running session's call is in, as far as macOS
    /// names them. Bundle identifiers only.
    pub(crate) fn live_call(&self) -> crate::screen_reader::window::Call {
        self.live_tracker.call.clone()
    }

    pub fn clear_live(&mut self) -> bool {
        self.live_tracker.clear()
    }

    pub fn answer_call_end(&mut self, id: u64, answer: CallEndAnswer) -> CallEndOutcome {
        self.live_tracker.answer(id, answer)
    }

    /// The running session `session_id` has received `lines_heard` final transcript
    /// lines in all, from either source. It does not depend on the call
    /// detector's signals, so it is the backstop for a missed end.
    pub fn observe_speech(
        &mut self,
        session_id: u64,
        lines_heard: u64,
        now: Instant,
    ) -> SpeechObservation {
        self.live_tracker
            .observe_speech(session_id, lines_heard, now)
    }

    fn clear(&mut self) -> bool {
        self.prompt.take().is_some()
    }

    /// One read of the signals. `busy` is true while a TalkQTE live session
    /// starts or runs, or its microphone check is on: the microphone is then
    /// TalkQTE's own business, and that spell of use gets no offer or
    /// auto-start. Returns whether the offer changed.
    pub fn observe(&mut self, signals: &Signals, busy: bool, now: Instant) -> bool {
        self.observe_with(signals, busy, false, now).prompt_changed
    }

    /// One read of the signals, also returning an automatic start when
    /// `auto_start` is enabled, `can_auto_start` is true (keys are configured
    /// and not a lab run), and a known meeting app or browser has used the
    /// microphone for `PREVIEW_SETTLE` (never on camera-only preview screens).
    pub fn observe_with(
        &mut self,
        signals: &Signals,
        busy: bool,
        can_auto_start: bool,
        now: Instant,
    ) -> Observation {
        self.observe_session(signals, None, busy, can_auto_start, now)
    }

    /// One read of the signals, handling both pre-call offer/auto-start (when
    /// idle) and meeting-end detection (when `live_session` is `Some(session)`).
    pub fn observe_session(
        &mut self,
        signals: &Signals,
        live_session: Option<u64>,
        busy: bool,
        can_auto_start: bool,
        now: Instant,
    ) -> Observation {
        self.observe_session_with_camera_preview(
            signals,
            live_session,
            busy,
            false,
            can_auto_start,
            now,
        )
    }

    /// Same as `observe_session`, additionally accepting `own_camera_preview`
    /// so TalkQTE's own pre-call Settings camera preview cannot trigger offers,
    /// auto-start, or false `spent` marking when a browser/meeting app is
    /// frontmost, while leaving `live_tracker` untouched so existing calls
    /// never receive a false call-ended signal.
    pub fn observe_session_with_camera_preview(
        &mut self,
        signals: &Signals,
        live_session: Option<u64>,
        busy: bool,
        own_camera_preview: bool,
        can_auto_start: bool,
        now: Instant,
    ) -> Observation {
        let call_end_changed = match live_session {
            Some(session_id) => self.live_tracker.observe(session_id, signals, now),
            None => self.live_tracker.clear(),
        };
        let effective_busy = busy || own_camera_preview || live_session.is_some();
        if !self.watching() {
            return Observation {
                prompt_changed: self.clear(),
                auto_start: None,
                call_end_changed,
            };
        }
        let current_candidate = resolve_candidate(signals);
        let other_mic = other_mic_active(signals);
        let external_camera = signals.camera_in_use && !own_camera_preview;
        let call_active = other_mic
            || (external_camera
                && (current_candidate.is_some()
                    || self.pending_candidate.is_some()
                    || self.prompt.is_some()));
        if effective_busy {
            if self.in_use_since.is_some() || call_active {
                self.spent = true;
                self.offer_spent = true;
            }
            self.mic_in_use_since = None;
            return Observation {
                prompt_changed: self.clear(),
                auto_start: None,
                call_end_changed,
            };
        }
        if !call_active {
            self.reset_spell();
            return Observation {
                prompt_changed: self.clear(),
                auto_start: None,
                call_end_changed,
            };
        }
        if let Some(ref candidate) = current_candidate {
            self.pending_candidate = Some(candidate.clone());
        }
        let since = *self.in_use_since.get_or_insert(now);
        let mic_since = if other_mic {
            Some(*self.mic_in_use_since.get_or_insert(now))
        } else {
            self.mic_in_use_since = None;
            None
        };
        if let Some((_, shown, bundle)) = &self.prompt {
            if now.saturating_duration_since(*shown) >= SHOWN_FOR {
                // Left to go away: as Not now, for the rest of this call.
                let bundle = bundle.clone();
                self.quiet_for(bundle, now);
                self.spent = true;
                return Observation {
                    prompt_changed: self.clear(),
                    auto_start: None,
                    call_end_changed,
                };
            }
        }
        self.quiet.retain(|(_, until)| *until > now);
        let candidate = current_candidate.or_else(|| self.pending_candidate.clone());
        let bundle = candidate.as_ref().map(|(app, _)| app.bundle_id.clone());
        let suppressed = bundle
            .as_ref()
            .is_some_and(|bundle| self.not_for_ids.contains(bundle))
            || self.quiet.iter().any(|(quiet, _)| *quiet == bundle);

        // Auto-start requires a known meeting app or browser that itself
        // holds an active call microphone. One that is merely in front while
        // another process holds the microphone (a virtual machine, a
        // recorder, dictation), a holder that cannot be named, or a
        // camera-only preview never starts listening by itself: those get the
        // one-click offer below instead.
        let holder = mic_holder(signals);
        let holder_suppressed = holder.as_ref().is_some_and(|(app, _)| {
            self.not_for_ids.contains(&app.bundle_id)
                || self
                    .quiet
                    .iter()
                    .any(|(quiet, _)| quiet.as_deref() == Some(app.bundle_id.as_str()))
        });
        if !self.spent
            && self.settings.auto_start
            && can_auto_start
            && !suppressed
            && !holder_suppressed
        {
            if let Some(mic_since) = mic_since {
                if now.saturating_duration_since(mic_since) >= PREVIEW_SETTLE {
                    if let Some((app, app_kind)) = holder.as_ref() {
                        self.spent = true;
                        self.offer_spent = true;
                        return Observation {
                            prompt_changed: self.clear(),
                            auto_start: Some(AutoStart {
                                bundle_id: app.bundle_id.clone(),
                                application: app.name.clone(),
                                kind: *app_kind,
                            }),
                            call_end_changed,
                        };
                    }
                }
            }
        }

        if self.prompt.is_some() {
            return Observation {
                prompt_changed: false,
                auto_start: None,
                call_end_changed,
            };
        }

        let settle = if candidate.is_some() {
            PREVIEW_SETTLE
        } else {
            SETTLE
        };
        if self.offer_spent || now.saturating_duration_since(since) < settle {
            return Observation {
                prompt_changed: false,
                auto_start: None,
                call_end_changed,
            };
        }
        self.offer_spent = true;
        if other_mic {
            self.spent = true;
        }
        if suppressed || !self.settings.enabled {
            return Observation {
                prompt_changed: false,
                auto_start: None,
                call_end_changed,
            };
        }
        self.next_id += 1;
        let prompt = Prompt {
            application: candidate.as_ref().map(|(app, _)| app.name.clone()),
            kind: candidate.as_ref().map(|(_, kind)| *kind),
            id: self.next_id,
        };
        self.prompt = Some((prompt, now, bundle));
        Observation {
            prompt_changed: true,
            auto_start: None,
            call_end_changed,
        }
    }

    fn quiet_for(&mut self, bundle: Option<String>, now: Instant) {
        self.quiet.retain(|(quiet, _)| *quiet != bundle);
        self.quiet.push((bundle, now + QUIET_FOR));
    }

    /// The person answered offer `id`. Returns what to preselect beside the
    /// microphone when they chose to start: a meeting application's name and
    /// bundle identifier, or nothing for a browser (whose audio would include
    /// every tab; the person can add it) or an unknown application. A stale
    /// answer changes nothing.
    pub fn answer(&mut self, id: u64, answer: Answer, now: Instant) -> Option<Option<Preselect>> {
        let (prompt, _, bundle) = self.prompt.take_if(|(prompt, _, _)| prompt.id == id)?;
        self.spent = true;
        self.offer_spent = true;
        match answer {
            Answer::Start => {
                return Some(match (prompt.kind, prompt.application, bundle) {
                    (Some(Kind::Meeting), Some(name), Some(bundle_id)) => {
                        Some(Preselect { name, bundle_id })
                    }
                    _ => None,
                })
            }
            Answer::Dismiss => self.quiet_for(bundle, now),
            Answer::NotForThisApp => {
                if let (Some(name), Some(bundle)) = (prompt.application, bundle) {
                    if !self.not_for_ids.contains(&bundle) {
                        self.not_for_ids.push(bundle);
                        self.settings.not_for.push(name);
                    }
                }
            }
            Answer::DontAskAgain => {
                self.set_enabled(false);
            }
        }
        None
    }
}

/// Local macOS metadata signals, read without any permission:
/// - Core Audio Process Object List (macOS 14.2+) for per-process mic input,
///   falling back to the default input device's "running somewhere" property,
/// - CoreMediaIO device "running somewhere" for camera preview detection,
/// - `NSWorkspace.frontmostApplication` for the frontmost app.
///
/// Neither opens the microphone or camera, nor reads audio, video frames, or
/// window content.
#[cfg(target_os = "macos")]
pub mod native {
    use super::{classify_mic_processes, Frontmost, ProcessAudioState, Signals};
    use std::ffi::{c_char, c_void, CStr};

    #[repr(C)]
    struct Address {
        selector: u32,
        scope: u32,
        element: u32,
    }

    const SYSTEM_OBJECT: u32 = 1;
    const fn code(text: &[u8; 4]) -> u32 {
        u32::from_be_bytes(*text)
    }
    const GLOBAL: u32 = code(b"glob");
    const DEFAULT_INPUT: u32 = code(b"dIn ");
    const RUNNING_SOMEWHERE: u32 = code(b"gone");
    const PROCESS_OBJECT_LIST: u32 = code(b"prs#");
    const PROCESS_PID: u32 = code(b"ppid");
    const PROCESS_BUNDLE_ID: u32 = code(b"pbid");
    const PROCESS_IS_RUNNING_INPUT: u32 = code(b"piri");
    const CMIO_HARDWARE_DEVICES: u32 = code(b"dev#");
    const UTF8_ENCODING: u32 = 0x0800_0100;

    #[link(name = "CoreAudio", kind = "framework")]
    extern "C" {
        fn AudioObjectGetPropertyDataSize(
            object: u32,
            address: *const Address,
            qualifier_size: u32,
            qualifier: *const c_void,
            data_size: *mut u32,
        ) -> i32;

        fn AudioObjectGetPropertyData(
            object: u32,
            address: *const Address,
            qualifier_size: u32,
            qualifier: *const c_void,
            data_size: *mut u32,
            data: *mut c_void,
        ) -> i32;
    }

    #[link(name = "CoreMediaIO", kind = "framework")]
    extern "C" {
        fn CMIOObjectGetPropertyDataSize(
            object: u32,
            address: *const Address,
            qualifier_size: u32,
            qualifier: *const c_void,
            data_size: *mut u32,
        ) -> i32;

        fn CMIOObjectGetPropertyData(
            object: u32,
            address: *const Address,
            qualifier_size: u32,
            qualifier: *const c_void,
            data_size: u32,
            data_used: *mut u32,
            data: *mut c_void,
        ) -> i32;
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFRelease(cf: *const c_void);
        fn CFStringGetLength(the_string: *const c_void) -> isize;
        fn CFStringGetMaximumSizeForEncoding(length: isize, encoding: u32) -> isize;
        fn CFStringGetCString(
            the_string: *const c_void,
            buffer: *mut c_char,
            buffer_size: isize,
            encoding: u32,
        ) -> u8;
    }

    struct CfOwned(*const c_void);
    impl Drop for CfOwned {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: `self.0` was returned by Core Audio's Copy/Get rule
                // for `kAudioProcessPropertyBundleID` and must be released once.
                unsafe { CFRelease(self.0) };
            }
        }
    }

    fn read_u32(object: u32, selector: u32) -> Option<u32> {
        let address = Address {
            selector,
            scope: GLOBAL,
            element: 0,
        };
        let mut value = 0_u32;
        let mut size = std::mem::size_of::<u32>() as u32;
        // SAFETY: a property read into a u32 of the size given; no capture.
        let status = unsafe {
            AudioObjectGetPropertyData(
                object,
                &address,
                0,
                std::ptr::null(),
                &mut size,
                (&mut value as *mut u32).cast(),
            )
        };
        (status == 0 && size as usize == std::mem::size_of::<u32>()).then_some(value)
    }

    fn read_i32(object: u32, selector: u32) -> Option<i32> {
        let address = Address {
            selector,
            scope: GLOBAL,
            element: 0,
        };
        let mut value = 0_i32;
        let mut size = std::mem::size_of::<i32>() as u32;
        // SAFETY: a property read into an i32 of the size given; no capture.
        let status = unsafe {
            AudioObjectGetPropertyData(
                object,
                &address,
                0,
                std::ptr::null(),
                &mut size,
                (&mut value as *mut i32).cast(),
            )
        };
        (status == 0 && size as usize == std::mem::size_of::<i32>()).then_some(value)
    }

    fn read_cfstring(object: u32, selector: u32) -> Option<String> {
        let address = Address {
            selector,
            scope: GLOBAL,
            element: 0,
        };
        let mut cf_str: *const c_void = std::ptr::null();
        let mut size = std::mem::size_of::<*const c_void>() as u32;
        // SAFETY: `AudioObjectGetPropertyData` writes one retained CFStringRef
        // on success, which `CfOwned` releases when dropped.
        let status = unsafe {
            AudioObjectGetPropertyData(
                object,
                &address,
                0,
                std::ptr::null(),
                &mut size,
                (&mut cf_str as *mut *const c_void).cast(),
            )
        };
        if status != 0 || size as usize != std::mem::size_of::<*const c_void>() || cf_str.is_null()
        {
            return None;
        }
        let owned = CfOwned(cf_str);
        // SAFETY: `owned.0` is a valid non-null CFStringRef.
        let len = unsafe { CFStringGetLength(owned.0) };
        if len <= 0 {
            return None;
        }
        // SAFETY: querying UTF-8 byte bound for a valid CFStringRef.
        let max_bytes = unsafe { CFStringGetMaximumSizeForEncoding(len, UTF8_ENCODING) };
        if max_bytes <= 0 {
            return None;
        }
        let mut buf = vec![0_u8; max_bytes as usize + 1];
        // SAFETY: `buf` has room for `max_bytes` plus the NUL terminator.
        let ok = unsafe {
            CFStringGetCString(
                owned.0,
                buf.as_mut_ptr().cast::<c_char>(),
                buf.len() as isize,
                UTF8_ENCODING,
            )
        };
        if ok == 0 {
            return None;
        }
        CStr::from_bytes_until_nul(&buf)
            .ok()
            .and_then(|s| s.to_str().ok())
            .map(str::to_owned)
    }

    fn read_u32_list(object: u32, selector: u32) -> Option<Vec<u32>> {
        let address = Address {
            selector,
            scope: GLOBAL,
            element: 0,
        };
        let mut size = 0_u32;
        // SAFETY: queries byte length of an AudioObjectID array property.
        let status = unsafe {
            AudioObjectGetPropertyDataSize(object, &address, 0, std::ptr::null(), &mut size)
        };
        if status != 0 {
            return None;
        }
        let elem_size = std::mem::size_of::<u32>();
        let count = size as usize / elem_size;
        if count == 0 {
            return Some(Vec::new());
        }
        let mut list = vec![0_u32; count];
        // SAFETY: `list` holds `count` u32 values matching `size` bytes.
        let status = unsafe {
            AudioObjectGetPropertyData(
                object,
                &address,
                0,
                std::ptr::null(),
                &mut size,
                list.as_mut_ptr().cast(),
            )
        };
        if status != 0 {
            return None;
        }
        list.truncate(size as usize / elem_size);
        Some(list)
    }

    fn read_cmio_u32(object: u32, selector: u32) -> Option<u32> {
        let address = Address {
            selector,
            scope: GLOBAL,
            element: 0,
        };
        let mut value = 0_u32;
        let mut used = 0_u32;
        // SAFETY: reads one CMIO u32 property into `value`.
        let status = unsafe {
            CMIOObjectGetPropertyData(
                object,
                &address,
                0,
                std::ptr::null(),
                std::mem::size_of::<u32>() as u32,
                &mut used,
                (&mut value as *mut u32).cast(),
            )
        };
        (status == 0 && used as usize == std::mem::size_of::<u32>()).then_some(value)
    }

    fn read_cmio_devices() -> Vec<u32> {
        let address = Address {
            selector: CMIO_HARDWARE_DEVICES,
            scope: GLOBAL,
            element: 0,
        };
        let mut size = 0_u32;
        // SAFETY: queries byte length of CMIODeviceID array.
        let status = unsafe {
            CMIOObjectGetPropertyDataSize(SYSTEM_OBJECT, &address, 0, std::ptr::null(), &mut size)
        };
        if status != 0 {
            return Vec::new();
        }
        let elem_size = std::mem::size_of::<u32>();
        let count = size as usize / elem_size;
        if count == 0 {
            return Vec::new();
        }
        let mut list = vec![0_u32; count];
        let mut used = 0_u32;
        // SAFETY: `list` holds `count` u32 device IDs matching `size` bytes.
        let status = unsafe {
            CMIOObjectGetPropertyData(
                SYSTEM_OBJECT,
                &address,
                0,
                std::ptr::null(),
                size,
                &mut used,
                list.as_mut_ptr().cast(),
            )
        };
        if status != 0 {
            return Vec::new();
        }
        list.truncate(used as usize / elem_size);
        list
    }

    /// Whether any CoreMediaIO camera device is currently running somewhere.
    /// Metadata only; requires no camera permission.
    pub fn camera_in_use() -> bool {
        read_cmio_devices().into_iter().any(|device| {
            device != 0
                && read_cmio_u32(device, RUNNING_SOMEWHERE).is_some_and(|running| running != 0)
        })
    }

    /// Whether any process has the default input device running.
    pub fn default_input_running_somewhere() -> bool {
        read_u32(SYSTEM_OBJECT, DEFAULT_INPUT)
            .filter(|device| *device != 0)
            .and_then(|device| read_u32(device, RUNNING_SOMEWHERE))
            .is_some_and(|running| running != 0)
    }

    /// Reads Core Audio Process Objects (macOS 14.2+), returning `None` when
    /// unavailable (e.g. macOS 14.0–14.1) so callers can fall back cleanly.
    fn read_process_audio_states() -> Option<Vec<ProcessAudioState>> {
        use objc2_app_kit::NSRunningApplication;
        let objects = read_u32_list(SYSTEM_OBJECT, PROCESS_OBJECT_LIST)?;
        objc2::rc::autoreleasepool(|_| {
            let mut states = Vec::with_capacity(objects.len());
            for obj in objects {
                let running_input =
                    read_u32(obj, PROCESS_IS_RUNNING_INPUT).is_some_and(|running| running != 0);
                if !running_input {
                    continue;
                }
                let raw_pid = read_i32(obj, PROCESS_PID);
                let pid = raw_pid.and_then(|p| u32::try_from(p).ok());
                let mut bundle_id = read_cfstring(obj, PROCESS_BUNDLE_ID);
                let mut name = None;
                if let Some(app_pid) = raw_pid.filter(|p| *p > 0) {
                    if let Some(running) =
                        NSRunningApplication::runningApplicationWithProcessIdentifier(app_pid)
                    {
                        if bundle_id.is_none() {
                            bundle_id = running.bundleIdentifier().map(|id| id.to_string());
                        }
                        name = running.localizedName().map(|n| n.to_string());
                    }
                }
                states.push(ProcessAudioState {
                    pid,
                    bundle_id,
                    name,
                    running_input,
                });
            }
            Some(states)
        })
    }

    /// Whether any non-TalkQTE process has a microphone running.
    pub fn microphone_in_use() -> bool {
        if let Some(states) = read_process_audio_states() {
            let classified = classify_mic_processes(&states, std::process::id());
            return match classified.other_mic_in_use {
                Some(in_use) => in_use,
                None => default_input_running_somewhere(),
            };
        }
        default_input_running_somewhere()
    }

    pub fn frontmost() -> Option<Frontmost> {
        use objc2_app_kit::NSWorkspace;
        // Read on a plain thread: drain what AppKit autoreleases each time,
        // rather than letting it build up.
        objc2::rc::autoreleasepool(|_| {
            let workspace = NSWorkspace::sharedWorkspace();
            let app = workspace.frontmostApplication()?;
            let bundle_id = app.bundleIdentifier()?.to_string();
            let name = app.localizedName()?.to_string();
            Some(Frontmost { bundle_id, name })
        })
    }

    pub fn read() -> Signals {
        let (microphone_in_use, active_mic_apps) = match read_process_audio_states() {
            Some(states) => {
                let classified = classify_mic_processes(&states, std::process::id());
                let mic_in_use = match classified.other_mic_in_use {
                    Some(in_use) => in_use,
                    None => default_input_running_somewhere(),
                };
                (mic_in_use, classified.active_mic_apps)
            }
            None => (default_input_running_somewhere(), Vec::new()),
        };
        Signals {
            microphone_in_use,
            camera_in_use: camera_in_use(),
            active_mic_apps,
            frontmost: frontmost(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zoom() -> Option<Frontmost> {
        Some(Frontmost {
            bundle_id: "us.zoom.xos".into(),
            name: "zoom.us".into(),
        })
    }

    fn on() -> Watcher {
        let mut watcher = Watcher::default();
        watcher.set_enabled(true);
        watcher
    }

    fn in_use(frontmost: Option<Frontmost>) -> Signals {
        Signals {
            microphone_in_use: true,
            frontmost,
            ..Signals::default()
        }
    }

    /// `app` itself holds the microphone, as the process list names it, and
    /// is in front.
    fn holding(app: Option<Frontmost>) -> Signals {
        Signals {
            microphone_in_use: true,
            active_mic_apps: app.iter().cloned().collect(),
            frontmost: app,
            ..Signals::default()
        }
    }

    #[test]
    fn prompt_is_on_by_default_and_nothing_is_offered_when_turned_off() {
        let mut watcher = Watcher::default();
        assert!(watcher.enabled());
        assert!(!watcher.auto_start());
        assert!(watcher.watching());

        assert!(watcher.set_enabled(false));
        assert!(!watcher.enabled());
        assert!(!watcher.watching());
        let start = Instant::now();
        for second in 0..60 {
            watcher.observe(&in_use(zoom()), false, start + Duration::from_secs(second));
        }
        assert_eq!(watcher.prompt(), None);
    }

    #[test]
    fn a_call_app_using_the_microphone_for_a_moment_is_offered_once_then_goes_away() {
        let mut watcher = on();
        let start = Instant::now();
        assert!(!watcher.observe(&in_use(zoom()), false, start));
        // Not before it has settled.
        assert!(!watcher.observe(&in_use(zoom()), false, start + Duration::from_secs(1)));
        assert!(watcher.observe(&in_use(zoom()), false, start + PREVIEW_SETTLE));
        let prompt = watcher.prompt().unwrap().clone();
        assert_eq!(prompt.application.as_deref(), Some("zoom.us"));
        assert_eq!(prompt.kind, Some(Kind::Meeting));
        // It goes away by itself and does not come back in the same call.
        assert!(watcher.observe(&in_use(zoom()), false, start + PREVIEW_SETTLE + SHOWN_FOR));
        assert_eq!(watcher.prompt(), None);
        for second in 0..120 {
            watcher.observe(
                &in_use(zoom()),
                false,
                start + Duration::from_secs(100 + second),
            );
        }
        assert_eq!(watcher.prompt(), None);
        // The microphone pausing within the same call, such as a mute,
        // brings no second offer for the app it was left for.
        let blip = start + Duration::from_secs(300);
        watcher.observe(&Signals::default(), false, blip);
        watcher.observe(&in_use(zoom()), false, blip);
        watcher.observe(&in_use(zoom()), false, blip + PREVIEW_SETTLE);
        assert_eq!(watcher.prompt(), None);
        // A new call, once that quiet time has passed, is offered again.
        let later = start + PREVIEW_SETTLE + SHOWN_FOR + QUIET_FOR;
        watcher.observe(&Signals::default(), false, later);
        watcher.observe(&in_use(zoom()), false, later);
        assert!(watcher.observe(&in_use(zoom()), false, later + PREVIEW_SETTLE));
        assert!(watcher.prompt().unwrap().id > prompt.id);
    }

    #[test]
    fn the_microphone_stopping_or_talkqte_listening_withdraws_the_offer() {
        let mut watcher = on();
        let start = Instant::now();
        watcher.observe(&in_use(zoom()), false, start);
        watcher.observe(&in_use(zoom()), false, start + PREVIEW_SETTLE);
        assert!(watcher.prompt().is_some());
        assert!(watcher.observe(&Signals::default(), false, start + SETTLE * 2));
        assert_eq!(watcher.prompt(), None);
        // TalkQTE's own session uses the microphone: no offer then, nor for
        // the rest of that spell after the session ends.
        let next = start + Duration::from_secs(100);
        watcher.observe(&in_use(zoom()), true, next);
        watcher.observe(&in_use(zoom()), true, next + SETTLE);
        assert_eq!(watcher.prompt(), None);
        watcher.observe(&in_use(zoom()), false, next + SETTLE * 3);
        assert_eq!(watcher.prompt(), None);
    }

    #[test]
    fn an_unknown_app_gets_a_microphone_offer_and_a_browser_is_named_as_one() {
        let mut watcher = on();
        let start = Instant::now();
        let notes = Some(Frontmost {
            bundle_id: "com.example.fictional-notes".into(),
            name: "Fictional Notes".into(),
        });
        watcher.observe(&in_use(notes.clone()), false, start);
        watcher.observe(&in_use(notes), false, start + SETTLE);
        let prompt = watcher.prompt().unwrap();
        assert_eq!((prompt.application.as_deref(), prompt.kind), (None, None));

        let mut watcher = on();
        let chrome = Some(Frontmost {
            bundle_id: "com.google.Chrome".into(),
            name: "Google Chrome".into(),
        });
        watcher.observe(&in_use(chrome.clone()), false, start);
        watcher.observe(&in_use(chrome), false, start + PREVIEW_SETTLE);
        assert_eq!(watcher.prompt().unwrap().kind, Some(Kind::Browser));
    }

    #[test]
    fn the_answers_start_dismiss_skip_an_app_or_turn_the_prompt_off() {
        let start = Instant::now();
        let offered = |watcher: &mut Watcher, at: Instant, app: Option<Frontmost>| {
            watcher.observe(&Signals::default(), false, at);
            watcher.observe(&in_use(app.clone()), false, at);
            watcher.observe(&in_use(app), false, at + SETTLE);
            watcher.prompt().map(|prompt| prompt.id)
        };
        let mut watcher = on();
        let id = offered(&mut watcher, start, zoom()).unwrap();
        // A stale answer changes nothing.
        assert_eq!(watcher.answer(id + 1, Answer::Start, start), None);
        assert_eq!(
            watcher.answer(id, Answer::Start, start),
            Some(Some(Preselect {
                name: "zoom.us".into(),
                bundle_id: "us.zoom.xos".into(),
            }))
        );
        assert_eq!(watcher.prompt(), None);

        // Not now covers the rest of that call for that app, not others.
        let at = start + Duration::from_secs(60);
        let id = offered(&mut watcher, at, zoom()).unwrap();
        assert_eq!(watcher.answer(id, Answer::Dismiss, at), None);
        assert_eq!(
            offered(&mut watcher, at + Duration::from_secs(60), zoom()),
            None
        );
        let facetime = Some(Frontmost {
            bundle_id: "com.apple.FaceTime".into(),
            name: "FaceTime".into(),
        });
        let id = offered(&mut watcher, at + Duration::from_secs(120), facetime).unwrap();
        watcher.answer(id, Answer::NotForThisApp, at);
        assert_eq!(watcher.settings().not_for, ["FaceTime"]);
        let at = at + QUIET_FOR + Duration::from_secs(1);
        assert!(
            offered(&mut watcher, at, zoom()).is_some(),
            "quiet time over"
        );
        let id = watcher.prompt().unwrap().id;
        watcher.answer(id, Answer::DontAskAgain, at);
        assert!(!watcher.enabled());
        assert_eq!(
            offered(&mut watcher, at + Duration::from_secs(60), zoom()),
            None
        );
    }

    #[test]
    fn saved_choices_come_back_named_and_still_skip_their_application() {
        let mut watcher = Watcher::default();
        watcher.restore(
            true,
            false,
            &[
                "us.zoom.xos".into(),
                "com.example.unknown".into(),
                "us.zoom.xos".into(),
            ],
        );
        assert!(watcher.enabled());
        assert_eq!(watcher.settings().not_for, ["Zoom"]);
        assert_eq!(watcher.not_for_ids(), ["us.zoom.xos"]);
        let start = Instant::now();
        watcher.observe(&in_use(zoom()), false, start);
        watcher.observe(&in_use(zoom()), false, start + PREVIEW_SETTLE);
        assert_eq!(watcher.prompt(), None);
        // Every application an offer can be skipped for has a name.
        for bundle in MEETING.iter().chain(BROWSERS) {
            assert!(known_name(bundle).is_some(), "{bundle}");
        }
        watcher.restore(true, false, &[]);
        assert_eq!(watcher.settings(), &Settings::default());
        watcher.restore(false, false, &[]);
        assert!(!watcher.enabled());
    }

    #[test]
    fn starting_from_a_browser_offer_preselects_the_microphone_only() {
        let mut watcher = on();
        let start = Instant::now();
        let chrome = Some(Frontmost {
            bundle_id: "com.google.Chrome".into(),
            name: "Google Chrome".into(),
        });
        watcher.observe(&in_use(chrome.clone()), false, start);
        watcher.observe(&in_use(chrome), false, start + PREVIEW_SETTLE);
        let id = watcher.prompt().unwrap().id;
        // Every tab's audio would come with the browser: the person adds it.
        assert_eq!(watcher.answer(id, Answer::Start, start), Some(None));
    }

    #[test]
    fn turning_it_off_withdraws_the_offer_at_once() {
        let mut watcher = on();
        let start = Instant::now();
        watcher.observe(&in_use(zoom()), false, start);
        watcher.observe(&in_use(zoom()), false, start + PREVIEW_SETTLE);
        assert!(watcher.set_enabled(false));
        assert_eq!(watcher.prompt(), None);
    }

    #[test]
    fn background_meeting_app_holding_mic_while_another_app_is_frontmost() {
        let mut watcher = on();
        let start = Instant::now();
        let signals = Signals {
            microphone_in_use: true,
            camera_in_use: false,
            active_mic_apps: vec![Frontmost {
                bundle_id: "com.hnc.Discord".into(),
                name: "Discord".into(),
            }],
            frontmost: Some(Frontmost {
                bundle_id: "com.example.fictional-editor".into(),
                name: "Fictional Editor".into(),
            }),
        };

        assert!(!watcher.observe(&signals, false, start));
        assert!(watcher.observe(&signals, false, start + PREVIEW_SETTLE));
        let prompt = watcher.prompt().unwrap().clone();
        assert_eq!(prompt.application.as_deref(), Some("Discord"));
        assert_eq!(prompt.kind, Some(Kind::Meeting));
        assert_eq!(
            watcher.answer(prompt.id, Answer::Start, start + PREVIEW_SETTLE),
            Some(Some(Preselect {
                name: "Discord".into(),
                bundle_id: "com.hnc.Discord".into(),
            }))
        );

        // If both a browser and a meeting app hold the mic, prefer the meeting app.
        let later = start + Duration::from_secs(60);
        watcher.observe(&Signals::default(), false, later);
        let both = Signals {
            microphone_in_use: true,
            camera_in_use: false,
            active_mic_apps: vec![
                Frontmost {
                    bundle_id: "com.google.Chrome".into(),
                    name: "Google Chrome".into(),
                },
                Frontmost {
                    bundle_id: "com.microsoft.teams2".into(),
                    name: "Microsoft Teams".into(),
                },
            ],
            frontmost: Some(Frontmost {
                bundle_id: "com.google.Chrome".into(),
                name: "Google Chrome".into(),
            }),
        };
        assert!(!watcher.observe(&both, false, later));
        assert!(watcher.observe(&both, false, later + PREVIEW_SETTLE));
        let prompt = watcher.prompt().unwrap();
        assert_eq!(prompt.application.as_deref(), Some("Microsoft Teams"));
        assert_eq!(prompt.kind, Some(Kind::Meeting));

        // Background browser holding mic while user Cmd-Tabbed to Terminal.
        let much_later = later + QUIET_FOR + Duration::from_secs(60);
        watcher.observe(&Signals::default(), false, much_later);
        let bg_browser = Signals {
            microphone_in_use: true,
            camera_in_use: false,
            active_mic_apps: vec![Frontmost {
                bundle_id: "company.thebrowser.Browser".into(),
                name: "Arc".into(),
            }],
            frontmost: Some(Frontmost {
                bundle_id: "com.apple.Terminal".into(),
                name: "Terminal".into(),
            }),
        };
        assert!(!watcher.observe(&bg_browser, false, much_later));
        assert!(watcher.observe(&bg_browser, false, much_later + PREVIEW_SETTLE));
        let prompt = watcher.prompt().unwrap();
        assert_eq!(prompt.application.as_deref(), Some("Arc"));
        assert_eq!(prompt.kind, Some(Kind::Browser));
    }

    #[test]
    fn camera_preview_triggers_with_muted_mic_and_ignores_unknown_camera_apps() {
        let mut watcher = on();
        let start = Instant::now();

        // Unknown app using camera with muted mic does not trigger a call offer.
        let photo_booth = Signals {
            microphone_in_use: false,
            camera_in_use: true,
            active_mic_apps: Vec::new(),
            frontmost: Some(Frontmost {
                bundle_id: "com.apple.PhotoBooth".into(),
                name: "Photo Booth".into(),
            }),
        };
        for ms in (0..=4000).step_by(500) {
            assert!(!watcher.observe(&photo_booth, false, start + Duration::from_millis(ms)));
        }
        assert_eq!(watcher.prompt(), None);

        // Known browser on an instant Google Meet preview screen (camera active, mic muted).
        let meet_preview = Signals {
            microphone_in_use: false,
            camera_in_use: true,
            active_mic_apps: Vec::new(),
            frontmost: Some(Frontmost {
                bundle_id: "com.google.Chrome".into(),
                name: "Google Chrome".into(),
            }),
        };
        let t1 = start + Duration::from_secs(10);
        assert!(!watcher.observe(&meet_preview, false, t1));
        assert!(!watcher.observe(&meet_preview, false, t1 + Duration::from_secs(1)));
        assert!(watcher.observe(&meet_preview, false, t1 + PREVIEW_SETTLE));
        let prompt = watcher.prompt().unwrap().clone();
        assert_eq!(prompt.application.as_deref(), Some("Google Chrome"));
        assert_eq!(prompt.kind, Some(Kind::Browser));

        // Unmuting the mic during the call keeps the spell active without re-offering.
        let unmuted = Signals {
            microphone_in_use: true,
            camera_in_use: true,
            active_mic_apps: vec![Frontmost {
                bundle_id: "com.google.Chrome".into(),
                name: "Google Chrome".into(),
            }],
            frontmost: meet_preview.frontmost.clone(),
        };
        assert!(!watcher.observe(&unmuted, false, t1 + Duration::from_secs(5)));
        assert_eq!(watcher.prompt(), Some(&prompt));

        // Closing the preview (both camera and mic off) withdraws the offer.
        assert!(watcher.observe(&Signals::default(), false, t1 + Duration::from_secs(6)));
        assert_eq!(watcher.prompt(), None);
    }

    #[test]
    fn self_pid_and_self_bundle_are_excluded() {
        let self_pid = 4242;
        assert!(is_self_process(Some(self_pid), None, self_pid));
        assert!(is_self_process(
            Some(9999),
            Some("app.talkqte.desktop"),
            self_pid
        ));
        assert!(is_self_process(
            Some(9999),
            Some("app.talkqte.mac.helper"),
            self_pid
        ));
        assert!(is_self_process(
            Some(9999),
            Some("com.talkqte.desktop"),
            self_pid
        ));
        assert!(!is_self_process(Some(9999), Some("us.zoom.xos"), self_pid));
        assert!(!is_self_process(
            Some(9999),
            Some("com.google.Chrome"),
            self_pid
        ));

        // When only TalkQTE (by PID or bundle) is running input, classify reports false.
        let only_self = classify_mic_processes(
            &[
                ProcessAudioState {
                    pid: Some(self_pid),
                    bundle_id: None,
                    name: None,
                    running_input: true,
                },
                ProcessAudioState {
                    pid: Some(5001),
                    bundle_id: Some("app.talkqte.helper".into()),
                    name: Some("TalkQTE Helper".into()),
                    running_input: true,
                },
            ],
            self_pid,
        );
        assert_eq!(only_self.other_mic_in_use, Some(false));
        assert!(only_self.active_mic_apps.is_empty());

        // TalkQTE + Chrome helper: TalkQTE excluded, Chrome helper canonicalized & deduplicated.
        let mixed = classify_mic_processes(
            &[
                ProcessAudioState {
                    pid: Some(self_pid),
                    bundle_id: Some("com.talkqte.desktop".into()),
                    name: Some("TalkQTE".into()),
                    running_input: true,
                },
                ProcessAudioState {
                    pid: Some(6001),
                    bundle_id: Some("com.google.Chrome.helper".into()),
                    name: Some("Google Chrome Helper".into()),
                    running_input: true,
                },
                ProcessAudioState {
                    pid: Some(6002),
                    bundle_id: Some("com.google.Chrome.helper.renderer".into()),
                    name: Some("Google Chrome Helper (Renderer)".into()),
                    running_input: true,
                },
                ProcessAudioState {
                    pid: Some(6003),
                    bundle_id: Some("us.zoom.xos".into()),
                    name: Some("zoom.us".into()),
                    running_input: false,
                },
            ],
            self_pid,
        );
        assert_eq!(mixed.other_mic_in_use, Some(true));
        assert_eq!(
            mixed.active_mic_apps,
            vec![Frontmost {
                bundle_id: "com.google.Chrome".into(),
                name: "Google Chrome".into(),
            }]
        );

        // Watcher also ignores self bundle IDs if ever passed in Signals.
        let mut watcher = on();
        let start = Instant::now();
        let self_signals = Signals {
            microphone_in_use: true,
            camera_in_use: false,
            active_mic_apps: vec![Frontmost {
                bundle_id: "app.talkqte.desktop".into(),
                name: "TalkQTE".into(),
            }],
            frontmost: Some(Frontmost {
                bundle_id: "com.talkqte.desktop".into(),
                name: "TalkQTE".into(),
            }),
        };
        watcher.observe(&self_signals, false, start);
        watcher.observe(&self_signals, false, start + SETTLE);
        let prompt = watcher.prompt().unwrap();
        assert_eq!((prompt.application.as_deref(), prompt.kind), (None, None));
    }

    #[test]
    fn preview_settle_is_faster_than_generic_mic_settle() {
        assert_eq!(PREVIEW_SETTLE, Duration::from_millis(1500));
        assert_eq!(SETTLE, Duration::from_secs(3));
        let start = Instant::now();

        // Known meeting app triggers at 1.5 s.
        let mut meeting_watcher = on();
        let slack = Some(Frontmost {
            bundle_id: "com.tinyspeck.slackmacgap".into(),
            name: "Slack".into(),
        });
        assert!(!meeting_watcher.observe(&in_use(slack.clone()), false, start));
        assert!(!meeting_watcher.observe(
            &in_use(slack.clone()),
            false,
            start + Duration::from_secs(1)
        ));
        assert!(meeting_watcher.observe(&in_use(slack), false, start + PREVIEW_SETTLE));
        assert_eq!(
            meeting_watcher.prompt().unwrap().application.as_deref(),
            Some("Slack")
        );

        // Generic mic-only (unknown app) waits the full 3 s.
        let mut generic_watcher = on();
        let unknown = Some(Frontmost {
            bundle_id: "com.example.dictation".into(),
            name: "Dictation".into(),
        });
        assert!(!generic_watcher.observe(&in_use(unknown.clone()), false, start));
        assert!(!generic_watcher.observe(&in_use(unknown.clone()), false, start + PREVIEW_SETTLE));
        assert!(!generic_watcher.observe(
            &in_use(unknown.clone()),
            false,
            start + Duration::from_millis(2500)
        ));
        assert!(generic_watcher.observe(&in_use(unknown), false, start + SETTLE));
        assert_eq!(generic_watcher.prompt().unwrap().application, None);
    }

    #[test]
    fn all_meeting_and_browser_providers_have_names_and_kinds() {
        let expected_meetings = [
            ("us.zoom.xos", "Zoom"),
            ("com.microsoft.teams2", "Microsoft Teams"),
            ("com.microsoft.teams", "Microsoft Teams"),
            ("com.apple.FaceTime", "FaceTime"),
            ("com.cisco.webexmeetingsapp", "Webex"),
            ("Cisco-Systems.Spark", "Webex"),
            ("com.tinyspeck.slackmacgap", "Slack"),
            ("com.hnc.Discord", "Discord"),
            ("net.whatsapp.WhatsApp", "WhatsApp"),
            ("ru.keepcoder.Telegram", "Telegram"),
            ("org.whispersystems.signal-desktop", "Signal"),
            ("app.tuple.app", "Tuple"),
            ("com.amazon.Amazon-Chime", "Amazon Chime"),
            ("com.ringcentral.glip", "RingCentral"),
            ("com.logmein.goto", "GoTo"),
            ("co.around.Around", "Around"),
            ("com.loom.desktop", "Loom"),
        ];
        for (bundle, name) in expected_meetings {
            assert_eq!(kind(bundle), Some(Kind::Meeting), "{bundle}");
            assert_eq!(known_name(bundle), Some(name), "{bundle}");
        }

        let expected_browsers = [
            ("com.google.Chrome", "Google Chrome"),
            ("com.apple.Safari", "Safari"),
            ("company.thebrowser.Browser", "Arc"),
            ("org.mozilla.firefox", "Firefox"),
            ("com.microsoft.edgemac", "Microsoft Edge"),
            ("com.brave.Browser", "Brave"),
            ("com.vivaldi.Vivaldi", "Vivaldi"),
            ("com.operasoftware.Opera", "Opera"),
            ("app.zen-browser.zen", "Zen"),
            ("company.thebrowser.dia", "Dia"),
        ];
        for (bundle, name) in expected_browsers {
            assert_eq!(kind(bundle), Some(Kind::Browser), "{bundle}");
            assert_eq!(known_name(bundle), Some(name), "{bundle}");
        }

        assert_eq!(MEETING.len(), expected_meetings.len());
        assert_eq!(BROWSERS.len(), expected_browsers.len());
    }

    #[test]
    fn auto_start_is_off_by_default_and_triggers_once_per_spell_when_enabled() {
        let mut watcher = Watcher::default();
        assert!(watcher.enabled());
        assert!(!watcher.auto_start());
        assert!(watcher.watching());
        assert!(watcher.set_enabled(false));
        assert!(!watcher.watching());
        assert!(watcher.set_auto_start(true));
        assert!(watcher.watching());

        let start = Instant::now();
        let none = Signals::default();
        assert!(watcher
            .observe_with(&holding(zoom()), false, true, start)
            .auto_start
            .is_none());
        let obs = watcher.observe_with(&holding(zoom()), false, true, start + PREVIEW_SETTLE);
        assert!(obs.auto_start.is_some());
        assert!(!obs.prompt_changed);
        assert_eq!(watcher.prompt(), None);

        // Same mic spell does not trigger auto-start again.
        assert!(watcher
            .observe_with(
                &holding(zoom()),
                false,
                true,
                start + PREVIEW_SETTLE + Duration::from_secs(5)
            )
            .auto_start
            .is_none());

        // Wait out QUIET_FOR and trigger again on a browser call.
        watcher.observe_with(&none, false, true, start + SETTLE + Duration::from_secs(6));
        watcher.observe_with(
            &none,
            false,
            true,
            start + SETTLE + Duration::from_secs(6) + QUIET_FOR,
        );
        let chrome = Some(Frontmost {
            bundle_id: "com.google.Chrome".into(),
            name: "Google Chrome".into(),
        });
        let next = start + SETTLE + Duration::from_secs(12) + QUIET_FOR;
        watcher.observe_with(&holding(chrome.clone()), false, true, next);
        assert!(watcher
            .observe_with(&holding(chrome), false, true, next + PREVIEW_SETTLE)
            .auto_start
            .is_some());
    }

    #[test]
    fn auto_start_never_fires_for_a_browser_in_front_while_another_process_holds_the_microphone() {
        // 7 December: a virtual machine took the Mac microphone while Chrome
        // was in front; auto-start began a session nobody asked for. Only
        // the offer may appear.
        let chrome = Frontmost {
            bundle_id: "com.google.Chrome".into(),
            name: "Google Chrome".into(),
        };
        let vm = Signals {
            microphone_in_use: true,
            active_mic_apps: vec![Frontmost {
                bundle_id: "com.parallels.vm".into(),
                name: "prl_vm_app".into(),
            }],
            frontmost: Some(chrome.clone()),
            ..Signals::default()
        };
        let mut watcher = Watcher::default();
        watcher.restore(true, true, &[]);
        let start = Instant::now();
        let mut offered = None;
        for tenth in 0..600 {
            let obs =
                watcher.observe_with(&vm, false, true, start + Duration::from_millis(tenth * 100));
            assert!(obs.auto_start.is_none(), "auto-started at {tenth}");
            offered = offered.or_else(|| watcher.prompt().cloned());
        }
        // The one-click offer names the browser in front, as before.
        let prompt = offered.expect("offered instead");
        assert_eq!(prompt.application.as_deref(), Some("Google Chrome"));

        // A holder without a bundle identifier is not named at all.
        let mut watcher = Watcher::default();
        watcher.restore(false, true, &[]);
        let unnamed = in_use(Some(chrome));
        for tenth in 0..600 {
            let obs = watcher.observe_with(
                &unnamed,
                false,
                true,
                start + Duration::from_millis(tenth * 100),
            );
            assert!(obs.auto_start.is_none(), "auto-started at {tenth}");
        }
    }

    #[test]
    fn auto_start_fires_when_the_known_app_itself_holds_the_microphone_even_behind_another_app() {
        let chrome = Frontmost {
            bundle_id: "com.google.Chrome".into(),
            name: "Google Chrome".into(),
        };
        let meet = Signals {
            microphone_in_use: true,
            active_mic_apps: vec![
                Frontmost {
                    bundle_id: "com.parallels.vm".into(),
                    name: "prl_vm_app".into(),
                },
                Frontmost {
                    bundle_id: "com.google.Chrome.helper".into(),
                    name: "Google Chrome Helper".into(),
                },
            ],
            frontmost: Some(Frontmost {
                bundle_id: "com.apple.finder".into(),
                name: "Finder".into(),
            }),
            ..Signals::default()
        };
        let mut watcher = Watcher::default();
        watcher.restore(false, true, &[]);
        let start = Instant::now();
        assert!(watcher
            .observe_with(&meet, false, true, start)
            .auto_start
            .is_none());
        let started = watcher
            .observe_with(&meet, false, true, start + PREVIEW_SETTLE)
            .auto_start
            .expect("auto-started for the browser holding the microphone");
        assert_eq!(started.bundle_id, chrome.bundle_id);

        // A holder on the Don't ask list is never auto-started.
        let mut watcher = Watcher::default();
        watcher.restore(false, true, &["com.google.Chrome".into()]);
        watcher.observe_with(&meet, false, true, start);
        assert!(watcher
            .observe_with(&meet, false, true, start + PREVIEW_SETTLE)
            .auto_start
            .is_none());
    }

    #[test]
    fn auto_start_skips_when_unavailable_busy_skipped_or_unknown_app() {
        let facetime = || {
            Some(Frontmost {
                bundle_id: "com.apple.FaceTime".into(),
                name: "FaceTime".into(),
            })
        };
        let mut watcher = Watcher::default();
        watcher.restore(false, true, &["us.zoom.xos".into()]);
        let start = Instant::now();

        // Unavailable: keys missing.
        watcher.observe_with(&in_use(facetime()), false, false, start);
        assert!(watcher
            .observe_with(&in_use(facetime()), false, false, start + PREVIEW_SETTLE)
            .auto_start
            .is_none());

        // Busy: session already active.
        let t2 = start + SETTLE + Duration::from_secs(10) + QUIET_FOR;
        watcher.observe_with(
            &Signals::default(),
            false,
            true,
            start + SETTLE + Duration::from_secs(1),
        );
        watcher.observe_with(&Signals::default(), false, true, t2);
        watcher.observe_with(&in_use(facetime()), true, true, t2 + Duration::from_secs(1));
        assert!(watcher
            .observe_with(
                &in_use(facetime()),
                true,
                true,
                t2 + Duration::from_secs(1) + PREVIEW_SETTLE
            )
            .auto_start
            .is_none());

        // Skipped app or unknown app.
        let t3 = t2 + Duration::from_secs(20) + QUIET_FOR;
        watcher.observe_with(
            &Signals::default(),
            false,
            true,
            t2 + SETTLE + Duration::from_secs(2),
        );
        watcher.observe_with(&Signals::default(), false, true, t3);
        watcher.observe_with(&in_use(zoom()), false, true, t3 + Duration::from_secs(1));
        assert!(watcher
            .observe_with(
                &in_use(zoom()),
                false,
                true,
                t3 + Duration::from_secs(1) + PREVIEW_SETTLE
            )
            .auto_start
            .is_none());

        let unknown = Some(Frontmost {
            bundle_id: "com.example.voice".into(),
            name: "Voice Memo".into(),
        });
        let t4 = t3 + Duration::from_secs(20) + QUIET_FOR;
        watcher.observe_with(
            &Signals::default(),
            false,
            true,
            t3 + SETTLE + Duration::from_secs(2),
        );
        watcher.observe_with(&Signals::default(), false, true, t4);
        watcher.observe_with(
            &in_use(unknown.clone()),
            false,
            true,
            t4 + Duration::from_secs(1),
        );
        assert!(watcher
            .observe_with(
                &in_use(unknown),
                false,
                true,
                t4 + Duration::from_secs(1) + SETTLE
            )
            .auto_start
            .is_none());
    }

    #[test]
    fn camera_preview_never_auto_starts_and_only_shows_offer_card() {
        let chrome = Frontmost {
            bundle_id: "com.google.Chrome".into(),
            name: "Google Chrome".into(),
        };
        let preview_signals = Signals {
            microphone_in_use: false,
            camera_in_use: true,
            active_mic_apps: Vec::new(),
            frontmost: Some(chrome.clone()),
        };

        // Even with auto_start=true and can_auto_start=true, camera preview
        // only shows the floating offer card and never triggers auto_start.
        let mut watcher = Watcher::default();
        watcher.restore(true, true, &[]);
        let start = Instant::now();
        assert_eq!(
            watcher.observe_with(&preview_signals, false, true, start),
            Observation::default()
        );
        let at_settle = watcher.observe_with(&preview_signals, false, true, start + PREVIEW_SETTLE);
        assert!(at_settle.prompt_changed);
        assert!(at_settle.auto_start.is_none());
        assert_eq!(
            watcher.prompt().and_then(|p| p.application.as_deref()),
            Some("Google Chrome")
        );

        // Staying on the green-room screen past settle still never auto-starts.
        for second in 2..=30 {
            let obs = watcher.observe_with(
                &preview_signals,
                false,
                true,
                start + Duration::from_secs(second),
            );
            assert!(obs.auto_start.is_none());
        }

        // Joining the call unmuted (active call mic) settles and triggers auto_start,
        // withdrawing the offer card.
        let joined = Signals {
            microphone_in_use: true,
            camera_in_use: true,
            active_mic_apps: vec![chrome.clone()],
            frontmost: Some(chrome.clone()),
        };
        let t_join = start + Duration::from_secs(31);
        assert!(watcher
            .observe_with(&joined, false, true, t_join)
            .auto_start
            .is_none());
        let started = watcher.observe_with(&joined, false, true, t_join + PREVIEW_SETTLE);
        assert!(started.auto_start.is_some());
        assert!(started.prompt_changed);
        assert_eq!(watcher.prompt(), None);

        // If the user dismissed the preview offer, joining later in the same spell
        // does not auto-start.
        let mut dismissed_watcher = Watcher::default();
        dismissed_watcher.restore(true, true, &[]);
        let t2 = start + Duration::from_secs(100);
        dismissed_watcher.observe_with(&preview_signals, false, true, t2);
        dismissed_watcher.observe_with(&preview_signals, false, true, t2 + PREVIEW_SETTLE);
        let offer_id = dismissed_watcher.prompt().unwrap().id;
        dismissed_watcher.answer(offer_id, Answer::Dismiss, t2 + PREVIEW_SETTLE);
        dismissed_watcher.observe_with(&joined, false, true, t2 + Duration::from_secs(5));
        assert!(dismissed_watcher
            .observe_with(
                &joined,
                false,
                true,
                t2 + Duration::from_secs(5) + PREVIEW_SETTLE
            )
            .auto_start
            .is_none());

        // With offer disabled and auto_start=true, camera preview shows nothing
        // and does not auto-start, yet joining with an active mic auto-starts.
        let mut auto_only = Watcher::default();
        auto_only.restore(false, true, &[]);
        auto_only.observe_with(&preview_signals, false, true, t2);
        assert_eq!(
            auto_only.observe_with(&preview_signals, false, true, t2 + Duration::from_secs(10)),
            Observation::default()
        );
        assert_eq!(auto_only.prompt(), None);
        auto_only.observe_with(&joined, false, true, t2 + Duration::from_secs(11));
        assert!(auto_only
            .observe_with(
                &joined,
                false,
                true,
                t2 + Duration::from_secs(11) + PREVIEW_SETTLE
            )
            .auto_start
            .is_some());
    }

    #[test]
    fn call_end_detection_requires_known_call_and_debounces_brief_mute() {
        let mut watcher = Watcher::default();
        // Works even when both start-offer and auto-start are off.
        watcher.restore(false, false, &[]);
        let start = Instant::now();
        let idle = Signals::default();

        // Unknown / solo live session with no known call active never surfaces Call ended.
        for second in 0..=60 {
            let obs = watcher.observe_session(
                &idle,
                Some(1),
                true,
                false,
                start + Duration::from_secs(second),
            );
            assert!(!obs.call_end_changed);
            assert_eq!(watcher.call_end_prompt(), None);
        }

        // Known Zoom call becomes active during live session 1.
        let zoom_active = Signals {
            microphone_in_use: true,
            camera_in_use: true,
            active_mic_apps: vec![zoom().unwrap()],
            frontmost: Some(Frontmost {
                bundle_id: "com.example.notes".into(),
                name: "Fictional Notes".into(),
            }),
        };
        let t_call = start + Duration::from_secs(70);
        let obs = watcher.observe_session(&zoom_active, Some(1), true, false, t_call);
        assert!(!obs.call_end_changed);

        // Brief mute + camera off shorter than CALL_END_GRACE resets cleanly on unmute.
        let t_mute = t_call + Duration::from_secs(5);
        assert!(
            !watcher
                .observe_session(&idle, Some(1), true, false, t_mute)
                .call_end_changed
        );
        assert!(
            !watcher
                .observe_session(
                    &idle,
                    Some(1),
                    true,
                    false,
                    t_mute + CALL_END_GRACE - Duration::from_secs(1)
                )
                .call_end_changed
        );
        assert!(
            !watcher
                .observe_session(
                    &zoom_active,
                    Some(1),
                    true,
                    false,
                    t_mute + Duration::from_secs(19)
                )
                .call_end_changed
        );
        assert_eq!(watcher.call_end_prompt(), None);

        // Full inactivity for CALL_END_GRACE surfaces CallEndPrompt.
        let t_hangup = t_mute + Duration::from_secs(30);
        assert!(
            !watcher
                .observe_session(&idle, Some(1), true, false, t_hangup)
                .call_end_changed
        );
        assert!(
            !watcher
                .observe_session(
                    &idle,
                    Some(1),
                    true,
                    false,
                    t_hangup + CALL_END_GRACE - Duration::from_millis(500)
                )
                .call_end_changed
        );
        let triggered =
            watcher.observe_session(&idle, Some(1), true, false, t_hangup + CALL_END_GRACE);
        assert!(triggered.call_end_changed);
        assert!(watcher.call_end_prompt().is_some());

        // Subsequent polls while still showing do not emit redundant changes.
        assert!(
            !watcher
                .observe_session(
                    &idle,
                    Some(1),
                    true,
                    false,
                    t_hangup + CALL_END_GRACE + Duration::from_secs(10)
                )
                .call_end_changed
        );
    }

    #[test]
    fn call_end_detection_excludes_talkqte_mic_and_waits_for_camera_and_mic_inactive() {
        let mut watcher = on();
        let start = Instant::now();
        let chrome = Frontmost {
            bundle_id: "com.google.Chrome".into(),
            name: "Google Chrome".into(),
        };

        // Known browser active via camera only (muted mic) arms call-end detection.
        let cam_only = Signals {
            microphone_in_use: false,
            camera_in_use: true,
            active_mic_apps: Vec::new(),
            frontmost: Some(chrome.clone()),
        };
        watcher.observe_session(&cam_only, Some(2), true, true, start);

        // Camera still active (even while another app is frontmost) keeps call active.
        let cam_other_app = Signals {
            microphone_in_use: false,
            camera_in_use: true,
            active_mic_apps: Vec::new(),
            frontmost: Some(Frontmost {
                bundle_id: "com.example.editor".into(),
                name: "Fictional Editor".into(),
            }),
        };
        watcher.observe_session(
            &cam_other_app,
            Some(2),
            true,
            true,
            start + Duration::from_secs(30),
        );
        assert_eq!(watcher.call_end_prompt(), None);

        // Camera turns off while TalkQTE's own process holds the mic:
        // classify_mic_processes excludes TalkQTE, so non-TalkQTE mic is inactive.
        let self_pid = 7777;
        let classified = classify_mic_processes(
            &[ProcessAudioState {
                pid: Some(self_pid),
                bundle_id: Some("app.talkqte.desktop".into()),
                name: Some("TalkQTE".into()),
                running_input: true,
            }],
            self_pid,
        );
        assert_eq!(classified.other_mic_in_use, Some(false));
        let only_talkqte = Signals {
            microphone_in_use: false,
            camera_in_use: false,
            active_mic_apps: classified.active_mic_apps,
            frontmost: Some(chrome),
        };
        let t_off = start + Duration::from_secs(35);
        watcher.observe_session(&only_talkqte, Some(2), true, true, t_off);
        assert_eq!(watcher.call_end_prompt(), None);
        let ended =
            watcher.observe_session(&only_talkqte, Some(2), true, true, t_off + CALL_END_GRACE);
        assert!(ended.call_end_changed);
        assert!(watcher.call_end_prompt().is_some());
    }

    #[test]
    fn call_end_prompt_withdraws_on_resume_and_handles_answers_and_session_end() {
        let mut watcher = on();
        let start = Instant::now();
        let idle = Signals::default();
        let slack_call = Signals {
            microphone_in_use: true,
            camera_in_use: false,
            active_mic_apps: vec![Frontmost {
                bundle_id: "com.tinyspeck.slackmacgap".into(),
                name: "Slack".into(),
            }],
            frontmost: None,
        };

        watcher.observe_session(&slack_call, Some(3), true, true, start);
        let t_end = start + Duration::from_secs(5);
        watcher.observe_session(&idle, Some(3), true, true, t_end);
        assert!(
            watcher
                .observe_session(&idle, Some(3), true, true, t_end + CALL_END_GRACE)
                .call_end_changed
        );
        let first_id = watcher.call_end_prompt().unwrap().id;

        // If the call resumes while Call ended is visible, the prompt withdraws.
        let t_resume = t_end + CALL_END_GRACE + Duration::from_secs(2);
        let resumed = watcher.observe_session(&slack_call, Some(3), true, true, t_resume);
        assert!(resumed.call_end_changed);
        assert_eq!(watcher.call_end_prompt(), None);

        // Stale answer to the withdrawn prompt is ignored.
        assert_eq!(
            watcher.answer_call_end(first_id, CallEndAnswer::StopAndSave),
            CallEndOutcome::default()
        );

        // Call ends again -> surfaces a new prompt ID.
        let t_end2 = t_resume + Duration::from_secs(4);
        watcher.observe_session(&idle, Some(3), true, true, t_end2);
        watcher.observe_session(&idle, Some(3), true, true, t_end2 + CALL_END_GRACE);
        let second_id = watcher.call_end_prompt().unwrap().id;
        assert!(second_id > first_id);

        // Keep recording clears the prompt and stays quiet while still inactive
        // or across a brief (< PREVIEW_SETTLE) blip.
        assert_eq!(
            watcher.answer_call_end(second_id, CallEndAnswer::KeepRecording),
            CallEndOutcome {
                changed: true,
                stop_and_save: false,
            }
        );
        assert_eq!(watcher.call_end_prompt(), None);
        let t_keep = t_end2 + CALL_END_GRACE + Duration::from_secs(1);
        watcher.observe_session(&idle, Some(3), true, true, t_keep + CALL_END_GRACE * 2);
        assert_eq!(watcher.call_end_prompt(), None);
        // Sub-settle blip does not re-arm.
        watcher.observe_session(
            &slack_call,
            Some(3),
            true,
            true,
            t_keep + Duration::from_secs(40),
        );
        watcher.observe_session(&idle, Some(3), true, true, t_keep + Duration::from_secs(41));
        watcher.observe_session(
            &idle,
            Some(3),
            true,
            true,
            t_keep + Duration::from_secs(41) + CALL_END_GRACE,
        );
        assert_eq!(watcher.call_end_prompt(), None);

        // A real second call (>= PREVIEW_SETTLE) re-arms and prompts on end.
        let t_call2 = t_keep + Duration::from_secs(70);
        watcher.observe_session(&slack_call, Some(3), true, true, t_call2);
        watcher.observe_session(&slack_call, Some(3), true, true, t_call2 + PREVIEW_SETTLE);
        let t_end3 = t_call2 + Duration::from_secs(10);
        watcher.observe_session(&idle, Some(3), true, true, t_end3);
        watcher.observe_session(&idle, Some(3), true, true, t_end3 + CALL_END_GRACE);
        let third_id = watcher.call_end_prompt().unwrap().id;
        assert!(third_id > second_id);

        // Stop & save clears the prompt and requests stop_and_save.
        assert_eq!(
            watcher.answer_call_end(third_id, CallEndAnswer::StopAndSave),
            CallEndOutcome {
                changed: true,
                stop_and_save: true,
            }
        );
        assert_eq!(watcher.call_end_prompt(), None);

        // Ending the live session externally clears any visible call-end prompt.
        let t_s4 = t_end3 + Duration::from_secs(60);
        watcher.observe_session(&slack_call, Some(4), true, true, t_s4);
        watcher.observe_session(&idle, Some(4), true, true, t_s4 + Duration::from_secs(1));
        watcher.observe_session(
            &idle,
            Some(4),
            true,
            true,
            t_s4 + Duration::from_secs(1) + CALL_END_GRACE,
        );
        assert!(watcher.call_end_prompt().is_some());
        let stopped =
            watcher.observe_session(&idle, None, false, true, t_s4 + Duration::from_secs(30));
        assert!(stopped.call_end_changed);
        assert_eq!(watcher.call_end_prompt(), None);
    }

    #[test]
    fn own_camera_preview_with_known_browser_foreground_never_offers_auto_starts_or_spends_spell() {
        let mut watcher = Watcher::default();
        watcher.set_enabled(true);
        watcher.set_auto_start(true);
        let t0 = Instant::now();
        let browser_with_own_cam = Signals {
            microphone_in_use: false,
            active_mic_apps: Vec::new(),
            camera_in_use: true,
            frontmost: Some(Frontmost {
                bundle_id: "com.google.Chrome".into(),
                name: "Google Chrome".into(),
            }),
        };

        // While TalkQTE's own Settings camera preview is active with Chrome
        // frontmost, neither offer nor auto-start triggers.
        for offset in [0, 1, 2, 5] {
            let obs = watcher.observe_session_with_camera_preview(
                &browser_with_own_cam,
                None,
                false,
                true,
                true,
                t0 + Duration::from_secs(offset),
            );
            assert!(obs.auto_start.is_none());
            assert_eq!(watcher.prompt(), None);
        }

        // After Settings preview stops, a real browser call with active mic
        // still triggers normally (the preview did NOT spend the spell!).
        let real_call = Signals {
            microphone_in_use: true,
            active_mic_apps: vec![Frontmost {
                bundle_id: "com.google.Chrome".into(),
                name: "Google Chrome".into(),
            }],
            camera_in_use: true,
            frontmost: Some(Frontmost {
                bundle_id: "com.google.Chrome".into(),
                name: "Google Chrome".into(),
            }),
        };
        let t_call = t0 + Duration::from_secs(10);
        let first = watcher
            .observe_session_with_camera_preview(&real_call, None, false, false, true, t_call);
        assert!(first.auto_start.is_none());
        let settled = watcher.observe_session_with_camera_preview(
            &real_call,
            None,
            false,
            false,
            true,
            t_call + PREVIEW_SETTLE,
        );
        assert!(settled.auto_start.is_some());
    }

    #[test]
    fn own_camera_preview_with_concurrent_external_mic_never_auto_starts_or_triggers_false_call_end(
    ) {
        let mut watcher = Watcher::default();
        watcher.set_enabled(true);
        watcher.set_auto_start(true);
        let t0 = Instant::now();
        let zoom_call = Signals {
            microphone_in_use: true,
            active_mic_apps: vec![Frontmost {
                bundle_id: "us.zoom.xos".into(),
                name: "Zoom".into(),
            }],
            camera_in_use: true,
            frontmost: Some(Frontmost {
                bundle_id: "us.zoom.xos".into(),
                name: "Zoom".into(),
            }),
        };

        // Pre-call: even with concurrent external mic active, TalkQTE's own
        // camera preview suppresses auto-start and offer cards.
        for offset in [0, 2, 5] {
            let obs = watcher.observe_session_with_camera_preview(
                &zoom_call,
                None,
                false,
                true,
                true,
                t0 + Duration::from_secs(offset),
            );
            assert!(obs.auto_start.is_none());
            assert_eq!(watcher.prompt(), None);
        }

        // During an existing live session with camera-only external activity,
        // `live_tracker` still receives unmodified `signals.camera_in_use` so
        // no false call-ended prompt fires.
        let zoom_cam_only = Signals {
            microphone_in_use: false,
            active_mic_apps: Vec::new(),
            camera_in_use: true,
            frontmost: Some(Frontmost {
                bundle_id: "us.zoom.xos".into(),
                name: "Zoom".into(),
            }),
        };
        let t_live = t0 + Duration::from_secs(20);
        watcher.observe_session_with_camera_preview(&zoom_call, Some(1), true, false, true, t_live);
        watcher.observe_session_with_camera_preview(
            &zoom_call,
            Some(1),
            true,
            false,
            true,
            t_live + PREVIEW_SETTLE,
        );
        // Even if `own_camera_preview` were transiently true during teardown,
        // `live_tracker` does NOT mask `camera_in_use` into a false call-end.
        watcher.observe_session_with_camera_preview(
            &zoom_cam_only,
            Some(1),
            true,
            true,
            true,
            t_live + Duration::from_secs(5),
        );
        watcher.observe_session_with_camera_preview(
            &zoom_cam_only,
            Some(1),
            true,
            true,
            true,
            t_live + Duration::from_secs(5) + CALL_END_GRACE + Duration::from_secs(1),
        );
        assert_eq!(watcher.call_end_prompt(), None);
    }

    // ---- the call-end backstop: scripted fictional device and speech timelines ----

    fn granola_and_meet() -> Signals {
        // A call in a browser, with a second note-taker still holding the
        // microphone after the call: the detector never sees the end.
        Signals {
            microphone_in_use: true,
            camera_in_use: false,
            active_mic_apps: vec![
                Frontmost {
                    bundle_id: "com.google.Chrome".into(),
                    name: "Google Chrome".into(),
                },
                Frontmost {
                    bundle_id: "com.granola.app".into(),
                    name: "Granola".into(),
                },
            ],
            frontmost: None,
        }
    }

    fn slack_call() -> Signals {
        Signals {
            microphone_in_use: true,
            camera_in_use: false,
            active_mic_apps: vec![Frontmost {
                bundle_id: "com.tinyspeck.slackmacgap".into(),
                name: "Slack".into(),
            }],
            frontmost: None,
        }
    }

    const MIN: Duration = Duration::from_secs(60);

    #[test]
    fn missed_end_a_device_held_after_the_call_still_prompts_after_ten_quiet_minutes_and_saves_five_later(
    ) {
        let mut watcher = on();
        let start = Instant::now();
        let held = granola_and_meet();
        watcher.observe_session(&held, Some(5), true, true, start);
        assert_eq!(
            watcher.observe_speech(5, 0, start),
            SpeechObservation::default()
        );
        // Lines arrive for twenty minutes, then the call ends but the
        // devices stay held, so the detector never fires.
        let mut lines = 0;
        for minute in 1..=20 {
            lines += 3;
            let at = start + MIN * minute;
            watcher.observe_session(&held, Some(5), true, true, at);
            assert!(!watcher.observe_speech(5, lines, at).auto_save);
        }
        let last_speech = start + MIN * 20;
        let before = last_speech + NO_SPEECH_PROMPT - Duration::from_secs(1);
        watcher.observe_session(&held, Some(5), true, true, before);
        assert_eq!(
            watcher.observe_speech(5, lines, before),
            SpeechObservation::default()
        );
        assert_eq!(watcher.call_end_prompt(), None);
        let prompted = last_speech + NO_SPEECH_PROMPT;
        assert!(watcher.observe_speech(5, lines, prompted).changed);
        let prompt = watcher.call_end_prompt().cloned().unwrap();
        assert_eq!(prompt.reason, CallEndReason::NoSpeech);
        assert_eq!(prompt.auto_save_minutes, 5);
        // Still held, still quiet: no save until the prompt has waited.
        let early = prompted + AUTO_SAVE_AFTER_PROMPT - Duration::from_secs(1);
        watcher.observe_session(&held, Some(5), true, true, early);
        assert!(!watcher.observe_speech(5, lines, early).auto_save);
        assert!(
            watcher.call_end_prompt().is_some(),
            "the held device does not withdraw it"
        );
        let saved = watcher.observe_speech(5, lines, prompted + AUTO_SAVE_AFTER_PROMPT);
        assert_eq!(
            saved,
            SpeechObservation {
                changed: true,
                auto_save: true,
                auto_save_reason: Some(CallEndReason::NoSpeech),
            }
        );
        assert_eq!(watcher.call_end_prompt(), None);
    }

    #[test]
    fn missed_end_on_mute_in_an_empty_room_or_with_no_detection_the_backstop_alone_decides() {
        // No signals at all (an app the detector does not know, or the
        // detector unsupported): only the quiet counts.
        let mut watcher = on();
        let start = Instant::now();
        watcher.observe_speech(6, 0, start);
        watcher.observe_speech(6, 4, start + MIN);
        let t = start + MIN + NO_SPEECH_PROMPT;
        assert!(watcher.observe_speech(6, 4, t).changed);
        let saved = watcher.observe_speech(6, 4, t + AUTO_SAVE_AFTER_PROMPT);
        assert_eq!(
            saved,
            SpeechObservation {
                changed: true,
                auto_save: true,
                auto_save_reason: Some(CallEndReason::NoSpeech),
            }
        );
    }

    #[test]
    fn call_ended_is_not_withdrawn_by_trailing_speech_and_auto_saves_after_45s() {
        assert_eq!(CALL_END_GRACE, Duration::from_secs(12));
        assert_eq!(CALL_END_AUTO_SAVE, Duration::from_secs(45));
        let mut watcher = on();
        let start = Instant::now();
        let idle = Signals::default();
        watcher.observe_session(&slack_call(), Some(7), true, true, start);
        watcher.observe_speech(7, 0, start);
        // After hanging up, both camera and non-TalkQTE mic stay inactive.
        let release = start + MIN;
        watcher.observe_session(&idle, Some(7), true, true, release);
        watcher.observe_session(
            &idle,
            Some(7),
            true,
            true,
            release + CALL_END_GRACE - Duration::from_secs(1),
        );
        assert_eq!(watcher.call_end_prompt(), None);
        let prompted = release + CALL_END_GRACE;
        watcher.observe_session(&idle, Some(7), true, true, prompted);
        let prompt = watcher.call_end_prompt().cloned().unwrap();
        assert_eq!(prompt.reason, CallEndReason::CallEnded);
        assert_eq!(prompt.auto_save_minutes, 1);
        // Trailing mic flush or ambient room noise must NOT withdraw Call ended.
        let flush = prompted + Duration::from_secs(2);
        assert_eq!(
            watcher.observe_speech(7, 1, flush),
            SpeechObservation::default()
        );
        assert_eq!(watcher.call_end_prompt().unwrap().id, prompt.id);
        // Still does not auto-save before CALL_END_AUTO_SAVE (45s).
        let almost = prompted + CALL_END_AUTO_SAVE - Duration::from_secs(1);
        assert_eq!(
            watcher.observe_speech(7, 2, almost),
            SpeechObservation::default()
        );
        assert!(watcher.call_end_prompt().is_some());
        // At CALL_END_AUTO_SAVE, it auto-saves even if ambient speech arrives.
        let saved = watcher.observe_speech(7, 3, prompted + CALL_END_AUTO_SAVE);
        assert_eq!(
            saved,
            SpeechObservation {
                changed: true,
                auto_save: true,
                auto_save_reason: Some(CallEndReason::CallEnded),
            }
        );
        assert_eq!(watcher.call_end_prompt(), None);
        // A stale answer after auto-save is ignored.
        assert_eq!(
            watcher.answer_call_end(prompt.id, CallEndAnswer::StopAndSave),
            CallEndOutcome::default()
        );
    }

    #[test]
    fn false_end_switching_calls_withdraws_the_prompt_when_the_next_call_takes_the_microphone() {
        let mut watcher = on();
        let start = Instant::now();
        let idle = Signals::default();
        watcher.observe_session(&slack_call(), Some(8), true, true, start);
        watcher.observe_speech(8, 0, start);
        let end = start + MIN;
        watcher.observe_session(&idle, Some(8), true, true, end);
        watcher.observe_session(&idle, Some(8), true, true, end + CALL_END_GRACE);
        assert!(watcher.call_end_prompt().is_some());
        let next_call = Signals {
            active_mic_apps: vec![Frontmost {
                bundle_id: "us.zoom.xos".into(),
                name: "zoom.us".into(),
            }],
            ..slack_call()
        };
        let joined = end + CALL_END_GRACE + Duration::from_secs(5);
        assert!(
            watcher
                .observe_session(&next_call, Some(8), true, true, joined)
                .call_end_changed
        );
        assert_eq!(watcher.call_end_prompt(), None);
        // Calling observe_speech after call media resumes does not auto-save.
        assert_eq!(
            watcher.observe_speech(8, 1, joined + CALL_END_AUTO_SAVE),
            SpeechObservation::default()
        );
    }

    #[test]
    fn keep_recording_withdraws_call_ended_and_prevents_45s_auto_save() {
        let mut watcher = on();
        let start = Instant::now();
        let idle = Signals::default();
        watcher.observe_session(&slack_call(), Some(9), true, true, start);
        watcher.observe_speech(9, 0, start);
        let last_line = start + MIN * 30;
        watcher.observe_speech(9, 40, last_line);
        let hangup = last_line + Duration::from_secs(5);
        watcher.observe_session(&idle, Some(9), true, true, hangup);
        let shown = hangup + CALL_END_GRACE;
        watcher.observe_session(&idle, Some(9), true, true, shown);
        assert!(!watcher.observe_speech(9, 40, shown).auto_save);
        let prompt = watcher.call_end_prompt().cloned().unwrap();
        assert_eq!(prompt.reason, CallEndReason::CallEnded);
        assert_eq!(prompt.auto_save_minutes, 1);
        // Pressing Keep recording dismisses Call ended cleanly without saving at 45s.
        assert_eq!(
            watcher.answer_call_end(prompt.id, CallEndAnswer::KeepRecording),
            CallEndOutcome {
                changed: true,
                stop_and_save: false,
            }
        );
        assert_eq!(watcher.call_end_prompt(), None);
        assert_eq!(
            watcher.observe_speech(9, 40, shown + CALL_END_AUTO_SAVE),
            SpeechObservation::default()
        );
        assert_eq!(watcher.call_end_prompt(), None);
        // Only after a fresh known call settles does Call ended re-arm.
        let fresh_call = shown + Duration::from_secs(60);
        watcher.observe_session(&slack_call(), Some(9), true, true, fresh_call);
        watcher.observe_session(
            &slack_call(),
            Some(9),
            true,
            true,
            fresh_call + PREVIEW_SETTLE,
        );
        let end2 = fresh_call + Duration::from_secs(5);
        watcher.observe_session(&idle, Some(9), true, true, end2);
        watcher.observe_session(&idle, Some(9), true, true, end2 + CALL_END_GRACE);
        assert_eq!(
            watcher.call_end_prompt().unwrap().reason,
            CallEndReason::CallEnded
        );
        let saved = watcher.observe_speech(9, 40, end2 + CALL_END_GRACE + CALL_END_AUTO_SAVE);
        assert_eq!(
            saved,
            SpeechObservation {
                changed: true,
                auto_save: true,
                auto_save_reason: Some(CallEndReason::CallEnded),
            }
        );
    }

    #[test]
    fn keep_recording_is_one_press_and_restarts_the_quiet_count() {
        let mut watcher = on();
        let start = Instant::now();
        watcher.observe_speech(10, 0, start);
        let t = start + NO_SPEECH_PROMPT;
        watcher.observe_speech(10, 0, t);
        let prompt = watcher.call_end_prompt().cloned().unwrap();
        assert_eq!(
            watcher.answer_call_end(prompt.id, CallEndAnswer::KeepRecording),
            CallEndOutcome {
                changed: true,
                stop_and_save: false
            }
        );
        let after = t + Duration::from_secs(1);
        assert_eq!(
            watcher.observe_speech(10, 0, after),
            SpeechObservation::default()
        );
        // Not again, and no save, until another full quiet stretch.
        let later = after + NO_SPEECH_PROMPT - Duration::from_secs(1);
        assert_eq!(
            watcher.observe_speech(10, 0, later),
            SpeechObservation::default()
        );
        assert!(
            watcher
                .observe_speech(10, 0, after + NO_SPEECH_PROMPT)
                .changed
        );
        assert_eq!(
            watcher.call_end_prompt().unwrap().reason,
            CallEndReason::NoSpeech
        );
    }

    #[test]
    fn a_no_speech_prompt_is_not_withdrawn_by_devices_only_by_speech_and_a_new_session_starts_clean(
    ) {
        let mut watcher = on();
        let start = Instant::now();
        watcher.observe_session(&slack_call(), Some(11), true, true, start);
        watcher.observe_speech(11, 0, start);
        let t = start + NO_SPEECH_PROMPT;
        watcher.observe_session(&slack_call(), Some(11), true, true, t);
        watcher.observe_speech(11, 0, t);
        assert!(watcher.call_end_prompt().is_some());
        watcher.observe_session(&slack_call(), Some(11), true, true, t + MIN);
        assert!(watcher.call_end_prompt().is_some());
        assert!(watcher.observe_speech(11, 1, t + MIN * 2).changed);
        assert_eq!(watcher.call_end_prompt(), None);
        // A new session never inherits the old quiet count.
        let next = t + MIN * 3;
        watcher.observe_speech(12, 0, next);
        assert_eq!(
            watcher.observe_speech(12, 0, next + NO_SPEECH_PROMPT - Duration::from_secs(1)),
            SpeechObservation::default()
        );
    }

    #[test]
    fn auto_start_ignores_arbitrary_mic_holders_and_respects_unavailable_and_busy_even_when_held() {
        let start = Instant::now();

        // Arbitrary non-call apps holding the mic (recorder, DAW, VM) never auto-start,
        // whether frontmost themselves or while a known meeting app is frontmost.
        for (bundle_id, name) in [
            ("com.example.fictional-recorder", "Fictional Recorder"),
            ("com.example.fictional-daw", "Fictional DAW"),
            ("com.parallels.vm", "Parallels VM"),
        ] {
            let mut watcher = Watcher::default();
            watcher.restore(false, true, &[]);
            let arbitrary = Frontmost {
                bundle_id: bundle_id.into(),
                name: name.into(),
            };
            let own_front = holding(Some(arbitrary.clone()));
            for tenth in 0..=40 {
                let obs = watcher.observe_with(
                    &own_front,
                    false,
                    true,
                    start + Duration::from_millis(tenth * 100),
                );
                assert!(obs.auto_start.is_none(), "{bundle_id} auto-started");
            }

            let mut watcher_with_zoom_front = Watcher::default();
            watcher_with_zoom_front.restore(false, true, &[]);
            let zoom_front_arbitrary_mic = Signals {
                microphone_in_use: true,
                camera_in_use: false,
                active_mic_apps: vec![arbitrary],
                frontmost: zoom(),
            };
            for tenth in 0..=40 {
                let obs = watcher_with_zoom_front.observe_with(
                    &zoom_front_arbitrary_mic,
                    false,
                    true,
                    start + Duration::from_millis(tenth * 100),
                );
                assert!(
                    obs.auto_start.is_none(),
                    "{bundle_id} behind Zoom auto-started"
                );
            }
        }

        // Known call app ACTUALLY holding the mic still skips when unavailable or busy.
        let mut unavailable = Watcher::default();
        unavailable.restore(false, true, &[]);
        unavailable.observe_with(&holding(zoom()), false, false, start);
        assert!(unavailable
            .observe_with(&holding(zoom()), false, false, start + PREVIEW_SETTLE)
            .auto_start
            .is_none());

        let mut busy_watcher = Watcher::default();
        busy_watcher.restore(false, true, &[]);
        busy_watcher.observe_with(&holding(zoom()), true, true, start);
        assert!(busy_watcher
            .observe_with(&holding(zoom()), true, true, start + PREVIEW_SETTLE)
            .auto_start
            .is_none());
        // Spell was marked spent while busy, so dropping busy mid-spell does not auto-start.
        assert!(busy_watcher
            .observe_with(&holding(zoom()), false, true, start + PREVIEW_SETTLE * 2)
            .auto_start
            .is_none());
    }

    #[test]
    fn not_for_exclusion_from_answer_blocks_auto_start_and_helper_subprocesses_until_cleared() {
        let mut watcher = Watcher::default();
        watcher.restore(true, false, &[]);
        let start = Instant::now();
        let chrome = Frontmost {
            bundle_id: "com.google.Chrome".into(),
            name: "Google Chrome".into(),
        };
        let chrome_helper = Signals {
            microphone_in_use: true,
            camera_in_use: false,
            active_mic_apps: vec![Frontmost {
                bundle_id: "com.google.Chrome.helper.renderer".into(),
                name: "Google Chrome Helper".into(),
            }],
            frontmost: Some(chrome.clone()),
        };

        // Offer for Chrome -> user chooses "Not for this app".
        watcher.observe_with(&holding(Some(chrome.clone())), false, true, start);
        watcher.observe_with(
            &holding(Some(chrome.clone())),
            false,
            true,
            start + PREVIEW_SETTLE,
        );
        let offer_id = watcher.prompt().unwrap().id;
        assert_eq!(
            watcher.answer(offer_id, Answer::NotForThisApp, start + PREVIEW_SETTLE),
            None
        );
        assert_eq!(watcher.not_for_ids(), ["com.google.Chrome"]);

        // Enable auto-start: excluded Chrome (and its helper subprocess) never auto-starts.
        watcher.set_auto_start(true);
        let t1 = start + Duration::from_secs(10);
        watcher.observe_with(&Signals::default(), false, true, t1);
        watcher.observe_with(&chrome_helper, false, true, t1 + Duration::from_secs(1));
        assert!(watcher
            .observe_with(
                &chrome_helper,
                false,
                true,
                t1 + Duration::from_secs(1) + PREVIEW_SETTLE
            )
            .auto_start
            .is_none());
        assert_eq!(watcher.prompt(), None);

        // Non-excluded Zoom holding the mic still auto-starts cleanly.
        let t2 = t1 + Duration::from_secs(10);
        watcher.observe_with(&Signals::default(), false, true, t2);
        watcher.observe_with(&holding(zoom()), false, true, t2 + Duration::from_secs(1));
        let started = watcher
            .observe_with(
                &holding(zoom()),
                false,
                true,
                t2 + Duration::from_secs(1) + PREVIEW_SETTLE,
            )
            .auto_start
            .expect("non-excluded Zoom auto-starts");
        assert_eq!(started.bundle_id, "us.zoom.xos");

        // Clearing not_for allows Chrome helper to auto-start again in a fresh spell.
        watcher.clear_not_for();
        assert!(watcher.not_for_ids().is_empty());
        let t3 = t2 + Duration::from_secs(10);
        watcher.observe_with(&Signals::default(), false, true, t3);
        watcher.observe_with(&chrome_helper, false, true, t3 + Duration::from_secs(1));
        let started_chrome = watcher
            .observe_with(
                &chrome_helper,
                false,
                true,
                t3 + Duration::from_secs(1) + PREVIEW_SETTLE,
            )
            .auto_start
            .expect("cleared Chrome auto-starts");
        assert_eq!(started_chrome.bundle_id, "com.google.Chrome");
    }

    #[test]
    fn duplicate_and_stale_detection_events_and_session_switches_are_ignored_cleanly() {
        let mut watcher = Watcher::default();
        watcher.restore(true, true, &[]);
        let start = Instant::now();
        let idle = Signals::default();

        // Duplicate polls at the same timestamp do not double-trigger auto_start.
        assert!(watcher
            .observe_with(&holding(zoom()), false, true, start)
            .auto_start
            .is_none());
        let settled_at = start + PREVIEW_SETTLE;
        let first = watcher.observe_with(&holding(zoom()), false, true, settled_at);
        assert!(first.auto_start.is_some());
        let dup_same_ts = watcher.observe_with(&holding(zoom()), false, true, settled_at);
        assert!(dup_same_ts.auto_start.is_none());
        assert!(!dup_same_ts.prompt_changed);
        // Out-of-order earlier timestamp is also a no-op.
        let earlier = watcher.observe_with(&holding(zoom()), false, true, start);
        assert!(earlier.auto_start.is_none());
        assert!(!earlier.prompt_changed);

        // Live session 20 sees a call end -> prompt shown.
        watcher.observe_session(&slack_call(), Some(20), true, true, settled_at);
        watcher.observe_speech(20, 3, settled_at);
        let t_end = settled_at + Duration::from_secs(5);
        watcher.observe_session(&idle, Some(20), true, true, t_end);
        let shown = watcher.observe_session(&idle, Some(20), true, true, t_end + CALL_END_GRACE);
        assert!(shown.call_end_changed);
        let stale_prompt_id = watcher.call_end_prompt().unwrap().id;

        // Duplicate idle polls at same timestamp emit no duplicate change.
        assert!(
            !watcher
                .observe_session(&idle, Some(20), true, true, t_end + CALL_END_GRACE)
                .call_end_changed
        );

        // Switching directly to session 21 clears session 20's prompt and rejects its stale ID.
        let t_new = t_end + CALL_END_GRACE + Duration::from_secs(2);
        let switched = watcher.observe_session(&idle, Some(21), true, true, t_new);
        assert!(switched.call_end_changed);
        assert_eq!(watcher.call_end_prompt(), None);
        assert_eq!(
            watcher.answer_call_end(stale_prompt_id, CallEndAnswer::StopAndSave),
            CallEndOutcome::default()
        );

        // Duplicate StopAndSave on an active prompt triggers stop_and_save at most once.
        watcher.observe_session(
            &slack_call(),
            Some(21),
            true,
            true,
            t_new + Duration::from_secs(1),
        );
        watcher.observe_session(&idle, Some(21), true, true, t_new + Duration::from_secs(2));
        watcher.observe_session(
            &idle,
            Some(21),
            true,
            true,
            t_new + Duration::from_secs(2) + CALL_END_GRACE,
        );
        let active_id = watcher.call_end_prompt().unwrap().id;
        assert_eq!(
            watcher.answer_call_end(active_id, CallEndAnswer::StopAndSave),
            CallEndOutcome {
                changed: true,
                stop_and_save: true,
            }
        );
        assert_eq!(
            watcher.answer_call_end(active_id, CallEndAnswer::StopAndSave),
            CallEndOutcome::default()
        );
    }
}
