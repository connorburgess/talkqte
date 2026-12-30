//! Fictional worker evidence only; these counts do not prove model usefulness.
use super::*;

fn balanced(engine: &Engine) {
    let s = engine.cue_outcomes();
    assert_eq!(
        s.dispatched,
        s.pending + s.accepted() + s.suppressed + s.stale + s.cancelled + s.errors
    );
}

#[test]
fn ended_diagnostics_distinguish_no_dispatch_quiet_suppression_and_failure() {
    let mut absent = Engine::live();
    absent.start().unwrap();
    absent.end();
    assert!(!absent.cue_outcomes().registered);
    assert_eq!(absent.cue_outcomes().dispatched, 0);
    assert_eq!(absent.cue_outcomes().quiet, 0);

    let mut off = Harness::unapproved(fictional_processor(), Duration::from_secs(5));
    off.line("The fictional bridge needs an owner.");
    off.engine.end();
    assert!(off.engine.cue_outcomes().registered);
    assert_eq!(off.engine.cue_outcomes().dispatched, 0);
    assert_eq!(off.engine.cue_outcomes().quiet, 0);

    for action in ["quiet", "suppressed", "invalid"] {
        let mut h = Harness::new();
        h.line("Who owns the garden delivery?");
        h.request();
        balanced(&h.engine);
        match action {
            "quiet" => h.reply("quiet", None, &["transcript:line-1"]),
            "suppressed" => h.reply(
                "show",
                Some("Who owns the garden delivery?"),
                &["transcript:line-1"],
            ),
            _ => {
                h.replies.send("{}".into()).unwrap();
                h.settle();
            }
        }
        let before = h.engine.cue_outcomes();
        h.engine.end();
        let after = h.engine.cue_outcomes();
        assert_eq!(before, after, "end must retain the actual outcome");
        assert_eq!(after.dispatched, 1);
        assert_eq!(after.quiet, u64::from(action == "quiet"));
        assert_eq!(after.suppressed, u64::from(action == "suppressed"));
        assert_eq!(after.errors, u64::from(action == "invalid"));
        assert_eq!(
            after.last_issue,
            (action == "invalid").then_some(projection::Issue::InvalidReply)
        );
        balanced(&h.engine);
        let kept = h.engine.keepable_meeting(false).unwrap();
        assert_eq!(kept.cue_outcomes, Some(after.clone()));
        let projected = h.engine.processing_snapshot(CaptureState::Unknown, 1);
        assert_eq!(projected.outcomes, after);
        assert_eq!(projected.phase, projection::Phase::Ended);
    }
}

#[test]
fn cancellation_is_counted_once_and_old_reply_cannot_touch_a_new_session() {
    let mut h = Harness::new();
    h.line("The greenhouse delivery needs a driver.");
    h.request();
    h.engine.revoke_processing();
    assert_eq!(h.engine.cue_outcomes().cancelled, 1);
    h.engine.revoke_processing();
    h.engine.end();
    assert_eq!(h.engine.cue_outcomes().cancelled, 1);
    balanced(&h.engine);
    let old_session = h.engine.session();
    h.engine.start().unwrap();
    assert_ne!(old_session, h.engine.session());
    h.replies
        .send(
            serde_json::json!({"action":"quiet","cue":null,"sourceIds":["transcript:line-1"]})
                .to_string(),
        )
        .unwrap();
    drain_without_another_request(&mut h);
    assert_eq!(h.engine.cue_outcomes().dispatched, 0);
    assert_eq!(h.engine.cue_outcomes().quiet, 0);
    assert_eq!(h.engine.cue_outcomes().cancelled, 0);
    balanced(&h.engine);
}

#[test]
fn shown_outcomes_survive_controls_and_blocked_requests_are_not_dispatches() {
    let mut h = Harness::new();
    h.engine.set_model_call_limit(1);
    h.show();
    assert_eq!(h.engine.cue_outcomes().shown, 1);
    h.engine.set_live_cues_paused(true).unwrap();
    h.engine.set_live_cues_paused(false).unwrap();
    h.line("The supplier still needs a confirmed delivery date.");
    assert_eq!(h.engine.cue_outcomes().dispatched, 1);
    assert_eq!(h.engine.cue_outcomes().blocked, 1);
    h.engine.end();
    assert_eq!(
        h.engine.cue_outcomes().last_issue,
        Some(projection::Issue::CallLimit)
    );
    assert_eq!(h.engine.cue_outcomes().shown, 1);
    balanced(&h.engine);
}

#[test]
fn outcome_projection_has_only_counts_and_fixed_codes_and_legacy_history_is_unknown() {
    let mut h = Harness::new();
    h.line("FICTIONAL_PRIVATE_SENTINEL needs a confirmed owner.");
    h.request();
    h.reply("quiet", None, &["transcript:line-1"]);
    h.engine.end();
    let json = serde_json::to_value(h.engine.cue_outcomes()).unwrap();
    assert_eq!(json.as_object().unwrap().len(), 13);
    for (key, value) in json.as_object().unwrap() {
        match key.as_str() {
            "registered" => assert!(value.is_boolean()),
            "lastIssue" => assert!(value.is_null()),
            _ => assert!(value.is_u64()),
        }
    }
    assert!(!json.to_string().contains("SENTINEL"));
    let mut old = serde_json::to_value(h.engine.keepable_meeting(false).unwrap()).unwrap();
    old.as_object_mut().unwrap().remove("cueOutcomes");
    let old: crate::meeting_history::Content = serde_json::from_value(old).unwrap();
    assert!(
        old.cue_outcomes.is_none(),
        "absence is unknown, never quiet"
    );
}

#[test]
fn a_transport_failure_is_not_quiet_and_survives_end_without_raw_error_text() {
    struct Offline;
    impl Evaluator for Offline {
        fn evaluate(&mut self, _: &Request, _: &Cancellation) -> Result<String, Failure> {
            Err(Failure::Unreachable)
        }
    }
    let worker = Worker::start(Offline, Duration::from_secs(5)).unwrap();
    let mut engine = Engine::live_with_evaluator(worker, fictional_processor());
    engine.start().unwrap();
    let review = engine
        .review_processing(ConversationScope::NewSpeechOnly, &[])
        .unwrap();
    engine.approve_processing(review).unwrap();
    engine.advance(10);
    engine
        .ingest(
            engine.session(),
            Segment {
                end_ms: None,
                id: "fictional-line".into(),
                at_ms: 10,
                speaker: "Speaker".into(),
                speaker_id: None,
                text: "The fictional delivery still needs an owner.".into(),
            },
        )
        .unwrap();
    let until = Instant::now() + Duration::from_secs(2);
    while engine.cue_outcomes().pending != 0 {
        assert!(Instant::now() < until);
        std::thread::sleep(Duration::from_millis(1));
        engine.poll_evaluation();
    }
    engine.end();
    let outcomes = engine.cue_outcomes();
    assert_eq!(outcomes.dispatched, 1);
    assert_eq!(outcomes.errors, 1);
    assert_eq!(outcomes.quiet, 0);
    assert_eq!(outcomes.last_issue, Some(projection::Issue::Unreachable));
    balanced(&engine);
}

#[test]
fn saved_evidence_waits_for_worker_settlement_and_resets_identity_with_counters() {
    use crate::cue_outcome_history::Finality;
    let mut h = Harness::new();
    h.line("The fictional orchard needs a confirmed owner.");
    h.request(); // Worker is held inside the fictional adapter until we reply.
    let progress = h.engine.cue_evidence_snapshot();
    assert_eq!(progress.parts[0].state, Finality::InProgress);
    assert_eq!(progress.parts[0].outcomes.pending, 1);
    h.engine.end();
    let ended = h.engine.cue_evidence_snapshot();
    assert_eq!(
        ended.parts[0].state,
        Finality::Incomplete,
        "cancel accounting is not proof the adapter has returned"
    );
    assert_eq!(ended.parts[0].outcomes.pending, 0);
    assert_eq!(ended.parts[0].outcomes.cancelled, 1);
    assert_eq!(ended.parts[0].part_id, progress.parts[0].part_id);
    assert_eq!(
        h.engine.cue_evidence_snapshot(),
        ended,
        "read is idempotent"
    );
    h.replies
        .send(r#"{"action":"quiet","cue":null,"sourceIds":["transcript:line-1"]}"#.into())
        .unwrap();
    drain_without_another_request(&mut h);
    let finalized = h.engine.cue_evidence_snapshot();
    assert_eq!(finalized.parts[0].state, Finality::Finalized);
    assert_eq!(
        finalized.parts[0].outcomes, ended.parts[0].outcomes,
        "late reply cannot add a terminal outcome"
    );
    assert!(finalized.parts[0].snapshot_revision > ended.parts[0].snapshot_revision);
    h.engine.start().unwrap();
    let next = h.engine.cue_evidence_snapshot();
    assert_ne!(next.parts[0].part_id, finalized.parts[0].part_id);
    assert_eq!(next.parts[0].outcomes.dispatched, 0);
    assert_eq!(next.parts[0].snapshot_revision, 0);
}

#[test]
fn quiet_reason_counts_aggregate_privately_deserialize_compatibly_and_stay_out_of_markdown() {
    use crate::cue_evaluator::{
        ObservationSupport, ObservedAction, QuietReasonCategory as Q, ReplyObservation,
    };
    use std::collections::BTreeMap;

    struct ScriptedQuiet {
        reasons: std::vec::IntoIter<Option<Q>>,
        last: ReplyObservation,
    }
    impl Evaluator for ScriptedQuiet {
        fn evaluate(&mut self, request: &Request, _: &Cancellation) -> Result<String, Failure> {
            let reason = self.reasons.next().flatten();
            self.last = ReplyObservation {
                raw: ObservedAction::Quiet,
                normalized: ObservedAction::Quiet,
                support: ObservationSupport::Supported,
                quiet_reason: reason,
            };
            let id = &request.sources().last().unwrap().id;
            Ok(serde_json::json!({"action":"quiet","cue":null,"sourceIds":[id]}).to_string())
        }
        fn take_observation(&mut self) -> ReplyObservation {
            std::mem::take(&mut self.last)
        }
    }

    let worker = Worker::start(
        ScriptedQuiet {
            reasons: vec![
                Some(Q::classify(
                    "Fragmented transcript mentioning FICTIONAL_PRIVATE_SENTINEL",
                )),
                Some(Q::classify("Already answered by Maya")),
                Some(Q::classify("Garbled audio echo")),
                None,
            ]
            .into_iter(),
            last: ReplyObservation::default(),
        },
        Duration::from_secs(5),
    )
    .unwrap();
    let mut engine = Engine::live_with_evaluator(worker, fictional_processor());
    engine.start().unwrap();
    let review = engine
        .review_processing(ConversationScope::NewSpeechOnly, &[])
        .unwrap();
    engine.approve_processing(review).unwrap();

    for (i, line) in [
        "Fictional line one about the greenhouse schedule.",
        "Fictional line two confirming the greenhouse owner.",
        "Fictional line three with noisy audio.",
        "Fictional line four routine check-in.",
    ]
    .into_iter()
    .enumerate()
    {
        let at_ms = (i as u64 + 1) * 3_000;
        engine.advance(3_000);
        engine
            .ingest(
                engine.session(),
                Segment {
                    end_ms: None,
                    id: format!("line-{}", i + 1),
                    at_ms,
                    speaker: "Speaker".into(),
                    speaker_id: None,
                    text: line.into(),
                },
            )
            .unwrap();
        let until = Instant::now() + Duration::from_secs(2);
        while engine.cue_outcomes().pending != 0 {
            assert!(Instant::now() < until);
            std::thread::sleep(Duration::from_millis(1));
            engine.poll_evaluation();
        }
    }
    engine.end();

    let outcomes = engine.cue_outcomes();
    assert_eq!(outcomes.dispatched, 4);
    assert_eq!(outcomes.quiet, 4);
    assert_eq!(
        outcomes.quiet_reasons,
        BTreeMap::from([(Q::GarbledTranscript, 2), (Q::AlreadyAnswered, 1)])
    );
    balanced(&engine);

    // Serialized CueOutcomes holds only fixed category keys and zero free text.
    let json = serde_json::to_value(&outcomes).unwrap();
    let serialized = json.to_string();
    assert!(!serialized.contains("SENTINEL"));
    assert!(!serialized.contains("Maya"));
    assert_eq!(
        json["quietReasons"],
        serde_json::json!({"garbledTranscript": 2, "alreadyAnswered": 1})
    );

    // Backward-compatible deserialization: legacy JSON without quietReasons loads cleanly.
    let mut legacy = json.clone();
    legacy.as_object_mut().unwrap().remove("quietReasons");
    let parsed_legacy: CueOutcomes = serde_json::from_value(legacy).unwrap();
    assert!(parsed_legacy.quiet_reasons.is_empty());

    // Unknown/free-text quietReason keys are rejected on deserialization.
    let mut bad_key = json;
    bad_key["quietReasons"] = serde_json::json!({"FICTIONAL_PRIVATE_SENTINEL": 1});
    assert!(serde_json::from_value::<CueOutcomes>(bad_key).is_err());

    // Kept meeting Markdown export excludes cueOutcomes and quietReasons completely.
    let kept = engine.keepable_meeting(false).unwrap();
    assert_eq!(kept.cue_outcomes.as_ref(), Some(&outcomes));
    let meeting = crate::meeting_history::Meeting {
        recovery_receipts: Vec::new(),
        line_commitments: Vec::new(),
        id: "fictional-meeting".into(),
        title: "Greenhouse planning".into(),
        revision: 1,
        folder: None,
        archived: false,
        shared_with_ai_apps: false,
        content: kept,
    };
    let md = meeting.markdown();
    for forbidden in [
        "quietReasons",
        "Quiet reasons",
        "garbledTranscript",
        "alreadyAnswered",
        "nothingActionable",
        "tooEarly",
        "SENTINEL",
    ] {
        assert!(!md.contains(forbidden), "Markdown leaked {forbidden}");
    }

    // Starting a new session resets quiet_reasons.
    engine.start().unwrap();
    assert!(engine.cue_outcomes().quiet_reasons.is_empty());
}
