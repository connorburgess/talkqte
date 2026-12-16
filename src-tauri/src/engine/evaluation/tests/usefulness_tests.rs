//! Scripted offline replies test display/permission boundaries, not a model's
//! ability to recognize brainstorming, answers, risk or useful context.
use super::*;

#[test]
fn copied_questions_are_suppressed_without_disabling_processing_or_creating_history() {
    for (speech, proposal) in [
        (
            "Who owns the garden delivery?",
            "Who owns the garden delivery?",
        ),
        (
            "So, WHO owns the garden delivery?",
            "Who owns the garden delivery?",
        ),
        (
            "Who owns the garden delivery",
            "Who owns the garden delivery?",
        ),
        (
            "A short update. When's the gate opening?",
            "When’s the gate opening?",
        ),
    ] {
        let mut h = Harness::new();
        h.line(speech);
        let input = h.request().prompt_input().unwrap();
        let input: serde_json::Value = serde_json::from_str(&input).unwrap();
        assert_eq!(input["events"][0]["speaker"], "Speaker");
        assert!(input.get("priorNotes").is_none());
        h.reply("show", Some(proposal), &["transcript:line-1"]);
        assert!(h.engine.state.cue.is_none());
        assert_eq!(h.engine.last_dropped, Some("spoken_question"));
        assert_eq!(
            diagnostic_value(&h.engine)["dropReasons"],
            serde_json::json!({"spoken_question":1})
        );
        assert!(h.engine.has_processing_permission());
        assert!(h.engine.shown_cues.is_empty());
        // Rejecting a redundant proposal neither disables the provider nor
        // prevents a later, different useful clarification.
        h.line("The truck must leave now, but no driver is assigned.");
        h.request();
        h.reply(
            "show",
            Some("Who can drive the truck now?"),
            &["transcript:line-2"],
        );
        assert_eq!(
            h.engine.state.cue.as_ref().unwrap().question,
            "Who can drive the truck now?"
        );
    }
}

#[test]
fn a_later_cited_consequence_can_revisit_an_older_unresolved_question() {
    let mut h = Harness::new();
    h.line("Who owns the garden delivery?");
    h.request();
    h.reply("quiet", None, &["transcript:line-1"]);
    h.line("Before we close, the seedlings cannot ship without a named recipient.");
    h.request();
    h.reply(
        "show",
        Some("Who owns the garden delivery?"),
        &["transcript:line-1", "transcript:line-2"],
    );
    let cue = h.engine.state.cue.as_ref().unwrap();
    assert_eq!(cue.question, "Who owns the garden delivery?");
    assert_eq!(cue.sources.len(), 2);
    assert!(cue
        .sources
        .iter()
        .any(|source| source.text.contains("cannot ship")));
}

#[test]
fn new_uncited_speech_cannot_make_a_copied_question_new_evidence() {
    let mut h = Harness::new();
    h.line("Who owns the garden delivery?");
    h.request();
    h.reply("quiet", None, &["transcript:line-1"]);
    h.line("Before we close, the seedlings cannot ship without a named recipient.");
    h.request();
    h.reply(
        "show",
        Some("Who owns the garden delivery?"),
        &["transcript:line-1"],
    );
    assert!(h.engine.state.cue.is_none());
    assert_eq!(h.engine.last_dropped, Some("spoken_question"));
}

#[test]
fn lexical_similarity_does_not_remove_a_different_constraint_or_a_reminder() {
    for (speech, proposal) in [
        ("Can we ship Friday?", "Can we ship Thursday?"),
        ("Can we ship Friday?", "Can we not ship Friday?"),
        ("Do we need two drivers?", "Do we need three drivers?"),
        (
            "Who owns the garden delivery?",
            "Delivery still needs a recipient before dispatch.",
        ),
    ] {
        let mut h = Harness::new();
        h.line(speech);
        h.request();
        h.reply("show", Some(proposal), &["transcript:line-1"]);
        assert_eq!(h.engine.state.cue.as_ref().unwrap().question, proposal);
    }
}

#[test]
fn useful_reminder_uses_only_explicitly_approved_note_and_current_speech() {
    use crate::context::Provider;
    let mut h = Harness::new();
    h.engine.set_notes(vec![selected(Provider::File, "review")]);
    h.approve_notes();
    h.line("The garden leaflet draft arrives Thursday; we plan to print Friday.");
    let request = h.request();
    assert!(
        request.prompt_input().is_err(),
        "default path must not send prior notes"
    );
    h.reply(
        "show",
        Some("Prior review required two days before printing."),
        &["transcript:line-1", "prior:file:review"],
    );
    let cue = h.engine.state.cue.as_ref().unwrap();
    assert_eq!(cue.sources.len(), 2);
    assert_eq!(cue.sources[1].text, "Legal review takes two days.");
    assert!(matches!(
        cue.sources[1].provenance,
        Provenance::PriorNote { .. }
    ));
    // Removal still retires the cue and its copied source; quality policy
    // cannot keep a useful-looking reminder after permission/source changes.
    h.engine.set_notes(vec![]);
    assert!(h.engine.state.cue.is_none());
}

#[test]
fn authored_quality_cases_flow_through_the_current_request_and_lifecycle() {
    let cases: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../scripts/fixtures/cue-usefulness.json"
    ))
    .unwrap();
    for case in cases["cases"].as_array().unwrap() {
        let mut h = if case["runningList"] == true {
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
        } else if case["history"] == true {
            let mut h = Harness::unapproved(
                fictional_processor()
                    .with_bounded_transcript_history()
                    .unwrap(),
                Duration::from_secs(5),
            );
            let review = h
                .engine
                .review_processing(ConversationScope::NewSpeechOnly, &[])
                .unwrap();
            h.engine.approve_processing(review).unwrap();
            h
        } else {
            Harness::new()
        };
        let speech = case["speech"].as_array().unwrap();
        let shown = &case["shown"];
        let shown_ids: Vec<&str> = shown["sourceIds"].as_array().map_or(vec![], |ids| {
            ids.iter().map(|id| id.as_str().unwrap()).collect()
        });
        let mut last = None;
        for (index, line) in speech.iter().enumerate() {
            if let Some(at) = case["atSeconds"][index].as_u64() {
                h.until(at * 1000);
            }
            h.line(line.as_str().unwrap());
            let request = h.request();
            if index + 1 < speech.len() {
                if shown["afterLine"].as_u64() == Some(index as u64 + 1) {
                    h.reply("show", shown["cue"].as_str(), &shown_ids);
                    assert!(h.engine.state.cue.is_some(), "{}", case["id"]);
                } else {
                    h.reply("quiet", None, &[&format!("transcript:line-{}", index + 1)]);
                }
            }
            last = Some(request);
        }
        let request = last.unwrap();
        let decision = &case["decision"];
        let ids: Vec<&str> = decision["sourceIds"]
            .as_array()
            .unwrap()
            .iter()
            .map(|id| id.as_str().unwrap())
            .collect();
        // Every authored citation is in the request the model would see.
        for id in &ids {
            assert!(
                request.sources().iter().any(|source| source.id == *id),
                "{} cites {id} outside its request",
                case["id"]
            );
        }
        if !shown.is_null() {
            // The shown cue ended and is listed with what it cited.
            assert!(request.existing_cue().is_none(), "{}", case["id"]);
            let earlier = request.earlier_cues().last().unwrap();
            assert_eq!(earlier.text, shown["cue"].as_str().unwrap());
            assert_eq!(earlier.source_ids, shown_ids);
            let input: serde_json::Value =
                serde_json::from_str(&request.prompt_input().unwrap()).unwrap();
            assert_eq!(input["earlierCues"][0]["sourceIds"], shown["sourceIds"]);
        }
        h.reply(
            decision["action"].as_str().unwrap(),
            decision["cue"].as_str(),
            &ids,
        );
        // A show the engine's guards drop: no cue, and the fixed reason.
        if let Some(reason) = case["dropped"].as_str() {
            assert!(h.engine.state.cue.is_none(), "{}", case["id"]);
            assert_eq!(h.engine.last_dropped, Some(reason), "{}", case["id"]);
            continue;
        }
        assert_eq!(
            h.engine.state.cue.is_some(),
            decision["action"] == "show",
            "{}",
            case["id"]
        );
        if let Some(cue) = &h.engine.state.cue {
            // Meeting cases never use the interview-only framing.
            assert!(!cue.question.starts_with("Earlier:"), "{}", case["id"]);
            assert_eq!(cue.sources.len(), ids.len(), "{}", case["id"]);
        }
    }
}

#[test]
fn a_show_citing_only_an_earlier_cues_lines_is_dropped_however_worded() {
    let mut h = Harness::new();
    h.line("The fictional Harbour stage crew still has no lead for Saturday.");
    h.request();
    h.reply("quiet", None, &["transcript:line-1"]);
    h.line("Saturday load-in starts at seven, so someone must lead it.");
    h.request();
    h.reply(
        "show",
        Some("Who leads the Saturday stage crew?"),
        &["transcript:line-1", "transcript:line-2"],
    );
    assert!(h.engine.state.cue.is_some());
    h.line("Let us come back to the crew later.");
    h.request();
    h.reply("withdraw", None, &["transcript:line-3"]);
    assert!(h.engine.state.cue.is_none());
    // Past the short pause after an unrejected cue, both lines still fresh.
    h.until(5_000);
    h.line("Mm-hm, yes, I am following.");
    let request = h.request();
    let earlier = &request.earlier_cues()[0];
    assert_eq!(earlier.state, crate::cue_evaluator::CueEnd::Withdrawn);
    assert_eq!(
        earlier.source_ids,
        ["transcript:line-1", "transcript:line-2"]
    );
    assert!(request
        .prompt_input()
        .unwrap()
        .contains(r#""state":"withdrawn","sourceIds":["transcript:line-1","transcript:line-2"]"#));
    let before = h.engine.cue_outcomes();
    // Reworded, so the exact-text repeat gate does not catch it; a subset
    // of the earlier lines is a repeat too.
    for ids in [
        &["transcript:line-2", "transcript:line-1"][..],
        &["transcript:line-2"][..],
    ] {
        h.reply("show", Some("Saturday crew still needs a lead."), ids);
        assert!(h.engine.state.cue.is_none());
        assert_eq!(h.engine.last_dropped, Some("repeat_sources"));
        if ids.len() == 2 {
            assert_eq!(
                diagnostic_value(&h.engine)["dropReasons"],
                serde_json::json!({"repeat_sources":1})
            );
        }
        h.line("Right, yes, carry on then.");
        h.request();
    }
    let after = h.engine.cue_outcomes();
    assert_eq!(after.suppressed, before.suppressed + 2);
    assert_eq!(after.shown, before.shown);
    assert!(h.engine.has_processing_permission());
    // A new line the cue rests on is new evidence, not a repeat.
    h.reply("quiet", None, &["transcript:line-6"]);
    h.line("The crew lead must also sign the venue form by Friday.");
    h.request();
    h.reply(
        "show",
        Some("Saturday crew lead must sign by Friday."),
        &["transcript:line-2", "transcript:line-7"],
    );
    assert_eq!(
        h.engine.state.cue.as_ref().unwrap().question,
        "Saturday crew lead must sign by Friday."
    );
}

#[test]
fn asked_you_is_not_suppressed_as_a_copied_question() {
    let mut h = Harness::named("Mira");
    h.line("Mira, can you open the garden gate?");
    h.request();
    let cue = h.engine.state.cue.as_ref().unwrap();
    assert_eq!(cue.kind, ASKED);
    h.reply("quiet", None, &["transcript:line-1"]);
    assert_eq!(h.engine.state.cue.as_ref().unwrap().kind, ASKED);
    h.line("Yes, I can open it at noon.");
    h.request();
    h.reply("resolved", None, &["transcript:line-2"]);
    assert!(h.engine.state.cue.is_none());
}

fn friday_or_thursday(h: &mut Harness) {
    h.line("The fictional Pine report is due on Friday.");
    h.request();
    h.reply("quiet", None, &["transcript:line-1"]);
    h.line("We will send the Pine report on Thursday.");
    h.request();
    h.reply(
        "show",
        Some("Friday or Thursday, which is it?"),
        &["transcript:line-1", "transcript:line-2"],
    );
}

#[test]
fn a_meeting_cue_worded_as_a_conflict_is_dropped_and_counted() {
    let mut h = Harness::new();
    let before = h.engine.cue_outcomes();
    friday_or_thursday(&mut h);
    assert!(h.engine.state.cue.is_none());
    assert_eq!(h.engine.last_dropped, Some("conflict_wording"));
    assert_eq!(
        diagnostic_value(&h.engine)["dropReasons"],
        serde_json::json!({"conflict_wording":1})
    );
    let after = h.engine.cue_outcomes();
    assert_eq!(after.suppressed, before.suppressed + 1);
    assert_eq!(after.shown, before.shown);
    assert!(h.engine.has_processing_permission());
    // The same contradiction worded plainly is shown.
    h.line("So the fictional Pine report goes out a day early.");
    h.request();
    h.reply(
        "show",
        Some("The Pine report is due Friday."),
        &["transcript:line-1", "transcript:line-3"],
    );
    assert_eq!(
        h.engine.state.cue.as_ref().unwrap().question,
        "The Pine report is due Friday."
    );
}

#[test]
fn the_conflict_wording_guard_also_applies_with_the_running_list() {
    let mut h = Harness::unapproved(
        fictional_processor().with_running_list().unwrap(),
        Duration::from_secs(5),
    );
    let review = h
        .engine
        .review_processing(ConversationScope::NewSpeechOnly, &[])
        .unwrap();
    h.engine.approve_processing(review).unwrap();
    // "Friday or Thursday, which is it?" only repeats the cited lines' words,
    // so with the running list the echo guard, which runs first, drops it.
    friday_or_thursday(&mut h);
    assert!(h.engine.state.cue.is_none());
    assert_eq!(h.engine.last_dropped, Some("echo_overlap"));
    assert_eq!(
        diagnostic_value(&h.engine)["dropReasons"],
        serde_json::json!({"echo_overlap":1})
    );
    // Conflict wording with words of its own reaches the wording guard.
    h.line("So the fictional Pine report goes out a day early.");
    h.request();
    h.reply(
        "show",
        Some("Which date holds for the reviewers' sign-off?"),
        &["transcript:line-1", "transcript:line-3"],
    );
    assert!(h.engine.state.cue.is_none());
    assert_eq!(h.engine.last_dropped, Some("conflict_wording"));
}

#[test]
fn interview_cues_are_not_affected_by_the_conflict_wording_guard() {
    let mut h = Harness::new();
    h.engine.state.session_mode = crate::cue_evaluator::SessionMode::Interview;
    friday_or_thursday(&mut h);
    assert_eq!(
        h.engine.state.cue.as_ref().unwrap().question,
        "Friday or Thursday, which is it?"
    );
}

#[test]
fn asked_you_is_not_affected_by_the_conflict_wording_guard() {
    let mut h = Harness::named("Mira");
    h.line("Mira, is the fictional hall booked or not?");
    h.request();
    let cue = h.engine.state.cue.as_ref().unwrap();
    // Raised by TalkQTE's own rule, never through the model-show guards.
    assert_eq!(cue.kind, ASKED);
    h.reply("quiet", None, &["transcript:line-1"]);
    assert_eq!(h.engine.state.cue.as_ref().unwrap().kind, ASKED);
}

fn with_running_list() -> Harness {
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

/// Two lines, then a model cue that restates the first.
fn kiosk_echo(h: &mut Harness, cue: &str) {
    h.line("The fictional kiosk now opens on the ninth, not the second.");
    h.request();
    h.reply("quiet", None, &["transcript:line-1"]);
    h.line("Okay, noted, the ninth it is then.");
    h.request();
    h.reply(
        "show",
        Some(cue),
        &["transcript:line-1", "transcript:line-2"],
    );
}

#[test]
fn with_the_running_list_an_echo_of_the_cited_lines_is_dropped_and_counted() {
    let mut h = with_running_list();
    let before = h.engine.cue_outcomes();
    kiosk_echo(&mut h, "The kiosk opens on the ninth now.");
    assert!(h.engine.state.cue.is_none());
    assert_eq!(h.engine.last_dropped, Some("echo_overlap"));
    let after = h.engine.cue_outcomes();
    assert_eq!(after.suppressed, before.suppressed + 1);
    assert_eq!(after.shown, before.shown);
    assert!(h.engine.has_processing_permission());
    // A cue that adds its own words is kept.
    h.line("The fictional banners still say the second.");
    h.request();
    h.reply(
        "show",
        Some("Banners need reprinting for the ninth."),
        &["transcript:line-1", "transcript:line-3"],
    );
    assert_eq!(
        h.engine.state.cue.as_ref().unwrap().question,
        "Banners need reprinting for the ninth."
    );
}

#[test]
fn without_the_running_list_the_echo_guard_does_not_run() {
    let mut h = Harness::new();
    kiosk_echo(&mut h, "The kiosk opens on the ninth now.");
    assert_eq!(
        h.engine.state.cue.as_ref().unwrap().question,
        "The kiosk opens on the ninth now."
    );
}

#[test]
fn interview_cues_are_not_affected_by_the_echo_guard() {
    let mut h = with_running_list();
    h.engine.state.session_mode = crate::cue_evaluator::SessionMode::Interview;
    kiosk_echo(&mut h, "The kiosk opens on the ninth now.");
    assert!(h.engine.state.cue.is_some());
}

#[test]
fn the_echo_guard_runs_before_conflict_wording() {
    let mut h = with_running_list();
    h.line("The fictional hall booking conflicts with the fair.");
    h.request();
    h.reply("quiet", None, &["transcript:line-1"]);
    h.line("Right, we should look at that soon.");
    h.request();
    h.reply(
        "show",
        Some("Hall booking conflicts with the fair."),
        &["transcript:line-1", "transcript:line-2"],
    );
    assert!(h.engine.state.cue.is_none());
    assert_eq!(h.engine.last_dropped, Some("echo_overlap"));
}

#[test]
fn asked_you_is_not_affected_by_the_echo_guard() {
    let mut h = Harness::unapproved(
        fictional_processor().with_running_list().unwrap(),
        Duration::from_secs(5),
    );
    h.engine.set_user_name(Some("Mira".into())).unwrap();
    let review = h
        .engine
        .review_processing(ConversationScope::NewSpeechOnly, &[])
        .unwrap();
    h.engine.approve_processing(review).unwrap();
    h.line("Mira, can you open the fictional kiosk on the ninth?");
    h.request();
    // Raised by TalkQTE's own rule, never through the model-show guards,
    // although its words are the line's.
    assert_eq!(h.engine.state.cue.as_ref().unwrap().kind, ASKED);
    h.reply("quiet", None, &["transcript:line-1"]);
    assert_eq!(h.engine.state.cue.as_ref().unwrap().kind, ASKED);
}

/// A promise without a date, then a model cue about it.
fn runbook(h: &mut Harness, cue: &str) {
    h.line("Priya will update the runbook.");
    h.request();
    h.reply("quiet", None, &["transcript:line-1"]);
    h.line("Okay, next up is the fictional newsletter layout.");
    h.request();
    h.reply(
        "show",
        Some(cue),
        &["transcript:line-1", "transcript:line-2"],
    );
}

#[test]
fn an_owner_or_date_question_is_exempt_from_the_echo_guard() {
    // Names are ordinary words in the app, so this overlaps 3/3, but it asks
    // for the missing date: kept.
    let mut h = with_running_list();
    runbook(&mut h, "By when will Priya update the runbook?");
    assert_eq!(
        h.engine.state.cue.as_ref().unwrap().question,
        "By when will Priya update the runbook?"
    );
    // Its statement twin only repeats the line: dropped.
    let mut h = with_running_list();
    runbook(&mut h, "Priya will update the runbook.");
    assert!(h.engine.state.cue.is_none());
    assert_eq!(h.engine.last_dropped, Some("echo_overlap"));
}
