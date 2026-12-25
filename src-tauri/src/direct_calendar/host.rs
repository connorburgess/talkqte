//! App-owned accounts and publication guards. Lock order credential_gate -> state.
//! Neither guard is held through browser wait or transport. Bounded local writes
//! are serialized with publication; a failed rotation retires access fail-closed.
use super::{
    oauth::{self, BrowserFlow, Registration, Transport},
    sync::{self, Copy},
    tokens::{Store, Tokens},
    Calendar, Cancel, Error, Event, Provider, SeriesFingerprint, MAX_ACCOUNTS, MAX_CALENDARS,
    MAX_SELECTED,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
};

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Disk {
    accounts: Vec<Saved>,
    #[serde(default)]
    rate_until: [u64; 2],
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Saved {
    id: String,
    provider: Provider,
    label: String,
    calendars: Vec<Calendar>,
    disabled: bool,
}
pub trait Persistence: Send + Sync {
    fn load(&self) -> Result<Disk, Error>;
    fn save(&self, disk: &Disk) -> Result<(), Error>;
}
pub struct Files(pub PathBuf);
impl Persistence for Files {
    fn load(&self) -> Result<Disk, Error> {
        let p = self.0.join("accounts.json");
        let f = match fs::File::open(p) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Disk::default()),
            Err(_) => return Err(Error::Storage),
        };
        let mut b = Vec::new();
        f.take(65_537)
            .read_to_end(&mut b)
            .map_err(|_| Error::Storage)?;
        if b.len() > 65_536 {
            return Err(Error::Storage);
        }
        serde_json::from_slice(&b).map_err(|_| Error::Storage)
    }
    fn save(&self, disk: &Disk) -> Result<(), Error> {
        let b = serde_json::to_vec(disk).map_err(|_| Error::Storage)?;
        if b.len() > 65_536 {
            return Err(Error::Limit);
        }
        fs::create_dir_all(&self.0).map_err(|_| Error::Storage)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&self.0, fs::Permissions::from_mode(0o700))
                .map_err(|_| Error::Storage)?;
        }
        let temp = self.0.join(format!(".accounts-{}.tmp", oauth::random()?));
        let result = (|| {
            let mut options = fs::OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            let mut f = options.open(&temp).map_err(|_| Error::Storage)?;
            f.write_all(&b).map_err(|_| Error::Storage)?;
            f.sync_all().map_err(|_| Error::Storage)?;
            fs::rename(&temp, self.0.join("accounts.json")).map_err(|_| Error::Storage)
        })();
        if result.is_err() {
            let _ = fs::remove_file(temp);
        }
        result
    }
}
#[derive(Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum AccountState {
    Ready,
    Syncing,
    Stale,
    ReconnectRequired,
    DisconnectFailed,
}
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountStatus {
    pub id: String,
    pub provider: Provider,
    pub label: String,
    pub calendars: Vec<Calendar>,
    pub state: AccountState,
    pub last_synced_at: Option<u64>,
    pub last_issue: Option<String>,
    pub results_limited: bool,
    pub auto_sync_enabled: bool,
    /// The next automatic sync: the later of the schedule and any wait.
    pub next_sync_at: Option<u64>,
    /// When the provider's last requested wait ends. Kept once it has passed,
    /// so the reader compares it with the current time.
    pub wait_until: Option<u64>,
    /// Selected calendars with no copy yet. A loaded calendar with no events
    /// has one, so this tells an unloaded day from an empty one.
    pub calendars_not_loaded: usize,
}
#[derive(Serialize)]
pub struct ProviderStatus {
    pub provider: Provider,
    pub configured: bool,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Limits {
    max_accounts: usize,
    max_calendars: usize,
    max_selected_calendars: usize,
    max_events: usize,
    window_days: u32,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub lifetime: String,
    pub revision: u64,
    pub providers: Vec<ProviderStatus>,
    pub accounts: Vec<AccountStatus>,
    pub events: Vec<Event>,
    pub connecting: bool,
    pub connecting_provider: Option<Provider>,
    pub limits: Limits,
}
struct Account {
    saved: Saved,
    status: AccountState,
    issue: Option<Error>,
    last_synced: Option<u64>,
    generation: u64,
    operation: Option<(u64, Cancel)>,
    access: Option<Tokens>,
    copies: BTreeMap<String, Copy>,
    auto_sync: bool,
    next_due: u64,
}
struct State {
    revision: u64,
    accounts: Vec<Account>,
    pending: Option<(u64, Provider, Cancel)>,
    next: u64,
    connection_floor: u64,
    rate_until: [u64; 2],
}
impl State {
    fn touch(&mut self) -> Result<(), Error> {
        self.revision = self
            .revision
            .checked_add(1)
            .filter(|n| *n <= 9_007_199_254_740_991)
            .ok_or(Error::Limit)?;
        Ok(())
    }
}
pub struct Host {
    lifetime: String,
    state: Mutex<State>,
    credential_gate: Mutex<()>,
    store: Box<dyn Store>,
    disk: Box<dyn Persistence>,
    transport: Box<dyn Transport>,
    registrations: Vec<Registration>,
    /// **Suggest a series for repeating meetings**. Off until the saved
    /// setting is applied at launch; while off the sync does not ask which
    /// repeating event an occurrence belongs to and no copy holds it.
    series_hints: AtomicBool,
}
#[derive(Clone)]
pub struct Connection {
    id: u64,
    provider: Provider,
    cancel: Cancel,
}
#[derive(Clone)]
struct Operation {
    id: u64,
    account: String,
    generation: u64,
    provider: Provider,
    cancel: Cancel,
}

/// Only for Google calendar pages loaded with previously cached access.
/// Refresh and identity calls go through the original bounded transport.
struct CachedGoogleReads<'a> {
    host: &'a Host,
    op: &'a Operation,
    transport: &'a dyn Transport,
    now: u64,
    renewed: std::sync::OnceLock<Result<Tokens, Error>>,
}

impl Transport for CachedGoogleReads<'_> {
    fn get(&self, p: Provider, url: &str, cached: &str) -> Result<oauth::Response, Error> {
        if p != Provider::Google
            || !oauth::allowed_api(p, url)?
                .path()
                .starts_with("/calendar/v3/")
        {
            return Err(Error::Invalid);
        }
        if let Some(result) = self.renewed.get() {
            let access = result.as_ref().map_err(|e| *e)?;
            return self.transport.get(p, url, &access.access);
        }
        let response = self.transport.get(p, url, cached)?;
        if response.status != 401 {
            return Ok(response);
        }
        // The cached access was refused. A transient refresh failure should
        // leave the next sync due for a refresh, not reuse this access.
        {
            let mut s = self.host.state.lock().map_err(|_| Error::Storage)?;
            current(&mut s, self.op)?.access = None;
        }
        let fresh = self
            .renewed
            .get_or_init(|| self.host.refresh_access(self.op, self.now, self.transport))
            .as_ref()
            .map_err(|e| *e)?;
        self.transport.get(p, url, &fresh.access)
    }

    fn post(&self, _: Provider, _: &str, _: &[(&str, &str)]) -> Result<oauth::Response, Error> {
        Err(Error::Invalid)
    }
}

fn disk_of(s: &State) -> Disk {
    Disk {
        accounts: s.accounts.iter().map(|a| a.saved.clone()).collect(),
        rate_until: s.rate_until,
    }
}
fn account_id(p: Provider, subject: &str) -> String {
    format!(
        "{}-{:x}",
        p.name().to_lowercase(),
        Sha256::digest(subject.as_bytes())
    )
}
fn current<'a>(s: &'a mut State, op: &Operation) -> Result<&'a mut Account, Error> {
    op.cancel.check()?;
    s.accounts
        .iter_mut()
        .find(|a| {
            a.saved.id == op.account
                && !a.saved.disabled
                && a.generation == op.generation
                && a.operation.as_ref().is_some_and(|(id, _)| *id == op.id)
        })
        .ok_or(Error::Cancelled)
}
impl Host {
    pub fn new(
        store: Box<dyn Store>,
        disk: Box<dyn Persistence>,
        transport: Box<dyn Transport>,
        registrations: Vec<Registration>,
    ) -> Result<Arc<Self>, Error> {
        let d = disk.load()?;
        if d.accounts.len() > MAX_ACCOUNTS {
            return Err(Error::Storage);
        }
        let mut seen = std::collections::HashSet::new();
        for a in &d.accounts {
            if !seen.insert(a.id.clone())
                || a.id.len() > 80
                || !a.id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                || a.calendars.len() > MAX_CALENDARS
                || a.calendars.iter().filter(|c| c.selected).count() > MAX_SELECTED
            {
                return Err(Error::Storage);
            }
            super::text(&a.label, 256)?;
            let mut calendars = std::collections::HashSet::new();
            for c in &a.calendars {
                super::text(&c.id, 1024)?;
                super::text(&c.name, 256)?;
                if !calendars.insert(&c.id) {
                    return Err(Error::Storage);
                }
            }
        }
        let accounts = d
            .accounts
            .into_iter()
            .map(|saved| Account {
                status: if saved.disabled {
                    AccountState::DisconnectFailed
                } else {
                    AccountState::Stale
                },
                saved,
                issue: None,
                last_synced: None,
                generation: 0,
                operation: None,
                access: None,
                copies: BTreeMap::new(),
                // Connected calendars just sync: on at launch, due at once.
                auto_sync: true,
                next_due: 0,
            })
            .collect();
        Ok(Arc::new(Self {
            lifetime: oauth::random()?,
            state: Mutex::new(State {
                revision: 0,
                accounts,
                pending: None,
                next: 0,
                connection_floor: 0,
                rate_until: d.rate_until,
            }),
            credential_gate: Mutex::new(()),
            store,
            disk,
            transport,
            registrations,
            series_hints: AtomicBool::new(false),
        }))
    }
    pub fn system(root: &Path) -> Result<Arc<Self>, Error> {
        Self::new(
            Box::new(super::tokens::SystemStore),
            Box::new(Files(root.to_path_buf())),
            Box::new(oauth::Network),
            [Provider::Google, Provider::Microsoft]
                .into_iter()
                .filter_map(Registration::shipped)
                .collect(),
        )
    }
    fn registration(&self, p: Provider) -> Result<Registration, Error> {
        self.registrations
            .iter()
            .find(|r| r.provider == p)
            .cloned()
            .ok_or(Error::Setup)
    }
    pub fn status(&self) -> Result<Status, Error> {
        let s = self.state.lock().map_err(|_| Error::Storage)?;
        Ok(Status {
            lifetime: self.lifetime.clone(),
            revision: s.revision,
            providers: [Provider::Google, Provider::Microsoft]
                .into_iter()
                .map(|provider| ProviderStatus {
                    provider,
                    configured: self.registration(provider).is_ok(),
                })
                .collect(),
            accounts: s
                .accounts
                .iter()
                .map(|a| AccountStatus {
                    id: a.saved.id.clone(),
                    provider: a.saved.provider,
                    label: a.saved.label.clone(),
                    calendars: a.saved.calendars.clone(),
                    state: a.status,
                    last_synced_at: a.last_synced,
                    last_issue: a.issue.map(|e| e.message().into()),
                    results_limited: a.issue == Some(Error::Limit),
                    auto_sync_enabled: a.auto_sync,
                    next_sync_at: if a.auto_sync
                        || s.rate_until[provider_index(a.saved.provider)] > 0
                    {
                        Some(
                            a.next_due
                                .max(s.rate_until[provider_index(a.saved.provider)]),
                        )
                    } else {
                        None
                    },
                    wait_until: Some(s.rate_until[provider_index(a.saved.provider)])
                        .filter(|until| *until > 0),
                    calendars_not_loaded: a
                        .saved
                        .calendars
                        .iter()
                        .filter(|c| c.selected && !a.copies.contains_key(&c.id))
                        .count(),
                })
                .collect(),
            events: s
                .accounts
                .iter()
                .filter(|a| !a.saved.disabled)
                .flat_map(|a| a.copies.values().flat_map(|c| c.events.values().cloned()))
                .collect(),
            connecting: s.pending.is_some(),
            connecting_provider: s.pending.as_ref().map(|(_, p, _)| *p),
            limits: Limits {
                max_accounts: MAX_ACCOUNTS,
                max_calendars: MAX_CALENDARS,
                max_selected_calendars: MAX_SELECTED,
                max_events: super::MAX_EVENTS,
                window_days: 31,
            },
        })
    }
    pub fn begin_connect(&self, p: Provider) -> Result<Connection, Error> {
        self.begin_connect_at(p, now_ms())
    }
    pub fn begin_connect_at(&self, p: Provider, now: u64) -> Result<Connection, Error> {
        self.registration(p)?;
        let mut s = self.state.lock().map_err(|_| Error::Storage)?;
        let retry = s.rate_until[provider_index(p)];
        if now < retry {
            return Err(Error::RateLimited((retry - now).div_ceil(1000)));
        }
        if s.pending.is_some() {
            return Err(Error::Busy);
        }
        s.next = s.next.checked_add(1).ok_or(Error::Limit)?;
        let op = Connection {
            id: s.next,
            provider: p,
            cancel: Cancel::default(),
        };
        s.pending = Some((op.id, p, op.cancel.clone()));
        s.touch()?;
        Ok(op)
    }
    pub fn cancel_connect(&self) -> Result<(), Error> {
        let mut s = self.state.lock().map_err(|_| Error::Storage)?;
        if let Some((_, _, c)) = s.pending.take() {
            c.retire()
        }
        s.touch()?;
        Ok(())
    }
    pub fn connect(
        &self,
        op: Connection,
        open: impl FnOnce(&str) -> Result<(), Error>,
        now: impl Fn() -> u64,
    ) -> Result<(), Error> {
        let result = (|| {
            op.cancel.check()?;
            let flow = BrowserFlow::bind(self.registration(op.provider)?)?;
            open(&flow.authorize_url())?;
            let code = flow.wait(&op.cancel)?;
            let transport = oauth::Bounded::new(self.transport.as_ref(), &op.cancel);
            let value = flow.exchange(&transport, &code)?;
            op.cancel.check()?;
            let tokens = Tokens::parse(value, None, now())?;
            let (subject, label) =
                sync::identity(&transport, op.provider, &tokens.access, &op.cancel)?;
            let calendars = sync::calendars(&transport, op.provider, &tokens.access, &op.cancel)?;
            self.finish_connect(&op, &subject, label, calendars, tokens)
        })();
        let mut s = self.state.lock().map_err(|_| Error::Storage)?;
        let quota_failed = if let Err(Error::RateLimited(seconds)) = result {
            let index = provider_index(op.provider);
            s.rate_until[index] =
                s.rate_until[index].max(now().saturating_add(seconds.saturating_mul(1000)));
            self.disk.save(&disk_of(&s)).is_err()
        } else {
            false
        };
        if s.pending.as_ref().is_some_and(|(id, _, _)| *id == op.id) {
            s.pending = None;
        }
        s.touch()?;
        if quota_failed {
            Err(Error::Storage)
        } else {
            result
        }
    }
    pub(crate) fn finish_connect(
        &self,
        op: &Connection,
        subject: &str,
        label: String,
        mut calendars: Vec<Calendar>,
        tokens: Tokens,
    ) -> Result<(), Error> {
        let _gate = self
            .credential_gate
            .lock()
            .map_err(|_| Error::CredentialStore)?;
        let mut s = self.state.lock().map_err(|_| Error::Storage)?;
        op.cancel.check()?;
        if !s
            .pending
            .as_ref()
            .is_some_and(|(id, p, _)| *id == op.id && *p == op.provider)
        {
            return Err(Error::Cancelled);
        }
        if op.id <= s.connection_floor {
            return Err(Error::Cancelled);
        }
        let id = account_id(op.provider, subject);
        if s.accounts
            .iter()
            .find(|a| a.saved.id == id)
            .is_some_and(|a| a.operation.is_some())
        {
            return Err(Error::Busy);
        }
        let existing = s.accounts.iter().position(|a| a.saved.id == id);
        if existing.is_none() && s.accounts.len() >= MAX_ACCOUNTS {
            return Err(Error::Limit);
        }
        if let Some(i) = existing {
            for c in &mut calendars {
                c.selected = s.accounts[i]
                    .saved
                    .calendars
                    .iter()
                    .any(|old| old.id == c.id && old.selected)
            }
        }
        self.store.set(&id, &tokens.refresh)?;
        let account = Account {
            saved: Saved {
                id: id.clone(),
                provider: op.provider,
                label,
                calendars,
                disabled: false,
            },
            status: AccountState::Ready,
            issue: None,
            last_synced: None,
            generation: 0,
            operation: None,
            access: Some(tokens),
            copies: BTreeMap::new(),
            // A new connection syncs at once, then on the interval.
            auto_sync: true,
            next_due: 0,
        };
        if let Some(i) = existing {
            s.accounts[i] = account;
        } else {
            s.accounts.push(account);
        }
        s.touch()?;
        if self.disk.save(&disk_of(&s)).is_err() {
            if let Some(a) = s.accounts.iter_mut().find(|a| a.saved.id == id) {
                a.saved.disabled = true;
                a.access = None;
                a.status = AccountState::ReconnectRequired;
                a.issue = Some(Error::Storage);
            }
            let _ = self.store.delete(&id);
            return Err(Error::Storage);
        }
        Ok(())
    }
    pub fn select(&self, id: &str, ids: &[String]) -> Result<(), Error> {
        if ids.len() > MAX_SELECTED {
            return Err(Error::Limit);
        }
        let mut unique = std::collections::HashSet::new();
        if !ids.iter().all(|id| unique.insert(id)) {
            return Err(Error::Invalid);
        }
        let mut s = self.state.lock().map_err(|_| Error::Storage)?;
        let a = s
            .accounts
            .iter_mut()
            .find(|a| a.saved.id == id && !a.saved.disabled)
            .ok_or(Error::Missing)?;
        if ids
            .iter()
            .any(|id| !a.saved.calendars.iter().any(|c| &c.id == id))
        {
            return Err(Error::Invalid);
        }
        if let Some((_, c)) = &a.operation {
            c.retire()
        }
        a.generation = a.generation.checked_add(1).ok_or(Error::Limit)?;
        for c in &mut a.saved.calendars {
            c.selected = ids.contains(&c.id)
        }
        a.copies.retain(|id, _| ids.contains(id));
        a.status = AccountState::Stale;
        a.issue = None;
        // A changed selection is fetched at once.
        a.next_due = 0;
        // A failed selection write is fail-closed for this launch; no access is widened.
        s.touch()?;
        if self.disk.save(&disk_of(&s)).is_err() {
            let a = s
                .accounts
                .iter_mut()
                .find(|a| a.saved.id == id)
                .ok_or(Error::Missing)?;
            a.access = None;
            for c in &mut a.saved.calendars {
                c.selected = false
            }
            a.copies.clear();
            a.issue = Some(Error::Storage);
            return Err(Error::Storage);
        }
        Ok(())
    }
    fn begin_sync(&self, id: &str, now: u64, automatic: bool) -> Result<Operation, Error> {
        let mut s = self.state.lock().map_err(|_| Error::Storage)?;
        let a = s
            .accounts
            .iter()
            .find(|a| a.saved.id == id && !a.saved.disabled)
            .ok_or(Error::Missing)?;
        if automatic && (!a.auto_sync || a.next_due > now) {
            return Err(Error::Cancelled);
        }
        self.registration(a.saved.provider)?;
        let retry = s.rate_until[provider_index(a.saved.provider)];
        if now < retry {
            return Err(Error::RateLimited((retry - now).div_ceil(1000)));
        }

        if a.operation.is_some() {
            return Err(Error::Busy);
        }
        let generation = a.generation;
        let provider = a.saved.provider;
        s.next = s.next.checked_add(1).ok_or(Error::Limit)?;
        let op = Operation {
            id: s.next,
            account: id.into(),
            generation,
            provider,
            cancel: Cancel::default(),
        };
        let a = current_without_operation(&mut s, id)?;
        a.operation = Some((op.id, op.cancel.clone()));
        a.status = AccountState::Syncing;
        a.issue = None;
        s.touch()?;
        Ok(op)
    }
    pub fn sync(&self, id: &str, now: u64) -> Result<(), Error> {
        self.run_sync(id, now, false)
    }
    pub fn sync_auto(&self, id: &str, now: u64) -> Result<(), Error> {
        self.run_sync(id, now, true)
    }
    fn run_sync(&self, id: &str, now: u64, automatic: bool) -> Result<(), Error> {
        let op = self.begin_sync(id, now, automatic)?;
        let started = std::time::Instant::now();
        let result = self.perform_sync(&op, now);
        let observed =
            now.saturating_add(started.elapsed().as_millis().try_into().unwrap_or(u64::MAX));
        let mut s = self.state.lock().map_err(|_| Error::Storage)?;
        let mut quota_storage_failed = false;
        if let Err(Error::RateLimited(seconds)) = result {
            let index = provider_index(op.provider);
            s.rate_until[index] =
                s.rate_until[index].max(observed.saturating_add(seconds.saturating_mul(1000)));
            // Quota survives selection retirement and disconnect, without accepting old data.
            quota_storage_failed = self.disk.save(&disk_of(&s)).is_err();
        }
        if let Some(a) = s
            .accounts
            .iter_mut()
            .find(|a| a.saved.id == id && a.operation.as_ref().is_some_and(|(n, _)| *n == op.id))
        {
            a.operation = None;
            a.next_due = now.saturating_add(300_000);
            if a.generation == op.generation {
                if let Err(error) = result {
                    a.issue = Some(error);
                    a.status = if matches!(error, Error::Authentication | Error::CredentialStore) {
                        a.access = None;
                        a.auto_sync = false;
                        AccountState::ReconnectRequired
                    } else {
                        AccountState::Stale
                    };
                }
            }
        }
        s.touch()?;
        if quota_storage_failed {
            Err(Error::Storage)
        } else {
            result
        }
    }
    fn refresh_access(
        &self,
        op: &Operation,
        now: u64,
        transport: &dyn Transport,
    ) -> Result<Tokens, Error> {
        let p = op.provider;
        let refresh = {
            let _gate = self
                .credential_gate
                .lock()
                .map_err(|_| Error::CredentialStore)?;
            let mut s = self.state.lock().map_err(|_| Error::Storage)?;
            current(&mut s, op)?;
            self.store.get(&op.account)?.ok_or(Error::Authentication)?
        };
        let fresh = super::tokens::refresh(transport, &self.registration(p)?, &refresh, now)?;
        let (subject, _) = sync::identity(transport, p, &fresh.access, &op.cancel)?;
        if account_id(p, &subject) != op.account {
            return Err(Error::Authentication);
        }
        let _gate = self
            .credential_gate
            .lock()
            .map_err(|_| Error::CredentialStore)?;
        let mut s = self.state.lock().map_err(|_| Error::Storage)?;
        let a = current(&mut s, op)?;
        // Rotation must be durable before accepting access; cancellation cannot install it.
        a.access = None;
        self.store.set(&op.account, &fresh.refresh)?;
        a.access = Some(fresh.clone());
        Ok(fresh)
    }

    /// Applies **Suggest a series for repeating meetings**. Every copy drops
    /// its sync cursor, so the next ordinary sync is a full one made with the
    /// same field list throughout; no request is made here. Off also drops
    /// every repeating event ID the copies hold.
    pub fn set_series_hints(&self, on: bool) -> Result<(), Error> {
        let mut s = self.state.lock().map_err(|_| Error::Storage)?;
        if self.series_hints.swap(on, Ordering::SeqCst) == on {
            return Ok(());
        }
        for copy in s.accounts.iter_mut().flat_map(|a| a.copies.values_mut()) {
            copy.cursor = None;
            if !on {
                for event in copy.events.values_mut() {
                    event.recurring_event_id = None;
                }
            }
        }
        Ok(())
    }
    /// The fingerprint of the repeating event this synced occurrence belongs
    /// to: none for a one-off event, an event that is not in a connected
    /// Google account's copy, or while the setting is off. Reads memory only.
    pub fn series_fingerprint(
        &self,
        provider: Provider,
        account_id: &str,
        calendar_id: &str,
        event_id: &str,
    ) -> Option<SeriesFingerprint> {
        if provider != Provider::Google || !self.series_hints.load(Ordering::SeqCst) {
            return None;
        }
        let s = self.state.lock().ok()?;
        let recurring = s
            .accounts
            .iter()
            .find(|a| {
                a.saved.id == account_id && a.saved.provider == provider && !a.saved.disabled
            })?
            .copies
            .get(calendar_id)?
            .events
            .get(event_id)?
            .recurring_event_id
            .as_deref()?;
        Some(SeriesFingerprint::of(
            provider,
            account_id,
            calendar_id,
            recurring,
        ))
    }
    /// For a test: the account as a disconnect leaves it, but with its event
    /// copies still held, as if they had not been cleared.
    #[cfg(test)]
    pub(super) fn disable_keeping_copies_for_test(&self, account_id: &str) {
        let mut s = self.state.lock().unwrap();
        let a = s
            .accounts
            .iter_mut()
            .find(|a| a.saved.id == account_id)
            .unwrap();
        a.saved.disabled = true;
    }
    /// The account tags of the Google accounts connected now. An account whose
    /// disconnect has begun is left out at once, even if a write then failed.
    /// Empty while the setting is off.
    pub fn series_account_tags(&self) -> Vec<String> {
        if !self.series_hints.load(Ordering::SeqCst) {
            return Vec::new();
        }
        self.state
            .lock()
            .map(|s| {
                s.accounts
                    .iter()
                    .filter(|a| a.saved.provider == Provider::Google && !a.saved.disabled)
                    .map(|a| SeriesFingerprint::account_tag(&a.saved.id))
                    .collect()
            })
            .unwrap_or_default()
    }
    fn perform_sync(&self, op: &Operation, now: u64) -> Result<(), Error> {
        let transport = oauth::Bounded::new(self.transport.as_ref(), &op.cancel);
        let repeating = self.series_hints.load(Ordering::SeqCst);
        let (p, access, old_calendars, prior) = {
            let mut s = self.state.lock().map_err(|_| Error::Storage)?;
            let a = current(&mut s, op)?;
            (
                a.saved.provider,
                a.access.clone(),
                a.saved.calendars.clone(),
                a.copies.clone(),
            )
        };
        let cached = access.filter(|a| a.expires_at > now.saturating_add(60_000));
        let google;
        let reads: &dyn Transport = if p == Provider::Google && cached.is_some() {
            google = CachedGoogleReads {
                host: self,
                op,
                transport: &transport,
                now,
                renewed: std::sync::OnceLock::new(),
            };
            &google
        } else {
            &transport
        };
        let access = match cached {
            Some(access) => access,
            None => self.refresh_access(op, now, &transport)?,
        };
        let mut calendars = sync::calendars(reads, p, &access.access, &op.cancel)?;
        for c in &mut calendars {
            c.selected = old_calendars
                .iter()
                .any(|old| old.id == c.id && old.selected)
        }
        // A complete calendar listing is authoritative access metadata. Retire
        // removed/unselected copies immediately, even if a later event page fails.
        {
            let mut s = self.state.lock().map_err(|_| Error::Storage)?;
            let a = current(&mut s, op)?;
            a.copies
                .retain(|id, _| calendars.iter().any(|c| c.selected && &c.id == id));
            a.saved.calendars = calendars.clone();
            s.touch()?;
            self.disk.save(&disk_of(&s))?;
        }
        let window = sync::Window::at(now)?;
        let mut copies = BTreeMap::new();
        for c in calendars.iter().filter(|c| c.selected) {
            let copy = match sync::events_with(
                reads,
                p,
                (&op.account, &c.id),
                &access.access,
                &window,
                prior.get(&c.id),
                &op.cancel,
                repeating,
            ) {
                Err(Error::ExpiredCursor) => sync::events_with(
                    reads,
                    p,
                    (&op.account, &c.id),
                    &access.access,
                    &window,
                    None,
                    &op.cancel,
                    repeating,
                ),
                r => r,
            }?;
            copies.insert(c.id.clone(), copy);
            if copies.values().map(|c| c.events.len()).sum::<usize>() > super::MAX_EVENTS {
                return Err(Error::Limit);
            }
        }
        let mut s = self.state.lock().map_err(|_| Error::Storage)?;
        let a = current(&mut s, op)?;
        a.saved.calendars = calendars;
        self.disk.save(&disk_of(&s))?;
        // The setting changed while this sync was out: what it read was asked
        // for under the old choice, so it keeps no repeating event ID and no
        // cursor, and the next sync is a full one.
        if self.series_hints.load(Ordering::SeqCst) != repeating {
            for copy in copies.values_mut() {
                copy.cursor = None;
                for event in copy.events.values_mut() {
                    event.recurring_event_id = None;
                }
            }
        }
        let a = current(&mut s, op)?;
        a.copies = copies;
        a.last_synced = Some(now);
        a.status = AccountState::Ready;
        a.issue = None;
        s.touch()?;
        Ok(())
    }
    /// The attendees of one event a session is being prepared from, with the
    /// account's own email domain. Only an event already in this account's
    /// synced copy of a selected calendar is read, with the access the last
    /// sync left: no refresh or rotation happens here, so expired access
    /// reads nothing and changes no account state.
    pub fn attendees(
        &self,
        id: &str,
        calendar_id: &str,
        event_id: &str,
        now: u64,
    ) -> Result<
        (
            Option<String>,
            Vec<crate::speaker_name_suggestions::attendees::Attendee>,
        ),
        Error,
    > {
        let (p, access, label, generation) = {
            let s = self.state.lock().map_err(|_| Error::Storage)?;
            let a = s
                .accounts
                .iter()
                .find(|a| a.saved.id == id && !a.saved.disabled)
                .ok_or(Error::Missing)?;
            let retry = s.rate_until[provider_index(a.saved.provider)];
            if now < retry {
                return Err(Error::RateLimited((retry - now).div_ceil(1000)));
            }
            if !a
                .copies
                .get(calendar_id)
                .is_some_and(|c| c.events.contains_key(event_id))
            {
                return Err(Error::Missing);
            }
            let access = a
                .access
                .as_ref()
                .filter(|t| t.expires_at > now.saturating_add(60_000))
                .ok_or(Error::Authentication)?
                .access
                .clone();
            (
                a.saved.provider,
                access,
                a.saved.label.clone(),
                a.generation,
            )
        };
        let cancel = Cancel::default();
        let transport = oauth::Bounded::new(self.transport.as_ref(), &cancel);
        let list = sync::attendees(&transport, p, (calendar_id, event_id), &access, &cancel)?;
        // Reject the response if the account was disconnected, disabled, or
        // had this calendar/event dropped while the HTTP request was in flight.
        {
            let s = self.state.lock().map_err(|_| Error::Storage)?;
            let still_current = s.accounts.iter().any(|a| {
                a.saved.id == id
                    && !a.saved.disabled
                    && a.generation == generation
                    && a.copies
                        .get(calendar_id)
                        .is_some_and(|c| c.events.contains_key(event_id))
            });
            if !still_current {
                return Err(Error::Cancelled);
            }
        }
        Ok((
            crate::speaker_name_suggestions::attendees::email_domain(&label),
            list,
        ))
    }
    pub fn set_auto_sync(&self, id: &str, enabled: bool, now: u64) -> Result<(), Error> {
        let mut s = self.state.lock().map_err(|_| Error::Storage)?;
        let a = current_without_operation(&mut s, id)?;
        a.auto_sync = enabled;
        a.next_due = now;
        if !enabled {
            if let Some((_, cancel)) = &a.operation {
                cancel.retire();
            }
            a.generation = a.generation.checked_add(1).ok_or(Error::Limit)?;
            a.status = AccountState::Stale;
        }
        s.touch()?;
        Ok(())
    }
    pub fn due(&self, now: u64) -> Result<Vec<String>, Error> {
        let s = self.state.lock().map_err(|_| Error::Storage)?;
        Ok(s.accounts
            .iter()
            .filter(|a| {
                a.auto_sync
                    && !a.saved.disabled
                    && a.operation.is_none()
                    && a.next_due <= now
                    && s.rate_until[provider_index(a.saved.provider)] <= now
            })
            .map(|a| a.saved.id.clone())
            .collect())
    }
    pub fn spawn(host: &Arc<Self>, changed: impl Fn() + Send + 'static) {
        let weak = Arc::downgrade(host);
        let _ = std::thread::Builder::new()
            .name("direct-calendar-sync".into())
            .spawn(move || loop {
                std::thread::sleep(std::time::Duration::from_secs(5));
                let Some(host) = weak.upgrade() else { break };
                let now = now_ms();
                if let Ok(ids) = host.due(now) {
                    for id in ids {
                        let _ = host.sync_auto(&id, now_ms());
                        changed();
                    }
                }
            });
    }
    pub fn disconnect(&self, id: &str) -> Result<(), Error> {
        self.disconnect_notifying(id, || {})
    }
    pub fn disconnect_notifying(&self, id: &str, notify: impl FnOnce()) -> Result<(), Error> {
        let (provider, refresh, operation) = {
            let _gate = self
                .credential_gate
                .lock()
                .map_err(|_| Error::CredentialStore)?;
            let mut s = self.state.lock().map_err(|_| Error::Storage)?;
            s.next = s.next.checked_add(1).ok_or(Error::Limit)?;
            let operation = s.next;
            s.connection_floor = operation;
            if let Some((_, _, cancel)) = s.pending.take() {
                cancel.retire();
            }

            let a = s
                .accounts
                .iter_mut()
                .find(|a| a.saved.id == id)
                .ok_or(Error::Missing)?;
            if let Some((_, c)) = &a.operation {
                c.retire();
            }
            a.saved.disabled = true;
            a.access = None;
            a.copies.clear();
            a.status = AccountState::DisconnectFailed;
            a.operation = Some((operation, Cancel::default()));
            let provider = a.saved.provider;
            s.touch()?;
            // Retire before fallible disk/key operations. Keep a disabled operation fence
            // through remote revoke so same-identity reconnect cannot race grant deletion.
            let persisted = self.disk.save(&disk_of(&s));
            let refresh = self.store.get(id);
            let deleted = self.store.delete(id);
            if persisted.is_err() || deleted.is_err() {
                let error = if deleted.is_err() {
                    Error::CredentialStore
                } else {
                    Error::Storage
                };
                if let Some(a) = s.accounts.iter_mut().find(|a| a.saved.id == id) {
                    a.operation = None;
                    a.issue = Some(error);
                }
                return Err(error);
            }
            (provider, refresh.ok().flatten(), operation)
        };
        notify();
        // No credential/state guard through transport. Microsoft has no equivalent
        // narrowly scoped revoke endpoint; broad sign-out permissions are not requested.
        let revoked = if provider == Provider::Google {
            if let Some(token) = refresh {
                self.transport
                    .post(
                        provider,
                        "https://oauth2.googleapis.com/revoke",
                        &[("token", token.as_str())],
                    )
                    .map(|r| (200..=299).contains(&r.status))
                    .unwrap_or(false)
            } else {
                false
            }
        } else {
            true
        };
        let mut s = self.state.lock().map_err(|_| Error::Storage)?;
        if !s.accounts.iter().any(|a| {
            a.saved.id == id
                && a.saved.disabled
                && a.operation.as_ref().is_some_and(|(n, _)| *n == operation)
        }) {
            return Err(Error::Cancelled);
        }
        s.accounts.retain(|a| a.saved.id != id);
        s.touch()?;
        self.disk.save(&disk_of(&s))?;
        if revoked {
            Ok(())
        } else {
            Err(Error::Revocation)
        }
    }
}
fn current_without_operation<'a>(s: &'a mut State, id: &str) -> Result<&'a mut Account, Error> {
    s.accounts
        .iter_mut()
        .find(|a| a.saved.id == id && !a.saved.disabled)
        .ok_or(Error::Missing)
}

fn provider_index(p: Provider) -> usize {
    match p {
        Provider::Google => 0,
        Provider::Microsoft => 1,
    }
}
pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis().try_into().unwrap_or(u64::MAX))
        .unwrap_or(0)
}
