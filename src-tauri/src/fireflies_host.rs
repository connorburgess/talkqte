//! App-owned Fireflies archive worker. No cue projection or provider approval.
//! Network and credential operations run outside the state lock. Restart is paused.
use crate::{fireflies as ff, integration_catalog as catalog};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use zeroize::Zeroizing;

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
    snapshot: u64,
    busy: bool,
    auto_sync: bool,
    once: bool,
    verified: bool,
    key_state: KeyState,
    error: Option<Error>,
}
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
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
    pub scope: catalog::Scope,
    pub snapshot: u64,
    pub total: usize,
    pub last_scan_at_ms: Option<u64>,
    pub entries: Vec<Metadata>,
}

pub struct Host {
    root: PathBuf,
    state: Mutex<State>,
    credential_gate: Mutex<()>,
    store: Box<dyn KeyStore>,
    factory: Box<dyn Factory>,
}
impl Host {
    /// Opens only local metadata. Never reads a credential or starts a connection.
    pub fn open(
        root: PathBuf,
        store: Box<dyn KeyStore>,
        factory: Box<dyn Factory>,
    ) -> Result<Self, Error> {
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
        Ok(Self {
            root,
            state: Mutex::new(State {
                saved,
                sync,
                session: None,
                retirement: ff::Retirement::default(),
                generation: 0,
                snapshot: 0,
                busy: false,
                auto_sync: false,
                once: false,
                verified: false,
                key_state,
                error: None,
            }),
            credential_gate: Mutex::new(()),
            store,
            factory,
        })
    }
    pub fn generation(&self) -> Result<u64, Error> {
        Ok(self.state.lock().map_err(|_| Error::Storage)?.generation)
    }
    pub fn status(&self) -> Result<Status, Error> {
        let s = self.state.lock().map_err(|_| Error::Storage)?;
        Ok(Status {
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
        })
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
        let _gate = self.credential_gate.try_lock().map_err(|_| Error::Busy)?;
        if self.store.kind() == "unavailable" {
            return Err(Error::CredentialStore);
        }
        let supplied = key.is_some();
        let (generation, retirement, previous) = {
            let mut s = self.state.lock().map_err(|_| Error::Storage)?;
            if s.generation != expected_generation {
                return Err(Error::Cancelled);
            }
            if s.busy {
                return Err(Error::Busy);
            }
            if now < s.saved.retry_at_ms {
                return Err(Error::NotDue);
            }
            retire(&mut s, true);
            s.busy = true;
            s.error = None;
            s.retirement = ff::Retirement::default();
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
                            persist(&self.root, &s.saved)?;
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
            if s.saved.scope.as_ref() != Some(&scope) {
                s.sync = None; // release the previous catalog lock before opening a new scope
                s.sync = Some(catalog::Sync::new(open_catalog(&self.root, &scope)?));
            }
            if s.sync.is_none() {
                s.sync = Some(catalog::Sync::new(open_catalog(&self.root, &scope)?));
            }
            s.saved.scope = Some(scope);
            s.saved.key_saved = true;
            persist(&self.root, &s.saved)?;
            s.session = Some(session);
            s.verified = true;
            s.key_state = KeyState::Saved;
            s.snapshot += 1;
            Ok(())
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
        }
        let mut s = self.state.lock().map_err(|_| Error::Storage)?;
        s.busy = false;
        // The credential gate still belongs to this attempt, so it must release
        // busy even after retirement. Only the current generation may publish
        // its setup error; a late quota was persisted independently above.
        if s.generation != generation {
            return Err(Error::Cancelled);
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
        result
    }
    pub fn start(&self, auto: bool, now: u64) -> Result<(), Error> {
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
        let scope = s.saved.scope.clone().ok_or(Error::NotConnected)?;
        let sync = s.sync.as_mut().ok_or(Error::NotConnected)?;
        sync.enable(&scope).map_err(|_| Error::Busy)?;
        s.auto_sync = auto;
        s.once = !auto;
        s.error = None;
        Ok(())
    }
    /// Immediate generation retirement; never waits for network or credential I/O.
    pub fn pause(&self) -> Result<(), Error> {
        let mut s = self.state.lock().map_err(|_| Error::Storage)?;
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
        Ok(())
    }
    pub fn retire_connection(&self) -> Result<u64, Error> {
        let mut s = self.state.lock().map_err(|_| Error::Storage)?;
        retire(&mut s, true);
        Ok(s.generation)
    }
    /// Call after retire_connection, on a blocking worker. Retained archive stays readable.
    pub fn forget_key(&self, generation: u64) -> Result<(), Error> {
        let _gate = self
            .credential_gate
            .lock()
            .map_err(|_| Error::CredentialStore)?;
        {
            if self.state.lock().map_err(|_| Error::Storage)?.generation != generation {
                return Err(Error::Cancelled);
            }
        }
        self.store.delete()?;
        let mut s = self.state.lock().map_err(|_| Error::Storage)?;
        s.saved.key_saved = false;
        s.key_state = KeyState::NotSet;
        persist(&self.root, &s.saved)
    }
    /// One bounded page; only the dedicated worker calls this. All I/O is outside
    /// the state lock until the catalog's atomic commit. Stop remains responsive.
    pub fn tick(&self, now: u64, finished_at: impl FnOnce() -> u64) -> bool {
        let mut stopped = false;
        let work = (|| {
            let mut s = self.state.lock().ok()?;
            if s.busy || !(s.auto_sync || s.once) || !s.verified || now < s.saved.retry_at_ms {
                return None;
            }
            let ticket = match s.sync.as_mut()?.begin(now) {
                Ok(ticket) => ticket,
                Err(catalog::Error::NotDue | catalog::Error::Busy) => return None,
                Err(_) => {
                    s.auto_sync = false;
                    s.once = false;
                    s.error = Some(Error::Unavailable);
                    stopped = true;
                    return None;
                }
            };
            let session = s.session.take()?;
            s.busy = true;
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
            return false;
        };
        if let Some(deadline) = rate {
            s.saved.retry_at_ms = s.saved.retry_at_ms.max(deadline);
            if persist(&self.root, &s.saved).is_err() {
                s.error = Some(Error::Storage);
                s.auto_sync = false;
                s.once = false;
            }
        }
        let finish = s
            .sync
            .as_mut()
            .map(|sync| sync.finish(&ticket, result, finished));
        s.busy = false;
        s.snapshot += 1;
        // Even a retired ticket's quota is committed by Sync::finish above.
        if s.verified {
            s.session = Some(session);
        }
        if generation != s.generation {
            return true;
        }
        if finish.is_some_and(|r| r.is_err()) {
            s.error = Some(Error::Storage);
            s.auto_sync = false;
            s.once = false;
        }
        let status = s.sync.as_ref().map(catalog::Sync::status);
        if let Some(status) = status {
            if matches!(status.state, catalog::SyncState::ReconnectRequired) {
                retire(&mut s, true);
                s.key_state = KeyState::Rejected;
                s.error = Some(Error::Authentication);
            } else if matches!(status.state, catalog::SyncState::Failed) {
                s.auto_sync = false;
                s.once = false;
            } else if s.once && status.state == catalog::SyncState::Ready && completed_scan {
                s.once = false;
                if let Some(sync) = &mut s.sync {
                    sync.stop(false);
                }
            }
        }
        true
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
            if host.tick(now_ms(), now_ms) {
                if let Ok(status) = host.status() {
                    changed(status);
                }
            }
        });
    }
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
#[cfg(test)]
mod tests;
