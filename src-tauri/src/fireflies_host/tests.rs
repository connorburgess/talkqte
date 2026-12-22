use super::*;
use std::{
    collections::VecDeque,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Condvar,
    },
};

#[derive(Default)]
struct Memory {
    key: Mutex<Option<Zeroizing<String>>>,
    reads: AtomicUsize,
    writes: AtomicUsize,
    write_gate: Mutex<Option<Arc<Gate>>>,
    fail_delete: AtomicBool,
}
impl KeyStore for Arc<Memory> {
    fn kind(&self) -> &'static str {
        "fictional"
    }
    fn get(&self) -> Result<Option<Zeroizing<String>>, Error> {
        self.reads.fetch_add(1, Ordering::SeqCst);
        Ok(self.key.lock().unwrap().clone())
    }
    fn set(&self, key: &str) -> Result<(), Error> {
        self.writes.fetch_add(1, Ordering::SeqCst);
        let gate = self.write_gate.lock().unwrap().take();
        if let Some(gate) = gate {
            gate.block();
        }
        *self.key.lock().unwrap() = Some(Zeroizing::new(key.into()));
        Ok(())
    }
    fn delete(&self) -> Result<(), Error> {
        if self.fail_delete.load(Ordering::SeqCst) {
            return Err(Error::CredentialStore);
        }
        *self.key.lock().unwrap() = None;
        Ok(())
    }
}
#[derive(Default)]
struct Gate {
    state: Mutex<(bool, bool)>,
    changed: Condvar,
}
impl Gate {
    fn block(&self) {
        let mut s = self.state.lock().unwrap();
        s.0 = true;
        self.changed.notify_all();
        while !s.1 {
            s = self.changed.wait(s).unwrap();
        }
    }
    fn entered(&self) {
        let s = self.state.lock().unwrap();
        let (s, timeout) = self
            .changed
            .wait_timeout_while(s, Duration::from_secs(5), |s| !s.0)
            .unwrap();
        assert!(!timeout.timed_out());
        assert!(s.0);
    }
    fn release(&self) {
        self.state.lock().unwrap().1 = true;
        self.changed.notify_all();
    }
}
struct Plan {
    account: &'static str,
    pages: VecDeque<Result<catalog::SyncPage, catalog::Failure>>,
    connect_gate: Option<Arc<Gate>>,
    connect_error: Option<ff::Error>,
    page_gate: Option<Arc<Gate>>,
}
struct Script {
    plans: Mutex<VecDeque<Plan>>,
    calls: AtomicUsize,
    fetches: Arc<AtomicUsize>,
}
impl Factory for Arc<Script> {
    fn connect(
        &self,
        _: Zeroizing<String>,
        selection: ff::Selection,
        window: ff::DateWindow,
        _: ff::Retirement,
        _: u64,
    ) -> Result<Box<dyn Session>, ff::Error> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let plan = self
            .plans
            .lock()
            .unwrap()
            .pop_front()
            .expect("unexpected connection");
        if let Some(gate) = &plan.connect_gate {
            gate.block();
        }
        if let Some(error) = plan.connect_error {
            return Err(error);
        }
        Ok(Box::new(ScriptSession {
            scope: scope(plan.account, selection, window),
            pages: plan.pages,
            gate: plan.page_gate,
            calls: self.fetches.clone(),
        }))
    }
}
struct ScriptSession {
    scope: catalog::Scope,
    pages: VecDeque<Result<catalog::SyncPage, catalog::Failure>>,
    gate: Option<Arc<Gate>>,
    calls: Arc<AtomicUsize>,
}
impl Session for ScriptSession {
    fn scope(&self) -> catalog::Scope {
        self.scope.clone()
    }
    fn fetch(
        &mut self,
        _: &catalog::Ticket,
        _: u64,
    ) -> Result<catalog::SyncPage, catalog::Failure> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if let Some(gate) = self.gate.take() {
            gate.block();
        }
        self.pages.pop_front().expect("unexpected page")
    }
}
fn scope(account: &str, selection: ff::Selection, window: ff::DateWindow) -> catalog::Scope {
    catalog::Scope {
        provider: "fireflies".into(),
        account_id: account.into(),
        workspace_id: account.into(),
        access_scope: format!(
            "{}:{}",
            if selection == ff::Selection::OwnedMeetings {
                "ownedMeetings"
            } else {
                "allAccessibleMeetings"
            },
            if window == ff::DateWindow::Last30CreationDays {
                "last30CreationDays"
            } else {
                "allAvailableCreationDates"
            }
        ),
    }
}
fn owned(account: &str) -> catalog::Scope {
    scope(
        account,
        ff::Selection::OwnedMeetings,
        ff::DateWindow::Last30CreationDays,
    )
}
fn page(account: &str, next: Option<&str>) -> catalog::SyncPage {
    catalog::SyncPage {
        scope: owned(account),
        records: vec![catalog::SourceRecord {
            source_id: "fictional-garden".into(),
            title: "Fictional garden".into(),
            meeting_date: None,
            date_basis: None,
            provider_created_at_ms: Some(1700000000000),
            provider_updated_at_ms: None,
            components: vec![catalog::Component {
                kind: "transcriptJson".into(),
                text: "Private fictional blue planter transcript.".into(),
            }],
            coverage: vec!["providerCreationDateNotMeetingDate".into()],
        }],
        withdrawn_ids: vec![],
        next_cursor: next.map(str::to_string),
        coverage: vec!["accessibleHistoryOnly".into()],
    }
}
fn plan(account: &'static str, pages: Vec<Result<catalog::SyncPage, catalog::Failure>>) -> Plan {
    Plan {
        account,
        pages: pages.into(),
        connect_gate: None,
        connect_error: None,
        page_gate: None,
    }
}
struct Fixture {
    root: PathBuf,
    store: Arc<Memory>,
    script: Arc<Script>,
}
impl Fixture {
    fn new(plans: Vec<Plan>) -> Self {
        static IDS: AtomicUsize = AtomicUsize::new(0);
        Self {
            root: std::env::temp_dir().join(format!(
                "talkqte-fireflies-host-{}-{}",
                std::process::id(),
                IDS.fetch_add(1, Ordering::SeqCst)
            )),
            store: Arc::default(),
            script: Arc::new(Script {
                plans: Mutex::new(plans.into()),
                calls: AtomicUsize::new(0),
                fetches: Arc::default(),
            }),
        }
    }
    fn open(&self) -> Arc<Host> {
        Arc::new(
            Host::open(
                self.root.clone(),
                Box::new(self.store.clone()),
                Box::new(self.script.clone()),
            )
            .unwrap(),
        )
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}
fn connect(host: &Host, key: Option<&str>) -> Result<(), Error> {
    host.connect(
        host.generation().unwrap(),
        key.map(|k| Zeroizing::new(k.into())),
        ff::Selection::OwnedMeetings,
        ff::DateWindow::Last30CreationDays,
        1000,
    )
}

#[test]
fn setup_verifies_then_pauses_and_restart_never_reads_key_or_connects() {
    let f = Fixture::new(vec![plan(
        "fictional-a",
        vec![Ok(page("fictional-a", None))],
    )]);
    let host = f.open();
    assert_eq!(f.store.reads.load(Ordering::SeqCst), 0);
    connect(&host, Some("fictional-key-a")).unwrap();
    assert!(host.status().unwrap().credential_verified);
    assert!(!host.tick(1000, || 1000));
    assert_eq!(f.script.fetches.load(Ordering::SeqCst), 0);
    host.start(true, 1000).unwrap();
    assert!(host.tick(1000, || 1000));
    drop(host);
    let host = f.open();
    let status = host.status().unwrap();
    assert!(!status.credential_verified);
    assert!(!status.auto_sync_opt_in);
    assert!(!host.tick(999999, || 999999));
    assert_eq!(f.script.calls.load(Ordering::SeqCst), 1);
    assert_eq!(f.store.reads.load(Ordering::SeqCst), 0);
    assert_eq!(
        host.list(&owned("fictional-a"), 0, 10, None)
            .unwrap()
            .entries
            .len(),
        1
    );
}
#[test]
fn one_scan_finishes_all_pages_then_stops_without_auto_import() {
    let f = Fixture::new(vec![plan(
        "fictional-a",
        vec![
            Ok(page("fictional-a", Some("next"))),
            Ok(page("fictional-a", None)),
        ],
    )]);
    let host = f.open();
    connect(&host, Some("fictional-key-a")).unwrap();
    host.start(false, 1000).unwrap();
    assert!(host.tick(1000, || 1000));
    assert!(host.tick(2000, || 2000));
    assert!(!host.tick(999999, || 999999));
    assert_eq!(
        host.status().unwrap().status.unwrap().state,
        catalog::SyncState::Paused
    );
    assert_eq!(f.script.fetches.load(Ordering::SeqCst), 2);
}
#[test]
fn metadata_listing_rejects_foreign_scope_stale_pages_and_never_serializes_content() {
    let f = Fixture::new(vec![plan(
        "fictional-a",
        vec![Ok(page("fictional-a", None))],
    )]);
    let host = f.open();
    connect(&host, Some("fictional-key-a")).unwrap();
    let before = host.list(&owned("fictional-a"), 0, 10, None).unwrap();
    host.start(false, 1000).unwrap();
    host.tick(1000, || 1000);
    assert!(matches!(
        host.list(&owned("fictional-b"), 0, 10, None),
        Err(Error::ScopeChanged)
    ));
    assert!(matches!(
        host.list(&owned("fictional-a"), 1, 10, Some(before.snapshot)),
        Err(Error::StalePage)
    ));
    assert!(matches!(
        host.list(&owned("fictional-a"), 0, 101, None),
        Err(Error::InvalidPage)
    ));
    let listing = host.list(&owned("fictional-a"), 0, 10, None).unwrap();
    assert_eq!(listing.entries[0].meeting_date, None);
    assert_eq!(listing.entries[0].fetched_at_ms, 1000);
    let json = serde_json::to_string(&listing).unwrap();
    assert!(!json.contains("blue planter"));
    assert!(!json.contains("fictional-key"));
    let status = serde_json::to_string(&host.status().unwrap()).unwrap();
    assert!(!status.contains("fictional-garden"));
}
#[test]
fn disconnected_archive_remains_readable_while_key_and_network_authority_are_removed() {
    let f = Fixture::new(vec![plan(
        "fictional-a",
        vec![Ok(page("fictional-a", None))],
    )]);
    let host = f.open();
    connect(&host, Some("fictional-key-a")).unwrap();
    host.start(false, 1000).unwrap();
    host.tick(1000, || 1000);
    let generation = host.retire_connection().unwrap();
    host.forget_key(generation).unwrap();
    assert!(f.store.key.lock().unwrap().is_none());
    assert_eq!(host.start(true, 2000), Err(Error::NotConnected));
    assert_eq!(
        host.list(&owned("fictional-a"), 0, 10, None).unwrap().total,
        1
    );
    let disk = fs::read_to_string(f.root.join("connection.json")).unwrap();
    assert!(!disk.contains("fictional-key"));
}
#[test]
fn saved_key_account_change_is_not_silently_accepted() {
    let f = Fixture::new(vec![
        plan("fictional-a", vec![]),
        plan("fictional-b", vec![]),
    ]);
    let host = f.open();
    connect(&host, Some("fictional-key-a")).unwrap();
    *f.store.key.lock().unwrap() = Some(Zeroizing::new("fictional-replaced-key".into()));
    assert_eq!(connect(&host, None), Err(Error::ScopeChanged));
    assert!(!host.status().unwrap().credential_verified);
    assert_eq!(host.status().unwrap().scope.unwrap(), owned("fictional-a"));
}
#[test]
fn cancelled_setup_cannot_store_a_late_key_or_enable_a_session() {
    let gate = Arc::new(Gate::default());
    let mut p = plan("fictional-a", vec![]);
    p.connect_gate = Some(gate.clone());
    let f = Fixture::new(vec![p]);
    let host = f.open();
    let worker = host.clone();
    let task = std::thread::spawn(move || connect(&worker, Some("fictional-key-a")));
    gate.entered();
    let generation = host.retire_connection().unwrap();
    gate.release();
    assert_eq!(task.join().unwrap(), Err(Error::Cancelled));
    host.forget_key(generation).unwrap();
    assert_eq!(f.store.writes.load(Ordering::SeqCst), 0);
    assert!(!host.status().unwrap().credential_verified);
}
#[test]
fn queued_connect_is_cancelled_by_a_newer_disconnect() {
    let f = Fixture::new(vec![]);
    let host = f.open();
    let old = host.generation().unwrap();
    host.retire_connection().unwrap();
    assert_eq!(
        host.connect(
            old,
            Some(Zeroizing::new("fictional-key".into())),
            ff::Selection::OwnedMeetings,
            ff::DateWindow::Last30CreationDays,
            1000
        ),
        Err(Error::Cancelled)
    );
    assert_eq!(f.script.calls.load(Ordering::SeqCst), 0);
}
#[test]
fn disconnect_during_page_discards_content_and_preserves_late_rate_limit_across_restart() {
    let gate = Arc::new(Gate::default());
    let mut p = plan(
        "fictional-a",
        vec![Err(catalog::Failure::RateLimited {
            retry_after_ms: 86_400_000,
        })],
    );
    p.page_gate = Some(gate.clone());
    let f = Fixture::new(vec![p]);
    let host = f.open();
    connect(&host, Some("fictional-key-a")).unwrap();
    host.start(true, 1000).unwrap();
    let worker = host.clone();
    let task = std::thread::spawn(move || worker.tick(1000, || 1000));
    gate.entered();
    let generation = host.retire_connection().unwrap();
    host.forget_key(generation).unwrap();
    gate.release();
    assert!(task.join().unwrap());
    assert_eq!(
        host.list(&owned("fictional-a"), 0, 10, None).unwrap().total,
        0
    );
    assert_eq!(host.status().unwrap().retry_not_before_ms, 86_401_000);
    drop(host);
    let host = f.open();
    assert_eq!(connect(&host, Some("fictional-key-a")), Err(Error::NotDue));
    assert_eq!(f.script.calls.load(Ordering::SeqCst), 1);
}
#[test]
fn paused_inflight_content_is_discarded_but_explicit_resume_can_use_same_verified_session() {
    let gate = Arc::new(Gate::default());
    let mut p = plan(
        "fictional-a",
        vec![Ok(page("fictional-a", None)), Ok(page("fictional-a", None))],
    );
    p.page_gate = Some(gate.clone());
    let f = Fixture::new(vec![p]);
    let host = f.open();
    connect(&host, Some("fictional-key-a")).unwrap();
    host.start(true, 1000).unwrap();
    let worker = host.clone();
    let task = std::thread::spawn(move || worker.tick(1000, || 1000));
    gate.entered();
    host.pause().unwrap();
    assert_eq!(host.start(true, 1000), Err(Error::Busy));
    gate.release();
    task.join().unwrap();
    assert_eq!(
        host.list(&owned("fictional-a"), 0, 10, None).unwrap().total,
        0
    );
    host.start(false, 2000).unwrap();
    host.tick(2000, || 2000);
    assert_eq!(
        host.list(&owned("fictional-a"), 0, 10, None).unwrap().total,
        1
    );
}
#[test]
fn private_storage_and_explicit_scope_switch_keep_catalogs_separate() {
    let f = Fixture::new(vec![
        plan("fictional-a", vec![Ok(page("fictional-a", None))]),
        plan("fictional-b", vec![]),
    ]);
    let host = f.open();
    connect(&host, Some("fictional-key-a")).unwrap();
    host.start(false, 1000).unwrap();
    host.tick(1000, || 1000);
    connect(&host, Some("fictional-key-b")).unwrap();
    assert_eq!(
        host.list(&owned("fictional-b"), 0, 10, None).unwrap().total,
        0
    );
    assert!(matches!(
        host.list(&owned("fictional-a"), 0, 10, None),
        Err(Error::ScopeChanged)
    ));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&f.root).unwrap().permissions().mode() & 0o777,
            0o700
        );
        assert_eq!(
            fs::metadata(f.root.join("connection.json"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
    }
}

#[test]
fn disconnect_during_credential_write_removes_the_late_saved_key() {
    let f = Fixture::new(vec![plan("fictional-a", vec![])]);
    let gate = Arc::new(Gate::default());
    *f.store.write_gate.lock().unwrap() = Some(gate.clone());
    let host = f.open();
    let worker = host.clone();
    let task = std::thread::spawn(move || connect(&worker, Some("fictional-key-a")));
    gate.entered();
    let generation = host.retire_connection().unwrap();
    gate.release();
    assert_eq!(task.join().unwrap(), Err(Error::Cancelled));
    host.forget_key(generation).unwrap();
    assert!(f.store.key.lock().unwrap().is_none());
    assert!(!host.status().unwrap().credential_verified);
}

#[test]
fn quota_wait_is_measured_conservatively_from_response_completion() {
    let f = Fixture::new(vec![plan(
        "fictional-a",
        vec![Err(catalog::Failure::RateLimited {
            retry_after_ms: 60000,
        })],
    )]);
    let host = f.open();
    connect(&host, Some("fictional-key-a")).unwrap();
    host.start(true, 1000).unwrap();
    host.tick(1000, || 31000);
    assert_eq!(host.status().unwrap().retry_not_before_ms, 91000);
    assert_eq!(host.start(false, 90999), Err(Error::NotDue));
}

#[test]
fn terminal_catalog_refusal_turns_off_worker_scheduling() {
    let f = Fixture::new(vec![plan("fictional-a", vec![])]);
    let host = f.open();
    connect(&host, Some("fictional-key-a")).unwrap();
    host.start(true, 1000).unwrap();
    host.state
        .lock()
        .unwrap()
        .sync
        .as_mut()
        .unwrap()
        .stop(false);
    assert!(host.tick(1000, || 1000));
    assert!(!host.status().unwrap().auto_sync_opt_in);
    assert!(!host.tick(2000, || 2000));
    assert_eq!(f.script.fetches.load(Ordering::SeqCst), 0);
}

#[test]
fn retired_setup_refusal_cannot_replace_current_error_or_key_state() {
    for disconnect in [false, true] {
        let gate = Arc::new(Gate::default());
        let mut p = plan("fictional-a", vec![]);
        p.connect_gate = Some(gate.clone());
        p.connect_error = Some(ff::Error::Authentication);
        let f = Fixture::new(vec![p, plan("fictional-a", vec![])]);
        let host = f.open();
        let worker = host.clone();
        let task = std::thread::spawn(move || connect(&worker, Some("fictional-key-a")));
        gate.entered();
        let retirement = if disconnect {
            Some(host.retire_connection().unwrap())
        } else {
            host.pause().unwrap();
            None
        };
        let before = host.status().unwrap();
        gate.release();
        assert_eq!(task.join().unwrap(), Err(Error::Cancelled));
        let after = host.status().unwrap();
        assert_eq!(after.error, before.error);
        assert_eq!(after.key_state, before.key_state);
        assert!(!after.credential_verified);
        assert_eq!(f.store.writes.load(Ordering::SeqCst), 0);
        assert_eq!(host.start(false, 1000), Err(Error::NotConnected));
        if let Some(generation) = retirement {
            host.forget_key(generation).unwrap();
        }
        // Settlement released the old attempt: an explicit new connect works.
        connect(&host, Some("fictional-key-b")).unwrap();
        assert!(host.status().unwrap().credential_verified);
    }
}

#[test]
fn current_setup_refusal_still_reports_rejected_credential() {
    let mut p = plan("fictional-a", vec![]);
    p.connect_error = Some(ff::Error::Authentication);
    let f = Fixture::new(vec![p]);
    let host = f.open();
    assert_eq!(
        connect(&host, Some("fictional-key-a")),
        Err(Error::Authentication)
    );
    let status = host.status().unwrap();
    assert_eq!(status.error, Some(Error::Authentication));
    assert_eq!(status.key_state, KeyState::Rejected);
    assert!(!status.credential_verified);
    assert_eq!(f.store.writes.load(Ordering::SeqCst), 0);
}

#[test]
fn retired_setup_rate_limit_keeps_durable_deadline_without_stale_error() {
    for disconnect in [false, true] {
        let gate = Arc::new(Gate::default());
        let mut p = plan("fictional-a", vec![]);
        p.connect_gate = Some(gate.clone());
        p.connect_error = Some(ff::Error::RateLimited { retry_at_ms: 61000 });
        let f = Fixture::new(vec![p]);
        let host = f.open();
        let worker = host.clone();
        let task = std::thread::spawn(move || connect(&worker, Some("fictional-key-a")));
        gate.entered();
        let retirement = if disconnect {
            Some(host.retire_connection().unwrap())
        } else {
            host.pause().unwrap();
            None
        };
        let before = host.status().unwrap();
        gate.release();
        assert_eq!(task.join().unwrap(), Err(Error::Cancelled));
        let after = host.status().unwrap();
        assert_eq!(after.error, before.error);
        assert_eq!(after.key_state, before.key_state);
        assert_eq!(after.retry_not_before_ms, 61000);
        assert_eq!(f.store.writes.load(Ordering::SeqCst), 0);
        if let Some(generation) = retirement {
            host.forget_key(generation).unwrap();
        }
        assert_eq!(connect(&host, Some("fictional-key-b")), Err(Error::NotDue));
        drop(host);
        let restarted = f.open();
        assert_eq!(restarted.status().unwrap().retry_not_before_ms, 61000);
        assert_eq!(
            connect(&restarted, Some("fictional-key-b")),
            Err(Error::NotDue)
        );
        assert_eq!(f.script.calls.load(Ordering::SeqCst), 1);
    }
}

fn is_hex_lifetime(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

#[test]
fn reversed_captured_status_after_newer_disconnect_is_orderable() {
    let f = Fixture::new(vec![plan(
        "fictional-a",
        vec![Ok(page("fictional-a", None))],
    )]);
    let host = f.open();
    connect(&host, Some("fictional-key-a")).unwrap();
    let started = host.start_status(true, 1000).unwrap();
    let older_captured = host.status().unwrap();
    assert_eq!(older_captured.lifetime, started.lifetime);
    assert_eq!(older_captured.revision, started.revision);

    let (gen_after_retire, retired) = host.retire_connection_status().unwrap();
    let (forget_res, disconnected) = host.forget_key_status(gen_after_retire).unwrap();
    forget_res.unwrap();

    // Deliver newer disconnected status first, then the older connected status:
    // a consumer comparing (lifetime, revision) keeps the newer disconnect.
    assert_eq!(older_captured.lifetime, retired.lifetime);
    assert_eq!(retired.lifetime, disconnected.lifetime);
    assert!(retired.revision > older_captured.revision);
    assert!(disconnected.revision > retired.revision);
    assert!(!disconnected.credential_verified);
    assert_eq!(disconnected.key_state, KeyState::NotSet);

    let mut accepted = disconnected.clone();
    if older_captured.lifetime == accepted.lifetime && older_captured.revision > accepted.revision {
        accepted = older_captured.clone();
    }
    assert_eq!(accepted.revision, disconnected.revision);
    assert!(!accepted.credential_verified);

    // Listing carries the same (lifetime, revision) while keeping pagination snapshot distinct.
    let listing = host.list(&owned("fictional-a"), 0, 10, None).unwrap();
    assert_eq!(listing.lifetime, disconnected.lifetime);
    assert_eq!(listing.revision, disconnected.revision);
    assert_ne!(listing.snapshot, listing.revision);
}

#[test]
fn reopen_creates_fresh_unpersisted_hex_lifetime_and_resets_revision() {
    let f = Fixture::new(vec![plan(
        "fictional-a",
        vec![Ok(page("fictional-a", None))],
    )]);
    let first = f.open();
    let initial = first.status().unwrap();
    assert!(is_hex_lifetime(&initial.lifetime));
    assert_eq!(initial.revision, 0);

    connect(&first, Some("fictional-key-a")).unwrap();
    first.start(false, 1000).unwrap();
    first.tick(1000, || 1000);
    let before_close = first.status().unwrap();
    assert_eq!(before_close.lifetime, initial.lifetime);
    assert!(before_close.revision > 0);
    let disk = fs::read_to_string(f.root.join("connection.json")).unwrap();
    assert!(!disk.contains(&before_close.lifetime));
    assert!(!before_close.lifetime.contains("fictional"));
    drop(first);

    let reopened = f.open();
    let after_reopen = reopened.status().unwrap();
    assert!(is_hex_lifetime(&after_reopen.lifetime));
    assert_ne!(after_reopen.lifetime, before_close.lifetime);
    assert_eq!(after_reopen.revision, 0);
    let listing = reopened.list(&owned("fictional-a"), 0, 10, None).unwrap();
    assert_eq!(listing.lifetime, after_reopen.lifetime);
    assert_eq!(listing.revision, 0);
}

#[test]
fn readonly_status_and_listing_keep_revision_stable_without_body_expansion() {
    let f = Fixture::new(vec![plan(
        "fictional-a",
        vec![Ok(page("fictional-a", None))],
    )]);
    let host = f.open();
    let s0 = host.status().unwrap();
    let s1 = host.status().unwrap();
    assert_eq!(s0.lifetime, s1.lifetime);
    assert_eq!(s0.revision, s1.revision);

    connect(&host, Some("fictional-key-a")).unwrap();
    host.start(false, 1000).unwrap();
    host.tick(1000, || 1000);

    let st_a = host.status().unwrap();
    let list_a = host.list(&owned("fictional-a"), 0, 10, None).unwrap();
    let st_b = host.status().unwrap();
    let list_b = host
        .list(&owned("fictional-a"), 0, 10, Some(list_a.snapshot))
        .unwrap();
    assert_eq!(st_a.lifetime, st_b.lifetime);
    assert_eq!(st_a.revision, st_b.revision);
    assert_eq!(list_a.lifetime, st_a.lifetime);
    assert_eq!(list_a.revision, st_a.revision);
    assert_eq!(list_b.lifetime, st_a.lifetime);
    assert_eq!(list_b.revision, st_a.revision);
    assert_eq!(list_a.snapshot, list_b.snapshot);

    // Zero body or credential leakage in serialized versioned payloads.
    let status_json = serde_json::to_string(&st_a).unwrap();
    let listing_json = serde_json::to_string(&list_a).unwrap();
    assert!(status_json.contains(&st_a.lifetime));
    assert!(listing_json.contains(&st_a.lifetime));
    assert!(!status_json.contains("fictional-garden"));
    assert!(!status_json.contains("blue planter"));
    assert!(!listing_json.contains("blue planter"));
    assert!(!listing_json.contains("fictional-key"));
}

#[test]
fn every_mutation_class_advances_revision_including_late_quota_and_retired_auth() {
    let connect_gate = Arc::new(Gate::default());
    let page_gate = Arc::new(Gate::default());
    let retired_auth_gate = Arc::new(Gate::default());
    let retired_quota_gate = Arc::new(Gate::default());

    let mut p_main = plan(
        "fictional-a",
        vec![
            Ok(page("fictional-a", Some("cursor-2"))),
            Err(catalog::Failure::RateLimited {
                retry_after_ms: 5_000,
            }),
            Err(catalog::Failure::Unauthorized),
        ],
    );
    p_main.connect_gate = Some(connect_gate.clone());
    p_main.page_gate = Some(page_gate.clone());

    let mut p_retired_auth = plan("fictional-a", vec![]);
    p_retired_auth.connect_gate = Some(retired_auth_gate.clone());
    p_retired_auth.connect_error = Some(ff::Error::Authentication);

    let mut p_retired_quota = plan("fictional-a", vec![]);
    p_retired_quota.connect_gate = Some(retired_quota_gate.clone());
    p_retired_quota.connect_error = Some(ff::Error::RateLimited {
        retry_at_ms: 50_000,
    });

    let p_cleanup = plan("fictional-a", vec![]);

    let mut p_auth_err = plan("fictional-a", vec![]);
    p_auth_err.connect_error = Some(ff::Error::Authentication);

    let p_terminal = plan("fictional-a", vec![]);

    let f = Fixture::new(vec![
        p_main,
        p_retired_auth,
        p_retired_quota,
        p_cleanup,
        p_auth_err,
        p_terminal,
    ]);
    let host = f.open();
    let mut last_rev = host.status().unwrap().revision;
    assert_eq!(last_rev, 0);

    // 1) Connect reservation advances revision while held, then acceptance + busy clear advance it.
    let worker = host.clone();
    let connect_task = std::thread::spawn(move || connect(&worker, Some("fictional-key-a")));
    connect_gate.entered();
    let reserved_rev = host.status().unwrap().revision;
    assert!(reserved_rev > last_rev);
    last_rev = reserved_rev;
    connect_gate.release();
    connect_task.join().unwrap().unwrap();
    let connected_rev = host.status().unwrap().revision;
    assert!(connected_rev > last_rev);
    last_rev = connected_rev;

    // 2) Auto opt-in and pause advance revision.
    let after_auto = host.start_status(true, 1000).unwrap();
    assert!(after_auto.revision > last_rev);
    last_rev = after_auto.revision;
    let after_pause = host.pause_status().unwrap();
    assert!(after_pause.revision > last_rev);
    last_rev = after_pause.revision;

    // 3) One-shot start, worker begin (observed while held), and page settlement advance revision.
    let after_once = host.start_status(false, 1000).unwrap();
    assert!(after_once.revision > last_rev);
    last_rev = after_once.revision;
    let worker = host.clone();
    let tick_task = std::thread::spawn(move || worker.tick_status(1000, || 1000));
    page_gate.entered();
    let begin_rev = host.status().unwrap().revision;
    assert!(begin_rev > last_rev);
    last_rev = begin_rev;
    page_gate.release();
    let after_page = tick_task.join().unwrap().unwrap();
    assert!(after_page.revision > last_rev);
    last_rev = after_page.revision;

    // 4) Worker page RateLimited quota settlement advances revision.
    let after_rate = host.tick_status(2000, || 2000).unwrap();
    assert!(after_rate.revision > last_rev);
    assert_eq!(after_rate.retry_not_before_ms, 7000);
    last_rev = after_rate.revision;

    // 5) Worker Authentication (ReconnectRequired) retirement advances revision.
    let after_worker_auth = host.tick_status(8000, || 8000).unwrap();
    assert!(after_worker_auth.revision > last_rev);
    assert_eq!(after_worker_auth.key_state, KeyState::Rejected);
    assert_eq!(after_worker_auth.error, Some(Error::Authentication));
    last_rev = after_worker_auth.revision;

    // 6) Disconnect retirement + key deletion advance revision.
    let (disconnect_gen, after_retire) = host.retire_connection_status().unwrap();
    assert!(after_retire.revision > last_rev);
    last_rev = after_retire.revision;
    let (forget_res, after_forget) = host.forget_key_status(disconnect_gen).unwrap();
    forget_res.unwrap();
    assert!(after_forget.revision > last_rev);
    last_rev = after_forget.revision;

    // 7) PR #525 retired auth: pause retires setup, then held Authentication settles busy=false
    // with a newer revision without stamping KeyState::Rejected or Error::Authentication.
    let worker = host.clone();
    let task = std::thread::spawn(move || {
        worker.connect(
            worker.generation().unwrap(),
            Some(Zeroizing::new("fictional-key-b".into())),
            ff::Selection::OwnedMeetings,
            ff::DateWindow::Last30CreationDays,
            9000,
        )
    });
    retired_auth_gate.entered();
    let paused_retired = host.pause_status().unwrap();
    assert!(paused_retired.revision > last_rev);
    last_rev = paused_retired.revision;
    retired_auth_gate.release();
    assert_eq!(task.join().unwrap(), Err(Error::Cancelled));
    let settled_retired_auth = host.status().unwrap();
    assert!(settled_retired_auth.revision > last_rev);
    assert_eq!(settled_retired_auth.key_state, KeyState::NotSet);
    assert_eq!(settled_retired_auth.error, paused_retired.error);
    last_rev = settled_retired_auth.revision;

    // 8) Retired setup RateLimited preserves durable quota and advances revision cleanly.
    let worker = host.clone();
    let task = std::thread::spawn(move || {
        worker.connect(
            worker.generation().unwrap(),
            Some(Zeroizing::new("fictional-key-c".into())),
            ff::Selection::OwnedMeetings,
            ff::DateWindow::Last30CreationDays,
            9500,
        )
    });
    retired_quota_gate.entered();
    let (_, retired_before_quota) = host.retire_connection_status().unwrap();
    assert!(retired_before_quota.revision > last_rev);
    last_rev = retired_before_quota.revision;
    retired_quota_gate.release();
    assert_eq!(task.join().unwrap(), Err(Error::Cancelled));
    let settled_retired_quota = host.status().unwrap();
    assert!(settled_retired_quota.revision > last_rev);
    assert_eq!(settled_retired_quota.retry_not_before_ms, 50_000);
    last_rev = settled_retired_quota.revision;

    // 9) Credential cleanup failure path after key_written advances revision.
    let write_gate = Arc::new(Gate::default());
    *f.store.write_gate.lock().unwrap() = Some(write_gate.clone());
    f.store.fail_delete.store(true, Ordering::SeqCst);
    let worker = host.clone();
    let task = std::thread::spawn(move || {
        worker.connect(
            worker.generation().unwrap(),
            Some(Zeroizing::new("fictional-key-d".into())),
            ff::Selection::OwnedMeetings,
            ff::DateWindow::Last30CreationDays,
            60_000,
        )
    });
    write_gate.entered();
    let (cleanup_gen, retired_write) = host.retire_connection_status().unwrap();
    assert!(retired_write.revision > last_rev);
    last_rev = retired_write.revision;
    write_gate.release();
    assert_eq!(task.join().unwrap(), Err(Error::Cancelled));
    let after_cleanup_fail = host.status().unwrap();
    assert!(after_cleanup_fail.revision > last_rev);
    assert_eq!(after_cleanup_fail.key_state, KeyState::Unreadable);
    last_rev = after_cleanup_fail.revision;
    f.store.fail_delete.store(false, Ordering::SeqCst);
    let (forget_res, after_recover_forget) = host.forget_key_status(cleanup_gen).unwrap();
    forget_res.unwrap();
    assert!(after_recover_forget.revision > last_rev);
    assert_eq!(after_recover_forget.key_state, KeyState::NotSet);
    last_rev = after_recover_forget.revision;

    // 10) Unretired connect Authentication failure advances revision and reports Rejected.
    let (auth_res, after_auth_err) = host
        .connect_status(
            host.generation().unwrap(),
            Some(Zeroizing::new("fictional-key-e".into())),
            ff::Selection::OwnedMeetings,
            ff::DateWindow::Last30CreationDays,
            61_000,
        )
        .unwrap();
    assert_eq!(auth_res, Err(Error::Authentication));
    assert!(after_auth_err.revision > last_rev);
    assert_eq!(after_auth_err.key_state, KeyState::Rejected);
    assert_eq!(after_auth_err.error, Some(Error::Authentication));
    last_rev = after_auth_err.revision;

    // 11) Worker terminal catalog refusal advances revision and disables opt-in.
    host.connect(
        host.generation().unwrap(),
        Some(Zeroizing::new("fictional-key-f".into())),
        ff::Selection::OwnedMeetings,
        ff::DateWindow::Last30CreationDays,
        62_000,
    )
    .unwrap();
    host.start(true, 62_000).unwrap();
    let before_terminal = host.status().unwrap().revision;
    assert!(before_terminal > last_rev);
    host.state
        .lock()
        .unwrap()
        .sync
        .as_mut()
        .unwrap()
        .stop(false);
    let after_terminal = host.tick_status(62_000, || 62_000).unwrap();
    assert!(after_terminal.revision > before_terminal);
    assert!(!after_terminal.auto_sync_opt_in);
    assert_eq!(after_terminal.error, Some(Error::Unavailable));
}

#[test]
fn near_bound_connect_preserves_stop_disconnect_and_held_completion_within_js_safe_integer() {
    let gate = Arc::new(Gate::default());
    let mut p = plan("fictional-a", vec![]);
    p.connect_gate = Some(gate.clone());
    p.connect_error = Some(ff::Error::RateLimited {
        retry_at_ms: 90_000,
    });
    let f = Fixture::new(vec![p]);
    let host = f.open();
    host.state.lock().unwrap().revision = ADMISSION_MAX_REVISION - 1;

    let worker = host.clone();
    let task = std::thread::spawn(move || connect(&worker, Some("fictional-key-a")));
    gate.entered();

    let at_bound = host.status().unwrap();
    assert_eq!(at_bound.revision, ADMISSION_MAX_REVISION);

    // Stop (pause) and Disconnect MUST still succeed at the admission ceiling.
    let paused = host.pause_status().unwrap();
    assert_eq!(paused.revision, ADMISSION_MAX_REVISION + 1);
    // Repeated no-op pause in the reserve zone does not burn reserve slots.
    let paused_again = host.pause_status().unwrap();
    assert_eq!(paused_again.revision, paused.revision);

    let (disconnect_gen, retired) = host.retire_connection_status().unwrap();
    assert_eq!(retired.revision, ADMISSION_MAX_REVISION + 2);
    // Repeated no-op disconnect in the reserve zone does not burn reserve slots.
    let (disconnect_gen_again, retired_again) = host.retire_connection_status().unwrap();
    assert_eq!(disconnect_gen_again, disconnect_gen);
    assert_eq!(retired_again.revision, retired.revision);

    // Held connect settles late quota and releases busy using settlement reserve.
    gate.release();
    assert_eq!(task.join().unwrap(), Err(Error::Cancelled));
    let settled = host.status().unwrap();
    assert!(settled.revision > retired.revision);
    assert!(settled.revision <= MAX_SAFE_REVISION);
    assert_eq!(settled.retry_not_before_ms, 90_000);
    assert!(!settled.credential_verified);

    // Forget key completes cleanly and stays JS-safe.
    let (forget_res, after_forget) = host.forget_key_status(disconnect_gen).unwrap();
    forget_res.unwrap();
    assert!(after_forget.revision <= MAX_SAFE_REVISION);
    assert_eq!(after_forget.key_state, KeyState::NotSet);

    // New admissions past the retry deadline refuse with Error::Unavailable without mutating state.
    let (refused, refused_status) = host
        .connect_status(
            host.generation().unwrap(),
            Some(Zeroizing::new("fictional-key-b".into())),
            ff::Selection::OwnedMeetings,
            ff::DateWindow::Last30CreationDays,
            100_000,
        )
        .unwrap();
    assert_eq!(refused, Err(Error::Unavailable));
    assert_eq!(refused_status.revision, after_forget.revision);
    assert!(refused_status.revision <= MAX_SAFE_REVISION);
    assert_eq!(f.script.calls.load(Ordering::SeqCst), 1);
}

#[test]
fn near_bound_page_fetch_and_continuing_opt_in_retire_cleanly_within_js_safe_integer() {
    // Subcase A: held page admitted right at ADMISSION_MAX_REVISION, then Pause + Disconnect +
    // forget_key + held page completion all succeed cleanly.
    {
        let gate = Arc::new(Gate::default());
        let mut p = plan(
            "fictional-a",
            vec![Ok(page("fictional-a", Some("next-cursor")))],
        );
        p.page_gate = Some(gate.clone());
        let f = Fixture::new(vec![p]);
        let host = f.open();
        connect(&host, Some("fictional-key-a")).unwrap();
        host.start(true, 1000).unwrap();
        host.state.lock().unwrap().revision = ADMISSION_MAX_REVISION - 1;

        let worker = host.clone();
        let task = std::thread::spawn(move || worker.tick_status(1000, || 1000));
        gate.entered();
        assert_eq!(host.status().unwrap().revision, ADMISSION_MAX_REVISION);

        let paused = host.pause_status().unwrap();
        assert_eq!(paused.revision, ADMISSION_MAX_REVISION + 1);
        assert!(!paused.auto_sync_opt_in);

        let (gen_after, retired) = host.retire_connection_status().unwrap();
        assert_eq!(retired.revision, ADMISSION_MAX_REVISION + 2);
        assert!(!retired.credential_verified);

        let (forget_res, forgotten) = host.forget_key_status(gen_after).unwrap();
        forget_res.unwrap();
        assert_eq!(forgotten.revision, ADMISSION_MAX_REVISION + 3);
        assert_eq!(forgotten.key_state, KeyState::NotSet);

        gate.release();
        let settled = task.join().unwrap().unwrap();
        assert_eq!(settled.revision, ADMISSION_MAX_REVISION + 4);
        assert!(settled.revision <= MAX_SAFE_REVISION);
        assert!(!settled.auto_sync_opt_in);
        assert!(!settled.credential_verified);
        assert_eq!(host.start(true, 2000), Err(Error::NotConnected));
        assert_eq!(
            connect(&host, Some("fictional-key-b")),
            Err(Error::Unavailable)
        );
    }

    // Subcase B: uninterrupted continuing auto-sync hits the admission ceiling on page settlement
    // and immediately stops opt-in rather than representing it as continuing.
    {
        let f = Fixture::new(vec![plan(
            "fictional-a",
            vec![
                Ok(page("fictional-a", Some("next-cursor"))),
                Ok(page("fictional-a", None)),
            ],
        )]);
        let host = f.open();
        connect(&host, Some("fictional-key-a")).unwrap();
        host.start(true, 1000).unwrap();
        host.state.lock().unwrap().revision = ADMISSION_MAX_REVISION - 1;

        let settled = host.tick_status(1000, || 1000).unwrap();
        assert_eq!(settled.revision, ADMISSION_MAX_REVISION + 1);
        assert!(!settled.auto_sync_opt_in);
        assert_eq!(settled.error, Some(Error::Unavailable));
        assert_eq!(host.start(true, 2000), Err(Error::Unavailable));

        // Disconnect and key deletion still succeed in the reserve.
        let (gen_after, retired) = host.retire_connection_status().unwrap();
        assert!(retired.revision > settled.revision);
        assert!(!retired.credential_verified);
        let (forget_res, forgotten) = host.forget_key_status(gen_after).unwrap();
        forget_res.unwrap();
        assert!(forgotten.revision > retired.revision);
        assert!(forgotten.revision <= MAX_SAFE_REVISION);
        assert_eq!(forgotten.key_state, KeyState::NotSet);
    }

    // Subcase C: start refuses at ADMISSION_MAX_REVISION - 1 so it never enables an unrunnable opt-in.
    {
        let f = Fixture::new(vec![plan("fictional-a", vec![])]);
        let host = f.open();
        connect(&host, Some("fictional-key-a")).unwrap();
        host.state.lock().unwrap().revision = ADMISSION_MAX_REVISION - 1;
        assert_eq!(host.start(true, 1000), Err(Error::Unavailable));
        assert!(!host.status().unwrap().auto_sync_opt_in);
        let (gen_after, _) = host.retire_connection_status().unwrap();
        host.forget_key(gen_after).unwrap();
        assert!(host.status().unwrap().revision <= MAX_SAFE_REVISION);
    }
}

#[test]
fn worst_case_six_reserve_transactions_reach_max_safe_revision_without_overflow() {
    let f = Fixture::new(vec![
        plan("fictional-a", vec![]),
        plan("fictional-b", vec![]),
    ]);
    let host = f.open();
    connect(&host, Some("fictional-key-a")).unwrap();

    // Force a failed catalog open on the second scope (after Tx 4c clears s.sync = None),
    // and force credential cleanup delete failure (leaving KeyState::Unreadable in Tx 4d),
    // exercising every single one of the 6 reserved post-admission transactions:
    //   +1 Tx 4c partial mutation (s.sync = None before open_catalog error)
    //   +2 Tx 4d cleanup failure (key_state = Unreadable)
    //   +3 Tx 4e terminal busy/error settlement
    //   +4 explicit pause()
    //   +5 explicit retire_connection()
    //   +6 explicit forget_key() after keychain recovers -> KeyState::NotSet
    let scope_b = owned("fictional-b");
    let digest = Sha256::digest(serde_json::to_vec(&scope_b).unwrap());
    fs::write(f.root.join(format!("{digest:x}")), b"not-a-directory").unwrap();
    f.store.fail_delete.store(true, Ordering::SeqCst);

    host.state.lock().unwrap().revision = ADMISSION_MAX_REVISION - 1;
    let (res, after_connect) = host
        .connect_status(
            host.generation().unwrap(),
            Some(Zeroizing::new("fictional-key-b".into())),
            ff::Selection::OwnedMeetings,
            ff::DateWindow::Last30CreationDays,
            2000,
        )
        .unwrap();
    assert_eq!(res, Err(Error::Storage));
    assert_eq!(after_connect.key_state, KeyState::Unreadable);
    assert_eq!(after_connect.revision, ADMISSION_MAX_REVISION + 3);

    let after_pause = host.pause_status().unwrap();
    assert_eq!(after_pause.revision, ADMISSION_MAX_REVISION + 4);

    let (disconnect_gen, after_disconnect) = host.retire_connection_status().unwrap();
    assert_eq!(after_disconnect.revision, ADMISSION_MAX_REVISION + 5);

    f.store.fail_delete.store(false, Ordering::SeqCst);
    let (forget_res, after_forget) = host.forget_key_status(disconnect_gen).unwrap();
    forget_res.unwrap();
    assert_eq!(after_forget.key_state, KeyState::NotSet);
    assert_eq!(after_forget.revision, MAX_SAFE_REVISION);

    // Further no-op pause/disconnect/forget stay idempotent at MAX_SAFE_REVISION,
    // and new admissions refuse cleanly.
    assert_eq!(host.pause_status().unwrap().revision, MAX_SAFE_REVISION);
    assert_eq!(
        host.retire_connection_status().unwrap().1.revision,
        MAX_SAFE_REVISION
    );
    assert_eq!(
        connect(&host, Some("fictional-key-c")),
        Err(Error::Unavailable)
    );
}

// ---- Explicit scoped summary reads (local archive only) ----

const FICTIONAL_TRANSCRIPT: &str = "Private fictional blue planter transcript.";
const FICTIONAL_CHAPTERS: &str = "Fictional teal chapter outline from the transcript.";

fn summary_json(overview: &str) -> String {
    serde_json::json!({
        "overview": overview,
        "action_items": "Fictional: water the ferns on Thursday.",
        "keywords": ["fictional ferns", "fictional trellis"],
        "transcript_chapters": FICTIONAL_CHAPTERS,
        "meeting_type": null,
        "gist": "   ",
    })
    .to_string()
}
fn summary_page(account: &str, summary: Option<String>) -> catalog::SyncPage {
    let mut page = page(account, None);
    page.records[0].components = vec![catalog::Component {
        kind: "transcriptJson".into(),
        text: FICTIONAL_TRANSCRIPT.into(),
    }];
    if let Some(summary) = summary {
        page.records[0].components.push(catalog::Component {
            kind: "summaryJson".into(),
            text: summary,
        });
    }
    page
}
/// Connects, imports one scan and returns the host with its retained record.
fn imported(f: &Fixture) -> Arc<Host> {
    let host = f.open();
    connect(&host, Some("fictional-key-a")).unwrap();
    host.start(false, 1000).unwrap();
    assert!(host.tick(1000, || 1000));
    host
}
fn body_request(host: &Host) -> BodyReadRequest {
    let status = host.status().unwrap();
    let listing = host.list(&owned("fictional-a"), 0, 10, None).unwrap();
    BodyReadRequest {
        lifetime: status.lifetime,
        after_revision: status.revision,
        scope: owned("fictional-a"),
        source_id: listing.entries[0].source_id.clone(),
        entry_revision: listing.entries[0].revision,
        part: BodyPart::Summary,
    }
}

#[test]
fn summary_read_returns_only_the_selected_stored_summary_without_network_key_or_revision() {
    let f = Fixture::new(vec![plan(
        "fictional-a",
        vec![Ok(summary_page(
            "fictional-a",
            Some(summary_json("Fictional overview of the garden rota.")),
        ))],
    )]);
    let host = imported(&f);
    let fetches = f.script.fetches.load(Ordering::SeqCst);
    let reads = f.store.reads.load(Ordering::SeqCst);
    let before = host.status().unwrap();
    let read = host.read_body(body_request(&host)).unwrap();
    let after = host.status().unwrap();
    assert_eq!(before.revision, after.revision);
    assert_eq!(read.revision, after.revision);
    assert_eq!(read.lifetime, after.lifetime);
    assert_eq!(f.script.fetches.load(Ordering::SeqCst), fetches);
    assert_eq!(f.script.calls.load(Ordering::SeqCst), 1);
    assert_eq!(f.store.reads.load(Ordering::SeqCst), reads);
    assert_eq!(read.source_id, "fictional-garden");
    assert_eq!(read.part, BodyPart::Summary);
    assert!(read.provider_summary_stored);
    assert_eq!(read.local_summary, None);
    let keys: Vec<_> = read.sections.iter().map(|s| s.key).collect();
    assert_eq!(keys, ["overview", "action_items", "keywords"]);
    assert_eq!(read.sections[2].text, "fictional ferns\nfictional trellis");
    assert!(!read.truncated);
    assert_eq!(read.max_chars, MAX_BODY_READ_CHARS);
    let json = serde_json::to_string(&read).unwrap();
    assert!(
        !json.contains("blue planter"),
        "transcript must not be read"
    );
    assert!(!json.contains("teal chapter"), "chapters are not returned");
    assert!(!json.contains("fictional-key"));
    let debug = format!("{read:?}");
    assert!(!debug.contains("garden rota") && !debug.contains("ferns"));
    // A record without a stored summary reads as empty, not as transcript.
    let f = Fixture::new(vec![plan(
        "fictional-a",
        vec![Ok(summary_page("fictional-a", None))],
    )]);
    let host = imported(&f);
    let read = host.read_body(body_request(&host)).unwrap();
    assert!(!read.provider_summary_stored);
    assert!(read.sections.is_empty());
    assert!(!serde_json::to_string(&read)
        .unwrap()
        .contains("blue planter"));
}

#[test]
fn summary_read_is_bounded_on_character_boundaries_and_counts_what_was_left_out() {
    let long = "é".repeat(MAX_BODY_READ_CHARS + 500);
    let f = Fixture::new(vec![plan(
        "fictional-a",
        vec![Ok(summary_page("fictional-a", Some(summary_json(&long))))],
    )]);
    let host = imported(&f);
    {
        // The person's separate local summary overlay is returned first and
        // shares the same bound; the provider original stays intact.
        let mut s = host.state.lock().unwrap();
        s.sync
            .as_mut()
            .unwrap()
            .edit_summary(
                "fictional-garden",
                1,
                0,
                Some("Fictional local edit.".into()),
            )
            .unwrap();
    }
    let read = host.read_body(body_request(&host)).unwrap();
    assert_eq!(read.local_summary.as_deref(), Some("Fictional local edit."));
    assert_eq!(read.local_summary_revision, 1);
    assert!(read.truncated);
    assert_eq!(read.returned_chars, MAX_BODY_READ_CHARS);
    let returned: usize = read.local_summary.as_ref().unwrap().chars().count()
        + read
            .sections
            .iter()
            .map(|s| s.text.chars().count())
            .sum::<usize>();
    assert_eq!(returned, MAX_BODY_READ_CHARS);
    assert_eq!(
        read.sections.len(),
        1,
        "later sections are left out at the bound"
    );
    assert!(read.sections[0].text.chars().all(|c| c == 'é'));
    let stored = "Fictional local edit.".chars().count()
        + MAX_BODY_READ_CHARS
        + 500
        + "Fictional: water the ferns on Thursday.".chars().count()
        + "fictional ferns\nfictional trellis".chars().count();
    assert_eq!(read.stored_chars, stored);
}

#[test]
fn summary_read_requested_before_stop_or_disconnect_is_retired_but_archive_stays_readable() {
    let f = Fixture::new(vec![plan(
        "fictional-a",
        vec![Ok(summary_page(
            "fictional-a",
            Some(summary_json("Fictional overview.")),
        ))],
    )]);
    let host = imported(&f);
    let before_stop = body_request(&host);
    let stopped = host.pause_status().unwrap();
    assert_eq!(stopped.body_read_fence, stopped.revision);
    assert_eq!(host.read_body(before_stop), Err(Error::Cancelled));
    let after_stop = body_request(&host);
    assert!(host.read_body(after_stop.clone()).is_ok());

    let (generation, disconnected) = host.retire_connection_status().unwrap();
    assert_eq!(disconnected.body_read_fence, disconnected.revision);
    host.forget_key(generation).unwrap();
    assert_eq!(host.read_body(after_stop), Err(Error::Cancelled));
    // Retained copies remain readable after an explicit, newer request.
    let after_disconnect = body_request(&host);
    let read = host.read_body(after_disconnect).unwrap();
    assert_eq!(read.sections[0].text, "Fictional overview.");
    assert!(!host.status().unwrap().credential_verified);
    assert_eq!(f.script.calls.load(Ordering::SeqCst), 1);
    let json = serde_json::to_value(host.status().unwrap()).unwrap();
    assert_eq!(json["bodyReadFence"], disconnected.revision);
}

#[test]
fn late_summary_read_finishing_after_stop_disconnect_or_resync_is_not_returned() {
    let f = Fixture::new(vec![
        plan(
            "fictional-a",
            vec![Ok(summary_page(
                "fictional-a",
                Some(summary_json("Fictional first.")),
            ))],
        ),
        plan(
            "fictional-a",
            vec![Ok(summary_page(
                "fictional-a",
                Some(summary_json("Fictional second.")),
            ))],
        ),
    ]);
    let host = imported(&f);

    let late = host.begin_body_read(body_request(&host)).unwrap();
    host.pause().unwrap();
    assert_eq!(host.finish_body_read(late).unwrap_err(), Error::Cancelled);

    let late = host.begin_body_read(body_request(&host)).unwrap();
    host.retire_connection().unwrap();
    assert_eq!(host.finish_body_read(late).unwrap_err(), Error::Cancelled);

    // A newer sync of the same entry retires a read of the older revision.
    connect(&host, Some("fictional-key-a")).unwrap();
    let late = host.begin_body_read(body_request(&host)).unwrap();
    let old = body_request(&host);
    host.start(false, 2000).unwrap();
    assert!(host.tick(2000, || 2000));
    assert_eq!(host.finish_body_read(late).unwrap_err(), Error::StalePage);
    let mut fresh = old;
    fresh.after_revision = host.status().unwrap().revision;
    assert_eq!(host.read_body(fresh), Err(Error::StalePage));
    let read = host.read_body(body_request(&host)).unwrap();
    assert_eq!(read.entry_revision, 2);
    assert_eq!(read.sections[0].text, "Fictional second.");
}

#[test]
fn out_of_order_summary_reads_each_carry_their_own_selection_and_host_version() {
    let f = Fixture::new(vec![plan(
        "fictional-a",
        vec![Ok(summary_page(
            "fictional-a",
            Some(summary_json("Fictional overview.")),
        ))],
    )]);
    let host = imported(&f);
    let first = host.begin_body_read(body_request(&host)).unwrap();
    let second = host.begin_body_read(body_request(&host)).unwrap();
    let second = host.finish_body_read(second).unwrap();
    let first = host.finish_body_read(first).unwrap();
    assert_eq!(first.revision, second.revision);
    assert_eq!(first.lifetime, second.lifetime);
    assert_eq!(first.entry_revision, 1);

    // Requests from another host lifetime, from a revision this host never
    // reached, for another scope or for an unknown record are all refused.
    let mut foreign = body_request(&host);
    foreign.lifetime = "0".repeat(64);
    assert_eq!(host.read_body(foreign), Err(Error::Cancelled));
    let mut future = body_request(&host);
    future.after_revision += 1;
    assert_eq!(host.read_body(future), Err(Error::Cancelled));
    let mut other = body_request(&host);
    other.scope = owned("fictional-b");
    assert_eq!(host.read_body(other), Err(Error::ScopeChanged));
    let mut unknown = body_request(&host);
    unknown.source_id = "fictional-absent".into();
    assert_eq!(host.read_body(unknown), Err(Error::NotFound));
    let mut control = body_request(&host);
    control.source_id = "fictional\ngarden".into();
    assert_eq!(host.read_body(control), Err(Error::NotFound));
    let mut stale = body_request(&host);
    stale.entry_revision = 7;
    assert_eq!(host.read_body(stale), Err(Error::StalePage));
}

#[test]
fn summary_read_refuses_withdrawn_records_and_transcript_parts() {
    let mut withdrawn = summary_page("fictional-a", None);
    withdrawn.records.clear();
    withdrawn.withdrawn_ids = vec!["fictional-garden".into()];
    let f = Fixture::new(vec![plan(
        "fictional-a",
        vec![
            Ok(summary_page(
                "fictional-a",
                Some(summary_json("Fictional.")),
            )),
            Ok(withdrawn),
        ],
    )]);
    let host = imported(&f);
    host.start(false, 2000).unwrap();
    assert!(host.tick(2000, || 2000));
    assert_eq!(host.read_body(body_request(&host)), Err(Error::Withheld));

    // The wire request cannot name a transcript (or any other) part.
    let request = |part: &str| {
        serde_json::from_value::<BodyReadRequest>(serde_json::json!({
            "lifetime": "a",
            "afterRevision": 1,
            "scope": owned("fictional-a"),
            "sourceId": "fictional-garden",
            "entryRevision": 1,
            "part": part,
        }))
    };
    assert!(request("summary").is_ok());
    assert!(request("transcript").is_err());
    assert!(request("transcriptJson").is_err());
}

#[test]
fn summary_read_errors_are_fixed_messages_without_record_text() {
    let f = Fixture::new(vec![plan(
        "fictional-a",
        vec![Ok(summary_page(
            "fictional-a",
            Some("not json: private fictional blue planter summary".into()),
        ))],
    )]);
    let host = imported(&f);
    let error = host.read_body(body_request(&host)).unwrap_err();
    assert_eq!(error, Error::Storage);
    for error in [
        Error::Storage,
        Error::Cancelled,
        Error::NotFound,
        Error::Withheld,
        Error::StalePage,
        Error::ScopeChanged,
    ] {
        let rendered = [
            error.message().to_owned(),
            format!("{error:?}"),
            serde_json::to_string(&error).unwrap(),
        ]
        .join(" ");
        assert!(!rendered.contains("planter"));
        assert!(!rendered.contains("fictional-garden"));
    }
    assert_eq!(
        serde_json::to_string(&Error::NotFound).unwrap(),
        "\"notFound\""
    );
    assert_eq!(
        serde_json::to_string(&Error::Withheld).unwrap(),
        "\"withheld\""
    );
    let pending = host.begin_body_read(body_request(&host)).unwrap();
    assert_eq!(format!("{pending:?}"), "PendingBodyRead(redacted)");
}

// ---- Explicit deletion of the local archive ----

fn files_named(dir: &Path, name: &str, found: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let kind = entry.file_type().unwrap();
        if kind.is_dir() {
            files_named(&entry.path(), name, found);
        } else if entry.file_name() == name {
            found.push(entry.path());
        }
    }
}
fn catalogs_on_disk(f: &Fixture) -> Vec<PathBuf> {
    let mut found = Vec::new();
    files_named(&f.root, "catalog.json", &mut found);
    found
}

#[test]
fn delete_removes_every_scope_archive_and_keeps_connection_key_and_unrelated_files() {
    let f = Fixture::new(vec![
        plan(
            "fictional-a",
            vec![Ok(summary_page(
                "fictional-a",
                Some(summary_json("Fictional overview.")),
            ))],
        ),
        plan("fictional-a", vec![]),
    ]);
    let host = imported(&f);
    // A second, explicitly chosen scope keeps the first scope's catalog on disk.
    host.connect(
        host.generation().unwrap(),
        Some(Zeroizing::new("fictional-key-a".into())),
        ff::Selection::AllAccessibleMeetings,
        ff::DateWindow::AllAvailableCreationDates,
        1000,
    )
    .unwrap();
    assert_eq!(catalogs_on_disk(&f).len(), 1);
    // Things deletion must not touch: unrelated names in the archive root, a
    // look-alike folder name that is not a catalog, and a sibling outside it.
    fs::write(f.root.join("unrelated.txt"), "fictional keep").unwrap();
    fs::create_dir_all(f.root.join("not-a-catalog")).unwrap();
    fs::write(f.root.join("not-a-catalog/catalog.json"), "{}").unwrap();
    let outside = f.root.with_file_name(format!(
        "{}-outside",
        f.root.file_name().unwrap().to_str().unwrap()
    ));
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("catalog.json"), "fictional outside").unwrap();
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&outside, f.root.join("f".repeat(64))).unwrap();
    }
    let before = host.status().unwrap();

    let (result, status) = host.delete_archive_status().unwrap();
    result.unwrap();
    assert!(status.delete_failures.is_empty());
    assert_eq!(status.error, None);
    assert_eq!(status.revision, before.revision + 2);
    assert_eq!(status.body_read_fence, status.revision);
    assert_eq!(status.status.as_ref().unwrap().retained_count, 0);
    assert!(!status.auto_sync_opt_in);
    // The connection, verified session and saved key are untouched.
    assert!(status.credential_verified);
    assert_eq!(status.key_state, KeyState::Saved);
    assert!(f.store.key.lock().unwrap().is_some());
    assert!(f.root.join("connection.json").exists());
    let current = host.status().unwrap().scope.unwrap();
    assert_eq!(host.list(&current, 0, 10, None).unwrap().total, 0);
    // Every Fireflies catalog is gone; unrelated files and the outside folder stay.
    assert_eq!(
        catalogs_on_disk(&f),
        [f.root.join("not-a-catalog/catalog.json")]
    );
    assert!(f.root.join("unrelated.txt").exists());
    assert_eq!(
        fs::read_to_string(outside.join("catalog.json")).unwrap(),
        "fictional outside"
    );
    // Restart reopens nothing that was deleted.
    drop(host);
    let host = f.open();
    let reopened = host.status().unwrap();
    assert_eq!(reopened.status.unwrap().retained_count, 0);
    assert_eq!(reopened.key_state, KeyState::Saved);
    let _ = fs::remove_dir_all(&outside);
}

#[test]
fn delete_is_refused_while_a_page_or_setup_is_in_flight_and_stops_further_scans() {
    let gate = Arc::new(Gate::default());
    let mut p = plan(
        "fictional-a",
        vec![
            Ok(summary_page(
                "fictional-a",
                Some(summary_json("Fictional.")),
            )),
            Ok(summary_page(
                "fictional-a",
                Some(summary_json("Fictional.")),
            )),
        ],
    );
    p.page_gate = Some(gate.clone());
    let f = Fixture::new(vec![p]);
    let host = f.open();
    connect(&host, Some("fictional-key-a")).unwrap();
    host.start(true, 1000).unwrap();
    let worker = host.clone();
    let task = std::thread::spawn(move || worker.tick(1000, || 1000));
    gate.entered();
    let (refused, during) = host.delete_archive_status().unwrap();
    assert_eq!(refused, Err(Error::Busy));
    assert!(during.auto_sync_opt_in, "a refused delete changes nothing");
    gate.release();
    assert!(task.join().unwrap());
    assert_eq!(catalogs_on_disk(&f).len(), 1);

    // Between pages, deletion stops the opted-in scan first.
    let (result, status) = host.delete_archive_status().unwrap();
    result.unwrap();
    assert!(!status.auto_sync_opt_in);
    let fetches = f.script.fetches.load(Ordering::SeqCst);
    assert!(!host.tick(400_000, || 400_000));
    assert_eq!(f.script.fetches.load(Ordering::SeqCst), fetches);
    assert!(catalogs_on_disk(&f).is_empty());
    assert_eq!(
        host.list(&owned("fictional-a"), 0, 10, None).unwrap().total,
        0
    );

    // A setup still verifying its key refuses deletion too.
    let connect_gate = Arc::new(Gate::default());
    let mut setup = plan("fictional-a", vec![]);
    setup.connect_gate = Some(connect_gate.clone());
    f.script.plans.lock().unwrap().push_back(setup);
    let worker = host.clone();
    let task = std::thread::spawn(move || connect(&worker, Some("fictional-key-a")));
    connect_gate.entered();
    assert_eq!(host.delete_archive_status().unwrap().0, Err(Error::Busy));
    connect_gate.release();
    task.join().unwrap().unwrap();
}

#[test]
fn a_scan_or_summary_read_admitted_before_delete_cannot_bring_content_back() {
    let f = Fixture::new(vec![plan(
        "fictional-a",
        vec![
            Ok(summary_page(
                "fictional-a",
                Some(summary_json("Fictional.")),
            )),
            Ok(summary_page(
                "fictional-a",
                Some(summary_json("Fictional again.")),
            )),
        ],
    )]);
    let host = imported(&f);
    let late_read = host.begin_body_read(body_request(&host)).unwrap();
    let stale_request = body_request(&host);
    host.start(true, 2000).unwrap();
    host.delete_archive_status().unwrap().0.unwrap();
    assert_eq!(
        host.finish_body_read(late_read).unwrap_err(),
        Error::Cancelled
    );
    assert_eq!(host.read_body(stale_request), Err(Error::Cancelled));
    // The opt-in admitted before deletion is gone; nothing is fetched or written.
    assert!(!host.tick(2000, || 2000));
    assert!(catalogs_on_disk(&f).is_empty());
    // Only a new explicit scan can import again.
    host.start(false, 3000).unwrap();
    assert!(host.tick(3000, || 3000));
    assert_eq!(
        host.list(&owned("fictional-a"), 0, 10, None).unwrap().total,
        1
    );
}

static FAIL_CATALOG_REMOVAL: AtomicBool = AtomicBool::new(false);
fn failing_remove(path: &Path) -> std::io::Result<()> {
    if FAIL_CATALOG_REMOVAL.load(Ordering::SeqCst)
        && path.file_name().is_some_and(|name| name == "catalog.json")
    {
        return Err(std::io::ErrorKind::PermissionDenied.into());
    }
    fs::remove_file(path)
}

#[test]
fn partial_delete_is_reported_with_what_remains_and_a_retry_completes_it() {
    let f = Fixture::new(vec![plan(
        "fictional-a",
        vec![Ok(summary_page(
            "fictional-a",
            Some(summary_json("Fictional private overview.")),
        ))],
    )]);
    let mut host = Host::open(
        f.root.clone(),
        Box::new(f.store.clone()),
        Box::new(f.script.clone()),
    )
    .unwrap();
    host.remove_file = failing_remove;
    let host = Arc::new(host);
    connect(&host, Some("fictional-key-a")).unwrap();
    host.start(false, 1000).unwrap();
    assert!(host.tick(1000, || 1000));

    FAIL_CATALOG_REMOVAL.store(true, Ordering::SeqCst);
    let (result, status) = host.delete_archive_status().unwrap();
    FAIL_CATALOG_REMOVAL.store(false, Ordering::SeqCst);
    assert_eq!(result, Err(Error::DeleteIncomplete));
    assert_eq!(status.error, Some(Error::DeleteIncomplete));
    assert_eq!(status.delete_failures, ["meetingContent", "archiveFolder"]);
    // The status is truthful: the meeting that could not be removed is still listed.
    assert_eq!(status.status.as_ref().unwrap().retained_count, 1);
    assert_eq!(catalogs_on_disk(&f).len(), 1);
    let json = serde_json::to_string(&status).unwrap();
    assert!(json.contains(r#""deleteFailures":["meetingContent","archiveFolder"]"#));
    assert!(!json.contains("private overview"));
    assert!(!json.contains(f.root.to_str().unwrap()));
    assert!(!Error::DeleteIncomplete.message().contains("catalog"));

    let (retry, status) = host.delete_archive_status().unwrap();
    retry.unwrap();
    assert!(status.delete_failures.is_empty());
    assert_eq!(status.error, None);
    assert_eq!(status.status.unwrap().retained_count, 0);
    assert!(catalogs_on_disk(&f).is_empty());
}

#[test]
fn delete_without_any_archive_succeeds_and_keeps_a_disconnected_state() {
    let f = Fixture::new(vec![plan(
        "fictional-a",
        vec![Ok(summary_page("fictional-a", None))],
    )]);
    let fresh = f.open();
    let (result, status) = fresh.delete_archive_status().unwrap();
    result.unwrap();
    assert!(status.scope.is_none() && status.status.is_none());
    drop(fresh);

    let host = imported(&f);
    let generation = host.retire_connection().unwrap();
    host.forget_key(generation).unwrap();
    let (result, status) = host.delete_archive_status().unwrap();
    result.unwrap();
    let sync_status = status.status.unwrap();
    assert_eq!(sync_status.state, catalog::SyncState::Disconnected);
    assert_eq!(sync_status.retained_count, 0);
    assert!(catalogs_on_disk(&f).is_empty());
}

/// A second copy of the app starting on the same folder, as an update restart
/// does while this copy is still running.
fn new_copy_opens(f: &Fixture) -> Result<usize, Error> {
    let host = Host::open(
        f.root.clone(),
        Box::new(f.store.clone()),
        Box::new(f.script.clone()),
    )?;
    let total = host.list(&owned("fictional-a"), 0, 10, None)?.total;
    Ok(total)
}

#[test]
fn an_update_restart_hands_the_archive_to_the_new_copy_while_this_one_still_runs() {
    let f = Fixture::new(vec![plan(
        "fictional-a",
        vec![Ok(summary_page("fictional-a", None))],
    )]);
    let host = imported(&f);
    host.start(true, 1000).unwrap();
    assert_eq!(new_copy_opens(&f), Err(Error::Storage));

    assert!(host.release_for_restart(Duration::ZERO));
    // Nothing in the closing copy can take the archive back or fetch again.
    assert_eq!(host.start(true, 400_000), Err(Error::Unavailable));
    assert_eq!(connect(&host, None), Err(Error::Unavailable));
    assert_eq!(
        host.delete_archive_status().unwrap().0,
        Err(Error::Unavailable)
    );
    assert!(!host.tick(400_000, || 400_000));
    assert_eq!(new_copy_opens(&f), Ok(1));
}

#[test]
fn a_deferred_restart_reopens_the_archive_paused_and_keeps_an_idle_connection() {
    let f = Fixture::new(vec![plan(
        "fictional-a",
        vec![
            Ok(summary_page("fictional-a", None)),
            Ok(summary_page("fictional-a", None)),
        ],
    )]);
    let host = imported(&f);
    let before = host.status().unwrap();
    assert!(host.release_for_restart(Duration::ZERO));
    host.reclaim_after_deferred_restart();

    assert_eq!(new_copy_opens(&f), Err(Error::Storage));
    let status = host.status().unwrap();
    assert!(status.revision > before.revision);
    assert!(status.credential_verified && !status.auto_sync_opt_in);
    assert_eq!(status.status.unwrap().state, catalog::SyncState::Paused);
    assert_eq!(
        host.list(&owned("fictional-a"), 0, 10, None).unwrap().total,
        1
    );
    host.start(false, 400_000).unwrap();
    assert!(host.tick(400_000, || 400_000));
}

#[test]
fn an_update_restart_cancels_a_page_in_flight_without_touching_the_saved_archive() {
    let gate = Arc::new(Gate::default());
    let mut p = plan(
        "fictional-a",
        vec![Ok(summary_page(
            "fictional-a",
            Some(summary_json("Fictional late page.")),
        ))],
    );
    p.page_gate = Some(gate.clone());
    let f = Fixture::new(vec![p]);
    let host = f.open();
    connect(&host, Some("fictional-key-a")).unwrap();
    host.start(true, 1000).unwrap();
    let worker = host.clone();
    let page = std::thread::spawn(move || worker.tick(1000, || 1000));
    gate.entered();

    // Still busy when the wait runs out: the archive stays with this copy.
    assert!(!host.release_for_restart(Duration::ZERO));
    assert_eq!(new_copy_opens(&f), Err(Error::Storage));

    let closing = host.clone();
    let release = std::thread::spawn(move || closing.release_for_restart(Duration::from_secs(30)));
    gate.release();
    assert!(release.join().unwrap());
    page.join().unwrap();
    assert!(
        catalogs_on_disk(&f).is_empty(),
        "the late page was discarded"
    );
    assert_eq!(new_copy_opens(&f), Ok(0));
}

static REMOVAL: std::sync::LazyLock<Gate> = std::sync::LazyLock::new(Gate::default);
fn held_remove(path: &Path) -> std::io::Result<()> {
    REMOVAL.block();
    fs::remove_file(path)
}

#[test]
fn an_update_restart_waits_for_a_confirmed_deletion_to_finish() {
    let f = Fixture::new(vec![plan(
        "fictional-a",
        vec![Ok(summary_page("fictional-a", None))],
    )]);
    let mut host = Host::open(
        f.root.clone(),
        Box::new(f.store.clone()),
        Box::new(f.script.clone()),
    )
    .unwrap();
    host.remove_file = held_remove;
    let host = Arc::new(host);
    connect(&host, Some("fictional-key-a")).unwrap();
    host.start(false, 1000).unwrap();
    assert!(host.tick(1000, || 1000));
    let worker = host.clone();
    let deletion = std::thread::spawn(move || worker.delete_archive_status().unwrap().0);
    REMOVAL.entered();
    assert!(!host.release_for_restart(Duration::ZERO));
    assert_eq!(catalogs_on_disk(&f).len(), 1);

    let closing = host.clone();
    let release = std::thread::spawn(move || closing.release_for_restart(Duration::from_secs(30)));
    REMOVAL.release();
    assert!(release.join().unwrap());
    deletion.join().unwrap().unwrap();
    assert!(catalogs_on_disk(&f).is_empty());
    assert_eq!(new_copy_opens(&f), Ok(0));
}
