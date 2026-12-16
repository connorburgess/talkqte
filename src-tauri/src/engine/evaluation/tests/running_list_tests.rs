//! The optional running list: fictional lines only. These pin which lines
//! are sent and that nothing changes with the option off; they say nothing
//! about whether a model uses the lines well.
use super::*;

fn fixture() -> serde_json::Value {
    serde_json::from_str(include_str!(
        "../../../../../scripts/fixtures/cue-running-list.json"
    ))
    .unwrap()
}

fn listed() -> Harness {
    let mut h = Harness::unapproved(
        fictional_processor().with_running_list().unwrap(),
        Duration::from_secs(5),
    );
    let review = h
        .engine
        .review_processing(ConversationScope::NewSpeechOnly, &[])
        .unwrap();
    h.engine.approve_processing(review).unwrap();
    h
}

/// A harness holding a fixture case's transcript, at its request time.
fn seeded(mut h: Harness, case: &serde_json::Value) -> Harness {
    h.engine.state.transcript = case["lines"]
        .as_array()
        .unwrap()
        .iter()
        .map(|line| Segment {
            end_ms: None,
            id: line["id"]
                .as_str()
                .unwrap()
                .strip_prefix("transcript:")
                .unwrap()
                .into(),
            at_ms: line["atMs"].as_u64().unwrap(),
            speaker: "Speaker".into(),
            speaker_id: None,
            text: line["text"].as_str().unwrap().into(),
        })
        .collect();
    h.engine.state.elapsed_ms = case["asOfMs"].as_u64().unwrap();
    h
}

fn input(h: &Harness) -> String {
    h.engine
        .evaluation_request()
        .unwrap()
        .unwrap()
        .prompt_input()
        .unwrap()
}

#[test]
fn the_phrase_rules_give_the_labs_answers() {
    for case in fixture()["phrases"].as_array().unwrap() {
        let text = case["text"].as_str().unwrap();
        assert_eq!(
            running_list::running_list_worthy(text),
            case["worthy"].as_bool().unwrap(),
            "{text:?}"
        );
    }
}

#[test]
fn the_app_builds_exactly_the_labs_running_list_requests() {
    for case in fixture()["requests"].as_array().unwrap() {
        let h = seeded(listed(), case);
        assert_eq!(input(&h), case["input"].as_str().unwrap(), "{}", case["id"]);
    }
}

#[test]
fn with_the_option_off_the_request_is_the_fresh_slice_byte_for_byte() {
    assert!(!fictional_processor().running_list);
    for case in fixture()["requests"].as_array().unwrap() {
        let off = input(&seeded(Harness::new(), case));
        // Today's request: of the last six lines, those under 18 seconds old.
        let lines = case["lines"].as_array().unwrap();
        let as_of = case["asOfMs"].as_u64().unwrap();
        let events: Vec<_> = lines[lines.len().saturating_sub(6)..]
            .iter()
            .filter(|line| as_of - line["atMs"].as_u64().unwrap() < CUE_MS)
            .map(|line| {
                serde_json::json!({
                    "id": line["id"], "speaker": "Speaker", "text": line["text"],
                })
            })
            .collect();
        assert_eq!(
            off,
            format!(
                "{{\"events\":{},\"existingCue\":null}}",
                serde_json::Value::Array(events)
            ),
            "{}",
            case["id"]
        );
        // Small talk only: the option on adds no lines, only the field
        // that chooses its prompt.
        if case["id"] == "small-talk-adds-nothing" {
            assert_eq!(
                input(&seeded(listed(), case)),
                format!("{},\"runningList\":true}}", &off[..off.len() - 1])
            );
        }
    }
}

#[test]
fn bounds_count_bytes_and_the_approved_speech_scope() {
    let cases = fixture();
    let requests = cases["requests"].as_array().unwrap();
    let by_id = |id: &str| requests.iter().find(|case| case["id"] == id).unwrap();
    // Eight at most, the newest kept.
    let r = seeded(listed(), by_id("newest-eight-of-twelve"))
        .engine
        .evaluation_request()
        .unwrap()
        .unwrap();
    assert_eq!(r.sources().len(), 9);
    assert_eq!(r.sources()[0].id, "transcript:line-5");
    // The serialized input stays within 16 KiB; the oldest go first.
    let h = seeded(listed(), by_id("byte-pressure-drops-oldest"));
    assert!(input(&h).len() <= HISTORY_INPUT_BYTES);
    let r = h.engine.evaluation_request().unwrap().unwrap();
    assert_eq!(r.sources()[0].id, "transcript:line-4");
    // Lines from before this approval are outside the speech scope.
    let mut h = seeded(listed(), by_id("cap-and-commitment-minutes-apart"));
    h.engine.cues_after_ms = Some(2_000);
    let r = h.engine.evaluation_request().unwrap().unwrap();
    assert!(r.sources().iter().all(|s| s.id != "transcript:line-1"));
}

#[test]
fn a_show_still_needs_a_fresh_cited_line() {
    let mut h = listed();
    h.said(
        1_000,
        1_000,
        "The fictional Harbour festival budget is capped at $4,000.",
    );
    h.request();
    h.reply("quiet", None, &["transcript:line-1"]);
    h.said(
        240_000,
        240_000,
        "We have signed for $6,000 on the stage hire.",
    );
    let request = h.request();
    let ids: Vec<_> = request.sources().iter().map(|s| s.id.as_str()).collect();
    assert_eq!(ids, ["transcript:line-1", "transcript:line-2"]);
    // The running-list line alone is never fresh evidence.
    h.reply(
        "show",
        Some("The budget is capped at $4,000."),
        &["transcript:line-1"],
    );
    assert!(h.engine.state.cue.is_none());
    assert_eq!(h.engine.last_dropped, Some("stale"));
    assert_eq!(
        diagnostic_value(&h.engine)["dropReasons"],
        serde_json::json!({"stale":1})
    );
    h.said(
        241_000,
        241_000,
        "So the stage hire is the big fictional cost.",
    );
    h.request();
    h.reply(
        "show",
        Some("Stage hire exceeds the $4,000 budget cap."),
        &["transcript:line-1", "transcript:line-2"],
    );
    let cue = h.engine.state.cue.as_ref().unwrap();
    assert_eq!(cue.sources.len(), 2);
    assert_eq!(
        cue.sources[0].text,
        "The fictional Harbour festival budget is capped at $4,000."
    );
}

#[test]
fn nothing_outlives_stop() {
    let mut h = listed();
    h.said(
        1_000,
        1_000,
        "The fictional Harbour festival budget is capped at $4,000.",
    );
    h.request();
    h.reply("quiet", None, &["transcript:line-1"]);
    let session = h.engine.session();
    h.engine.begin_live_stop();
    assert!(h.engine.finish_live_stop(session));
    assert!(h.engine.evaluation_request().unwrap().is_none());
    h.engine.start().unwrap();
    let review = h
        .engine
        .review_processing(ConversationScope::NewSpeechOnly, &[])
        .unwrap();
    h.engine.approve_processing(review).unwrap();
    h.said(
        30_000,
        30_000,
        "We agreed the fictional fair opens on Saturday.",
    );
    let request = h.request();
    assert_eq!(request.sources().len(), 1);
    assert!(request
        .sources()
        .iter()
        .all(|s| !s.text.contains("capped at $4,000")));
}

#[test]
fn the_option_is_part_of_the_reviewed_configuration() {
    let on = fictional_processor().with_running_list().unwrap();
    assert!(on.running_list);
    assert!(on
        .disclosure
        .data_policy
        .ends_with(permission::RUNNING_LIST_DISCLOSURE));
    assert!(!fictional_processor()
        .disclosure
        .data_policy
        .contains("Running list"));
    // Applying it twice adds the sentence once.
    let twice = on.clone().with_running_list().unwrap();
    assert_eq!(twice.disclosure.data_policy, on.disclosure.data_policy);
    // Not combined with bounded history, either way round.
    assert!(on.clone().with_bounded_transcript_history().is_err());
    assert!(fictional_processor()
        .with_bounded_transcript_history()
        .unwrap()
        .with_running_list()
        .is_err());
    // A review that cannot fit the sentence cannot turn it on.
    let mut long = fictional_processor();
    long.disclosure.data_policy = "p".repeat(2_000);
    assert!(long.with_running_list().is_err());
    // A launch setting can never approve it; only a review can.
    let mut h = Harness::unapproved(on, Duration::from_secs(5));
    let review = h
        .engine
        .review_processing(ConversationScope::NewSpeechOnly, &[])
        .unwrap();
    assert!(h
        .engine
        .approve_processing_with_origin(review, true)
        .is_err());
}

#[test]
fn the_short_trigger_skip_and_the_running_list_work_together() {
    let mut h = listed();
    h.engine.evaluation.as_mut().unwrap().short_trigger_skip = true;
    h.said(
        1_000,
        1_000,
        "The fictional Harbour festival budget is capped at $4,000.",
    );
    h.request();
    h.reply("quiet", None, &["transcript:line-1"]);
    // A two-word line starts no request on its own...
    h.said(240_000, 240_000, "Okay, sure.");
    drain_without_another_request(&mut h);
    // ...and goes with the next one, beside the running-list line.
    h.said(
        241_500,
        243_000,
        "We have signed for $6,000 on the stage hire.",
    );
    let request = h.request();
    let ids: Vec<_> = request.sources().iter().map(|s| s.id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "transcript:line-1",
            "transcript:line-2",
            "transcript:line-3"
        ]
    );
    h.reply(
        "show",
        Some("Stage hire exceeds the $4,000 budget cap."),
        &["transcript:line-1", "transcript:line-3"],
    );
    assert_eq!(h.engine.state.cue.as_ref().unwrap().sources.len(), 2);
    // Its 18 s run from when the fresh line reached the engine; the
    // running-list line it also cites cannot lengthen or shorten that.
    assert_eq!(h.engine.cue_deadline, 261_000);
}
