//! Read-only Fireflies archive adapter. No app command enables this module yet.
//! All requests use the documented GraphQL endpoint, on a worker owned by the
//! caller. Archive acquisition never grants permission to send context to a model.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::HashSet,
    io::Read,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};
use zeroize::Zeroizing;

pub const ENDPOINT: &str = "https://api.fireflies.ai/graphql";
pub const PAGE_SIZE: usize = 10;
pub const MAX_RESPONSE_BYTES: usize = 8 * 1024 * 1024;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const IDENTITY: &str = "query TalkQTEAccount { user { user_id } }";
const FIELDS: &str = "id title date dateString is_live sentences { index speaker_id speaker_name text raw_text start_time end_time } speakers { id name } summary { action_items keywords outline overview shorthand_bullet notes gist bullet_gist short_summary short_overview meeting_type topics_discussed transcript_chapters } meeting_info { fred_joined silent_meeting summary_status }";

/// Explicit local acquisition scope, not the provider key's server-side scope.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Selection {
    OwnedMeetings,
    AllAccessibleMeetings,
}

/// The provider filters transcript creation, not the actual meeting date.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DateWindow {
    Last30CreationDays,
    AllAvailableCreationDates,
}
const THIRTY_DAYS_MS: i64 = 30 * 24 * 60 * 60 * 1000;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreationBounds {
    pub from_ms: i64,
    pub to_ms: i64,
}

/// Opaque to the UI. Never persist or log credentials with checkpoint data.
pub struct ApiKey(Zeroizing<String>);
impl ApiKey {
    pub fn new(value: String) -> Result<Self, Error> {
        let value = Zeroizing::new(value);
        if value.is_empty()
            || value.len() > 4096
            || value
                .bytes()
                .any(|b| b.is_ascii_control() || b.is_ascii_whitespace())
        {
            return Err(Error::Authentication);
        }
        Ok(Self(value))
    }
}
impl std::fmt::Debug for ApiKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ApiKey(redacted)")
    }
}

/// Fixed, content-free errors. Never expose a response body, URL or token.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    Authentication,
    Forbidden,
    PlanRestricted,
    NotFound,
    Unavailable,
    InvalidResponse,
    TooLarge,
    Cancelled,
    WrongScope,
    /// Retry no earlier than this instant. Includes daily limits, never capped
    /// to a shorter wait. Caller persists its backoff; this module never sleeps.
    RateLimited {
        retry_at_ms: i64,
    },
}

pub struct Reply {
    pub status: u16,
    pub retry_after_seconds: Option<u64>,
    pub reset_seconds: Option<u64>,
    pub body: Vec<u8>,
}
pub trait Transport {
    fn post(&mut self, key: &ApiKey, request: &Value) -> Result<Reply, Error>;
}
pub struct Network;
impl Transport for Network {
    fn post(&mut self, key: &ApiKey, request: &Value) -> Result<Reply, Error> {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(REQUEST_TIMEOUT))
            .https_only(true)
            .http_status_as_error(false)
            .max_redirects(0)
            .user_agent("TalkQTE")
            .build()
            .into();
        let response = agent
            .post(ENDPOINT)
            .header("Authorization", &format!("Bearer {}", key.0.as_str()))
            .send_json(request)
            .map_err(|_| Error::Unavailable)?;
        let status = response.status().as_u16();
        let seconds = |name: &str| {
            response
                .headers()
                .get(name)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.parse().ok())
        };
        let retry_after_seconds = seconds("retry-after");
        let reset_seconds = seconds("x-ratelimit-reset");
        let mut body = Vec::new();
        response
            .into_body()
            .into_reader()
            .take(MAX_RESPONSE_BYTES as u64 + 1)
            .read_to_end(&mut body)
            .map_err(|_| Error::Unavailable)?;
        if body.len() > MAX_RESPONSE_BYTES {
            return Err(Error::TooLarge);
        }
        Ok(Reply {
            status,
            retry_after_seconds,
            reset_seconds,
            body,
        })
    }
}

/// Clones can retire an in-flight adapter without waiting for network I/O.
/// A sent HTTP request is not recalled; its result is discarded. The owner
/// must subsequently call disconnect/drop to wipe the retained key.
#[derive(Clone, Default)]
pub struct Retirement(Arc<AtomicBool>);
impl Retirement {
    pub fn retire(&self) {
        self.0.store(true, Ordering::SeqCst);
    }
    fn check(&self) -> Result<(), Error> {
        if self.0.load(Ordering::SeqCst) {
            Err(Error::Cancelled)
        } else {
            Ok(())
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Scope {
    pub account_id: String,
    pub selection: Selection,
    pub date_window: DateWindow,
}

/// Offset pagination is not a consistent snapshot or an edit/deletion feed.
/// Restart from zero after reaching the end; never infer deletion by omission.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Checkpoint {
    pub scope: Scope,
    pub skip: u32,
    pub creation_bounds: Option<CreationBounds>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Meeting {
    pub source_id: String,
    pub title: String,
    /// Fireflies defines `date` as transcript creation, NOT meeting start.
    pub provider_created_at_ms: Option<i64>,
    pub provider_date_string: Option<String>,
    pub meeting_date: Option<String>,
    pub meeting_timezone: Option<String>,
    pub provider_updated_at_ms: Option<i64>,
    /// Complete requested fields, retaining sentence IDs/timing/speakers and
    /// summary structure, without a 2,000-character context excerpt cutoff.
    pub content: Value,
    pub coverage: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Page {
    pub scope: Scope,
    pub meetings: Vec<Meeting>,
    pub next: Option<Checkpoint>,
    pub deferred_live_ids: Vec<String>,
    pub coverage: Vec<String>,
}

pub struct Adapter<T> {
    transport: T,
    key: Option<ApiKey>,
    scope: Scope,
    retirement: Retirement,
    retry_not_before_ms: Option<i64>,
}
impl<T: Transport> Adapter<T> {
    /// Call only after the person approves archive acquisition and retention
    /// for this explicit selection. Identity comes from the key, not the UI.
    pub fn connect(
        mut transport: T,
        key: ApiKey,
        selection: Selection,
        date_window: DateWindow,
        retirement: Retirement,
        now_ms: i64,
    ) -> Result<Self, Error> {
        retirement.check()?;
        let data = request(
            &mut transport,
            &key,
            &retirement,
            IDENTITY,
            json!({}),
            now_ms,
        )?;
        let account_id = identifier(data.pointer("/user/user_id"))?.to_owned();
        retirement.check()?;
        Ok(Self {
            transport,
            key: Some(key),
            scope: Scope {
                account_id,
                selection,
                date_window,
            },
            retirement,
            retry_not_before_ms: None,
        })
    }
    pub fn scope(&self) -> &Scope {
        &self.scope
    }

    /// This namespace is the authenticated account API view, not a team claim.
    /// AllAccessibleMeetings is broader than OwnedMeetings only by explicit
    /// selection; changing it cannot reuse a catalog or checkpoint.
    pub fn catalog_scope(&self) -> crate::integration_catalog::Scope {
        crate::integration_catalog::Scope {
            provider: "fireflies".into(),
            account_id: self.scope.account_id.clone(),
            workspace_id: self.scope.account_id.clone(),
            access_scope: format!(
                "{}:{}",
                match self.scope.selection {
                    Selection::OwnedMeetings => "ownedMeetings",
                    Selection::AllAccessibleMeetings => "allAccessibleMeetings",
                },
                match self.scope.date_window {
                    DateWindow::Last30CreationDays => "last30CreationDays",
                    DateWindow::AllAvailableCreationDates => "allAvailableCreationDates",
                }
            ),
        }
    }

    /// Worker-side half of the shared sync transaction. The host first calls
    /// Sync::begin, releases its lock, calls this, then reacquires the lock for
    /// Sync::finish. Only finish may commit, and it rejects retired tickets.
    /// Opening a catalog/connecting this adapter does not enable Sync.
    pub fn fetch_ticket(
        &mut self,
        ticket: &crate::integration_catalog::Ticket,
        now_ms: u64,
    ) -> Result<crate::integration_catalog::SyncPage, crate::integration_catalog::Failure> {
        use crate::integration_catalog::{Component, Failure, SourceRecord, SyncPage};
        if ticket.scope != self.catalog_scope() {
            return Err(Failure::Unauthorized);
        }
        let checkpoint: Option<Checkpoint> = ticket
            .cursor
            .as_ref()
            .map(|cursor| serde_json::from_str(cursor).map_err(|_| Failure::Unsupported))
            .transpose()?;
        let now = i64::try_from(now_ms).map_err(|_| Failure::Unsupported)?;
        let page = self
            .page(checkpoint.as_ref(), now)
            .map_err(|error| match error {
                Error::Authentication | Error::Forbidden | Error::WrongScope => {
                    Failure::Unauthorized
                }
                Error::Unavailable => Failure::Transient,
                Error::RateLimited { retry_at_ms } => Failure::RateLimited {
                    retry_after_ms: retry_at_ms.saturating_sub(now).max(0) as u64,
                },
                _ => Failure::Unsupported,
            })?;
        let records = page
            .meetings
            .into_iter()
            .map(|meeting| {
                let mut components = Vec::new();
                for (field, kind) in [
                    ("sentences", "transcriptJson"),
                    ("summary", "summaryJson"),
                    ("speakers", "speakersJson"),
                    ("meeting_info", "meetingInfoJson"),
                ] {
                    if let Some(value) = meeting.content.get(field).filter(|v| !v.is_null()) {
                        components.push(Component {
                            kind: kind.into(),
                            text: value.to_string(),
                        });
                    }
                }
                if let Some(date) = meeting.provider_date_string {
                    components.push(Component {
                        kind: "providerDateString".into(),
                        text: date,
                    });
                }
                SourceRecord {
                    source_id: meeting.source_id,
                    title: meeting.title,
                    meeting_date: None,
                    date_basis: None,
                    provider_created_at_ms: meeting.provider_created_at_ms,
                    provider_updated_at_ms: None,
                    components,
                    coverage: meeting.coverage,
                }
            })
            .collect();
        let mut coverage: Vec<String> = [
            "accountScoped",
            "noWorkspaceBinding",
            "offsetScanNotSnapshot",
            "accessibleHistoryOnly",
            "providerCreationDateNotMeetingDate",
            "noDeletionFeed",
            "appOutputsAndCustomSummarySectionsNotImported",
            "mediaNotImported",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect();
        if !page.deferred_live_ids.is_empty() {
            coverage.push("liveRecordsDeferred".into());
        }
        coverage.push(
            match self.scope.date_window {
                DateWindow::Last30CreationDays => "last30TranscriptCreationDaysNotMeetingDays",
                DateWindow::AllAvailableCreationDates => "allAvailableCreationDatesRequested",
            }
            .into(),
        );
        Ok(SyncPage {
            scope: self.catalog_scope(),
            records,
            withdrawn_ids: vec![],
            next_cursor: page
                .next
                .map(|c| serde_json::to_string(&c).map_err(|_| Failure::Unsupported))
                .transpose()?,
            coverage,
        })
    }
    pub fn disconnect(&mut self) {
        self.retirement.retire();
        self.key = None;
    }

    /// One bounded page per call; &mut prevents concurrent requests. The
    /// caller commits content and checkpoint atomically, then schedules the
    /// next page according to its opt-in, quota and lifecycle state.
    pub fn page(&mut self, checkpoint: Option<&Checkpoint>, now_ms: i64) -> Result<Page, Error> {
        self.retirement.check()?;
        let skip = match checkpoint {
            Some(c) if c.scope == self.scope && c.skip <= i32::MAX as u32 - PAGE_SIZE as u32 => {
                c.skip
            }
            Some(_) => return Err(Error::WrongScope),
            None => 0,
        };
        let creation_bounds = match (self.scope.date_window, checkpoint) {
            (DateWindow::AllAvailableCreationDates, Some(c)) if c.creation_bounds.is_some() => {
                return Err(Error::WrongScope)
            }
            (DateWindow::AllAvailableCreationDates, _) => None,
            (DateWindow::Last30CreationDays, Some(c)) => {
                let bounds = c.creation_bounds.as_ref().ok_or(Error::WrongScope)?;
                if bounds.from_ms < 0
                    || bounds.to_ms.checked_sub(bounds.from_ms) != Some(THIRTY_DAYS_MS)
                {
                    return Err(Error::WrongScope);
                }
                Some(bounds.clone())
            }
            (DateWindow::Last30CreationDays, None) => Some(CreationBounds {
                from_ms: now_ms
                    .checked_sub(THIRTY_DAYS_MS)
                    .filter(|v| *v >= 0)
                    .ok_or(Error::WrongScope)?,
                to_ms: now_ms,
            }),
        };
        let iso = |ms| {
            chrono::DateTime::from_timestamp_millis(ms)
                .map(|d| d.to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
                .ok_or(Error::WrongScope)
        };
        let from = creation_bounds
            .as_ref()
            .map(|b| iso(b.from_ms))
            .transpose()?;
        let to = creation_bounds.as_ref().map(|b| iso(b.to_ms)).transpose()?;
        let query = format!("query TalkQTEArchive($limit: Int, $skip: Int, $mine: Boolean, $from: DateTime, $to: DateTime) {{ transcripts(limit: $limit, skip: $skip, mine: $mine, fromDate: $from, toDate: $to) {{ {FIELDS} }} }}");
        let mine = match self.scope.selection {
            Selection::OwnedMeetings => Some(true),
            Selection::AllAccessibleMeetings => None,
        };
        let data = self.call(
            &query,
            json!({"limit": PAGE_SIZE, "skip": skip, "mine": mine, "from": from, "to": to}),
            now_ms,
        )?;
        let items = data
            .get("transcripts")
            .and_then(Value::as_array)
            .ok_or(Error::InvalidResponse)?;
        if items.len() > PAGE_SIZE {
            return Err(Error::InvalidResponse);
        }
        let mut seen = HashSet::new();
        let mut meetings = Vec::new();
        let mut deferred_live_ids = Vec::new();
        for item in items {
            let id = identifier(item.get("id"))?;
            if !seen.insert(id) {
                return Err(Error::InvalidResponse);
            }
            if let Some(bounds) = &creation_bounds {
                let date = item
                    .get("date")
                    .and_then(Value::as_f64)
                    .filter(|n| n.is_finite() && n.fract() == 0.0)
                    .ok_or(Error::InvalidResponse)?;
                if date < bounds.from_ms as f64 || date > bounds.to_ms as f64 {
                    return Err(Error::WrongScope);
                }
            }
            match item.get("is_live").and_then(Value::as_bool) {
                Some(true) => deferred_live_ids.push(id.to_owned()),
                Some(false) => meetings.push(map_meeting(item)?),
                None => return Err(Error::InvalidResponse),
            }
        }
        self.retirement.check()?;
        Ok(Page {
            scope: self.scope.clone(), meetings, deferred_live_ids,
            next: (items.len() == PAGE_SIZE).then(|| Checkpoint { scope: self.scope.clone(), skip: skip + PAGE_SIZE as u32, creation_bounds }),
            coverage: vec!["Accessible records only; offset scan is not proof of complete history.".into(),
                "No deletion or edit cursor; repeat scans are needed and omissions never mean deleted.".into(),
                "AI App outputs, custom summary sections, media and attachments are not acquired in this slice.".into()],
        })
    }

    /// Recheck a known catalog ID for edits or inaccessible content. Null means
    /// unavailable, not a confirmed deletion. Caller must withhold stale copies
    /// from fresh cue selection until checked, and retain their provenance.
    pub fn refresh(&mut self, source_id: &str, now_ms: i64) -> Result<Option<Meeting>, Error> {
        identifier(Some(&Value::String(source_id.into())))?;
        // Owned-only scope is checked by the same query filter before details;
        // a direct ID lookup cannot enforce that selection with this schema.
        if self.scope.selection == Selection::OwnedMeetings
            || self.scope.date_window == DateWindow::Last30CreationDays
        {
            return Err(Error::WrongScope);
        }
        let query =
            format!("query TalkQTERefresh($id: String!) {{ transcript(id: $id) {{ {FIELDS} }} }}");
        let data = self.call(&query, json!({"id": source_id}), now_ms)?;
        let item = data.get("transcript").ok_or(Error::InvalidResponse)?;
        if item.is_null() {
            return Ok(None);
        }
        if identifier(item.get("id"))? != source_id {
            return Err(Error::WrongScope);
        }
        if item.get("is_live").and_then(Value::as_bool) != Some(false) {
            return Err(Error::Unavailable);
        }
        let meeting = map_meeting(item)?;
        self.retirement.check()?;
        Ok(Some(meeting))
    }
    fn call(&mut self, query: &str, variables: Value, now_ms: i64) -> Result<Value, Error> {
        self.retirement.check()?;
        if let Some(retry_at_ms) = self.retry_not_before_ms.filter(|at| now_ms < *at) {
            return Err(Error::RateLimited { retry_at_ms });
        }
        let key = self.key.as_ref().ok_or(Error::Cancelled)?;
        let result = request(
            &mut self.transport,
            key,
            &self.retirement,
            query,
            variables,
            now_ms,
        );
        if let Err(Error::RateLimited { retry_at_ms }) = &result {
            self.retry_not_before_ms = Some(*retry_at_ms);
        }
        if matches!(result, Err(Error::Authentication | Error::Forbidden)) {
            self.disconnect();
        }
        result
    }
}

fn identifier(value: Option<&Value>) -> Result<&str, Error> {
    value
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty() && s.len() <= 256 && !s.chars().any(char::is_control))
        .ok_or(Error::InvalidResponse)
}

fn request<T: Transport>(
    transport: &mut T,
    key: &ApiKey,
    retirement: &Retirement,
    query: &str,
    variables: Value,
    now_ms: i64,
) -> Result<Value, Error> {
    retirement.check()?;
    let result = transport.post(key, &json!({"query": query, "variables": variables}));
    // A request already sent may consume quota even after retirement. Preserve
    // its fixed rate-limit metadata for Sync::finish; never accept late data.
    let reply = result?;
    if reply.body.len() > MAX_RESPONSE_BYTES {
        return Err(Error::TooLarge);
    }
    if reply.status == 401 {
        return Err(Error::Authentication);
    }
    if reply.status == 403 {
        return Err(Error::Forbidden);
    }
    if reply.status == 429 {
        let header_deadline = reply
            .retry_after_seconds
            .into_iter()
            .chain(reply.reset_seconds)
            .max()
            .map(|seconds| {
                now_ms.saturating_add(
                    i64::try_from(seconds)
                        .unwrap_or(i64::MAX)
                        .saturating_mul(1000),
                )
            });
        let body: Option<Value> = serde_json::from_slice(&reply.body).ok();
        let body_deadline = body
            .as_ref()
            .and_then(|b| b.get("errors"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|e| {
                e.pointer("/extensions/metadata/retryAfter")
                    .and_then(Value::as_i64)
            })
            .max();
        let retry_at_ms = header_deadline
            .into_iter()
            .chain(body_deadline)
            .max()
            .unwrap_or_else(|| now_ms.saturating_add(3_600_000));
        return Err(Error::RateLimited {
            retry_at_ms: retry_at_ms.max(now_ms.saturating_add(1000)),
        });
    }
    if reply.status >= 500 {
        return Err(Error::Unavailable);
    }
    if reply.status != 200 {
        return Err(Error::InvalidResponse);
    }
    let body: Value = serde_json::from_slice(&reply.body).map_err(|_| Error::InvalidResponse)?;
    if let Some(errors) = body.get("errors") {
        let errors = errors.as_array().ok_or(Error::InvalidResponse)?;
        if !errors.is_empty() {
            // GraphQL permits HTTP 200 with partial data. Never commit it.
            for error in errors {
                match error.pointer("/extensions/code").and_then(Value::as_str) {
                    Some("auth_failed" | "invalid_auth") => return Err(Error::Authentication),
                    Some(
                        "forbidden"
                        | "not_in_team"
                        | "account_cancelled"
                        | "require_elevated_privilege",
                    ) => return Err(Error::Forbidden),
                    Some("paid_required") => return Err(Error::PlanRestricted),
                    Some("object_not_found") => return Err(Error::NotFound),
                    Some("too_many_requests") => {
                        let retry = error
                            .pointer("/extensions/metadata/retryAfter")
                            .and_then(Value::as_i64)
                            .unwrap_or_else(|| now_ms.saturating_add(3_600_000));
                        return Err(Error::RateLimited {
                            retry_at_ms: retry.max(now_ms.saturating_add(1000)),
                        });
                    }
                    _ => (),
                }
            }
            return Err(Error::InvalidResponse);
        }
    }
    retirement.check()?;
    body.get("data")
        .filter(|v| v.is_object())
        .cloned()
        .ok_or(Error::InvalidResponse)
}

fn map_meeting(item: &Value) -> Result<Meeting, Error> {
    let source_id = identifier(item.get("id"))?.to_owned();
    let title = item
        .get("title")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty() && s.len() <= 4096)
        .ok_or(Error::InvalidResponse)?
        .to_owned();
    let provider_created_at_ms = match item.get("date") {
        None | Some(Value::Null) => None,
        Some(v) => {
            let n = v
                .as_f64()
                .filter(|n| {
                    n.is_finite() && *n >= 0.0 && *n <= 253_402_300_799_999.0 && n.fract() == 0.0
                })
                .ok_or(Error::InvalidResponse)?;
            Some(n as i64)
        }
    };
    let provider_date_string = match item.get("dateString") {
        None | Some(Value::Null) => None,
        Some(Value::String(s))
            if s.len() <= 64 && chrono::DateTime::parse_from_rfc3339(s).is_ok() =>
        {
            Some(s.clone())
        }
        _ => return Err(Error::InvalidResponse),
    };
    let mut coverage = vec![
        "Meeting start date and original timezone unknown; provider date is transcript creation."
            .into(),
        "No provider revision timestamp; freshness is a local fetch observation.".into(),
    ];
    let mut content = serde_json::Map::new();
    for name in ["sentences", "summary", "speakers", "meeting_info"] {
        let value = item.get(name).ok_or(Error::InvalidResponse)?;
        if value.is_null() {
            coverage.push(format!("{name} unavailable from provider."));
        } else if (name == "sentences" || name == "speakers") && !value.is_array()
            || (name == "summary" || name == "meeting_info") && !value.is_object()
        {
            return Err(Error::InvalidResponse);
        }
        content.insert(name.into(), value.clone());
    }
    Ok(Meeting {
        source_id,
        title,
        provider_created_at_ms,
        provider_date_string,
        meeting_date: None,
        meeting_timezone: None,
        provider_updated_at_ms: None,
        content: Value::Object(content),
        coverage,
    })
}

#[cfg(test)]
mod tests;
