//! App-owned Fireflies archive worker. No cue projection or provider approval.
//! Network and credential operations run outside the state lock. Restart is paused.
use crate::{fireflies as ff, integration_catalog as catalog};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fmt::Write as _,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{Arc, Condvar, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use zeroize::Zeroizing;

/// Largest integer representable without precision loss in JavaScript (`Number.MAX_SAFE_INTEGER`).
pub const MAX_SAFE_REVISION: u64 = 9_007_199_254_740_991;

/// Revision slots reserved exclusively for settling already-admitted operations
/// and retiring active sessions/credentials once the admission ceiling is reached.
///
/// Proof of worst-case post-admission mutating lock transactions once
/// `revision >= ADMISSION_MAX_REVISION` blocks all new `connect`, `start`, and
/// `tick` page-fetch admissions (with repeated no-op `pause`, `retire_connection`,
/// and `forget_key` calls in the reserve zone made idempotent):
///
/// 1. At most one in-flight admitted operation exists (`busy == true`, since
///    `connect` and `tick` are mutually exclusive on `busy`):
///    - In-flight `connect`: at most 3 settlement lock transactions:
///      (a) late `RateLimited` quota persistence OR catalog/key/session acceptance
///      (including partial mutation if `open_catalog`/`persist` fails),
///      (b) post-failure credential cleanup (`result.is_err() && key_written`),
///      (c) terminal `busy = false` / error / `key_state` settlement.
///    - In-flight local archive deletion (also holds `busy`): exactly 1
///      settlement lock transaction (reopen the empty catalog and report).
///    - In-flight `tick`: at most 1 settlement lock transaction (page/quota/auth
///      settlement, which also disables continuing `auto_sync`/`once` opt-in in
///      the same lock once `revision >= ADMISSION_MAX_REVISION`).
///    - No in-flight operation, but pending `auto_sync`/`once` opt-in hits
///      `tick` terminal exhaustion: at most 1 lock transaction.
///
///    Maximum across these mutually exclusive cases = 3.
/// 2. Explicit `pause()` while active opt-in or an unretired connect/sync exists:
///    at most 1 transaction (subsequent calls in the reserve zone are idempotent).
/// 3. Explicit `retire_connection()` (Disconnect) while connected, busy, or sync
///    is not yet `Disconnected`: at most 1 transaction (subsequent calls in the
///    reserve zone are idempotent while still returning current `generation`).
/// 4. Explicit `forget_key(generation)` while `saved.key_saved` or
///    `key_state != KeyState::NotSet`: at most 1 transaction (subsequent calls in
///    the reserve zone after key state is cleared are idempotent).
///
/// Total worst-case reserve needed = 3 + 1 + 1 + 1 = 6.
pub const RETIREMENT_RESERVE: u64 = 6;

/// Highest revision reachable by admitting new work (`connect`, `start`, or a
/// new `tick` page fetch). `connect` and `tick` refuse new admission once
/// `revision >= ADMISSION_MAX_REVISION`; `start` additionally requires room for
/// at least one subsequent `tick` admission (`revision + 1 < ADMISSION_MAX_REVISION`)
/// so it never enables continuing opt-in that cannot start a page fetch.
pub const ADMISSION_MAX_REVISION: u64 = MAX_SAFE_REVISION - RETIREMENT_RESERVE;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Error {
    Busy,
    Cancelled,
    Storage,
    CredentialStore,
    MissingKey,
    InvalidKey,
    Authentication,
    ScopeChanged,
    NotConnected,
    NotDue,
    InvalidPage,
    StalePage,
    Unavailable,
    NotFound,
    Withheld,
    DeleteIncomplete,
}
impl Error {
    pub fn message(self) -> &'static str {
        match self {
    Self::Busy => "A Fireflies operation is still finishing.", Self::Cancelled => "The Fireflies operation was stopped.",
    Self::Storage => "The local Fireflies archive is unavailable.", Self::CredentialStore => "The Fireflies credential store is unavailable.",
    Self::MissingKey => "Enter a Fireflies API key.", Self::InvalidKey => "The Fireflies API key format is invalid.",
    Self::Authentication => "Fireflies did not authorize this credential. Reconnect explicitly.",
    Self::ScopeChanged => "The Fireflies account or acquisition scope changed. Connect with the intended key and scope.",
    Self::NotConnected => "Connect Fireflies before starting a scan.", Self::NotDue => "The Fireflies retry deadline has not passed.",
    Self::InvalidPage => "Choose a page of at most 100 archive records.", Self::StalePage => "The archive changed. Restart the listing.",
    Self::Unavailable => "Fireflies is unavailable. Try again later.",
    Self::NotFound => "This meeting is no longer in the local Fireflies archive. Refresh the list.",
    Self::Withheld => "Fireflies reports this meeting as unavailable, so its stored summary is withheld.",
    Self::DeleteIncomplete => "Some local Fireflies files could not be deleted. Try again.",
}
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum KeyState {
    NotSet,
    Saved,
    Rejected,
    Unreadable,
}

pub trait KeyStore: Send + Sync {
    fn kind(&self) -> &'static str;
    fn get(&self) -> Result<Option<Zeroizing<String>>, Error>;
    fn set(&self, key: &str) -> Result<(), Error>;
    fn delete(&self) -> Result<(), Error>;
}
pub trait Session: Send {
    fn scope(&self) -> catalog::Scope;
    fn fetch(
        &mut self,
        ticket: &catalog::Ticket,
        now: u64,
    ) -> Result<catalog::SyncPage, catalog::Failure>;
}
impl<T: ff::Transport + Send> Session for ff::Adapter<T> {
    fn scope(&self) -> catalog::Scope {
        self.catalog_scope()
    }
    fn fetch(
        &mut self,
        ticket: &catalog::Ticket,
        now: u64,
    ) -> Result<catalog::SyncPage, catalog::Failure> {
        self.fetch_ticket(ticket, now)
    }
}
pub trait Factory: Send + Sync {
    fn connect(
        &self,
        key: Zeroizing<String>,
        selection: ff::Selection,
        window: ff::DateWindow,
        retirement: ff::Retirement,
        now: u64,
    ) -> Result<Box<dyn Session>, ff::Error>;
}
pub struct NetworkFactory;
impl Factory for NetworkFactory {
    fn connect(
        &self,
        key: Zeroizing<String>,
        selection: ff::Selection,
        window: ff::DateWindow,
        retirement: ff::Retirement,
        now: u64,
    ) -> Result<Box<dyn Session>, ff::Error> {
        let key = ff::ApiKey::new(key.to_string())?;
        Ok(Box::new(ff::Adapter::connect(
            ff::Network,
            key,
            selection,
            window,
            retirement,
            i64::try_from(now).map_err(|_| ff::Error::InvalidResponse)?,
        )?))
    }
}
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Saved {
    scope: Option<catalog::Scope>,
    key_saved: bool,
    retry_at_ms: u64,
}
struct State {
    saved: Saved,
    sync: Option<catalog::Sync>,
    session: Option<Box<dyn Session>>,
    retirement: ff::Retirement,
    generation: u64,
    revision: u64,
    snapshot: u64,
    busy: bool,
    auto_sync: bool,
    once: bool,
    verified: bool,
    key_state: KeyState,
    error: Option<Error>,
    pause_retired: bool,
    disconnect_retired: bool,
    /// Revision of the latest Stop, Disconnect, setup or authorization
    /// retirement. A body read requested before it, or still finishing when it
    /// moved, is retired instead of returned.
    read_fence: u64,
    /// Kinds of local archive file the last deletion could not remove; empty
    /// after a complete deletion. Never paths or record content.
    delete_failures: Vec<&'static str>,
    /// Set once an update restart asked for the archive; admits no new work.
    released: bool,
}
impl State {
    fn fence_reads(&mut self) {
        self.read_fence = self.revision;
    }
    fn can_admit(&self) -> bool {
        !self.released && self.revision < ADMISSION_MAX_REVISION
    }
    fn can_admit_start(&self) -> bool {
        !self.released
            && self
                .revision
                .checked_add(1)
                .is_some_and(|next| next < ADMISSION_MAX_REVISION)
    }
    fn bump_admission(&mut self) -> Result<(), Error> {
        let next = self
            .revision
            .checked_add(1)
            .filter(|&n| n <= ADMISSION_MAX_REVISION)
            .ok_or(Error::Unavailable)?;
        self.revision = next;
        Ok(())
    }
    fn bump_settlement(&mut self) -> Result<(), Error> {
        let next = self
            .revision
            .checked_add(1)
            .filter(|&n| n <= MAX_SAFE_REVISION)
            .ok_or(Error::Unavailable)?;
        self.revision = next;
        Ok(())
    }
}
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub lifetime: String,
    pub revision: u64,
    pub backend_activated: bool,
    pub key_state: KeyState,
    pub key_store_kind: &'static str,
    pub credential_verified: bool,
    pub scope: Option<catalog::Scope>,
    pub access_scope: Option<String>,
    pub auto_sync_opt_in: bool,
    pub status: Option<catalog::Status>,
    pub error: Option<Error>,
    pub retry_not_before_ms: u64,
    /// Body reads requested at an older revision are retired by the host.
    pub body_read_fence: u64,
    /// Kinds of local archive file the last deletion left behind.
    pub delete_failures: Vec<&'static str>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Metadata {
    pub source_id: String,
    pub title: String,
    pub meeting_date: Option<String>,
    pub date_basis: Option<String>,
    pub provider_created_at_ms: Option<i64>,
    pub provider_updated_at_ms: Option<i64>,
    pub imported_at_ms: u64,
    pub fetched_at_ms: u64,
    pub revision: u64,
    pub available: bool,
    pub component_kinds: Vec<String>,
    pub has_local_summary: bool,
    pub local_summary_revision: u64,
    pub coverage: Vec<String>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Listing {
    pub lifetime: String,
    pub revision: u64,
    pub scope: catalog::Scope,
    pub snapshot: u64,
    pub total: usize,
    pub last_scan_at_ms: Option<u64>,
    pub entries: Vec<Metadata>,
}

pub struct Host {
    lifetime: String,
    root: PathBuf,
    state: Mutex<State>,
    /// Signalled whenever an operation stops being in flight.
    idle: Condvar,
    credential_gate: Mutex<()>,
    store: Box<dyn KeyStore>,
    factory: Box<dyn Factory>,
    /// File removal used by archive deletion; tests substitute failures.
    remove_file: fn(&Path) -> std::io::Result<()>,
}
impl Host {
    /// Opens only local metadata. Never reads a credential or starts a connection.
    pub fn open(
        root: PathBuf,
        store: Box<dyn KeyStore>,
        factory: Box<dyn Factory>,
    ) -> Result<Self, Error> {
        let lifetime = fresh_lifetime()?;
        private_dir(&root)?;
        let saved: Saved = match fs::File::open(root.join("connection.json")) {
            Ok(file) => {
                let mut bytes = Vec::new();
                file.take(16385)
                    .read_to_end(&mut bytes)
                    .map_err(|_| Error::Storage)?;
                if bytes.len() > 16384 {
                    return Err(Error::Storage);
                }
                serde_json::from_slice(&bytes).map_err(|_| Error::Storage)?
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Saved::default(),
            Err(_) => return Err(Error::Storage),
        };
        let sync = saved
            .scope
            .as_ref()
            .map(|scope| open_catalog(&root, scope).map(catalog::Sync::new))
            .transpose()?;
        let key_state = if saved.key_saved {
            KeyState::Saved
        } else {
            KeyState::NotSet
        };
        let disconnect_retired = sync.is_none();
        Ok(Self {
            lifetime,
            root,
            state: Mutex::new(State {
                saved,
                sync,
                session: None,
                retirement: ff::Retirement::default(),
                generation: 0,
                revision: 0,
                snapshot: 0,
                busy: false,
                auto_sync: false,
                once: false,
                verified: false,
                key_state,
                error: None,
                pause_retired: true,
                disconnect_retired,
                read_fence: 0,
                delete_failures: Vec::new(),
                released: false,
            }),
            idle: Condvar::new(),
            credential_gate: Mutex::new(()),
            store,
            factory,
            remove_file: archive::unlink,
        })
    }
    pub fn generation(&self) -> Result<u64, Error> {
        Ok(self.state.lock().map_err(|_| Error::Storage)?.generation)
    }
    fn project_status(&self, s: &State) -> Status {
        Status {
            lifetime: self.lifetime.clone(),
            revision: s.revision,
            backend_activated: true,
            key_state: s.key_state,
            key_store_kind: self.store.kind(),
            credential_verified: s.verified,
            scope: s.saved.scope.clone(),
            access_scope: s.saved.scope.as_ref().map(|x| x.access_scope.clone()),
            auto_sync_opt_in: s.auto_sync,
            status: s.sync.as_ref().map(catalog::Sync::status),
            error: s.error,
            retry_not_before_ms: s.saved.retry_at_ms,
            body_read_fence: s.read_fence,
            delete_failures: s.delete_failures.clone(),
        }
    }
    pub fn status(&self) -> Result<Status, Error> {
        let s = self.state.lock().map_err(|_| Error::Storage)?;
        Ok(self.project_status(&s))
    }
    /// Explicit setup, never starts import. None means explicitly reuse the stored key.
    pub fn connect(
        &self,
        expected_generation: u64,
        key: Option<Zeroizing<String>>,
        selection: ff::Selection,
        window: ff::DateWindow,
        now: u64,
    ) -> Result<(), Error> {
        self.connect_status(expected_generation, key, selection, window, now)?
            .0
    }
    /// Explicit setup returning the atomically captured terminal `Status`.
    pub fn connect_status(
        &self,
        expected_generation: u64,
        key: Option<Zeroizing<String>>,
        selection: ff::Selection,
        window: ff::DateWindow,
        now: u64,
    ) -> Result<(Result<(), Error>, Status), Error> {
        let Ok(_gate) = self.credential_gate.try_lock() else {
            return Ok((Err(Error::Busy), self.status()?));
        };
        if self.store.kind() == "unavailable" {
            return Ok((Err(Error::CredentialStore), self.status()?));
        }
        let supplied = key.is_some();
        let (generation, retirement, previous) = {
            let mut s = self.state.lock().map_err(|_| Error::Storage)?;
            if s.generation != expected_generation {
                return Ok((Err(Error::Cancelled), self.project_status(&s)));
            }
            if s.busy {
                return Ok((Err(Error::Busy), self.project_status(&s)));
            }
            if now < s.saved.retry_at_ms {
                return Ok((Err(Error::NotDue), self.project_status(&s)));
            }
            if !s.can_admit() {
                return Ok((Err(Error::Unavailable), self.project_status(&s)));
            }
            retire(&mut s, true);
            s.busy = true;
            s.error = None;
            s.retirement = ff::Retirement::default();
            s.pause_retired = false;
            s.disconnect_retired = false;
            s.bump_admission()?;
            s.fence_reads();
            (s.generation, s.retirement.clone(), s.saved.scope.clone())
        };
        let mut key_written = false;
        let result = (|| {
            let key = match key {
                Some(k) => k,
                None => self.store.get()?.ok_or(Error::MissingKey)?,
            };
            ff::ApiKey::new(key.to_string()).map_err(|_| Error::InvalidKey)?;
            let session =
                match self
                    .factory
                    .connect(key.clone(), selection, window, retirement, now)
                {
                    Ok(session) => session,
                    Err(e) => {
                        if let ff::Error::RateLimited { retry_at_ms } = e {
                            let mut s = self.state.lock().map_err(|_| Error::Storage)?;
                            s.saved.retry_at_ms =
                                s.saved.retry_at_ms.max(retry_at_ms.max(0) as u64);
                            let persisted = persist(&self.root, &s.saved);
                            s.bump_settlement()?;
                            persisted?;
                        }
                        return Err(match e {
                            ff::Error::Authentication | ff::Error::Forbidden => {
                                Error::Authentication
                            }
                            ff::Error::Cancelled => Error::Cancelled,
                            ff::Error::RateLimited { .. } => Error::NotDue,
                            _ => Error::Unavailable,
                        });
                    }
                };
            let scope = session.scope();
            if !supplied
                && previous
                    .as_ref()
                    .is_some_and(|p| p.account_id != scope.account_id)
            {
                return Err(Error::ScopeChanged);
            }
            {
                let s = self.state.lock().map_err(|_| Error::Storage)?;
                if s.generation != generation {
                    return Err(Error::Cancelled);
                }
            }
            // Serialized with disconnect; a cancellation during the store write deletes
            // this key before releasing the gate, so a late save cannot reconnect.
            self.store.set(&key)?;
            key_written = true;
            let mut s = self.state.lock().map_err(|_| Error::Storage)?;
            if s.generation != generation {
                drop(s);
                self.store.delete()?;
                return Err(Error::Cancelled);
            }
            let mut mutated = false;
            let accept = (|| -> Result<(), Error> {
                if s.saved.scope.as_ref() != Some(&scope) {
                    s.sync = None; // release the previous catalog lock before opening a new scope
                    mutated = true;
                    s.sync = Some(catalog::Sync::new(open_catalog(&self.root, &scope)?));
                }
                if s.sync.is_none() {
                    s.sync = Some(catalog::Sync::new(open_catalog(&self.root, &scope)?));
                }
                s.saved.scope = Some(scope);
                s.saved.key_saved = true;
                mutated = true;
                persist(&self.root, &s.saved)?;
                s.session = Some(session);
                s.verified = true;
                s.key_state = KeyState::Saved;
                s.snapshot += 1;
                Ok(())
            })();
            if mutated {
                s.bump_settlement()?;
            }
            accept
        })();
        if result.is_err() && key_written {
            // A failed setup must not leave an unbound replacement credential.
            let deletion = self.store.delete();
            let mut s = self.state.lock().map_err(|_| Error::Storage)?;
            if deletion.is_ok() {
                s.saved.key_saved = false;
                s.key_state = KeyState::NotSet;
            } else {
                s.key_state = KeyState::Unreadable;
            }
            let _ = persist(&self.root, &s.saved);
            s.bump_settlement()?;
        }
        let mut s = self.state.lock().map_err(|_| Error::Storage)?;
        s.busy = false;
        self.idle.notify_all();
        // The credential gate still belongs to this attempt, so it must release
        // busy even after retirement. Only the current generation may publish
        // its setup error; a late quota was persisted independently above.
        if s.generation != generation {
            s.bump_settlement()?;
            return Ok((Err(Error::Cancelled), self.project_status(&s)));
        }
        if let Err(error) = result {
            s.error = Some(error);
            if error == Error::Authentication {
                s.key_state = KeyState::Rejected;
            }
            if error == Error::CredentialStore {
                s.key_state = KeyState::Unreadable;
            }
        }
        s.bump_settlement()?;
        let status = self.project_status(&s);
        Ok((result, status))
    }
    pub fn start(&self, auto: bool, now: u64) -> Result<(), Error> {
        self.start_status(auto, now).map(|_| ())
    }
    pub fn start_status(&self, auto: bool, now: u64) -> Result<Status, Error> {
        let mut s = self.state.lock().map_err(|_| Error::Storage)?;
        if s.busy {
            return Err(Error::Busy);
        }
        if !s.verified || s.session.is_none() {
            return Err(Error::NotConnected);
        }
        if now < s.saved.retry_at_ms {
            return Err(Error::NotDue);
        }
        if !s.can_admit_start() {
            return Err(Error::Unavailable);
        }
        let scope = s.saved.scope.clone().ok_or(Error::NotConnected)?;
        let sync = s.sync.as_mut().ok_or(Error::NotConnected)?;
        sync.enable(&scope).map_err(|_| Error::Busy)?;
        s.auto_sync = auto;
        s.once = !auto;
        s.error = None;
        s.pause_retired = false;
        s.disconnect_retired = false;
        s.bump_admission()?;
        Ok(self.project_status(&s))
    }
    /// Immediate generation retirement; never waits for network or credential I/O.
    pub fn pause(&self) -> Result<(), Error> {
        self.pause_status().map(|_| ())
    }
    pub fn pause_status(&self) -> Result<Status, Error> {
        let mut s = self.state.lock().map_err(|_| Error::Storage)?;
        let needs_pause = !s.pause_retired
            || s.auto_sync
            || s.once
            || s.sync.as_ref().is_some_and(|sync| {
                !matches!(
                    sync.status().state,
                    catalog::SyncState::Paused | catalog::SyncState::Disconnected
                )
            });
        if !s.can_admit() && !needs_pause {
            return Ok(self.project_status(&s));
        }
        // Pausing a pending connect must also retire its identity result.
        if !s.verified {
            retire(&mut s, false);
        } else {
            s.generation += 1;
            s.auto_sync = false;
            s.once = false;
            if let Some(sync) = &mut s.sync {
                sync.stop(false);
            }
        }
        s.pause_retired = true;
        s.bump_settlement()?;
        s.fence_reads();
        Ok(self.project_status(&s))
    }
    pub fn retire_connection(&self) -> Result<u64, Error> {
        self.retire_connection_status().map(|(g, _)| g)
    }
    pub fn retire_connection_status(&self) -> Result<(u64, Status), Error> {
        let mut s = self.state.lock().map_err(|_| Error::Storage)?;
        let needs_disconnect = !s.disconnect_retired
            || s.verified
            || s.session.is_some()
            || s.auto_sync
            || s.once
            || s.sync
                .as_ref()
                .is_some_and(|sync| sync.status().state != catalog::SyncState::Disconnected);
        if !s.can_admit() && !needs_disconnect {
            return Ok((s.generation, self.project_status(&s)));
        }
        retire(&mut s, true);
        s.pause_retired = true;
        s.disconnect_retired = true;
        s.bump_settlement()?;
        s.fence_reads();
        Ok((s.generation, self.project_status(&s)))
    }
    /// Call after retire_connection, on a blocking worker. Retained archive stays readable.
    pub fn forget_key(&self, generation: u64) -> Result<(), Error> {
        self.forget_key_status(generation)?.0
    }
    pub fn forget_key_status(&self, generation: u64) -> Result<(Result<(), Error>, Status), Error> {
        let _gate = self
            .credential_gate
            .lock()
            .map_err(|_| Error::CredentialStore)?;
        {
            let s = self.state.lock().map_err(|_| Error::Storage)?;
            if s.generation != generation {
                return Ok((Err(Error::Cancelled), self.project_status(&s)));
            }
        }
        if let Err(err) = self.store.delete() {
            return Ok((Err(err), self.status()?));
        }
        let mut s = self.state.lock().map_err(|_| Error::Storage)?;
        let changed = s.saved.key_saved || s.key_state != KeyState::NotSet;
        s.saved.key_saved = false;
        s.key_state = KeyState::NotSet;
        if s.can_admit() || changed {
            s.bump_settlement()?;
        }
        let persisted = persist(&self.root, &s.saved);
        let status = self.project_status(&s);
        Ok((persisted, status))
    }
    /// One bounded page; only the dedicated worker calls this. All I/O is outside
    /// the state lock until the catalog's atomic commit. Stop remains responsive.
    pub fn tick(&self, now: u64, finished_at: impl FnOnce() -> u64) -> bool {
        self.tick_status(now, finished_at).is_some()
    }
    pub fn tick_status(&self, now: u64, finished_at: impl FnOnce() -> u64) -> Option<Status> {
        let mut stopped = None;
        let work = (|| {
            let mut s = self.state.lock().ok()?;
            if s.busy
                || !(s.auto_sync || s.once)
                || !s.verified
                || s.session.is_none()
                || now < s.saved.retry_at_ms
            {
                return None;
            }
            if !s.can_admit() {
                s.auto_sync = false;
                s.once = false;
                s.pause_retired = true;
                s.error = Some(Error::Unavailable);
                if let Some(sync) = &mut s.sync {
                    sync.stop(false);
                }
                let _ = s.bump_settlement();
                stopped = Some(self.project_status(&s));
                return None;
            }
            let ticket = match s.sync.as_mut()?.begin(now) {
                Ok(ticket) => ticket,
                Err(catalog::Error::NotDue | catalog::Error::Busy) => return None,
                Err(_) => {
                    s.auto_sync = false;
                    s.once = false;
                    s.pause_retired = true;
                    s.error = Some(Error::Unavailable);
                    let _ = s.bump_settlement();
                    stopped = Some(self.project_status(&s));
                    return None;
                }
            };
            let session = s.session.take()?;
            s.busy = true;
            s.pause_retired = false;
            s.disconnect_retired = false;
            s.bump_admission().ok()?;
            Some((ticket, session, s.generation))
        })();
        let Some((ticket, mut session, generation)) = work else {
            return stopped;
        };
        let result = session.fetch(&ticket, now);
        let finished = finished_at().max(now);
        let completed_scan = result.as_ref().is_ok_and(|page| page.next_cursor.is_none());
        let rate = match &result {
            Err(catalog::Failure::RateLimited { retry_after_ms }) => {
                Some(finished.saturating_add(*retry_after_ms))
            }
            _ => None,
        };
        let Ok(mut s) = self.state.lock() else {
            return None;
        };
        if let Some(deadline) = rate {
            s.saved.retry_at_ms = s.saved.retry_at_ms.max(deadline);
            if persist(&self.root, &s.saved).is_err() {
                s.error = Some(Error::Storage);
                s.auto_sync = false;
                s.once = false;
                s.pause_retired = true;
            }
        }
        let finish = s
            .sync
            .as_mut()
            .map(|sync| sync.finish(&ticket, result, finished));
        s.busy = false;
        self.idle.notify_all();
        s.snapshot += 1;
        // Even a retired ticket's quota is committed by Sync::finish above.
        if s.verified {
            s.session = Some(session);
        }
        if generation != s.generation {
            let _ = s.bump_settlement();
            return Some(self.project_status(&s));
        }
        if finish.is_some_and(|r| r.is_err()) {
            s.error = Some(Error::Storage);
            s.auto_sync = false;
            s.once = false;
            s.pause_retired = true;
        }
        let status = s.sync.as_ref().map(catalog::Sync::status);
        let mut reconnect_required = false;
        if let Some(status) = status {
            if matches!(status.state, catalog::SyncState::ReconnectRequired) {
                reconnect_required = true;
                retire(&mut s, true);
                s.pause_retired = true;
                s.disconnect_retired = true;
                s.key_state = KeyState::Rejected;
                s.error = Some(Error::Authentication);
            } else if matches!(status.state, catalog::SyncState::Failed) {
                s.auto_sync = false;
                s.once = false;
                s.pause_retired = true;
            } else if s.once && status.state == catalog::SyncState::Ready && completed_scan {
                s.once = false;
                s.pause_retired = true;
                if let Some(sync) = &mut s.sync {
                    sync.stop(false);
                }
            }
        }
        if (s.auto_sync || s.once) && !s.can_admit() {
            s.auto_sync = false;
            s.once = false;
            s.pause_retired = true;
            if let Some(sync) = &mut s.sync {
                sync.stop(false);
            }
            if s.error.is_none() {
                s.error = Some(Error::Unavailable);
            }
        }
        let _ = s.bump_settlement();
        if reconnect_required {
            s.fence_reads();
        }
        Some(self.project_status(&s))
    }
    pub fn list(
        &self,
        scope: &catalog::Scope,
        offset: u32,
        limit: u32,
        snapshot: Option<u64>,
    ) -> Result<Listing, Error> {
        if limit == 0 || limit > 100 {
            return Err(Error::InvalidPage);
        }
        let s = self.state.lock().map_err(|_| Error::Storage)?;
        if s.saved.scope.as_ref() != Some(scope) {
            return Err(Error::ScopeChanged);
        }
        if (offset > 0 && snapshot.is_none()) || snapshot.is_some_and(|v| v != s.snapshot) {
            return Err(Error::StalePage);
        }
        let sync = s.sync.as_ref().ok_or(Error::Storage)?;
        let entries = sync.catalog().entries();
        let offset = usize::try_from(offset).map_err(|_| Error::InvalidPage)?;
        Ok(Listing {
            lifetime: self.lifetime.clone(),
            revision: s.revision,
            scope: scope.clone(),
            snapshot: s.snapshot,
            total: entries.len(),
            last_scan_at_ms: sync.status().last_scan_at_ms,
            entries: entries
                .iter()
                .skip(offset)
                .take(limit as usize)
                .map(|e| Metadata {
                    source_id: e.source.source_id.clone(),
                    title: e.source.title.clone(),
                    meeting_date: e.source.meeting_date.clone(),
                    date_basis: e.source.date_basis.clone(),
                    provider_created_at_ms: e.source.provider_created_at_ms,
                    provider_updated_at_ms: e.source.provider_updated_at_ms,
                    imported_at_ms: e.imported_at_ms,
                    fetched_at_ms: e.fetched_at_ms,
                    revision: e.revision,
                    available: e.available,
                    component_kinds: e.source.components.iter().map(|c| c.kind.clone()).collect(),
                    has_local_summary: e.local_summary.is_some(),
                    local_summary_revision: e.local_summary_revision,
                    coverage: e.source.coverage.clone(),
                })
                .collect(),
        })
    }
    pub fn spawn(host: &Arc<Self>, changed: impl Fn(Status) + Send + 'static) {
        let weak = Arc::downgrade(host);
        std::thread::spawn(move || loop {
            std::thread::sleep(Duration::from_secs(1));
            let Some(host) = weak.upgrade() else {
                break;
            };
            if let Some(status) = host.tick_status(now_ms(), now_ms) {
                changed(status);
            }
        });
    }
}
fn fresh_lifetime() -> Result<String, Error> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|_| Error::Unavailable)?;
    let mut out = String::with_capacity(64);
    for byte in bytes {
        let _ = write!(&mut out, "{byte:02x}");
    }
    Ok(out)
}
fn retire(s: &mut State, disconnect: bool) {
    s.generation += 1;
    s.retirement.retire();
    s.session = None;
    s.verified = false;
    s.auto_sync = false;
    s.once = false;
    if let Some(sync) = &mut s.sync {
        sync.stop(disconnect);
    }
}
pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .min(u128::from(u64::MAX)) as u64
}
fn private_dir(root: &Path) -> Result<(), Error> {
    fs::create_dir_all(root).map_err(|_| Error::Storage)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(root, fs::Permissions::from_mode(0o700)).map_err(|_| Error::Storage)?;
    }
    Ok(())
}
fn open_catalog(root: &Path, scope: &catalog::Scope) -> Result<catalog::Catalog, Error> {
    if scope.provider != "fireflies" || scope.account_id != scope.workspace_id {
        return Err(Error::ScopeChanged);
    }
    let digest = Sha256::digest(serde_json::to_vec(scope).map_err(|_| Error::Storage)?);
    catalog::Catalog::open(&root.join(format!("{digest:x}")), scope.clone())
        .map_err(|_| Error::Storage)
}
fn persist(root: &Path, saved: &Saved) -> Result<(), Error> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let temporary = root.join("connection.pending");
    let mut file = options.open(&temporary).map_err(|_| Error::Storage)?;
    file.write_all(&serde_json::to_vec(saved).map_err(|_| Error::Storage)?)
        .map_err(|_| Error::Storage)?;
    file.sync_all().map_err(|_| Error::Storage)?;
    fs::rename(temporary, root.join("connection.json")).map_err(|_| Error::Storage)
}

/// First activation targets macOS. Other platforms fail closed, never use a file fallback.
pub struct SystemKeyStore;
impl KeyStore for SystemKeyStore {
    fn kind(&self) -> &'static str {
        if cfg!(target_os = "macos") {
            "keychain"
        } else {
            "unavailable"
        }
    }
    fn get(&self) -> Result<Option<Zeroizing<String>>, Error> {
        #[cfg(target_os = "macos")]
        {
            match security_framework::passwords::get_generic_password(
                "app.talkqte.fireflies",
                "api-key",
            ) {
                Ok(bytes) => {
                    let bytes = Zeroizing::new(bytes);
                    Ok(Some(Zeroizing::new(
                        std::str::from_utf8(&bytes)
                            .map_err(|_| Error::CredentialStore)?
                            .into(),
                    )))
                }
                Err(e) if e.code() == -25300 => Ok(None),
                Err(_) => Err(Error::CredentialStore),
            }
        }
        #[cfg(not(target_os = "macos"))]
        {
            Err(Error::CredentialStore)
        }
    }
    fn set(&self, key: &str) -> Result<(), Error> {
        #[cfg(target_os = "macos")]
        {
            security_framework::passwords::set_generic_password(
                "app.talkqte.fireflies",
                "api-key",
                key.as_bytes(),
            )
            .map_err(|_| Error::CredentialStore)
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = key;
            Err(Error::CredentialStore)
        }
    }
    fn delete(&self) -> Result<(), Error> {
        #[cfg(target_os = "macos")]
        {
            match security_framework::passwords::delete_generic_password(
                "app.talkqte.fireflies",
                "api-key",
            ) {
                Ok(()) => Ok(()),
                Err(e) if e.code() == -25300 => Ok(()),
                Err(_) => Err(Error::CredentialStore),
            }
        }
        #[cfg(not(target_os = "macos"))]
        {
            Err(Error::CredentialStore)
        }
    }
}
mod archive;
mod body;
mod release;
pub use body::{BodyPart, BodyRead, BodyReadRequest, SummarySection, MAX_BODY_READ_CHARS};
#[cfg(test)]
mod tests;
