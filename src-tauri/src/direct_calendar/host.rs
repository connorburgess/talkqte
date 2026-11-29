//! App-owned accounts and publication guards. Lock order credential_gate -> state.
//! Neither guard is held through browser wait or transport. Bounded local writes
//! are serialized with publication; a failed rotation retires access fail-closed.
use super::{
    oauth::{self, BrowserFlow, Registration, Transport},
    sync::{self, Copy},
    tokens::{Store, Tokens},
    Calendar, Cancel, Error, Event, Provider, MAX_ACCOUNTS, MAX_CALENDARS, MAX_SELECTED,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Disk {
    accounts: Vec<Saved>,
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
}
struct State {
    accounts: Vec<Account>,
    pending: Option<(u64, Provider, Cancel)>,
    next: u64,
}
pub struct Host {
    state: Mutex<State>,
    credential_gate: Mutex<()>,
    store: Box<dyn Store>,
    disk: Box<dyn Persistence>,
    transport: Box<dyn Transport>,
    registrations: Vec<Registration>,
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
    cancel: Cancel,
}
fn disk_of(s: &State) -> Disk {
    Disk {
        accounts: s.accounts.iter().map(|a| a.saved.clone()).collect(),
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
            })
            .collect();
        Ok(Arc::new(Self {
            state: Mutex::new(State {
                accounts,
                pending: None,
                next: 0,
            }),
            credential_gate: Mutex::new(()),
            store,
            disk,
            transport,
            registrations,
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
        self.registration(p)?;
        let mut s = self.state.lock().map_err(|_| Error::Storage)?;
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
        Ok(op)
    }
    pub fn cancel_connect(&self) -> Result<(), Error> {
        let mut s = self.state.lock().map_err(|_| Error::Storage)?;
        if let Some((_, _, c)) = s.pending.take() {
            c.retire()
        }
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
            let value = flow.exchange(self.transport.as_ref(), &code)?;
            op.cancel.check()?;
            let tokens = Tokens::parse(value, None, now())?;
            let (subject, label) = sync::identity(
                self.transport.as_ref(),
                op.provider,
                &tokens.access,
                &op.cancel,
            )?;
            let calendars = sync::calendars(
                self.transport.as_ref(),
                op.provider,
                &tokens.access,
                &op.cancel,
            )?;
            self.finish_connect(&op, &subject, label, calendars, tokens)
        })();
        let mut s = self.state.lock().map_err(|_| Error::Storage)?;
        if s.pending.as_ref().is_some_and(|(id, _, _)| *id == op.id) {
            s.pending = None;
        }
        result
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
        };
        if let Some(i) = existing {
            s.accounts[i] = account;
        } else {
            s.accounts.push(account);
        }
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
        // A failed selection write is fail-closed for this launch; no access is widened.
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
    fn begin_sync(&self, id: &str) -> Result<Operation, Error> {
        let mut s = self.state.lock().map_err(|_| Error::Storage)?;
        let a = s
            .accounts
            .iter()
            .find(|a| a.saved.id == id && !a.saved.disabled)
            .ok_or(Error::Missing)?;
        self.registration(a.saved.provider)?;
        if a.operation.is_some() {
            return Err(Error::Busy);
        }
        let generation = a.generation;
        s.next = s.next.checked_add(1).ok_or(Error::Limit)?;
        let op = Operation {
            id: s.next,
            account: id.into(),
            generation,
            cancel: Cancel::default(),
        };
        let a = current_without_operation(&mut s, id)?;
        a.operation = Some((op.id, op.cancel.clone()));
        a.status = AccountState::Syncing;
        a.issue = None;
        Ok(op)
    }
    pub fn sync(&self, id: &str, now: u64) -> Result<(), Error> {
        let op = self.begin_sync(id)?;
        let result = self.perform_sync(&op, now);
        let mut s = self.state.lock().map_err(|_| Error::Storage)?;
        if let Some(a) = s
            .accounts
            .iter_mut()
            .find(|a| a.saved.id == id && a.operation.as_ref().is_some_and(|(n, _)| *n == op.id))
        {
            a.operation = None;
            if a.generation == op.generation {
                if let Err(error) = result {
                    a.issue = Some(error);
                    a.status = if matches!(error, Error::Authentication | Error::CredentialStore) {
                        a.access = None;
                        AccountState::ReconnectRequired
                    } else {
                        AccountState::Stale
                    };
                }
            }
        }
        result
    }
    fn perform_sync(&self, op: &Operation, now: u64) -> Result<(), Error> {
        let (p, mut access, old_calendars, prior) = {
            let mut s = self.state.lock().map_err(|_| Error::Storage)?;
            let a = current(&mut s, op)?;
            (
                a.saved.provider,
                a.access.clone(),
                a.saved.calendars.clone(),
                a.copies.clone(),
            )
        };
        if !access
            .as_ref()
            .is_some_and(|a| a.expires_at > now.saturating_add(60_000))
        {
            let refresh = {
                let _gate = self
                    .credential_gate
                    .lock()
                    .map_err(|_| Error::CredentialStore)?;
                let mut s = self.state.lock().map_err(|_| Error::Storage)?;
                current(&mut s, op)?;
                self.store.get(&op.account)?.ok_or(Error::Authentication)?
            };
            let fresh = super::tokens::refresh(
                self.transport.as_ref(),
                p,
                &self.registration(p)?.client_id,
                &refresh,
                now,
            )?;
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
            access = Some(fresh);
        }
        let access = access.ok_or(Error::Authentication)?;
        let mut calendars =
            sync::calendars(self.transport.as_ref(), p, &access.access, &op.cancel)?;
        for c in &mut calendars {
            c.selected = old_calendars
                .iter()
                .any(|old| old.id == c.id && old.selected)
        }
        let window = sync::Window::at(now)?;
        let mut copies = BTreeMap::new();
        for c in calendars.iter().filter(|c| c.selected) {
            let copy = match sync::events(
                self.transport.as_ref(),
                p,
                &op.account,
                &c.id,
                &access.access,
                &window,
                prior.get(&c.id),
                &op.cancel,
            ) {
                Err(Error::ExpiredCursor) => sync::events(
                    self.transport.as_ref(),
                    p,
                    &op.account,
                    &c.id,
                    &access.access,
                    &window,
                    None,
                    &op.cancel,
                ),
                r => r,
            }?;
            copies.insert(c.id.clone(), copy);
        }
        let mut s = self.state.lock().map_err(|_| Error::Storage)?;
        let a = current(&mut s, op)?;
        a.saved.calendars = calendars;
        self.disk.save(&disk_of(&s))?;
        let a = current(&mut s, op)?;
        a.copies = copies;
        a.last_synced = Some(now);
        a.status = AccountState::Ready;
        a.issue = None;
        Ok(())
    }
    pub fn disconnect(&self, id: &str) -> Result<(), Error> {
        let (provider, refresh, operation) = {
            let _gate = self
                .credential_gate
                .lock()
                .map_err(|_| Error::CredentialStore)?;
            let mut s = self.state.lock().map_err(|_| Error::Storage)?;
            s.next = s.next.checked_add(1).ok_or(Error::Limit)?;
            let operation = s.next;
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
