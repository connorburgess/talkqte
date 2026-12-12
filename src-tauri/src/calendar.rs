//! Opt-in local calendar awareness for pre-call prompts.
//!
//! Off by default (`settings.json` `calendarPrompts: false`). When turned on by
//! the user on macOS (and never during lab runs), TalkQTE reads only upcoming
//! events in a tight window (starting within the next 5 minutes or currently in
//! progress within the first 10 minutes) through Apple EventKit, extracting
//! only the event identifier/start time for deduplication, a sanitized title,
//! start/end timestamps, and whether URL/location/notes contain a known meeting
//! link. Attendee lists, organizers, descriptions, and unrelated calendar entries
//! are never retained. Notes are inspected transiently only for meeting-link
//! detection; attendees and organizers are never accessed. Everything stays local.

use serde::Serialize;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// How often the macOS calendar thread polls EventKit while enabled.
pub const POLL_INTERVAL: Duration = Duration::from_secs(15);
/// Events starting up to this many seconds from now are queried.
pub const UPCOMING_WINDOW_SECS: i64 = 5 * 60;
/// Events already in progress up to this many seconds after start are queried.
pub const IN_PROGRESS_WINDOW_SECS: i64 = 10 * 60;
/// Surface the pre-call prompt ~2 minutes before start (<= 149s rounds to "2 min").
pub const PROMPT_LEAD_SECS: i64 = 149;
/// Maximum characters retained in a prompt or pre-filled meeting title.
pub const MAX_TITLE_CHARS: usize = 120;
/// Maximum number of deduplication keys kept in memory.
const MAX_SEEN_EVENTS: usize = 200;
/// Prune deduplication keys older than 2 hours.
const SEEN_RETENTION_SECS: i64 = 2 * 60 * 60;

/// Known video/audio meeting link hosts and markers.
const MEETING_DOMAINS: &[&str] = &[
    "meet.google.com",
    "zoom.us",
    "teams.microsoft.com",
    "teams.live.com",
    "webex.com",
    "whereby.com",
    "around.co",
    "tuple.app",
    "chime.aws",
    "meet.jit.si",
    "discord.gg",
];

/// Returns the current Unix timestamp in seconds.
pub fn now_epoch_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

fn is_domain_prefix_boundary(ch: char) -> bool {
    ch.is_whitespace()
        || matches!(
            ch,
            '/' | '.' | '@' | ':' | '(' | '<' | '"' | '\'' | ',' | '=' | '['
        )
}

fn is_domain_suffix_boundary(rest: &str) -> bool {
    let mut chars = rest.chars();
    let Some(next) = chars.next() else {
        return true;
    };
    if next.is_whitespace()
        || matches!(
            next,
            '/' | '?' | '#' | ':' | ')' | '>' | '"' | '\'' | ',' | ']'
        )
    {
        return true;
    }
    // Allow trailing sentence punctuation like "zoom.us." only if not followed
    // by another hostname label (so "zoom.us.evil.com" does not match).
    if next == '.' {
        return !chars
            .next()
            .is_some_and(|after| after.is_ascii_alphanumeric());
    }
    false
}

fn contains_domain(lower: &str, domain: &str) -> bool {
    let mut start = 0;
    while let Some(offset) = lower[start..].find(domain) {
        let idx = start + offset;
        let end = idx + domain.len();
        let before_ok = lower[..idx]
            .chars()
            .next_back()
            .is_none_or(is_domain_prefix_boundary);
        let after_ok = is_domain_suffix_boundary(&lower[end..]);
        if before_ok && after_ok {
            return true;
        }
        start = idx + 1;
    }
    false
}

fn contains_word(lower: &str, word: &str) -> bool {
    let mut start = 0;
    while let Some(offset) = lower[start..].find(word) {
        let idx = start + offset;
        let end = idx + word.len();
        let before_ok = lower[..idx]
            .chars()
            .next_back()
            .is_none_or(|ch| !ch.is_ascii_alphanumeric());
        let after_ok = lower[end..]
            .chars()
            .next()
            .is_none_or(|ch| !ch.is_ascii_alphanumeric());
        if before_ok && after_ok {
            return true;
        }
        start = idx + 1;
    }
    false
}

/// Checks whether a single text field contains a known meeting link or huddle marker.
pub fn has_meeting_link(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    MEETING_DOMAINS
        .iter()
        .any(|domain| contains_domain(&lower, domain))
        || contains_word(&lower, "huddle")
}

/// Checks URL, location, and notes fields for a known meeting link.
/// Raw field contents are discarded immediately after this check.
pub fn event_has_meeting_link(
    url: Option<&str>,
    location: Option<&str>,
    notes: Option<&str>,
) -> bool {
    [url, location, notes]
        .into_iter()
        .flatten()
        .any(has_meeting_link)
}

/// Strips control/bidi-override characters, normalizes whitespace, and bounds length.
pub fn sanitize_title(raw: &str) -> String {
    let filtered: String = raw
        .chars()
        .filter(|c| {
            (!c.is_control() || c.is_whitespace())
                && !matches!(
                    c,
                    '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{200E}' | '\u{200F}' | '\u{061C}'
                )
        })
        .collect();
    let normalized = filtered.split_whitespace().collect::<Vec<_>>().join(" ");
    let count = normalized.chars().count();
    if count <= MAX_TITLE_CHARS {
        return normalized;
    }
    let mut truncated: String = normalized
        .chars()
        .take(MAX_TITLE_CHARS.saturating_sub(1))
        .collect();
    truncated = truncated.trim_end().to_string();
    truncated.push('…');
    truncated
}

/// Permission status exposed to Settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PermissionStatus {
    Off,
    Connected,
    Denied,
    Unavailable,
}

/// The status TalkQTE acts on, from EventKit's raw `EKAuthorizationStatus`
/// and the last explicit request. EventKit's class-level
/// `authorizationStatusForEntityType:` can keep an old value while TalkQTE is
/// running after the person changes TalkQTE's switch in System Settings →
/// Privacy & Security → Calendars (seen on the owner's Mac on 1 December 2026:
/// access on, status still "not determined" until TalkQTE was restarted). A
/// request asks the system directly, and once the person has decided it
/// answers without a prompt. So while the raw status still reads what it read
/// when that request ran, the request's answer wins; once the raw status
/// changes, it is current again. Returns the status and whether the request's
/// answer is still in force. `None` as the answer means no answer arrived.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn effective_status(
    raw: isize,
    last_request: Option<(Option<bool>, isize)>,
) -> (PermissionStatus, bool) {
    match last_request {
        Some((Some(granted), at)) if at == raw => (
            if granted {
                PermissionStatus::Connected
            } else {
                PermissionStatus::Denied
            },
            true,
        ),
        _ => (
            match raw {
                0 => PermissionStatus::Off,       // NotDetermined
                3 => PermissionStatus::Connected, // FullAccess / Authorized
                _ => PermissionStatus::Denied,    // Restricted, Denied, WriteOnly
            },
            false,
        ),
    }
}

/// Minimal metadata extracted from one calendar event in the tight window.
/// Contains no raw URLs, notes, locations, attendees, or calendar identifiers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalendarEvent {
    pub id: String,
    pub title: String,
    pub start_epoch_s: i64,
    pub end_epoch_s: i64,
    pub has_meeting_link: bool,
    pub is_all_day: bool,
}

/// Provider-independent calendar source. Production macOS uses EventKit;
/// unit tests use a scripted fake; lab runs and other OSes use `UnavailableSource`.
pub trait CalendarSource: Send + Sync {
    fn authorization_status(&self) -> PermissionStatus;
    /// Explicitly re-checks OS authorization without blocking on an active read.
    /// Clears any idle cached handle first, or defers handle disposal until an
    /// in-flight read releases it, so already-granted, newly-granted, or
    /// revoked permissions are seen without restarting the app.
    fn refresh_authorization_status(&self) -> PermissionStatus {
        self.authorization_status()
    }
    /// Worker-only post-read authorization verification. Drops any live cached
    /// handle before querying OS status so revocation during enumeration cannot
    /// hide behind a cached connection.
    fn verify_authorization_after_read(&self) -> PermissionStatus {
        self.refresh_authorization_status()
    }
    fn request_access(&self) -> PermissionStatus;
    /// Separate wider agenda query. Existing prompt fakes remain unavailable.
    fn agenda(
        &self,
        _ticket: &crate::calendar_agenda::Ticket,
    ) -> Result<crate::calendar_agenda::Batch, crate::calendar_agenda::ReadError> {
        Err(crate::calendar_agenda::ReadError::Unavailable)
    }
    fn agenda_change_version(&self) -> u64 {
        0
    }
    fn upcoming_events(
        &self,
        window_start_epoch_s: i64,
        window_end_epoch_s: i64,
    ) -> Vec<CalendarEvent>;
}

/// No calendar integration (non-macOS platforms and lab runs).
pub struct UnavailableSource;

impl CalendarSource for UnavailableSource {
    fn authorization_status(&self) -> PermissionStatus {
        PermissionStatus::Unavailable
    }
    fn request_access(&self) -> PermissionStatus {
        PermissionStatus::Unavailable
    }
    fn upcoming_events(&self, _: i64, _: i64) -> Vec<CalendarEvent> {
        Vec::new()
    }
}

/// Pre-call prompt sent to the floating companion window.
/// Narrow by design: only prompt ID, bounded title, and rounded minutes until start.
/// Never carries raw calendar event IDs, links, notes, locations, or attendees.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Prompt {
    pub id: u64,
    pub title: String,
    pub minutes_until_start: i64,
}

/// An answer from the companion's pre-call prompt.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Answer {
    Start,
    Dismiss,
}

/// Calendar settings payload for the Settings UI.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub enabled: bool,
    pub status: PermissionStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct EventKey {
    id: String,
    start_epoch_s: i64,
}

#[derive(Clone, Debug)]
struct ActivePrompt {
    prompt: Prompt,
    key: EventKey,
    /// The event's start and end, kept only when it was the one candidate
    /// in the window: with two, the wrong meeting's end would be worse than
    /// none. Read by the agenda time check; never stored or sent.
    window: Option<(i64, i64)>,
}

fn minutes_until_start(delta_secs: i64) -> i64 {
    if delta_secs >= 0 {
        (delta_secs + 30) / 60
    } else {
        -((-delta_secs + 30) / 60)
    }
}

fn in_prompt_window(start_epoch_s: i64, end_epoch_s: i64, now_epoch_s: i64) -> bool {
    if end_epoch_s <= start_epoch_s || end_epoch_s <= now_epoch_s {
        return false;
    }
    let delta = start_epoch_s - now_epoch_s;
    (-IN_PROGRESS_WINDOW_SECS..=PROMPT_LEAD_SECS).contains(&delta)
}

#[derive(Default)]
pub struct Watcher {
    enabled: bool,
    active: Option<ActivePrompt>,
    seen: Vec<EventKey>,
    next_id: u64,
    settings_revision: u64,
}

impl Watcher {
    pub fn enabled(&self) -> bool {
        self.enabled
    }

    /// Reserves the latest setting intent before any asynchronous native work.
    pub fn begin_settings_change(&mut self) -> u64 {
        self.settings_revision = self.settings_revision.wrapping_add(1);
        self.settings_revision
    }

    pub fn settings_change_is_current(&self, revision: u64) -> bool {
        revision == self.settings_revision
    }

    /// A superseded permission/query result must neither enable nor be persisted.
    pub fn finish_settings_change(&mut self, revision: u64, enabled: bool) -> Option<bool> {
        self.settings_change_is_current(revision)
            .then(|| self.set_enabled(enabled))
    }

    /// Enables or disables calendar prompts. Disabling immediately clears any active prompt.
    pub fn set_enabled(&mut self, enabled: bool) -> bool {
        self.begin_settings_change();
        let changed = self.enabled != enabled;
        self.enabled = enabled;
        if !enabled {
            return self.clear_active() || changed;
        }
        changed
    }

    pub fn prompt(&self) -> Option<&Prompt> {
        self.active.as_ref().map(|active| &active.prompt)
    }

    pub fn clear_active(&mut self) -> bool {
        self.active.take().is_some()
    }

    /// Consumes and returns the currently active prompt's title if a live session
    /// is starting directly from the notebook while the prompt is displayed.
    pub fn take_active_title(&mut self) -> Option<String> {
        self.active.take().map(|active| active.prompt.title)
    }

    /// The scheduled start and end of the prompt `id` (any prompt when
    /// None), if it is showing and was the only candidate event.
    pub fn active_window(&self, id: Option<u64>) -> Option<(i64, i64)> {
        self.active
            .as_ref()
            .filter(|active| id.is_none_or(|id| active.prompt.id == id))
            .and_then(|active| active.window)
    }

    /// Observes the latest events from `CalendarSource` in the tight window.
    /// Returns `true` when the displayed prompt changed.
    pub fn observe(&mut self, events: &[CalendarEvent], busy: bool, now_epoch_s: i64) -> bool {
        if !self.enabled || busy {
            return self.clear_active();
        }
        self.seen
            .retain(|key| key.start_epoch_s >= now_epoch_s - SEEN_RETENTION_SECS);

        if let Some(active) = &mut self.active {
            if let Some(matched) = events.iter().find(|event| {
                event.id == active.key.id
                    && event.start_epoch_s == active.key.start_epoch_s
                    && !event.is_all_day
                    && event.has_meeting_link
                    && in_prompt_window(event.start_epoch_s, event.end_epoch_s, now_epoch_s)
            }) {
                let title = sanitize_title(&matched.title);
                if title.is_empty() {
                    return self.clear_active();
                }
                let mins = minutes_until_start(matched.start_epoch_s - now_epoch_s);
                let changed =
                    active.prompt.minutes_until_start != mins || active.prompt.title != title;
                active.prompt.minutes_until_start = mins;
                active.prompt.title = title;
                if let Some(window) = &mut active.window {
                    window.1 = matched.end_epoch_s;
                }
                return changed;
            }
            return self.clear_active();
        }

        let mut candidates: Vec<(&CalendarEvent, String)> = events
            .iter()
            .filter(|event| {
                !event.is_all_day
                    && event.has_meeting_link
                    && in_prompt_window(event.start_epoch_s, event.end_epoch_s, now_epoch_s)
                    && !self.seen.iter().any(|seen| {
                        seen.id == event.id && seen.start_epoch_s == event.start_epoch_s
                    })
            })
            .filter_map(|event| {
                let title = sanitize_title(&event.title);
                (!title.is_empty()).then_some((event, title))
            })
            .collect();

        candidates.sort_by(|(a, _), (b, _)| {
            (a.start_epoch_s - now_epoch_s)
                .abs()
                .cmp(&(b.start_epoch_s - now_epoch_s).abs())
                .then_with(|| a.start_epoch_s.cmp(&b.start_epoch_s))
                .then_with(|| a.id.cmp(&b.id))
        });

        let sole = candidates.len() == 1;
        let Some((chosen, title)) = candidates.into_iter().next() else {
            return false;
        };

        let key = EventKey {
            id: chosen.id.clone(),
            start_epoch_s: chosen.start_epoch_s,
        };
        if self.seen.len() >= MAX_SEEN_EVENTS {
            let drain = self.seen.len() + 1 - MAX_SEEN_EVENTS;
            self.seen.drain(..drain);
        }
        self.seen.push(key.clone());
        self.next_id += 1;
        self.active = Some(ActivePrompt {
            prompt: Prompt {
                id: self.next_id,
                title,
                minutes_until_start: minutes_until_start(chosen.start_epoch_s - now_epoch_s),
            },
            key,
            window: sole.then_some((chosen.start_epoch_s, chosen.end_epoch_s)),
        });
        true
    }

    /// Handles the user's answer to prompt `id`.
    /// Returns `Some(title)` when `Start` is chosen, `None` for `Dismiss` or stale `id`.
    pub fn answer(&mut self, id: u64, answer: Answer) -> Option<String> {
        let active = self.active.take_if(|active| active.prompt.id == id)?;
        match answer {
            Answer::Start => Some(active.prompt.title),
            Answer::Dismiss => None,
        }
    }
}

/// EventKit's predicate matches overlapping events, including old or ended
/// entries. Filter timestamps before reading any title or link-bearing field.
#[cfg(any(target_os = "macos", test))]
fn query_candidate(start: f64, end: f64, window_start: i64, window_end: i64, now: i64) -> bool {
    start.is_finite()
        && end.is_finite()
        && start >= window_start as f64
        && start <= window_end as f64
        && end > start
        && end > now as f64
}

/// Returns the calendar source for the running app: EventKit on macOS outside
/// lab runs, and `UnavailableSource` in lab runs or on other platforms.
pub fn for_app() -> Box<dyn CalendarSource> {
    #[cfg(target_os = "macos")]
    if !crate::settings::lab_run() {
        return Box::new(macos::EventKitSource::new());
    }
    Box::new(UnavailableSource)
}

#[cfg(any(target_os = "macos", test))]
mod store_state {
    use super::PermissionStatus;
    use std::sync::{
        atomic::{AtomicBool, Ordering},
        Mutex, TryLockError,
    };

    /// Coordinates an optional cached calendar store handle with OS authorization
    /// queries.
    ///
    /// Lock ordering invariant: `store` is always acquired before `auth_check`
    /// whenever both are held (`store` -> `auth_check`), and `auth_check` is
    /// never held while acquiring `store`. Enumeration (`with_store`) holds only
    /// `store`, so nonblocking UI refreshes (`refresh_authorization_status`)
    /// never wait on an in-flight read; they record `pending_refresh` on
    /// `WouldBlock` and let `with_store` dispose of the handle on release.
    /// Fresh verification (`verify_authorization_after_read`,
    /// `clear_and_query_blocking`, and idle `refresh_authorization_status`)
    /// holds `store` across clear and `query_raw` so no concurrent `with_store`
    /// can create or query a cached handle between store disposal and the OS
    /// status query. If either mutex is poisoned, all operations fail closed
    /// (`PermissionStatus::Off` / `Err(())`).
    pub(super) struct AuthStoreState<S> {
        store: Mutex<Option<S>>,
        auth_check: Mutex<()>,
        pending_refresh: AtomicBool,
    }

    impl<S> AuthStoreState<S> {
        pub(super) fn new() -> Self {
            Self {
                store: Mutex::new(None),
                auth_check: Mutex::new(()),
                pending_refresh: AtomicBool::new(false),
            }
        }

        fn is_poisoned(&self) -> bool {
            self.store.is_poisoned() || self.auth_check.is_poisoned()
        }

        fn query_status_locked(
            &self,
            query_raw: impl FnOnce() -> PermissionStatus,
        ) -> PermissionStatus {
            if self.is_poisoned() {
                return PermissionStatus::Off;
            }
            let Ok(_auth_guard) = self.auth_check.lock() else {
                return PermissionStatus::Off;
            };
            query_raw()
        }

        pub(super) fn authorization_status(
            &self,
            query_raw: impl FnOnce() -> PermissionStatus,
            drop_store: impl Fn(S),
        ) -> PermissionStatus {
            if self.is_poisoned() {
                return PermissionStatus::Off;
            }
            if self.pending_refresh.load(Ordering::Acquire) {
                match self.store.try_lock() {
                    Ok(mut guard) => {
                        self.pending_refresh.store(false, Ordering::Release);
                        if let Some(old) = guard.take() {
                            drop_store(old);
                        }
                        let status = self.query_status_locked(query_raw);
                        drop(guard);
                        return status;
                    }
                    Err(TryLockError::WouldBlock) => {}
                    Err(TryLockError::Poisoned(_)) => return PermissionStatus::Off,
                }
            }
            let status = self.query_status_locked(query_raw);
            if status != PermissionStatus::Connected {
                match self.store.try_lock() {
                    Ok(mut guard) => {
                        self.pending_refresh.store(false, Ordering::Release);
                        if let Some(old) = guard.take() {
                            drop_store(old);
                        }
                    }
                    Err(TryLockError::WouldBlock) => {
                        self.pending_refresh.store(true, Ordering::Release);
                    }
                    Err(TryLockError::Poisoned(_)) => return PermissionStatus::Off,
                }
            }
            status
        }

        /// Nonblocking refresh safe for UI commands and background polls.
        /// When `store` is idle, holds `store` across clear and `query_raw` so
        /// no concurrent `with_store` can inject a cached handle in between.
        /// When a worker holds `store`, records `pending_refresh` without
        /// blocking so `with_store` disposes of the handle on release.
        pub(super) fn refresh_authorization_status(
            &self,
            query_raw: impl FnOnce() -> PermissionStatus,
            make_store: impl FnOnce() -> Option<S>,
            drop_store: impl Fn(S),
        ) -> PermissionStatus {
            if self.is_poisoned() {
                return PermissionStatus::Off;
            }
            match self.store.try_lock() {
                Ok(mut guard) => {
                    self.pending_refresh.store(false, Ordering::Release);
                    let old = guard.take();
                    let had_store = old.is_some();
                    if let Some(old) = old {
                        drop_store(old);
                    }
                    let status = self.query_status_locked(query_raw);
                    if status == PermissionStatus::Connected
                        && had_store
                        && !self.pending_refresh.load(Ordering::Acquire)
                    {
                        if let Some(store) = make_store() {
                            *guard = Some(store);
                        }
                    }
                    drop(guard);
                    status
                }
                Err(TryLockError::WouldBlock) => {
                    self.pending_refresh.store(true, Ordering::Release);
                    self.query_status_locked(query_raw)
                }
                Err(TryLockError::Poisoned(_)) => PermissionStatus::Off,
            }
        }

        /// Blocking store clear + OS status query for background workers
        /// (`request_access`), holding `store` across clear and `query_raw`.
        pub(super) fn clear_and_query_blocking(
            &self,
            query_raw: impl FnOnce() -> PermissionStatus,
            drop_store: impl Fn(S),
        ) -> PermissionStatus {
            if self.is_poisoned() {
                return PermissionStatus::Off;
            }
            let Ok(mut guard) = self.store.lock() else {
                return PermissionStatus::Off;
            };
            self.pending_refresh.store(false, Ordering::Release);
            if let Some(old) = guard.take() {
                drop_store(old);
            }
            let status = self.query_status_locked(query_raw);
            drop(guard);
            status
        }

        /// Blocking post-read verification for background workers: holds
        /// `store` across handle disposal and `query_raw` so no concurrent
        /// `with_store` can create or query a cached handle before the OS
        /// status check completes.
        pub(super) fn verify_authorization_after_read(
            &self,
            query_raw: impl FnOnce() -> PermissionStatus,
            make_store: impl FnOnce() -> Option<S>,
            drop_store: impl Fn(S),
        ) -> PermissionStatus {
            if self.is_poisoned() {
                return PermissionStatus::Off;
            }
            let Ok(mut guard) = self.store.lock() else {
                return PermissionStatus::Off;
            };
            self.pending_refresh.store(false, Ordering::Release);
            if let Some(old) = guard.take() {
                drop_store(old);
            }
            let status = self.query_status_locked(query_raw);
            if status == PermissionStatus::Connected
                && !self.pending_refresh.load(Ordering::Acquire)
            {
                if let Some(store) = make_store() {
                    *guard = Some(store);
                }
            }
            drop(guard);
            status
        }

        /// Runs a read closure while holding `store`. Honors any refresh
        /// deferred before or during the read by disposing of the store before
        /// releasing `store`.
        pub(super) fn with_store<R>(
            &self,
            make_store: impl FnOnce() -> Option<S>,
            drop_store: impl Fn(S),
            read: impl FnOnce(&S) -> R,
        ) -> Result<R, ()> {
            if self.is_poisoned() {
                return Err(());
            }
            let mut guard = self.store.lock().map_err(|_| ())?;
            if self.pending_refresh.swap(false, Ordering::AcqRel) {
                if let Some(stale) = guard.take() {
                    drop_store(stale);
                }
            }
            if guard.is_none() {
                let Some(store) = make_store() else {
                    return Err(());
                };
                *guard = Some(store);
            }
            let result = {
                let Some(store) = guard.as_ref() else {
                    return Err(());
                };
                read(store)
            };
            if self.pending_refresh.swap(false, Ordering::AcqRel) {
                if let Some(stale) = guard.take() {
                    drop_store(stale);
                }
            }
            Ok(result)
        }
    }
}

#[cfg(target_os = "macos")]
mod macos {
    use super::{
        event_has_meeting_link, store_state::AuthStoreState, CalendarEvent, CalendarSource,
        PermissionStatus,
    };
    use block2::RcBlock;
    use objc2::{
        class, msg_send,
        rc::{autoreleasepool, Retained},
        runtime::{AnyObject, Bool},
        sel,
    };
    use objc2_foundation::{NSArray, NSString};
    use std::sync::{mpsc, Mutex, PoisonError};
    use std::time::Duration;

    #[link(name = "EventKit", kind = "framework")]
    extern "C" {}

    const EK_ENTITY_TYPE_EVENT: usize = 0;

    // SAFETY: EKEventStore is thread-safe for read queries and access requests,
    // and all access in EventKitSource is serialized through AuthStoreState.
    struct StoreHandle(Retained<AnyObject>);
    unsafe impl Send for StoreHandle {}
    unsafe impl Sync for StoreHandle {}

    fn make_store() -> Option<StoreHandle> {
        // SAFETY: `EKEventStore` responds to `new` and returns a retained instance.
        let store: Option<Retained<AnyObject>> =
            autoreleasepool(|_| unsafe { msg_send![class!(EKEventStore), new] });
        store.map(StoreHandle)
    }

    fn drop_store(handle: StoreHandle) {
        autoreleasepool(|_| drop(handle));
    }

    pub struct EventKitSource {
        state: AuthStoreState<StoreHandle>,
        changes: crate::calendar_agenda_macos::Changes,
        /// The last request's answer and the raw status when it ran
        /// (see [`super::effective_status`]).
        last_request: Mutex<Option<(Option<bool>, isize)>>,
    }

    impl EventKitSource {
        pub fn new() -> Self {
            Self {
                state: AuthStoreState::new(),
                changes: crate::calendar_agenda_macos::Changes::default(),
                last_request: Mutex::new(None),
            }
        }
    }

    fn current_raw_status() -> isize {
        // SAFETY: class method taking EKEntityTypeEvent (0) and returning NSInteger.
        // Always drain temporary Foundation/EventKit autoreleased objects (including
        // weak NSHashTable enumeration inside EKDaemonConnection) so raw Rust
        // threads never pin a disconnected connection with stale cached status.
        autoreleasepool(|_| unsafe {
            msg_send![class!(EKEventStore), authorizationStatusForEntityType: EK_ENTITY_TYPE_EVENT]
        })
    }

    /// Asks for full access to events and waits up to 60 s for the answer.
    /// Shows a prompt only while the person has not decided; afterwards
    /// macOS answers at once with the current decision. A fresh store is
    /// used and dropped inside the pool, so waiting never holds a lock and no
    /// unauthorized connection stays alive.
    fn ask_for_full_access() -> Option<bool> {
        autoreleasepool(|_| {
            let store: Option<Retained<AnyObject>> =
                unsafe { msg_send![class!(EKEventStore), new] };
            let store = store?;
            let (tx, rx) = mpsc::channel::<bool>();
            let block = RcBlock::new(move |granted: Bool, _error: *mut AnyObject| {
                let _ = tx.send(granted.as_bool());
            });
            unsafe {
                let responds_full: Bool = msg_send![
                    &*store,
                    respondsToSelector: sel!(requestFullAccessToEventsWithCompletion:)
                ];
                if responds_full.as_bool() {
                    let _: () =
                        msg_send![&*store, requestFullAccessToEventsWithCompletion: &*block];
                } else {
                    let _: () = msg_send![
                        &*store,
                        requestAccessToEntityType: EK_ENTITY_TYPE_EVENT,
                        completion: &*block
                    ];
                }
            }
            rx.recv_timeout(Duration::from_secs(60)).ok()
        })
    }

    fn nsstring_to_string(value: Option<Retained<NSString>>) -> Option<String> {
        value.map(|s| s.to_string())
    }

    impl EventKitSource {
        /// The OS status, corrected by the last request while EventKit's
        /// class-level status has not moved since (see
        /// [`super::effective_status`]).
        fn effective_status(&self) -> PermissionStatus {
            let raw = current_raw_status();
            let mut last = self
                .last_request
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            let (status, in_force) = super::effective_status(raw, *last);
            if !in_force {
                *last = None;
            }
            status
        }
    }

    impl CalendarSource for EventKitSource {
        fn agenda_change_version(&self) -> u64 {
            self.changes.version()
        }
        fn agenda(
            &self,
            ticket: &crate::calendar_agenda::Ticket,
        ) -> Result<crate::calendar_agenda::Batch, crate::calendar_agenda::ReadError> {
            use crate::calendar_agenda::ReadError;
            if ticket.cancelled() {
                return Err(ReadError::Cancelled);
            }
            if self.authorization_status() != PermissionStatus::Connected {
                return Err(ReadError::Unavailable);
            }
            self.changes.install();
            self.state
                .with_store(make_store, drop_store, |handle| {
                    if ticket.cancelled() {
                        return Err(ReadError::Cancelled);
                    }
                    crate::calendar_agenda_macos::read(&handle.0, ticket)
                })
                .unwrap_or(Err(ReadError::Failed))
        }
        fn authorization_status(&self) -> PermissionStatus {
            self.state
                .authorization_status(|| self.effective_status(), drop_store)
        }

        fn refresh_authorization_status(&self) -> PermissionStatus {
            self.state.refresh_authorization_status(
                || self.effective_status(),
                make_store,
                drop_store,
            )
        }

        fn verify_authorization_after_read(&self) -> PermissionStatus {
            self.state.verify_authorization_after_read(
                || self.effective_status(),
                make_store,
                drop_store,
            )
        }

        fn request_access(&self) -> PermissionStatus {
            // Always ask: after the person has decided, macOS answers without
            // a prompt, and that answer is current even when EventKit's
            // class-level status is not (a switch changed in System Settings
            // while TalkQTE runs). "Allow Calendar access" and the re-check
            // when the person returns to TalkQTE both come here.
            let raw = current_raw_status();
            let answer = ask_for_full_access();
            *self
                .last_request
                .lock()
                .unwrap_or_else(PoisonError::into_inner) = Some((answer, raw));
            // Return the resulting status rather than fabricating one when
            // no answer arrived (missing entitlement or prompt timeout);
            // callers surface an explicit recovery error.
            self.state
                .clear_and_query_blocking(|| self.effective_status(), drop_store)
        }

        fn upcoming_events(
            &self,
            window_start_epoch_s: i64,
            window_end_epoch_s: i64,
        ) -> Vec<CalendarEvent> {
            if self.authorization_status() != PermissionStatus::Connected {
                return Vec::new();
            }
            self.state
                .with_store(make_store, drop_store, |handle| {
                    let store = &handle.0;
                    autoreleasepool(|_| {
                        let start_date: Option<Retained<AnyObject>> = unsafe {
                            msg_send![
                                class!(NSDate),
                                dateWithTimeIntervalSince1970: window_start_epoch_s as f64
                            ]
                        };
                        let end_date: Option<Retained<AnyObject>> = unsafe {
                            msg_send![
                                class!(NSDate),
                                dateWithTimeIntervalSince1970: window_end_epoch_s as f64
                            ]
                        };
                        let (Some(start_date), Some(end_date)) = (start_date, end_date) else {
                            return Vec::new();
                        };
                        let predicate: Option<Retained<AnyObject>> = unsafe {
                            msg_send![
                                &**store,
                                predicateForEventsWithStartDate: &*start_date,
                                endDate: &*end_date,
                                calendars: std::ptr::null::<AnyObject>()
                            ]
                        };
                        let Some(predicate) = predicate else {
                            return Vec::new();
                        };
                        let events: Option<Retained<NSArray<AnyObject>>> =
                            unsafe { msg_send![&**store, eventsMatchingPredicate: &*predicate] };
                        let Some(events) = events else {
                            return Vec::new();
                        };
                        let count: usize = unsafe { msg_send![&*events, count] };
                        let mut out = Vec::with_capacity(count);
                        for index in 0..count {
                            let event: *mut AnyObject =
                                unsafe { msg_send![&*events, objectAtIndex: index] };
                            if event.is_null() {
                                continue;
                            }
                            let is_all_day: Bool = unsafe { msg_send![event, isAllDay] };
                            if is_all_day.as_bool() {
                                continue;
                            }
                            let start_obj: Option<Retained<AnyObject>> =
                                unsafe { msg_send![event, startDate] };
                            let end_obj: Option<Retained<AnyObject>> =
                                unsafe { msg_send![event, endDate] };
                            let (Some(start_obj), Some(end_obj)) = (start_obj, end_obj) else {
                                continue;
                            };
                            let start_secs: f64 =
                                unsafe { msg_send![&*start_obj, timeIntervalSince1970] };
                            let end_secs: f64 =
                                unsafe { msg_send![&*end_obj, timeIntervalSince1970] };
                            if !super::query_candidate(
                                start_secs,
                                end_secs,
                                window_start_epoch_s,
                                window_end_epoch_s,
                                super::now_epoch_secs(),
                            ) {
                                continue;
                            }
                            let id =
                                nsstring_to_string(unsafe { msg_send![event, eventIdentifier] });
                            let title = nsstring_to_string(unsafe { msg_send![event, title] });
                            let (Some(id), Some(title)) = (id, title) else {
                                continue;
                            };
                            let url_obj: Option<Retained<AnyObject>> =
                                unsafe { msg_send![event, URL] };
                            let url_str = url_obj.and_then(|u| {
                                nsstring_to_string(unsafe { msg_send![&*u, absoluteString] })
                            });
                            let location =
                                nsstring_to_string(unsafe { msg_send![event, location] });
                            let notes = nsstring_to_string(unsafe { msg_send![event, notes] });
                            // Extract only whether a known meeting link is present; never retain raw
                            // URL, location, notes, or ever read attendees/organizer.
                            let has_meeting_link = event_has_meeting_link(
                                url_str.as_deref(),
                                location.as_deref(),
                                notes.as_deref(),
                            );
                            out.push(CalendarEvent {
                                id,
                                title: super::sanitize_title(&title),
                                start_epoch_s: start_secs.round() as i64,
                                end_epoch_s: end_secs.round() as i64,
                                has_meeting_link,
                                is_all_day: false,
                            });
                        }
                        out
                    })
                })
                .unwrap_or_default()
        }
    }
}

#[cfg(test)]
pub mod fake {
    use super::{CalendarEvent, CalendarSource, PermissionStatus};
    use std::sync::Mutex;

    /// Scripted offline calendar source for unit tests. Never touches Apple Calendar.
    pub struct FakeSource {
        pub status: Mutex<PermissionStatus>,
        pub grant_on_request: Mutex<PermissionStatus>,
        pub events: Mutex<Vec<CalendarEvent>>,
        pub requests: Mutex<u32>,
        pub fetches: Mutex<Vec<(i64, i64)>>,
    }

    impl Default for FakeSource {
        fn default() -> Self {
            Self {
                status: Mutex::new(PermissionStatus::Off),
                grant_on_request: Mutex::new(PermissionStatus::Connected),
                events: Mutex::new(Vec::new()),
                requests: Mutex::new(0),
                fetches: Mutex::new(Vec::new()),
            }
        }
    }

    impl CalendarSource for FakeSource {
        fn authorization_status(&self) -> PermissionStatus {
            *self.status.lock().unwrap()
        }
        fn request_access(&self) -> PermissionStatus {
            *self.requests.lock().unwrap() += 1;
            let next = *self.grant_on_request.lock().unwrap();
            *self.status.lock().unwrap() = next;
            next
        }
        fn upcoming_events(
            &self,
            window_start_epoch_s: i64,
            window_end_epoch_s: i64,
        ) -> Vec<CalendarEvent> {
            self.fetches
                .lock()
                .unwrap()
                .push((window_start_epoch_s, window_end_epoch_s));
            self.events
                .lock()
                .unwrap()
                .iter()
                .filter(|event| {
                    event.start_epoch_s >= window_start_epoch_s
                        && event.start_epoch_s <= window_end_epoch_s
                })
                .cloned()
                .collect()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{fake::FakeSource, *};

    #[test]
    fn a_request_answer_wins_while_eventkit_status_is_stale() {
        use PermissionStatus::*;
        // No request yet: the raw EKAuthorizationStatus decides.
        assert_eq!(effective_status(0, None), (Off, false));
        assert_eq!(effective_status(3, None), (Connected, false));
        for denied in [1, 2, 4, 9] {
            assert_eq!(effective_status(denied, None), (Denied, false));
        }
        // Switched on in System Settings while running: status still reads
        // "not determined" (0), but the request answered yes.
        assert_eq!(
            effective_status(0, Some((Some(true), 0))),
            (Connected, true)
        );
        // Switched off while running: status still reads full access (3),
        // but the request answered no.
        assert_eq!(effective_status(3, Some((Some(false), 3))), (Denied, true));
        // Once EventKit's status moves, it is current again.
        assert_eq!(
            effective_status(3, Some((Some(true), 0))),
            (Connected, false)
        );
        assert_eq!(effective_status(2, Some((Some(true), 0))), (Denied, false));
        // No answer (timeout): the raw status stands.
        assert_eq!(effective_status(0, Some((None, 0))), (Off, false));
    }

    fn event(id: &str, title: &str, start: i64, end: i64, link: bool) -> CalendarEvent {
        CalendarEvent {
            id: id.into(),
            title: title.into(),
            start_epoch_s: start,
            end_epoch_s: end,
            has_meeting_link: link,
            is_all_day: false,
        }
    }

    #[test]
    fn detects_all_major_meeting_providers_and_rejects_unrelated_text() {
        let matches = [
            "https://meet.google.com/abc-defg-hij",
            "Join Zoom: https://us02web.zoom.us/j/9988776655",
            "https://zoom.us/j/123456",
            "https://teams.microsoft.com/l/meetup-join/19%3ameeting",
            "https://teams.live.com/meet/999999",
            "https://acme.webex.com/meet/design",
            "https://whereby.com/fictional-room",
            "https://around.co/r/fictional",
            "https://tuple.app/c/fictional",
            "https://chime.aws/1234567890",
            "https://meet.jit.si/FictionalSync",
            "https://discord.gg/fictional-server",
            "https://app.slack.com/huddle/T123/C456",
            "Quick Slack Huddle",
            "Join at zoom.us.",
        ];
        for sample in matches {
            assert!(has_meeting_link(sample), "expected match for {sample}");
        }

        let non_matches = [
            "",
            "Conference room B",
            "https://example.com/calendar",
            "https://notzoom.us/j/123",
            "https://zoom.us.evil.example/j/123",
            "Team huddled in hallway",
            "Lunch at noon",
        ];
        for sample in non_matches {
            assert!(!has_meeting_link(sample), "unexpected match for {sample}");
        }

        assert!(event_has_meeting_link(
            Some("https://meet.google.com/xyz-abcd-efg"),
            None,
            None
        ));
        assert!(event_has_meeting_link(
            None,
            Some("https://acme.webex.com/meet/weekly"),
            None
        ));
        assert!(event_has_meeting_link(
            None,
            None,
            Some("Join on Slack Huddle")
        ));
        assert!(!event_has_meeting_link(
            None,
            Some("Room 4B"),
            Some("Bring notebook")
        ));
    }

    #[test]
    fn off_by_default_and_clears_prompt_when_disabled() {
        let mut watcher = Watcher::default();
        assert!(!watcher.enabled());
        let now = 1_700_000_000;
        let events = [event(
            "e1",
            "Weekly Design Sync",
            now + 120,
            now + 1920,
            true,
        )];
        assert!(!watcher.observe(&events, false, now));
        assert_eq!(watcher.prompt(), None);

        assert!(watcher.set_enabled(true));
        assert!(watcher.observe(&events, false, now));
        assert!(watcher.prompt().is_some());

        assert!(watcher.set_enabled(false));
        assert_eq!(watcher.prompt(), None);
        assert!(!watcher.observe(&events, false, now));
    }

    #[test]
    fn pre_call_window_timing_and_in_progress_bounds() {
        let mut watcher = Watcher::default();
        watcher.set_enabled(true);
        let start = 1_700_000_000;
        let end = start + 1_800;
        let events = [event("e1", "Weekly Design Sync", start, end, true)];

        // 4 minutes before start: still outside lead window (~2 min before start).
        assert!(!watcher.observe(&events, false, start - 240));
        assert_eq!(watcher.prompt(), None);

        // ~2 minutes before start: prompt surfaces with "starts in 2 min".
        assert!(watcher.observe(&events, false, start - 120));
        assert_eq!(
            watcher.prompt(),
            Some(&Prompt {
                id: 1,
                title: "Weekly Design Sync".into(),
                minutes_until_start: 2,
            })
        );

        // 1 minute before start: updates countdown while keeping same prompt id.
        assert!(watcher.observe(&events, false, start - 60));
        assert_eq!(
            watcher.prompt(),
            Some(&Prompt {
                id: 1,
                title: "Weekly Design Sync".into(),
                minutes_until_start: 1,
            })
        );

        // Starting now.
        assert!(watcher.observe(&events, false, start));
        assert_eq!(watcher.prompt().unwrap().minutes_until_start, 0);

        // 11 minutes past start: outside 10-minute in-progress window -> withdraws.
        assert!(watcher.observe(&events, false, start + 11 * 60));
        assert_eq!(watcher.prompt(), None);

        // An event already 11 minutes in progress never prompts.
        let mut fresh = Watcher::default();
        fresh.set_enabled(true);
        assert!(!fresh.observe(&events, false, start + 11 * 60));
        assert_eq!(fresh.prompt(), None);

        // An event without a meeting link or an all-day event never prompts.
        let no_link = [event("e2", "Lunch", start, end, false)];
        assert!(!fresh.observe(&no_link, false, start - 60));
        assert_eq!(fresh.prompt(), None);
        let mut all_day = event("e3", "Offsite", start, end, true);
        all_day.is_all_day = true;
        assert!(!fresh.observe(&[all_day], false, start - 60));
        assert_eq!(fresh.prompt(), None);
    }

    #[test]
    fn the_time_check_gets_an_end_time_only_from_a_single_matched_event() {
        let start = 1_700_000_000;
        let mut watcher = Watcher::default();
        watcher.set_enabled(true);
        let one = [event(
            "e1",
            "Fictional Planning",
            start,
            start + 3_600,
            true,
        )];
        assert!(watcher.observe(&one, false, start - 60));
        let id = watcher.prompt().unwrap().id;
        assert_eq!(watcher.active_window(Some(id + 1)), None);
        assert_eq!(
            watcher.active_window(Some(id)),
            Some((start, start + 3_600))
        );
        // The event's end moved before Start: the new end is used.
        let moved = [event(
            "e1",
            "Fictional Planning",
            start,
            start + 2_700,
            true,
        )];
        watcher.observe(&moved, false, start - 30);
        assert_eq!(watcher.active_window(None), Some((start, start + 2_700)));

        // Two candidate events: the wrong meeting's end is worse than none.
        let mut watcher = Watcher::default();
        watcher.set_enabled(true);
        let two = [
            event("e1", "Fictional Planning", start, start + 3_600, true),
            event("e2", "Fictional Review", start + 60, start + 1_800, true),
        ];
        assert!(watcher.observe(&two, false, start - 60));
        assert!(watcher.prompt().is_some());
        assert_eq!(watcher.active_window(None), None);
    }

    #[test]
    fn once_per_event_deduplication_and_recurring_occurrences() {
        let mut watcher = Watcher::default();
        watcher.set_enabled(true);
        let start = 1_700_000_000;
        let events = [event("series-1", "Daily Standup", start, start + 900, true)];

        assert!(watcher.observe(&events, false, start - 120));
        let id = watcher.prompt().unwrap().id;
        assert_eq!(watcher.answer(id, Answer::Dismiss), None);
        assert_eq!(watcher.prompt(), None);

        // Same occurrence does not prompt again.
        assert!(!watcher.observe(&events, false, start - 60));
        assert_eq!(watcher.prompt(), None);

        // Stale answer changes nothing.
        assert_eq!(watcher.answer(id, Answer::Start), None);

        // Next day's occurrence with same series id prompts once.
        let tomorrow = start + 86_400;
        let next_events = [event(
            "series-1",
            "Daily Standup",
            tomorrow,
            tomorrow + 900,
            true,
        )];
        assert!(watcher.observe(&next_events, false, tomorrow - 120));
        let next_id = watcher.prompt().unwrap().id;
        assert!(next_id > id);
        assert_eq!(
            watcher.answer(next_id, Answer::Start),
            Some("Daily Standup".into())
        );
        assert_eq!(watcher.prompt(), None);
    }

    #[test]
    fn fake_calendar_source_queries_tight_window_only() {
        let source = FakeSource::default();
        assert_eq!(source.authorization_status(), PermissionStatus::Off);
        assert_eq!(source.request_access(), PermissionStatus::Connected);
        let now = 1_700_000_000;
        *source.events.lock().unwrap() = vec![
            event("far", "Later Meeting", now + 3600, now + 5400, true),
            event("near", "Fictional Sync", now + 120, now + 1920, true),
        ];
        let fetched =
            source.upcoming_events(now - IN_PROGRESS_WINDOW_SECS, now + UPCOMING_WINDOW_SECS);
        assert_eq!(fetched.len(), 1);
        assert_eq!(fetched[0].id, "near");
        assert_eq!(
            *source.fetches.lock().unwrap(),
            [(now - IN_PROGRESS_WINDOW_SECS, now + UPCOMING_WINDOW_SECS)]
        );
    }

    #[test]
    fn edited_or_cancelled_events_withdraw_the_offer_and_stale_start_cannot_apply_title() {
        let mut watcher = Watcher::default();
        watcher.set_enabled(true);
        let now = 1_700_000_000;
        let mut meeting = event(
            "fictional-1",
            "Fictional Review",
            now + 120,
            now + 1800,
            true,
        );
        assert!(watcher.observe(&[meeting.clone()], false, now));
        let id = watcher.prompt().unwrap().id;
        meeting.title = "Fictional Revised Review".into();
        assert!(watcher.observe(&[meeting.clone()], false, now));
        assert_eq!(watcher.prompt().unwrap().title, "Fictional Revised Review");
        meeting.has_meeting_link = false;
        assert!(watcher.observe(&[meeting], false, now));
        assert!(watcher.prompt().is_none());
        assert_eq!(watcher.answer(id, Answer::Start), None);
    }

    #[test]
    fn query_scope_excludes_completed_events_and_old_overlaps_before_extracting_fields() {
        let now = 1_700_000_000;
        let lower = now - IN_PROGRESS_WINDOW_SECS;
        let upper = now + UPCOMING_WINDOW_SECS;
        let eligible =
            |start: i64, end: i64| query_candidate(start as f64, end as f64, lower, upper, now);
        assert!(eligible(now + 120, now + 1800));
        assert!(eligible(now - 120, now + 600));
        // EventKit can return both of these overlaps; neither may expose fields.
        assert!(!eligible(now - 120, now - 1));
        assert!(!eligible(now - 120, now));
        assert!(!eligible(lower - 1, now + 600));
        assert!(!eligible(upper + 1, now + 1800));
        assert!(!query_candidate(
            f64::NAN,
            now as f64 + 600.0,
            lower,
            upper,
            now
        ));
    }

    #[test]
    fn sanitizes_control_and_bidi_characters_from_event_titles() {
        let clean = sanitize_title("  Weekly\u{202E} Design\n\tSync  ");
        assert_eq!(clean, "Weekly Design Sync");
    }

    struct CachedEventKitModel {
        os_status: std::sync::Mutex<PermissionStatus>,
        live_handles: std::sync::Mutex<Vec<(usize, Option<PermissionStatus>)>>,
        next_id: std::sync::atomic::AtomicUsize,
    }

    struct ModelHandle {
        id: usize,
        model: std::sync::Arc<CachedEventKitModel>,
    }

    impl CachedEventKitModel {
        fn new(initial: PermissionStatus) -> std::sync::Arc<Self> {
            std::sync::Arc::new(Self {
                os_status: std::sync::Mutex::new(initial),
                live_handles: std::sync::Mutex::new(Vec::new()),
                next_id: std::sync::atomic::AtomicUsize::new(1),
            })
        }

        fn set_os_status(&self, status: PermissionStatus) {
            *self.os_status.lock().unwrap() = status;
        }

        fn make_handle(self: &std::sync::Arc<Self>) -> Option<ModelHandle> {
            let id = self
                .next_id
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            self.live_handles.lock().unwrap().push((id, None));
            Some(ModelHandle {
                id,
                model: std::sync::Arc::clone(self),
            })
        }

        fn record_query(&self, handle: &ModelHandle) {
            let current = *self.os_status.lock().unwrap();
            let mut handles = self.live_handles.lock().unwrap();
            if let Some((_, cached)) = handles.iter_mut().find(|(id, _)| *id == handle.id) {
                *cached = Some(current);
            }
        }

        fn drop_handle(handle: ModelHandle) {
            handle
                .model
                .live_handles
                .lock()
                .unwrap()
                .retain(|(id, _)| *id != handle.id);
        }

        fn live_handle_count(&self) -> usize {
            self.live_handles.lock().unwrap().len()
        }

        /// Mirrors macOS EventKit `authorizationStatusForEntityType:`: while
        /// any queried store handle remains alive in `livingConnections`, its
        /// cached status wins over a newer OS revocation until the handle drops.
        fn query_raw(&self) -> PermissionStatus {
            let handles = self.live_handles.lock().unwrap();
            if let Some(cached) = handles.iter().find_map(|(_, cached)| *cached) {
                return cached;
            }
            drop(handles);
            *self.os_status.lock().unwrap()
        }
    }

    #[test]
    fn held_store_refresh_defers_without_blocking_and_catches_revocation_on_release() {
        use std::sync::{mpsc, Arc};
        let model = CachedEventKitModel::new(PermissionStatus::Connected);
        let state = Arc::new(store_state::AuthStoreState::<ModelHandle>::new());

        state
            .with_store(
                || model.make_handle(),
                CachedEventKitModel::drop_handle,
                |handle| model.record_query(handle),
            )
            .unwrap();
        assert_eq!(model.live_handle_count(), 1);

        let (entered_tx, entered_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let worker_model = Arc::clone(&model);
        let worker_state = Arc::clone(&state);
        let worker = std::thread::spawn(move || {
            worker_state
                .with_store(
                    || worker_model.make_handle(),
                    CachedEventKitModel::drop_handle,
                    |handle| {
                        worker_model.record_query(handle);
                        entered_tx.send(()).unwrap();
                        release_rx.recv().unwrap();
                    },
                )
                .unwrap();
        });

        entered_rx
            .recv_timeout(std::time::Duration::from_secs(2))
            .unwrap();
        model.set_os_status(PermissionStatus::Denied);

        // Must return immediately without waiting for `release_tx` while
        // recording a deferred disposal for the in-flight worker.
        let during_read = state.refresh_authorization_status(
            || model.query_raw(),
            || model.make_handle(),
            CachedEventKitModel::drop_handle,
        );
        assert_eq!(during_read, PermissionStatus::Connected);

        release_tx.send(()).unwrap();
        worker.join().unwrap();

        // Worker release honored the deferred refresh and dropped the stale handle.
        assert_eq!(model.live_handle_count(), 0);
        assert_eq!(
            state.authorization_status(|| model.query_raw(), CachedEventKitModel::drop_handle),
            PermissionStatus::Denied
        );
    }

    #[test]
    fn post_read_verification_drops_live_store_and_detects_revocation_during_enumeration() {
        let model = CachedEventKitModel::new(PermissionStatus::Connected);
        let state = store_state::AuthStoreState::<ModelHandle>::new();

        state
            .with_store(
                || model.make_handle(),
                CachedEventKitModel::drop_handle,
                |handle| model.record_query(handle),
            )
            .unwrap();
        assert_eq!(model.live_handle_count(), 1);

        // Revocation during enumeration hides behind the live handle on a plain query.
        model.set_os_status(PermissionStatus::Denied);
        assert_eq!(
            state.authorization_status(|| model.query_raw(), CachedEventKitModel::drop_handle),
            PermissionStatus::Connected
        );

        // Post-read verification drops the live handle first and catches revocation.
        assert_eq!(
            state.verify_authorization_after_read(
                || model.query_raw(),
                || model.make_handle(),
                CachedEventKitModel::drop_handle,
            ),
            PermissionStatus::Denied
        );
        assert_eq!(model.live_handle_count(), 0);

        // Re-granting Full Access in System Settings is recognized without restart.
        model.set_os_status(PermissionStatus::Connected);
        assert_eq!(
            state.refresh_authorization_status(
                || model.query_raw(),
                || model.make_handle(),
                CachedEventKitModel::drop_handle,
            ),
            PermissionStatus::Connected
        );
    }

    #[test]
    fn refresh_recreates_fresh_store_when_connected_and_drops_when_revoked() {
        let model = CachedEventKitModel::new(PermissionStatus::Connected);
        let state = store_state::AuthStoreState::<ModelHandle>::new();

        state
            .with_store(
                || model.make_handle(),
                CachedEventKitModel::drop_handle,
                |handle| model.record_query(handle),
            )
            .unwrap();
        assert_eq!(model.live_handle_count(), 1);

        // Refreshing while still connected replaces the queried store with a fresh idle handle.
        assert_eq!(
            state.refresh_authorization_status(
                || model.query_raw(),
                || model.make_handle(),
                CachedEventKitModel::drop_handle,
            ),
            PermissionStatus::Connected
        );
        assert_eq!(model.live_handle_count(), 1);

        // Revoking after refresh is detected on the very next refresh and leaves no live store.
        model.set_os_status(PermissionStatus::Denied);
        assert_eq!(
            state.refresh_authorization_status(
                || model.query_raw(),
                || model.make_handle(),
                CachedEventKitModel::drop_handle,
            ),
            PermissionStatus::Denied
        );
        assert_eq!(model.live_handle_count(), 0);
    }

    #[test]
    fn poisoned_auth_check_or_store_mutex_fails_closed() {
        use std::panic::{catch_unwind, AssertUnwindSafe};

        let poisoned_auth = store_state::AuthStoreState::<()>::new();
        let _ = catch_unwind(AssertUnwindSafe(|| {
            let _ = poisoned_auth.authorization_status(|| panic!("simulated auth panic"), |_| {});
        }));
        assert_eq!(
            poisoned_auth.authorization_status(|| PermissionStatus::Connected, |_| {}),
            PermissionStatus::Off
        );
        assert_eq!(
            poisoned_auth.refresh_authorization_status(
                || PermissionStatus::Connected,
                || Some(()),
                |_| {},
            ),
            PermissionStatus::Off
        );
        assert_eq!(
            poisoned_auth.verify_authorization_after_read(
                || PermissionStatus::Connected,
                || Some(()),
                |_| {},
            ),
            PermissionStatus::Off
        );
        assert_eq!(
            poisoned_auth.clear_and_query_blocking(|| PermissionStatus::Connected, |_| {}),
            PermissionStatus::Off
        );
        assert!(poisoned_auth
            .with_store(|| Some(()), |_| {}, |_| 1_u8)
            .is_err());

        let poisoned_store = store_state::AuthStoreState::<()>::new();
        let _ = catch_unwind(AssertUnwindSafe(|| {
            let _ =
                poisoned_store.with_store(|| Some(()), |_| {}, |_| panic!("simulated read panic"));
        }));
        assert_eq!(
            poisoned_store.authorization_status(|| PermissionStatus::Connected, |_| {}),
            PermissionStatus::Off
        );
        assert_eq!(
            poisoned_store.refresh_authorization_status(
                || PermissionStatus::Connected,
                || Some(()),
                |_| {},
            ),
            PermissionStatus::Off
        );
        assert_eq!(
            poisoned_store.verify_authorization_after_read(
                || PermissionStatus::Connected,
                || Some(()),
                |_| {},
            ),
            PermissionStatus::Off
        );
        assert_eq!(
            poisoned_store.clear_and_query_blocking(|| PermissionStatus::Connected, |_| {}),
            PermissionStatus::Off
        );
        assert!(poisoned_store
            .with_store(|| Some(()), |_| {}, |_| 1_u8)
            .is_err());
    }

    #[test]
    fn overlapping_second_read_cannot_inject_stale_connected_into_post_read_verification() {
        use std::sync::{mpsc, Arc};
        use std::time::Duration;

        // Interleaving 1: A enters verify_authorization_after_read, clears the
        // existing store, and pauses inside query_raw. B attempts with_store
        // concurrently while OS status is still Connected, then OS revokes to
        // Denied before A reads status. Because A holds `store` across clear
        // and query_raw, B cannot create or query a cached Connected handle
        // before A observes Denied.
        let model = CachedEventKitModel::new(PermissionStatus::Connected);
        let state = Arc::new(store_state::AuthStoreState::<ModelHandle>::new());
        state
            .with_store(
                || model.make_handle(),
                CachedEventKitModel::drop_handle,
                |handle| model.record_query(handle),
            )
            .unwrap();
        assert_eq!(model.live_handle_count(), 1);

        let (a_in_query_tx, a_in_query_rx) = mpsc::channel();
        let (a_resume_tx, a_resume_rx) = mpsc::channel();
        let a_model = Arc::clone(&model);
        let a_state = Arc::clone(&state);
        let thread_a = std::thread::spawn(move || {
            a_state.verify_authorization_after_read(
                || {
                    assert_eq!(a_model.live_handle_count(), 0);
                    a_in_query_tx.send(()).unwrap();
                    a_resume_rx.recv().unwrap();
                    a_model.query_raw()
                },
                || a_model.make_handle(),
                CachedEventKitModel::drop_handle,
            )
        });

        a_in_query_rx.recv_timeout(Duration::from_secs(2)).unwrap();

        let (b_entered_tx, b_entered_rx) = mpsc::channel();
        let b_model = Arc::clone(&model);
        let b_state = Arc::clone(&state);
        let thread_b = std::thread::spawn(move || {
            b_state
                .with_store(
                    || {
                        b_entered_tx.send(()).unwrap();
                        b_model.make_handle()
                    },
                    CachedEventKitModel::drop_handle,
                    |handle| b_model.record_query(handle),
                )
                .unwrap();
        });

        // B must remain blocked on `store` while A is between clear and query.
        assert!(matches!(
            b_entered_rx.recv_timeout(Duration::from_millis(50)),
            Err(mpsc::RecvTimeoutError::Timeout)
        ));

        model.set_os_status(PermissionStatus::Denied);
        a_resume_tx.send(()).unwrap();
        assert_eq!(thread_a.join().unwrap(), PermissionStatus::Denied);

        // Once A finishes, B unblocks and its own post-read check also sees Denied.
        b_entered_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        thread_b.join().unwrap();
        assert_eq!(
            state.verify_authorization_after_read(
                || model.query_raw(),
                || model.make_handle(),
                CachedEventKitModel::drop_handle,
            ),
            PermissionStatus::Denied
        );
        assert_eq!(model.live_handle_count(), 0);

        // Interleaving 2: B already holds `with_store` with a cached Connected
        // handle, OS revokes to Denied, and A calls verify_authorization_after_read.
        // A must wait for B to release `store`, drop B's live handle, and observe
        // Denied instead of reading B's cached Connected status.
        model.set_os_status(PermissionStatus::Connected);
        let (b_holding_tx, b_holding_rx) = mpsc::channel();
        let (b_release_tx, b_release_rx) = mpsc::channel();
        let b2_model = Arc::clone(&model);
        let b2_state = Arc::clone(&state);
        let thread_b2 = std::thread::spawn(move || {
            b2_state
                .with_store(
                    || b2_model.make_handle(),
                    CachedEventKitModel::drop_handle,
                    |handle| {
                        b2_model.record_query(handle);
                        b_holding_tx.send(()).unwrap();
                        b_release_rx.recv().unwrap();
                    },
                )
                .unwrap();
        });

        b_holding_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        model.set_os_status(PermissionStatus::Denied);

        let (a2_done_tx, a2_done_rx) = mpsc::channel();
        let a2_model = Arc::clone(&model);
        let a2_state = Arc::clone(&state);
        let thread_a2 = std::thread::spawn(move || {
            let status = a2_state.verify_authorization_after_read(
                || a2_model.query_raw(),
                || a2_model.make_handle(),
                CachedEventKitModel::drop_handle,
            );
            a2_done_tx.send(status).unwrap();
        });

        assert!(matches!(
            a2_done_rx.recv_timeout(Duration::from_millis(50)),
            Err(mpsc::RecvTimeoutError::Timeout)
        ));

        b_release_tx.send(()).unwrap();
        thread_b2.join().unwrap();
        assert_eq!(
            a2_done_rx.recv_timeout(Duration::from_secs(2)).unwrap(),
            PermissionStatus::Denied
        );
        thread_a2.join().unwrap();
        assert_eq!(model.live_handle_count(), 0);
    }
}
