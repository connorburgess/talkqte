use super::*;
use std::collections::VecDeque;

struct Fake {
    replies: VecDeque<Result<Reply, Error>>,
    requests: Vec<Value>,
    retire_on_call: Option<(usize, Retirement)>,
}
impl Transport for Fake {
    fn post(&mut self, _: &ApiKey, request: &Value) -> Result<Reply, Error> {
        self.requests.push(request.clone());
        if let Some((call, retirement)) = &self.retire_on_call {
            if *call == self.requests.len() {
                retirement.retire();
            }
        }
        self.replies
            .pop_front()
            .expect("unexpected network request")
    }
}
fn reply(body: Value) -> Result<Reply, Error> {
    Ok(Reply {
        status: 200,
        retry_after_seconds: None,
        reset_seconds: None,
        body: serde_json::to_vec(&body).unwrap(),
    })
}
fn meeting(id: &str) -> Value {
    json!({"id":id,"title":"Fictional lunar garden review","date":1767225600000_f64,
        "dateString":"2026-01-01T00:00:00.000Z","is_live":false,
        "sentences":[{"index":0,"speaker_id":0,"speaker_name":"River","text":"Use the blue planter.","raw_text":"Use the blue planter.","start_time":0.0,"end_time":2.0}],
        "speakers":[{"id":0,"name":"River"}],"summary":{"overview":"A fictional planter decision.","action_items":"River will check the planter."},
        "meeting_info":{"summary_status":"processed"}})
}
fn adapter(responses: Vec<Result<Reply, Error>>, selection: Selection) -> Adapter<Fake> {
    adapter_with_window(responses, selection, DateWindow::AllAvailableCreationDates)
}
fn adapter_with_window(
    responses: Vec<Result<Reply, Error>>,
    selection: Selection,
    window: DateWindow,
) -> Adapter<Fake> {
    let mut replies = VecDeque::from([reply(
        json!({"data":{"user":{"user_id":"fictional-account"}}}),
    )]);
    replies.extend(responses);
    Adapter::connect(
        Fake {
            replies,
            requests: vec![],
            retire_on_call: None,
        },
        ApiKey::new("fictional-key".into()).unwrap(),
        selection,
        window,
        Retirement::default(),
        1000,
    )
    .unwrap()
}
fn page(items: Vec<Value>) -> Result<Reply, Error> {
    reply(json!({"data":{"transcripts":items}}))
}

#[test]
fn full_content_keeps_source_creation_distinct_from_unknown_meeting_date() {
    let mut source = meeting("garden-1");
    let complete = "Fictional context. ".repeat(1000);
    source["sentences"][0]["text"] = json!(complete);
    let mut adapter = adapter(vec![page(vec![source])], Selection::AllAccessibleMeetings);
    let result = adapter.page(None, 12345).unwrap();
    let record = &result.meetings[0];
    assert_eq!(record.provider_created_at_ms, Some(1767225600000));
    assert_eq!(record.meeting_date, None);
    assert_eq!(record.meeting_timezone, None);
    assert_eq!(record.provider_updated_at_ms, None);
    assert_eq!(record.content["sentences"][0]["text"], complete);
    assert_eq!(record.content["sentences"][0]["speaker_name"], "River");
    assert!(result.next.is_none());
    assert!(!result.coverage.is_empty());
    assert_eq!(
        adapter.transport.requests[1]["variables"]["mine"],
        Value::Null
    );
    assert!(adapter
        .transport
        .requests
        .iter()
        .all(|r| !r.to_string().contains("fictional-key")));
}

#[test]
fn offset_resume_is_bound_to_account_and_selection() {
    let rows = (0..PAGE_SIZE)
        .map(|n| meeting(&format!("garden-{n}")))
        .collect();
    let mut adapter = adapter(vec![page(rows), page(vec![])], Selection::OwnedMeetings);
    let next = adapter.page(None, 0).unwrap().next.unwrap();
    assert_eq!(next.skip, PAGE_SIZE as u32);
    assert_eq!(adapter.transport.requests[1]["variables"]["mine"], true);
    let mut foreign = next.clone();
    foreign.scope.account_id = "other-fictional-account".into();
    assert_eq!(adapter.page(Some(&foreign), 0), Err(Error::WrongScope));
    foreign.scope = next.scope.clone();
    foreign.scope.selection = Selection::AllAccessibleMeetings;
    assert_eq!(adapter.page(Some(&foreign), 0), Err(Error::WrongScope));
    assert!(adapter.page(Some(&next), 0).unwrap().next.is_none());
    assert_eq!(adapter.transport.requests.len(), 3);
    assert_eq!(
        adapter.transport.requests[2]["variables"]["skip"],
        PAGE_SIZE
    );
}

#[test]
fn daily_rate_limit_is_not_shortened_and_epoch_is_not_seconds() {
    let limited = Ok(Reply {
        status: 429,
        retry_after_seconds: Some(86_400),
        reset_seconds: Some(30),
        body: vec![],
    });
    let graphql = reply(
        json!({"errors":[{"extensions":{"code":"too_many_requests","metadata":{"retryAfter":90_000_000}}}]}),
    );
    let mut adapter = adapter(vec![limited, graphql], Selection::AllAccessibleMeetings);
    assert_eq!(
        adapter.page(None, 1000),
        Err(Error::RateLimited {
            retry_at_ms: 86_401_000
        })
    );
    assert_eq!(
        adapter.page(None, 2000),
        Err(Error::RateLimited {
            retry_at_ms: 86_401_000
        })
    );
    assert_eq!(adapter.transport.requests.len(), 2); // blocked without a request
    assert_eq!(
        adapter.page(None, 86_401_000),
        Err(Error::RateLimited {
            retry_at_ms: 90_000_000
        })
    );
    assert_eq!(adapter.transport.requests.len(), 3); // no hidden retry
}

#[test]
fn partial_graphql_success_never_commits_or_leaks_error_text() {
    let mut adapter = adapter(
        vec![reply(
            json!({"data":{"transcripts":[meeting("garden-1")]},"errors":[{"message":"fictional confidential detail","extensions":{"code":"unknown"}}]}),
        )],
        Selection::AllAccessibleMeetings,
    );
    let error = adapter.page(None, 0).unwrap_err();
    assert_eq!(error, Error::InvalidResponse);
    assert!(!format!("{error:?}").contains("confidential"));
}

#[test]
fn authentication_failure_retires_key_and_requires_new_connection() {
    let mut adapter = adapter(
        vec![Ok(Reply {
            status: 401,
            retry_after_seconds: None,
            reset_seconds: None,
            body: vec![],
        })],
        Selection::AllAccessibleMeetings,
    );
    assert_eq!(adapter.page(None, 0), Err(Error::Authentication));
    assert!(adapter.key.is_none());
    assert_eq!(adapter.page(None, 0), Err(Error::Cancelled));
    assert_eq!(adapter.transport.requests.len(), 2);
}

#[test]
fn disconnect_discards_inflight_reply_and_prevents_later_access() {
    let mut adapter = adapter(
        vec![page(vec![meeting("garden-1")])],
        Selection::AllAccessibleMeetings,
    );
    adapter.transport.retire_on_call = Some((2, adapter.retirement.clone()));
    assert_eq!(adapter.page(None, 0), Err(Error::Cancelled));
    adapter.disconnect();
    assert!(adapter.key.is_none());
    assert_eq!(adapter.page(None, 0), Err(Error::Cancelled));
    assert_eq!(adapter.transport.requests.len(), 2);
}

#[test]
fn live_captions_are_not_archived_as_complete_postmeeting_content() {
    let mut live = meeting("garden-live");
    live["is_live"] = json!(true);
    let mut adapter = adapter(
        vec![page(vec![live, meeting("garden-ended")])],
        Selection::AllAccessibleMeetings,
    );
    let result = adapter.page(None, 0).unwrap();
    assert_eq!(result.deferred_live_ids, ["garden-live"]);
    assert_eq!(result.meetings.len(), 1);
    assert_eq!(result.meetings[0].source_id, "garden-ended");
}

#[test]
fn unknown_dates_and_unavailable_components_are_preserved_honestly() {
    let mut source = meeting("garden-1");
    source["date"] = Value::Null;
    source["dateString"] = Value::Null;
    source["summary"] = Value::Null;
    let mut adapter = adapter(vec![page(vec![source])], Selection::AllAccessibleMeetings);
    let record = adapter.page(None, 999999).unwrap().meetings.remove(0);
    assert_eq!(record.provider_created_at_ms, None);
    assert_eq!(record.meeting_date, None);
    assert!(record
        .coverage
        .iter()
        .any(|s| s.contains("summary unavailable")));
}

#[test]
fn refresh_keeps_stable_ids_and_detectable_edits_without_inventing_revision() {
    let original = meeting("garden-1");
    let mut edited = original.clone();
    edited["summary"]["overview"] = json!("Revised fictional planter decision.");
    let mut adapter = adapter(
        vec![
            reply(json!({"data":{"transcript":original}})),
            reply(json!({"data":{"transcript":edited}})),
            reply(json!({"data":{"transcript":null}})),
        ],
        Selection::AllAccessibleMeetings,
    );
    let first = adapter.refresh("garden-1", 10).unwrap().unwrap();
    let second = adapter.refresh("garden-1", 20).unwrap().unwrap();
    assert_eq!(first.source_id, second.source_id);
    assert_ne!(first.content, second.content);
    assert_eq!(second.provider_updated_at_ms, None);
    assert!(adapter.refresh("garden-1", 30).unwrap().is_none()); // unavailable, not delete
}

#[test]
fn wrong_id_or_scope_cannot_enter_catalog_on_refresh() {
    let mut all = adapter(
        vec![reply(json!({"data":{"transcript":meeting("other")}}))],
        Selection::AllAccessibleMeetings,
    );
    assert_eq!(all.refresh("garden-1", 0), Err(Error::WrongScope));
    let mut own = adapter(vec![], Selection::OwnedMeetings);
    assert_eq!(own.refresh("garden-1", 0), Err(Error::WrongScope));
    assert_eq!(own.transport.requests.len(), 1);
}

#[test]
fn duplicate_ids_missing_fields_and_oversize_fail_whole_page() {
    let mut malformed = meeting("garden-2");
    malformed.as_object_mut().unwrap().remove("sentences");
    let mut adapter = adapter(
        vec![
            page(vec![meeting("garden-1"), meeting("garden-1")]),
            page(vec![meeting("garden-1"), malformed]),
            Ok(Reply {
                status: 200,
                retry_after_seconds: None,
                reset_seconds: None,
                body: vec![b' '; MAX_RESPONSE_BYTES + 1],
            }),
        ],
        Selection::AllAccessibleMeetings,
    );
    assert_eq!(adapter.page(None, 0), Err(Error::InvalidResponse));
    assert_eq!(adapter.page(None, 0), Err(Error::InvalidResponse));
    assert_eq!(adapter.page(None, 0), Err(Error::TooLarge));
}

#[test]
fn offline_recovery_resends_same_checkpoint_without_implicit_retry() {
    let mut adapter = adapter(
        vec![Err(Error::Unavailable), page(vec![meeting("garden-1")])],
        Selection::AllAccessibleMeetings,
    );
    assert_eq!(adapter.page(None, 0), Err(Error::Unavailable));
    assert_eq!(adapter.transport.requests.len(), 2);
    assert_eq!(adapter.page(None, 5000).unwrap().meetings.len(), 1);
    assert_eq!(adapter.transport.requests[1], adapter.transport.requests[2]);
}

#[test]
fn rate_limit_uses_body_epoch_when_header_is_missing_or_shorter() {
    let body = serde_json::to_vec(&json!({"errors":[{"extensions":{"code":"too_many_requests","metadata":{"retryAfter":90_000_000}}}]})).unwrap();
    for header in [None, Some(30)] {
        let mut adapter = adapter(
            vec![Ok(Reply {
                status: 429,
                retry_after_seconds: header,
                reset_seconds: None,
                body: body.clone(),
            })],
            Selection::AllAccessibleMeetings,
        );
        assert_eq!(
            adapter.page(None, 1000),
            Err(Error::RateLimited {
                retry_at_ms: 90_000_000
            })
        );
        assert_eq!(
            adapter.page(None, 5000),
            Err(Error::RateLimited {
                retry_at_ms: 90_000_000
            })
        );
        assert_eq!(adapter.transport.requests.len(), 2);
    }
}

#[test]
fn plan_and_missing_object_failures_do_not_claim_deletion() {
    for (code, expected) in [
        ("paid_required", Error::PlanRestricted),
        ("object_not_found", Error::NotFound),
    ] {
        let mut adapter = adapter(
            vec![reply(json!({"errors":[{"extensions":{"code":code}}]}))],
            Selection::AllAccessibleMeetings,
        );
        assert_eq!(adapter.refresh("garden-1", 0), Err(expected));
        assert!(adapter.key.is_some());
    }
}

struct TempCatalog(std::path::PathBuf);
impl TempCatalog {
    fn new() -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        Self(std::env::temp_dir().join(format!(
            "talkqte-fictional-fireflies-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        )))
    }
}
impl Drop for TempCatalog {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn synced_provider_edit_survives_restart_without_clobbering_local_summary() {
    use crate::integration_catalog::{Catalog, Sync};
    let dir = TempCatalog::new();
    let mut edited = meeting("garden-1");
    edited["summary"]["overview"] = json!("A revised fictional provider summary.");
    let mut adapter = adapter(
        vec![page(vec![meeting("garden-1")]), page(vec![edited])],
        Selection::AllAccessibleMeetings,
    );
    let scope = adapter.catalog_scope();
    let mut sync = Sync::new(Catalog::open(&dir.0, scope.clone()).unwrap());
    assert!(sync.begin(1000).is_err()); // retention/sync stays off until enabled
    sync.enable(&scope).unwrap();
    let ticket = sync.begin(1000).unwrap();
    let response = adapter.fetch_ticket(&ticket, 1000);
    sync.finish(&ticket, response, 1000).unwrap();
    sync.edit_summary(
        "garden-1",
        1,
        0,
        Some("My fictional local interpretation.".into()),
    )
    .unwrap();
    let ticket = sync.begin(301000).unwrap();
    let response = adapter.fetch_ticket(&ticket, 301000);
    sync.finish(&ticket, response, 301000).unwrap();
    assert_eq!(sync.catalog().entries().len(), 1);
    let entry = &sync.catalog().entries()[0];
    assert_eq!(entry.source.meeting_date, None);
    assert_eq!(entry.source.provider_created_at_ms, Some(1767225600000));
    assert_eq!(entry.imported_at_ms, 1000);
    assert_eq!(entry.fetched_at_ms, 301000);
    assert_eq!(
        entry.local_summary.as_deref(),
        Some("My fictional local interpretation.")
    );
    assert_eq!(entry.local_summary_revision, 1);
    assert!(entry
        .source
        .components
        .iter()
        .any(|c| c.kind == "summaryJson" && c.text.contains("revised fictional")));
    assert!(entry
        .source
        .components
        .iter()
        .any(|c| c.kind == "transcriptJson" && c.text.contains("blue planter")));
    assert!(sync
        .status()
        .coverage
        .iter()
        .any(|c| c == "noWorkspaceBinding"));
    drop(sync);
    let reopened = Catalog::open(&dir.0, scope).unwrap();
    assert_eq!(reopened.entries()[0].local_summary_revision, 1);
    assert_eq!(
        reopened.entries()[0].local_summary.as_deref(),
        Some("My fictional local interpretation.")
    );
}

#[test]
fn shared_sync_rejects_late_adapter_page_after_stop_and_scope_change() {
    use crate::integration_catalog::{Catalog, Sync};
    let dir = TempCatalog::new();
    let mut adapter = adapter(
        vec![page(vec![meeting("garden-1")])],
        Selection::OwnedMeetings,
    );
    let scope = adapter.catalog_scope();
    let mut sync = Sync::new(Catalog::open(&dir.0, scope.clone()).unwrap());
    sync.enable(&scope).unwrap();
    let ticket = sync.begin(0).unwrap();
    let page = adapter.fetch_ticket(&ticket, 0);
    sync.stop(true);
    assert!(sync.finish(&ticket, page, 1000).is_err());
    assert!(sync.catalog().entries().is_empty());
    let mut other = ticket;
    other.scope.access_scope = "allAccessibleMeetings:allAvailableCreationDates".into();
    assert!(matches!(
        adapter.fetch_ticket(&other, 0),
        Err(crate::integration_catalog::Failure::Unauthorized)
    ));
    assert_eq!(adapter.transport.requests.len(), 2);
}

#[test]
fn catalog_backfill_deduplicates_page_overlap_and_never_deletes_on_omission() {
    use crate::integration_catalog::{Catalog, Sync};
    let dir = TempCatalog::new();
    let rows = (0..PAGE_SIZE)
        .map(|n| meeting(&format!("garden-{n}")))
        .collect();
    let mut adapter = adapter(
        vec![page(rows), page(vec![meeting("garden-0")]), page(vec![])],
        Selection::OwnedMeetings,
    );
    let scope = adapter.catalog_scope();
    let mut sync = Sync::new(Catalog::open(&dir.0, scope.clone()).unwrap());
    sync.enable(&scope).unwrap();
    for now in [0, 1000, 301000] {
        let ticket = sync.begin(now).unwrap();
        let response = adapter.fetch_ticket(&ticket, now);
        sync.finish(&ticket, response, now).unwrap();
    }
    assert_eq!(sync.catalog().entries().len(), PAGE_SIZE);
    assert_eq!(sync.status().unavailable_count, 0);
    assert!(sync
        .status()
        .coverage
        .iter()
        .any(|c| c == "accessibleHistoryOnly"));
}

#[test]
fn thirty_day_creation_filter_is_explicit_and_frozen_across_pages() {
    let now = 1768003200000; // Fictional scan: 2026-01-10 UTC.
    let rows = (0..PAGE_SIZE)
        .map(|n| meeting(&format!("garden-{n}")))
        .collect();
    let mut adapter = adapter_with_window(
        vec![page(rows), page(vec![])],
        Selection::OwnedMeetings,
        DateWindow::Last30CreationDays,
    );
    let first = adapter.page(None, now).unwrap();
    let checkpoint = first.next.unwrap();
    assert_eq!(
        checkpoint.creation_bounds,
        Some(CreationBounds {
            from_ms: now - THIRTY_DAYS_MS,
            to_ms: now
        })
    );
    let variables = adapter.transport.requests[1]["variables"].clone();
    assert_eq!(variables["from"], "2025-12-11T00:00:00.000Z");
    assert_eq!(variables["to"], "2026-01-10T00:00:00.000Z");
    assert_eq!(first.meetings[0].meeting_date, None);
    adapter.page(Some(&checkpoint), now + 60_000).unwrap();
    assert_eq!(
        adapter.transport.requests[2]["variables"]["from"],
        variables["from"]
    );
    assert_eq!(
        adapter.transport.requests[2]["variables"]["to"],
        variables["to"]
    );
    assert_eq!(
        adapter.catalog_scope().access_scope,
        "ownedMeetings:last30CreationDays"
    );
    assert_eq!(adapter.refresh("garden-1", now), Err(Error::WrongScope));
}

#[test]
fn date_window_cannot_reuse_broader_checkpoint_or_accept_out_of_window_content() {
    let now = 1768003200000;
    let mut too_old = meeting("old-garden");
    too_old["date"] = json!(now - THIRTY_DAYS_MS - 1);
    let mut unknown = meeting("unknown-garden");
    unknown["date"] = Value::Null;
    let mut adapter = adapter_with_window(
        vec![page(vec![too_old]), page(vec![unknown])],
        Selection::AllAccessibleMeetings,
        DateWindow::Last30CreationDays,
    );
    let mut wrong = Checkpoint {
        scope: adapter.scope.clone(),
        skip: 10,
        creation_bounds: None,
    };
    assert_eq!(adapter.page(Some(&wrong), now), Err(Error::WrongScope));
    wrong.scope.date_window = DateWindow::AllAvailableCreationDates;
    assert_eq!(adapter.page(Some(&wrong), now), Err(Error::WrongScope));
    assert_eq!(adapter.transport.requests.len(), 1);
    assert_eq!(adapter.page(None, now), Err(Error::WrongScope));
    assert_eq!(adapter.page(None, now), Err(Error::InvalidResponse));
}

#[test]
fn thirty_day_catalog_coverage_never_claims_meeting_date_history() {
    use crate::integration_catalog::{Catalog, Sync};
    let dir = TempCatalog::new();
    let mut adapter = adapter_with_window(
        vec![page(vec![meeting("garden-1")])],
        Selection::OwnedMeetings,
        DateWindow::Last30CreationDays,
    );
    let scope = adapter.catalog_scope();
    let mut sync = Sync::new(Catalog::open(&dir.0, scope.clone()).unwrap());
    sync.enable(&scope).unwrap();
    let ticket = sync.begin(1768003200000).unwrap();
    let result = adapter.fetch_ticket(&ticket, 1768003200000);
    sync.finish(&ticket, result, 1768003200000).unwrap();
    assert!(sync
        .status()
        .coverage
        .iter()
        .any(|c| c == "last30TranscriptCreationDaysNotMeetingDays"));
    assert_eq!(sync.catalog().entries()[0].source.meeting_date, None);
}

#[test]
fn rolling_window_retains_archive_without_refreshing_aged_out_records() {
    use crate::integration_catalog::{Catalog, Sync};
    let dir = TempCatalog::new();
    let first_scan = 1768003200000_u64; // 2026-01-10 UTC.
    let later_scan = first_scan + THIRTY_DAYS_MS as u64;
    let mut adapter = adapter_with_window(
        vec![page(vec![meeting("garden-1")]), page(vec![])],
        Selection::OwnedMeetings,
        DateWindow::Last30CreationDays,
    );
    let scope = adapter.catalog_scope();
    let mut sync = Sync::new(Catalog::open(&dir.0, scope.clone()).unwrap());
    sync.enable(&scope).unwrap();
    let ticket = sync.begin(first_scan).unwrap();
    let result = adapter.fetch_ticket(&ticket, first_scan);
    sync.finish(&ticket, result, first_scan).unwrap();
    sync.edit_summary(
        "garden-1",
        1,
        0,
        Some("Local garden interpretation.".into()),
    )
    .unwrap();
    let archived = sync.catalog().entries()[0].clone();

    let ticket = sync.begin(later_scan).unwrap();
    let result = adapter.fetch_ticket(&ticket, later_scan);
    sync.finish(&ticket, result, later_scan).unwrap();
    assert_eq!(
        adapter.transport.requests[2]["variables"]["from"],
        adapter.transport.requests[1]["variables"]["to"]
    );
    assert_eq!(sync.catalog().entries(), std::slice::from_ref(&archived));
    assert_eq!(archived.fetched_at_ms, first_scan);
    assert!(archived.fetched_at_ms < later_scan);
    assert!(archived.available); // Outside acquisition window is not withdrawal.
    drop(sync);
    let reopened = Catalog::open(&dir.0, scope).unwrap();
    assert_eq!(reopened.entries(), &[archived]);
}

#[test]
fn cancelled_request_still_records_provider_quota_deadline_in_catalog() {
    use crate::integration_catalog::{Catalog, Sync};
    let dir = TempCatalog::new();
    let mut adapter = adapter(
        vec![Ok(Reply {
            status: 429,
            retry_after_seconds: Some(86400),
            reset_seconds: None,
            body: vec![],
        })],
        Selection::OwnedMeetings,
    );
    let scope = adapter.catalog_scope();
    let mut sync = Sync::new(Catalog::open(&dir.0, scope.clone()).unwrap());
    sync.enable(&scope).unwrap();
    let ticket = sync.begin(1000).unwrap();
    adapter.transport.retire_on_call = Some((2, adapter.retirement.clone()));
    let response = adapter.fetch_ticket(&ticket, 1000);
    sync.stop(true);
    assert!(sync.finish(&ticket, response, 1000).is_err());
    sync.enable(&scope).unwrap();
    assert_eq!(sync.status().next_attempt_at_ms, Some(86401000));
    assert!(sync.begin(2000).is_err());
    assert!(sync.catalog().entries().is_empty());
}
