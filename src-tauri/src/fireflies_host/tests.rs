use super::*;
use std::{
    collections::VecDeque,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Condvar,
    },
};

#[derive(Default)]
struct Memory {
    key: Mutex<Option<Zeroizing<String>>>,
    reads: AtomicUsize,
    writes: AtomicUsize,
    write_gate: Mutex<Option<Arc<Gate>>>,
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
