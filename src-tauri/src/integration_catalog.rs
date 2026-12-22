//! Durable provider context, separate from ContextStore and model approval.
//! No production command opens this store yet. Adapters must establish a
//! provider-supported account/workspace binding before enabling a sync.

use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs::{self, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

const VERSION: u32 = 1;
pub const MAX_RECORDS: usize = 10_000;
pub const MAX_FILE_BYTES: u64 = 64 * 1024 * 1024;
pub const MAX_RECORD_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_PAGE_RECORDS: usize = 100;
const POLL_MS: u64 = 300_000;
const MAX_PAGES_PER_SCAN: usize = 1_000;
static OWNERS: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Scope {
    pub provider: String,
    pub account_id: String,
    /// An account-scoped API may use account_id here only when its adapter
    /// explicitly documents that scope; this does not prove workspace binding.
    pub workspace_id: String,
    /// Stable adapter selection, including filters and approved access breadth.
    pub access_scope: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Component {
    /// Adapter-defined stable label, e.g. privateNotes, summary, transcript.
    pub kind: String,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SourceRecord {
    pub source_id: String,
    pub title: String,
    /// Exact source date or RFC3339 timestamp, retaining its supplied offset.
    /// None means unknown, never the creation, update or import date.
    pub meeting_date: Option<String>,
    pub date_basis: Option<String>,
    pub provider_created_at_ms: Option<i64>,
    pub provider_updated_at_ms: Option<i64>,
    pub components: Vec<Component>,
    /// Fixed adapter labels for missing/limited content. Never server prose.
    pub coverage: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Entry {
    pub source: SourceRecord,
    pub imported_at_ms: u64,
    pub fetched_at_ms: u64,
    /// Local content revision, also changes for availability changes.
    pub revision: u64,
    pub available: bool,
    /// Local overlay; provider components remain intact through edits/revert.
    #[serde(default)]
    pub local_summary: Option<String>,
    #[serde(default)]
    pub local_summary_revision: u64,
}

#[derive(Clone, Debug)]
pub struct SyncPage {
    pub scope: Scope,
    pub records: Vec<SourceRecord>,
    /// Only explicit provider withdrawal evidence, never missing list rows.
    pub withdrawn_ids: Vec<String>,
    pub next_cursor: Option<String>,
    pub coverage: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    Invalid,
    Capacity,
    Storage,
    NewerVersion,
    Scope,
    Busy,
    NotDue,
    Stopped,
    CursorLoop,
    InUse,
    Conflict,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Disk {
    version: u32,
    scope: Scope,
    entries: Vec<Entry>,
    coverage: Vec<String>,
    /// Finished the accessible listing, not proof of complete provider history.
    last_scan_at_ms: Option<u64>,
    #[serde(default)]
    retry_not_before_ms: Option<u64>,
}

/// One owner per catalog folder, across processes. The lock belongs to the open
/// file, which a child process being started briefly shares, so closing our
/// descriptor alone could leave the folder locked until that child is running.
/// Releasing it explicitly frees it for every holder at once.
struct OwnerLock(fs::File);
impl OwnerLock {
    fn acquire(file: fs::File) -> Result<Self, Error> {
        file.try_lock().map_err(|_| Error::InUse)?;
        Ok(Self(file))
    }
}
impl Drop for OwnerLock {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

/// A caller-supplied app-data directory, never a path derived from source IDs.
/// Open fails closed on corruption, scope mismatch and newer formats.
pub struct Catalog {
    _lock: OwnerLock,
    dir: PathBuf,
    data: Disk,
}

fn label(value: &str) -> bool {
    !value.is_empty() && value.len() <= 256 && !value.chars().any(char::is_control)
}
fn labels(values: &[String]) -> bool {
    values.len() <= 32 && values.iter().all(|value| label(value))
}
fn valid_scope(scope: &Scope) -> bool {
    label(&scope.provider)
        && label(&scope.account_id)
        && label(&scope.workspace_id)
        && label(&scope.access_scope)
}
pub fn valid_source_date(value: &str) -> bool {
    crate::context::valid_date(value) || chrono::DateTime::parse_from_rfc3339(value).is_ok()
}
fn valid_record(record: &SourceRecord) -> bool {
    let mut kinds = HashSet::new();
    label(&record.source_id)
        && !record.title.trim().is_empty()
        && record.title.len() <= 4096
        && match (&record.meeting_date, &record.date_basis) {
            (None, None) => true,
            (Some(date), Some(basis)) => valid_source_date(date) && label(basis),
            _ => false,
        }
        && record.components.len() <= 32
        && record
            .components
            .iter()
            .all(|part| label(&part.kind) && kinds.insert(&part.kind))
        && record
            .components
            .iter()
            .map(|part| part.text.len())
            .sum::<usize>()
            <= MAX_RECORD_BYTES
        && labels(&record.coverage)
}

impl Catalog {
    pub fn open(dir: &Path, scope: Scope) -> Result<Self, Error> {
        if !valid_scope(&scope) {
            return Err(Error::Scope);
        }
        fs::create_dir_all(dir).map_err(|_| Error::Storage)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(dir, fs::Permissions::from_mode(0o700))
                .map_err(|_| Error::Storage)?;
        }
        let mut options = OpenOptions::new();
        options.read(true).write(true).create(true).truncate(false);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let lock = options
            .open(dir.join(".catalog.lock"))
            .map_err(|_| Error::Storage)?;
        let lock = OwnerLock::acquire(lock)?;
        let path = dir.join("catalog.json");
        let data = match fs::File::open(&path) {
            Ok(file) => {
                let mut bytes = Vec::new();
                file.take(MAX_FILE_BYTES + 1)
                    .read_to_end(&mut bytes)
                    .map_err(|_| Error::Storage)?;
                if bytes.len() as u64 > MAX_FILE_BYTES {
                    return Err(Error::Capacity);
                }
                // Check version before interpreting fields of a future format.
                let value: serde_json::Value =
                    serde_json::from_slice(&bytes).map_err(|_| Error::Invalid)?;
                if value
                    .get("version")
                    .and_then(|v| v.as_u64())
                    .is_some_and(|v| v > u64::from(VERSION))
                {
                    return Err(Error::NewerVersion);
                }
                let data: Disk = serde_json::from_value(value).map_err(|_| Error::Invalid)?;
                if data.version != VERSION {
                    return Err(Error::Invalid);
                }
                if data.scope != scope {
                    return Err(Error::Scope);
                }
                let mut ids = HashSet::new();
                if data.entries.len() > MAX_RECORDS
                    || !labels(&data.coverage)
                    || data.entries.iter().any(|entry| {
                        !valid_record(&entry.source)
                            || entry
                                .local_summary
                                .as_ref()
                                .is_some_and(|text| text.len() > MAX_RECORD_BYTES)
                            || entry.revision == 0
                            || entry.fetched_at_ms < entry.imported_at_ms
                            || !ids.insert(&entry.source.source_id)
                    })
                {
                    return Err(Error::Invalid);
                }
                data
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Disk {
                version: VERSION,
                scope,
                entries: vec![],
                coverage: vec![],
                last_scan_at_ms: None,
                retry_not_before_ms: None,
            },
            Err(_) => return Err(Error::Storage),
        };
        Ok(Self {
            _lock: lock,
            dir: dir.to_owned(),
            data,
        })
    }

    pub fn entries(&self) -> &[Entry] {
        &self.data.entries
    }
    pub fn scope(&self) -> &Scope {
        &self.data.scope
    }

    fn write(&self, data: &Disk) -> Result<(), Error> {
        let bytes = serde_json::to_vec(data).map_err(|_| Error::Invalid)?;
        if bytes.len() as u64 > MAX_FILE_BYTES {
            return Err(Error::Capacity);
        }
        fs::create_dir_all(&self.dir).map_err(|_| Error::Storage)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&self.dir, fs::Permissions::from_mode(0o700))
                .map_err(|_| Error::Storage)?;
        }
        let temp = self.dir.join(format!(
            ".catalog-{}-{}.tmp",
            std::process::id(),
            OWNERS.fetch_add(1, Ordering::Relaxed)
        ));
        let result = (|| {
            let mut options = OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            let mut file = options.open(&temp).map_err(|_| Error::Storage)?;
            file.write_all(&bytes).map_err(|_| Error::Storage)?;
            file.sync_all().map_err(|_| Error::Storage)?;
            fs::rename(&temp, self.dir.join("catalog.json")).map_err(|_| Error::Storage)?;
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(temp);
        }
        result
    }

    fn apply(&mut self, page: SyncPage, now_ms: u64) -> Result<(), Error> {
        if page.scope != self.data.scope {
            return Err(Error::Scope);
        }
        let mut ids = HashSet::new();
        if page.records.len() > MAX_PAGE_RECORDS
            || page.withdrawn_ids.len() > MAX_PAGE_RECORDS
            || !labels(&page.coverage)
            || page
                .records
                .iter()
                .any(|r| !valid_record(r) || !ids.insert(r.source_id.clone()))
            || page
                .withdrawn_ids
                .iter()
                .any(|id| !label(id) || !ids.insert(id.clone()))
        {
            return Err(Error::Invalid);
        }
        let mut data = self.data.clone();
        for mut source in page.records {
            if let Some(entry) = data
                .entries
                .iter_mut()
                .find(|e| e.source.source_id == source.source_id)
            {
                if let Some(old) = entry.source.provider_updated_at_ms {
                    if source.provider_updated_at_ms.is_none_or(|new| new < old) {
                        add_reason(&mut data.coverage, "olderOrUnknownRevision");
                        continue;
                    }
                }
                // A restricted/partial response must not replace a full transcript
                // with a summary. Retained components are explicitly unconfirmed;
                // a future reviewed projection must not treat them as fresh.
                for old in &entry.source.components {
                    match source
                        .components
                        .iter_mut()
                        .find(|part| part.kind == old.kind)
                    {
                        Some(part)
                            if !component_has_content(part) && component_has_content(old) =>
                        {
                            *part = old.clone();
                            add_reason(&mut source.coverage, "retainedComponentsNotConfirmed");
                        }
                        None => {
                            source.components.push(old.clone());
                            add_reason(&mut source.coverage, "retainedComponentsNotConfirmed");
                        }
                        _ => {}
                    }
                }
                if !valid_record(&source) {
                    return Err(Error::Capacity);
                }
                if entry.source != source || !entry.available {
                    entry.revision = entry.revision.checked_add(1).ok_or(Error::Capacity)?;
                    entry.source = source;
                    entry.available = true;
                }
                entry.fetched_at_ms = entry.fetched_at_ms.max(now_ms);
            } else {
                if data.entries.len() == MAX_RECORDS {
                    return Err(Error::Capacity);
                }
                data.entries.push(Entry {
                    source,
                    imported_at_ms: now_ms,
                    fetched_at_ms: now_ms,
                    revision: 1,
                    available: true,
                    local_summary: None,
                    local_summary_revision: 0,
                });
            }
        }
        for id in page.withdrawn_ids {
            if let Some(entry) = data.entries.iter_mut().find(|e| e.source.source_id == id) {
                if entry.available {
                    entry.available = false;
                    entry.revision = entry.revision.checked_add(1).ok_or(Error::Capacity)?;
                }
            }
        }
        for reason in page.coverage {
            add_reason(&mut data.coverage, &reason);
        }
        data.retry_not_before_ms = None;
        if page.next_cursor.is_none() {
            data.last_scan_at_ms = Some(now_ms);
        }
        self.write(&data)?;
        self.data = data;
        Ok(())
    }

    fn retain_retry_deadline(&mut self, deadline: u64) -> Result<(), Error> {
        let mut data = self.data.clone();
        data.retry_not_before_ms = Some(data.retry_not_before_ms.unwrap_or(0).max(deadline));
        self.write(&data)?;
        self.data = data;
        Ok(())
    }

    /// Optimistic local edit/revert. Neither operation changes provider text or
    /// authorizes generation/writeback. Both revisions bind any future draft.
    pub fn edit_summary(
        &mut self,
        id: &str,
        source_revision: u64,
        local_revision: u64,
        text: Option<String>,
    ) -> Result<(), Error> {
        if text
            .as_ref()
            .is_some_and(|text| text.len() > MAX_RECORD_BYTES)
        {
            return Err(Error::Capacity);
        }
        let mut data = self.data.clone();
        let entry = data
            .entries
            .iter_mut()
            .find(|entry| entry.source.source_id == id)
            .ok_or(Error::Invalid)?;
        if entry.revision != source_revision || entry.local_summary_revision != local_revision {
            return Err(Error::Conflict);
        }
        entry.local_summary = text;
        entry.local_summary_revision = entry
            .local_summary_revision
            .checked_add(1)
            .ok_or(Error::Capacity)?;
        self.write(&data)?;
        self.data = data;
        Ok(())
    }

    /// Explicit removal of retained content. The sync owner must stop first.
    pub fn delete_all(self) -> Result<(), Error> {
        match fs::remove_file(self.dir.join("catalog.json")) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(_) => Err(Error::Storage),
        }
    }
}
// Empty transport values are not authoritative component deletion. A future
// adapter contract must carry explicit component withdrawal before clearing one.
fn component_has_content(component: &Component) -> bool {
    !matches!(component.text.trim(), "" | "[]" | "{}" | "null")
}

fn add_reason(reasons: &mut Vec<String>, reason: &str) {
    if !reasons.iter().any(|r| r == reason) && reasons.len() < 32 {
        reasons.push(reason.into());
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SyncState {
    Paused,
    Ready,
    Fetching,
    Backoff,
    ReconnectRequired,
    Disconnected,
    Failed,
}

/// Metadata only: no credentials, note content, source IDs or account identity.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub state: SyncState,
    pub retained_count: usize,
    pub unavailable_count: usize,
    pub last_scan_at_ms: Option<u64>,
    pub next_attempt_at_ms: Option<u64>,
    pub coverage: Vec<String>,
    pub pages_in_scan: usize,
}

#[derive(Clone, Debug)]
pub struct Ticket {
    owner: u64,
    generation: u64,
    serial: u64,
    pub scope: Scope,
    pub cursor: Option<String>,
}
#[derive(Clone, Copy, Debug)]
pub enum Failure {
    Transient,
    RateLimited { retry_after_ms: u64 },
    Unauthorized,
    Unsupported,
}

/// One outstanding request even after cancellation: a timeout does not prove
/// network work ended. Host drives begin/finish; this module starts no timer.
pub struct Sync {
    catalog: Catalog,
    owner: u64,
    generation: u64,
    serial: u64,
    pending: Option<(u64, u64)>,
    state: SyncState,
    cursor: Option<String>,
    cursors: HashSet<String>,
    pages: usize,
    scan_started: bool,
    failures: u32,
    next_at: Option<u64>,
}
impl Sync {
    pub fn new(catalog: Catalog) -> Self {
        let next_at = catalog.data.retry_not_before_ms;
        Self {
            catalog,
            owner: OWNERS.fetch_add(1, Ordering::Relaxed),
            generation: 0,
            serial: 0,
            pending: None,
            state: SyncState::Paused,
            cursor: None,
            cursors: HashSet::new(),
            pages: 0,
            scan_started: false,
            failures: 0,
            next_at,
        }
    }
    pub fn catalog(&self) -> &Catalog {
        &self.catalog
    }
    pub fn edit_summary(
        &mut self,
        id: &str,
        source_revision: u64,
        local_revision: u64,
        text: Option<String>,
    ) -> Result<(), Error> {
        self.catalog
            .edit_summary(id, source_revision, local_revision, text)
    }

    pub fn status(&self) -> Status {
        let mut coverage = self.catalog.data.coverage.clone();
        if self.catalog.data.last_scan_at_ms.is_none() || self.scan_started {
            add_reason(&mut coverage, "scanIncomplete");
        }
        Status {
            state: self.state,
            retained_count: self.catalog.data.entries.len(),
            unavailable_count: self
                .catalog
                .data
                .entries
                .iter()
                .filter(|e| !e.available)
                .count(),
            last_scan_at_ms: self.catalog.data.last_scan_at_ms,
            next_attempt_at_ms: self.next_at,
            coverage,
            pages_in_scan: self.pages,
        }
    }
    /// Called only after explicit retention/sync approval and a verified binding.
    pub fn enable(&mut self, verified_scope: &Scope) -> Result<(), Error> {
        if verified_scope != self.catalog.scope() {
            return Err(Error::Scope);
        }
        if self.pending.is_some() {
            return Err(Error::Busy);
        }
        self.generation += 1;
        self.state = SyncState::Ready;
        self.cursor = None;
        self.cursors.clear();
        self.pages = 0;
        self.scan_started = false;
        self.failures = 0;
        self.next_at = self.catalog.data.retry_not_before_ms;
        Ok(())
    }
    pub fn stop(&mut self, disconnect: bool) {
        self.generation += 1;
        self.state = if disconnect {
            SyncState::Disconnected
        } else {
            SyncState::Paused
        };
        self.next_at = self.catalog.data.retry_not_before_ms;
    }
    pub fn begin(&mut self, now_ms: u64) -> Result<Ticket, Error> {
        if self.pending.is_some() {
            return Err(Error::Busy);
        }
        if !matches!(self.state, SyncState::Ready | SyncState::Backoff) {
            return Err(Error::Stopped);
        }
        if self.next_at.is_some_and(|next| now_ms < next) {
            return Err(Error::NotDue);
        }
        if !self.scan_started {
            self.pages = 0;
            self.scan_started = true;
        }
        if self.pages >= MAX_PAGES_PER_SCAN {
            self.state = SyncState::Failed;
            return Err(Error::Capacity);
        }
        self.serial += 1;
        self.pending = Some((self.generation, self.serial));
        self.state = SyncState::Fetching;
        Ok(Ticket {
            owner: self.owner,
            generation: self.generation,
            serial: self.serial,
            scope: self.catalog.scope().clone(),
            cursor: self.cursor.clone(),
        })
    }
    pub fn finish(
        &mut self,
        ticket: &Ticket,
        result: Result<SyncPage, Failure>,
        now_ms: u64,
    ) -> Result<(), Error> {
        if ticket.owner != self.owner || self.pending != Some((ticket.generation, ticket.serial)) {
            return Err(Error::Stopped);
        }
        self.pending = None;
        if ticket.generation != self.generation {
            // Cancellation retires content, not the provider's already incurred
            // quota. Keep a late rate-limit deadline for this exact scope.
            if let Err(Failure::RateLimited { retry_after_ms }) = result {
                self.catalog
                    .retain_retry_deadline(now_ms.saturating_add(retry_after_ms))?;
                self.next_at = self.catalog.data.retry_not_before_ms;
            }
            return Err(Error::Stopped);
        }
        match result {
            Ok(page) => {
                if page.scope != ticket.scope {
                    self.state = SyncState::ReconnectRequired;
                    return Err(Error::Scope);
                }
                if let Some(cursor) = &page.next_cursor {
                    if cursor.is_empty() || cursor.len() > 4096 || self.cursors.contains(cursor) {
                        self.state = SyncState::Failed;
                        return Err(Error::CursorLoop);
                    }
                }
                let next = page.next_cursor.clone();
                if let Err(error) = self.catalog.apply(page, now_ms) {
                    self.state = SyncState::Failed;
                    return Err(error);
                }
                self.pages += 1;
                if let Some(cursor) = &next {
                    self.cursors.insert(cursor.clone());
                }
                self.cursor = next;
                self.failures = 0;
                self.state = SyncState::Ready;
                self.next_at = self
                    .cursor
                    .is_none()
                    .then_some(now_ms.saturating_add(POLL_MS));
                if self.cursor.is_none() {
                    self.scan_started = false;
                    self.cursors.clear();
                }
                Ok(())
            }
            Err(Failure::Unauthorized) => {
                self.state = SyncState::ReconnectRequired;
                self.next_at = None;
                Ok(())
            }
            Err(Failure::Unsupported) => {
                self.state = SyncState::Failed;
                self.next_at = None;
                Ok(())
            }
            Err(failure) => {
                self.failures = self.failures.saturating_add(1);
                let backoff = 1_000_u64 << self.failures.min(8);
                let delay = match failure {
                    Failure::RateLimited { retry_after_ms } => backoff.max(retry_after_ms),
                    _ => backoff,
                };
                let deadline = now_ms.saturating_add(delay);
                if let Err(error) = self.catalog.retain_retry_deadline(deadline) {
                    self.state = SyncState::Failed;
                    return Err(error);
                }
                self.next_at = self.catalog.data.retry_not_before_ms;
                self.state = if self.failures >= 5 {
                    SyncState::Failed
                } else {
                    SyncState::Backoff
                };
                Ok(())
            }
        }
    }
}

#[cfg(test)]
mod tests;
