use super::*;

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        Self(std::env::temp_dir().join(format!(
            "talkqte-fictional-catalog-{}-{}",
            std::process::id(),
            OWNERS.fetch_add(1, Ordering::Relaxed)
        )))
    }
    fn sync(&self) -> Sync {
        Sync::new(Catalog::open(&self.0, scope()).unwrap())
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn scope() -> Scope {
    Scope {
        provider: "granola".into(),
        account_id: "fictional-account".into(),
        workspace_id: "fictional-garden".into(),
        access_scope: "personalNotes".into(),
    }
}
fn record(id: &str, updated: Option<i64>, text: &str) -> SourceRecord {
    SourceRecord {
        source_id: id.into(),
        title: "Garden planning".into(),
        meeting_date: Some("2026-10-31T23:30:00-07:00".into()),
        date_basis: Some("meeting_at".into()),
        provider_created_at_ms: Some(10),
        provider_updated_at_ms: updated,
        components: vec![Component {
            kind: "summary".into(),
            text: text.into(),
        }],
        coverage: vec!["transcriptNotFetched".into()],
    }
}
fn page(records: Vec<SourceRecord>, cursor: Option<&str>) -> SyncPage {
    SyncPage {
        scope: scope(),
        records,
        withdrawn_ids: vec![],
        next_cursor: cursor.map(str::to_owned),
        coverage: vec!["workspaceScopeOnly".into()],
    }
}
fn apply(sync: &mut Sync, page: SyncPage, now: u64) {
    let ticket = sync.begin(now).unwrap();
    sync.finish(&ticket, Ok(page), now).unwrap();
}

#[test]
fn full_content_dates_and_dedup_survive_restart_without_auto_enabling() {
    let fixture = Fixture::new();
    let mut sync = fixture.sync();
    assert_eq!(sync.begin(0).unwrap_err(), Error::Stopped);
    sync.enable(&scope()).unwrap();
    let text = "The fictional garden needs a water tank. ".repeat(500);
    apply(
        &mut sync,
        page(vec![record("note1", Some(20), &text)], Some("page2")),
        100,
    );
    apply(
        &mut sync,
        page(vec![record("note1", Some(20), &text)], None),
        200,
    );
    drop(sync);
    let restarted = fixture.sync();
    assert_eq!(restarted.status().state, SyncState::Paused);
    assert_eq!(restarted.status().last_scan_at_ms, Some(200));
    let entries = restarted.catalog().entries();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].source.components[0].text, text);
    assert_eq!(
        entries[0].source.meeting_date.as_deref(),
        Some("2026-10-31T23:30:00-07:00")
    );
    assert_eq!(
        (
            entries[0].imported_at_ms,
            entries[0].fetched_at_ms,
            entries[0].revision
        ),
        (100, 200, 1)
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(fixture.0.join("catalog.json"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
    }
}

#[test]
fn newer_edits_change_revision_but_older_or_unknown_versions_never_replace_known_content() {
    let fixture = Fixture::new();
    let mut sync = fixture.sync();
    sync.enable(&scope()).unwrap();
    for (index, (updated, text)) in [
        (Some(20), "First"),
        (Some(30), "Edited"),
        (Some(25), "Old"),
        (None, "Unknown"),
    ]
    .into_iter()
    .enumerate()
    {
        apply(
            &mut sync,
            page(
                vec![record("note1", updated, text)],
                Some(&format!("p{index}")),
            ),
            index as u64,
        );
    }
    let entry = &sync.catalog().entries()[0];
    assert_eq!(entry.source.components[0].text, "Edited");
    assert_eq!(entry.revision, 2);
    assert_eq!(entry.imported_at_ms, 0);
    assert_eq!(entry.fetched_at_ms, 1);
    assert!(sync
        .status()
        .coverage
        .contains(&"olderOrUnknownRevision".into()));
}

#[test]
fn partial_and_finished_listings_never_delete_omitted_records() {
    let fixture = Fixture::new();
    let mut sync = fixture.sync();
    sync.enable(&scope()).unwrap();
    apply(
        &mut sync,
        page(vec![record("note1", None, "Keep this source")], Some("p2")),
        1,
    );
    apply(&mut sync, page(vec![], None), 2);
    assert_eq!(sync.catalog().entries().len(), 1);
    assert!(sync.catalog().entries()[0].available);
    assert_eq!(sync.status().last_scan_at_ms, Some(2));
    assert_eq!(sync.begin(3).unwrap_err(), Error::NotDue);
    let mut withdrawn = page(vec![], None);
    withdrawn.withdrawn_ids.push("note1".into());
    apply(&mut sync, withdrawn, POLL_MS + 2);
    assert!(!sync.catalog().entries()[0].available);
    assert_eq!(sync.catalog().entries()[0].revision, 2);
    assert_eq!(
        sync.catalog().entries()[0].source.components[0].text,
        "Keep this source"
    );
}

#[test]
fn disconnect_fences_late_pages_and_waits_for_settlement_before_reenable() {
    let fixture = Fixture::new();
    let mut sync = fixture.sync();
    sync.enable(&scope()).unwrap();
    let ticket = sync.begin(1).unwrap();
    sync.stop(true);
    assert_eq!(sync.enable(&scope()), Err(Error::Busy));
    assert_eq!(
        sync.finish(
            &ticket,
            Ok(page(vec![record("late", None, "Must not persist")], None)),
            2
        ),
        Err(Error::Stopped)
    );
    assert_eq!(sync.status().state, SyncState::Disconnected);
    assert!(sync.catalog().entries().is_empty());
    assert!(!fixture.0.join("catalog.json").exists());
    sync.enable(&scope()).unwrap();
    let new_ticket = sync.begin(3).unwrap();
    assert_eq!(
        sync.finish(&ticket, Err(Failure::Unauthorized), 4),
        Err(Error::Stopped)
    );
    assert_eq!(sync.status().state, SyncState::Fetching);
    sync.finish(&new_ticket, Ok(page(vec![], None)), 5).unwrap();
}

#[test]
fn account_or_workspace_changes_reject_entire_page_and_cross_owner_tickets() {
    let fixture = Fixture::new();
    let other_fixture = Fixture::new();
    let mut sync = fixture.sync();
    let mut other = other_fixture.sync();
    sync.enable(&scope()).unwrap();
    other.enable(&scope()).unwrap();
    let ticket = sync.begin(0).unwrap();
    let other_ticket = other.begin(0).unwrap();
    assert_eq!(
        sync.finish(&other_ticket, Ok(page(vec![], None)), 1),
        Err(Error::Stopped)
    );
    let mut wrong = page(vec![record("note1", None, "Wrong workspace")], None);
    wrong.scope.workspace_id = "other-garden".into();
    assert_eq!(sync.finish(&ticket, Ok(wrong), 1), Err(Error::Scope));
    assert!(sync.catalog().entries().is_empty());
    assert_eq!(sync.status().state, SyncState::ReconnectRequired);
}

#[test]
fn rate_limits_honor_full_retry_after_and_auth_never_retries() {
    let fixture = Fixture::new();
    let mut sync = fixture.sync();
    sync.enable(&scope()).unwrap();
    let ticket = sync.begin(100).unwrap();
    sync.finish(
        &ticket,
        Err(Failure::RateLimited {
            retry_after_ms: 3_600_000,
        }),
        100,
    )
    .unwrap();
    assert_eq!(sync.begin(3_600_099).unwrap_err(), Error::NotDue);
    let ticket = sync.begin(3_600_100).unwrap();
    sync.finish(&ticket, Err(Failure::Unauthorized), 3_600_101)
        .unwrap();
    assert_eq!(sync.begin(u64::MAX).unwrap_err(), Error::Stopped);
    assert_eq!(sync.status().state, SyncState::ReconnectRequired);
}

#[test]
fn retries_are_bounded_and_repeated_cursor_does_not_commit() {
    let fixture = Fixture::new();
    let mut sync = fixture.sync();
    sync.enable(&scope()).unwrap();
    for _ in 0..5 {
        let now = sync.status().next_attempt_at_ms.unwrap_or(0);
        let ticket = sync.begin(now).unwrap();
        sync.finish(&ticket, Err(Failure::Transient), now).unwrap();
    }
    assert_eq!(sync.status().state, SyncState::Failed);
    sync.enable(&scope()).unwrap();
    let now = sync.status().next_attempt_at_ms.unwrap();
    apply(&mut sync, page(vec![], Some("p2")), now);
    let ticket = sync.begin(now + 1).unwrap();
    assert_eq!(
        sync.finish(
            &ticket,
            Ok(page(vec![record("bad", None, "Loop")], Some("p2"))),
            now + 1
        ),
        Err(Error::CursorLoop)
    );
    assert!(sync.catalog().entries().is_empty());
    assert_eq!(sync.status().last_scan_at_ms, None);
}

#[test]
fn unknown_meeting_dates_stay_unknown_and_malformed_or_oversized_pages_are_atomic() {
    let fixture = Fixture::new();
    let mut sync = fixture.sync();
    sync.enable(&scope()).unwrap();
    let mut unknown = record("unknown", Some(99), "No meeting date");
    unknown.meeting_date = None;
    unknown.date_basis = None;
    apply(&mut sync, page(vec![unknown], Some("p2")), 100);
    let mut invalid = record("invalid", None, "Bad date");
    invalid.meeting_date = Some("2026-02-30".into());
    let ticket = sync.begin(101).unwrap();
    assert_eq!(
        sync.finish(
            &ticket,
            Ok(page(vec![record("valid", None, "Atomic"), invalid], None)),
            101
        ),
        Err(Error::Invalid)
    );
    assert_eq!(sync.catalog().entries().len(), 1);
    assert_eq!(sync.catalog().entries()[0].source.meeting_date, None);
    sync.enable(&scope()).unwrap();
    let ticket = sync.begin(102).unwrap();
    assert_eq!(
        sync.finish(
            &ticket,
            Ok(page(
                vec![record("large", None, &"x".repeat(MAX_RECORD_BYTES + 1))],
                None
            )),
            102
        ),
        Err(Error::Invalid)
    );
    assert_eq!(sync.catalog().entries().len(), 1);
}

#[test]
fn corrupt_future_and_wrong_scope_files_are_preserved_without_overwrite() {
    let fixture = Fixture::new();
    fs::create_dir_all(&fixture.0).unwrap();
    let path = fixture.0.join("catalog.json");
    for (text, expected) in [
        ("not JSON", Error::Invalid),
        ("{\"version\":999,\"future\":true}", Error::NewerVersion),
    ] {
        fs::write(&path, text).unwrap();
        assert_eq!(Catalog::open(&fixture.0, scope()).err(), Some(expected));
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
    }
    fs::remove_file(&path).unwrap();
    let mut sync = fixture.sync();
    sync.enable(&scope()).unwrap();
    apply(&mut sync, page(vec![], None), 1);
    drop(sync);
    let mut wrong = scope();
    wrong.account_id = "other-account".into();
    assert_eq!(Catalog::open(&fixture.0, wrong).err(), Some(Error::Scope));
}

#[test]
fn storage_failure_keeps_previous_memory_snapshot() {
    let fixture = Fixture::new();
    let mut sync = fixture.sync();
    sync.enable(&scope()).unwrap();
    fs::create_dir(fixture.0.join("catalog.json")).unwrap();
    let ticket = sync.begin(1).unwrap();
    assert_eq!(
        sync.finish(
            &ticket,
            Ok(page(vec![record("note1", None, "Not saved")], None)),
            1
        ),
        Err(Error::Storage)
    );
    assert!(sync.catalog().entries().is_empty());
    fs::remove_dir(fixture.0.join("catalog.json")).unwrap();
}

#[test]
fn another_catalog_owner_cannot_overwrite_an_open_archive() {
    let fixture = Fixture::new();
    let first = fixture.sync();
    assert_eq!(Catalog::open(&fixture.0, scope()).err(), Some(Error::InUse));
    drop(first);
    assert!(Catalog::open(&fixture.0, scope()).is_ok());
}

/// Starts short child processes on two threads until `work` returns. Each one
/// briefly shares this process's open files, including a held catalog lock.
#[cfg(unix)]
fn while_starting_children(work: impl FnOnce()) {
    struct Done<'a>(&'a std::sync::atomic::AtomicBool);
    impl Drop for Done<'_> {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Relaxed);
        }
    }
    let done = std::sync::atomic::AtomicBool::new(false);
    let (started, first) = std::sync::mpsc::channel();
    std::thread::scope(|scope| {
        // Ends the threads even if `work` panics.
        let _done = Done(&done);
        for _ in 0..2 {
            let (started, done) = (started.clone(), &done);
            scope.spawn(move || {
                while !done.load(Ordering::Relaxed) {
                    let status = std::process::Command::new("/usr/bin/true").status();
                    assert!(status.unwrap().success());
                    let _ = started.send(());
                }
            });
        }
        first.recv().unwrap();
        work();
    });
}

#[cfg(unix)]
#[test]
fn a_closed_catalog_reopens_at_once_while_child_processes_start() {
    let fixture = Fixture::new();
    while_starting_children(|| {
        for _ in 0..300 {
            let catalog = Catalog::open(&fixture.0, scope()).unwrap();
            // Long enough for a child to start while the catalog is open.
            std::thread::sleep(std::time::Duration::from_micros(200));
            drop(catalog);
        }
    });
}

#[cfg(unix)]
#[test]
fn a_second_owner_is_still_refused_while_child_processes_start() {
    let fixture = Fixture::new();
    let first = fixture.sync();
    while_starting_children(|| {
        for _ in 0..300 {
            assert_eq!(Catalog::open(&fixture.0, scope()).err(), Some(Error::InUse));
        }
    });
    drop(first);
    assert!(Catalog::open(&fixture.0, scope()).is_ok());
}

/// The same overlap without timing: another holder of the open lock file, such
/// as a child still starting, outlives the catalog.
#[test]
fn closing_frees_the_folder_even_if_the_lock_file_stays_open_elsewhere() {
    let fixture = Fixture::new();
    let first = Catalog::open(&fixture.0, scope()).unwrap();
    let shared = first._lock.0.try_clone().unwrap();
    assert_eq!(Catalog::open(&fixture.0, scope()).err(), Some(Error::InUse));
    drop(first);
    let second = Catalog::open(&fixture.0, scope()).unwrap();
    // The earlier holder closing late does not release the new owner's lock.
    drop(shared);
    assert_eq!(Catalog::open(&fixture.0, scope()).err(), Some(Error::InUse));
    drop(second);
    assert!(Catalog::open(&fixture.0, scope()).is_ok());
}

#[test]
fn same_title_different_ids_stay_distinct_and_partial_updates_retain_full_transcript() {
    let fixture = Fixture::new();
    let mut sync = fixture.sync();
    sync.enable(&scope()).unwrap();
    let mut first = record("meeting1", Some(20), "First summary");
    first.components.push(Component {
        kind: "transcript".into(),
        text: "Full fictional transcript. ".repeat(1000),
    });
    apply(
        &mut sync,
        page(
            vec![
                first.clone(),
                record("meeting2", Some(20), "Different meeting"),
            ],
            None,
        ),
        100,
    );
    sync.enable(&scope()).unwrap();
    apply(&mut sync, page(vec![first], Some("p2")), 200);
    apply(
        &mut sync,
        page(vec![record("meeting1", Some(30), "Edited summary")], None),
        201,
    );
    assert_eq!(sync.catalog().entries().len(), 2);
    let entry = &sync.catalog().entries()[0];
    assert_eq!(entry.revision, 2);
    assert_eq!(entry.source.components[0].text, "Edited summary");
    assert!(entry
        .source
        .components
        .iter()
        .any(|c| c.kind == "transcript" && c.text.len() > 2000));
    assert!(entry
        .source
        .coverage
        .contains(&"retainedComponentsNotConfirmed".into()));
    drop(sync);
    let reopened = fixture.sync();
    assert_eq!(reopened.catalog().entries().len(), 2);
    assert_eq!(reopened.catalog().entries()[0].revision, 2);
}

#[test]
fn local_summary_edits_survive_source_sync_and_reject_stale_writers() {
    let fixture = Fixture::new();
    let mut sync = fixture.sync();
    sync.enable(&scope()).unwrap();
    apply(
        &mut sync,
        page(
            vec![record("note1", Some(10), "Provider original")],
            Some("p2"),
        ),
        1,
    );
    sync.edit_summary("note1", 1, 0, Some("My local summary".into()))
        .unwrap();
    apply(
        &mut sync,
        page(vec![record("note1", Some(20), "Provider edited")], None),
        2,
    );
    let entry = &sync.catalog().entries()[0];
    assert_eq!(entry.local_summary.as_deref(), Some("My local summary"));
    assert_eq!(entry.source.components[0].text, "Provider edited");
    assert_eq!(
        sync.edit_summary("note1", 1, 1, Some("Late draft".into())),
        Err(Error::Conflict)
    );
    assert_eq!(
        sync.edit_summary("note1", 2, 0, Some("Old editor".into())),
        Err(Error::Conflict)
    );
    sync.edit_summary("note1", 2, 1, None).unwrap();
    assert_eq!(sync.catalog().entries()[0].local_summary, None);
    assert_eq!(sync.catalog().entries()[0].local_summary_revision, 2);
    drop(sync);
    let reopened = fixture.sync();
    assert_eq!(reopened.catalog().entries()[0].local_summary_revision, 2);
    assert_eq!(
        reopened.catalog().entries()[0].source.components[0].text,
        "Provider edited"
    );
}

#[test]
fn rate_limit_deadline_survives_stop_reenable_and_process_restart() {
    let fixture = Fixture::new();
    let mut sync = fixture.sync();
    sync.enable(&scope()).unwrap();
    let ticket = sync.begin(100).unwrap();
    sync.finish(
        &ticket,
        Err(Failure::RateLimited {
            retry_after_ms: 86_400_000,
        }),
        100,
    )
    .unwrap();
    sync.stop(true);
    sync.enable(&scope()).unwrap();
    assert_eq!(sync.begin(101).unwrap_err(), Error::NotDue);
    drop(sync);
    let mut reopened = fixture.sync();
    reopened.enable(&scope()).unwrap();
    assert_eq!(reopened.begin(86_400_099).unwrap_err(), Error::NotDue);
    let ticket = reopened.begin(86_400_100).unwrap();
    reopened
        .finish(&ticket, Ok(page(vec![], None)), 86_400_100)
        .unwrap();
}

#[test]
fn stopping_an_inflight_request_does_not_discard_its_late_rate_limit() {
    let fixture = Fixture::new();
    let mut sync = fixture.sync();
    sync.enable(&scope()).unwrap();
    let ticket = sync.begin(0).unwrap();
    sync.stop(true);
    assert_eq!(
        sync.finish(
            &ticket,
            Err(Failure::RateLimited {
                retry_after_ms: 60_000
            }),
            100
        ),
        Err(Error::Stopped)
    );
    assert_eq!(sync.status().state, SyncState::Disconnected);
    sync.enable(&scope()).unwrap();
    assert_eq!(sync.begin(60_099).unwrap_err(), Error::NotDue);
    assert!(sync.catalog().entries().is_empty());
}

#[test]
fn empty_or_restricted_component_values_cannot_erase_a_retained_transcript() {
    let fixture = Fixture::new();
    let mut sync = fixture.sync();
    sync.enable(&scope()).unwrap();
    let mut source = record("note1", Some(10), "Summary");
    source.components.push(Component {
        kind: "transcript_json".into(),
        text: r#"[{"text":"Full fictional meeting"}]"#.into(),
    });
    apply(&mut sync, page(vec![source.clone()], Some("p0")), 1);
    for (index, empty) in ["", " ", "[]", "null", "{}"].into_iter().enumerate() {
        source.provider_updated_at_ms = Some(20 + index as i64);
        source.components[1].text = empty.into();
        apply(
            &mut sync,
            page(vec![source.clone()], Some(&format!("p{}", index + 1))),
            2 + index as u64,
        );
        let kept = &sync.catalog().entries()[0].source;
        assert!(kept.components[1].text.contains("Full fictional meeting"));
        assert!(kept
            .coverage
            .contains(&"retainedComponentsNotConfirmed".into()));
    }
}

/// 29 November (689e81bd): `catalog.json` before retry deadlines were kept
/// (`retryNotBeforeMs`) and with entries that never had a local summary.
#[test]
fn a_catalog_saved_before_retry_deadlines_opens_with_every_entry() {
    let fixture = Fixture::new();
    fs::create_dir_all(&fixture.0).unwrap();
    fs::write(
        fixture.0.join("catalog.json"),
        br#"{"version":1,"scope":{"provider":"granola","accountId":"fictional-account","workspaceId":"fictional-garden","accessScope":"personalNotes"},"entries":[{"source":{"sourceId":"fictional-note-1","title":"Garden planning","meetingDate":"2026-10-31T23:30:00-07:00","dateBasis":"meeting_at","providerCreatedAtMs":10,"providerUpdatedAtMs":20,"components":[{"kind":"summary","text":"Plant the pears in March."}],"coverage":["transcriptNotFetched"]},"importedAtMs":100,"fetchedAtMs":100,"revision":1,"available":true}],"coverage":["workspaceScopeOnly"],"lastScanAtMs":100}"#,
    )
    .unwrap();
    let catalog = Catalog::open(&fixture.0, scope()).unwrap();
    assert_eq!(catalog.entries().len(), 1);
    let entry = &catalog.entries()[0];
    assert_eq!(entry.source.components[0].text, "Plant the pears in March.");
    assert_eq!(entry.local_summary, None);
    assert_eq!(entry.local_summary_revision, 0);
}
