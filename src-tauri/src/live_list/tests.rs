//! The live list's own rules, on fictional lines only. These pin what is
//! sent, when, and which operations apply; they say nothing about whether
//! a model writes a useful list.
use super::*;
use serde_json::{json, Value};

fn line(n: usize, at_ms: u64, text: &str) -> Line {
    Line {
        id: format!("transcript:line-{n}"),
        at_ms,
        text: text.into(),
        speaker: LineSpeaker::Remote(Some(0)),
    }
}

/// `count` lines, one every three seconds from `from_ms`.
fn lines(count: usize, from_ms: u64) -> Vec<Line> {
    (1..=count)
        .map(|n| {
            line(
                n,
                from_ms + n as u64 * 3_000,
                &format!("Fictional garden line number {n} about the compost rota."),
            )
        })
        .collect()
}

fn op(kind: &str) -> Value {
    json!({
        "op": kind, "id": null, "into": null, "section": null, "text": null,
        "ownerName": null, "ownerSpeakerOf": null, "due": null, "reason": null,
        "sourceIds": []
    })
}

fn add(section: &str, text: &str, sources: &[&str]) -> Value {
    let mut value = op("add");
    value["section"] = section.into();
    value["text"] = text.into();
    value["sourceIds"] = json!(sources);
    value
}

fn reply(ops: &[Value]) -> String {
    json!({ "ops": ops }).to_string()
}

fn input(prepared: &Prepared) -> Value {
    serde_json::from_str(&prepared.input).unwrap()
}

/// A list with one successful request over `ls`.
fn applied(list: &mut LiveList, ls: &[Line], ops: &[Value]) -> Applied {
    let prepared = list.prepare(ls, 60_000, None, false).unwrap();
    list.sent(60_000);
    list.apply(&prepared, &reply(ops), 60_000, ls).unwrap()
}

#[test]
fn the_lab_tested_prompt_v2_ships_unchanged_and_only_topics_ship_on() {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(SYSTEM_PROMPT.as_bytes());
    let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(
        hex,
        "deb4c2e75bd3e0628f6ae753b4259e46867f3551743769336c30de1e8faf5efd"
    );
    assert_eq!(sections_on(), vec![Section::Topic]);
    // A section switched off drops its operations.
    let mut list = LiveList::new(0);
    let ls = lines(4, 0);
    let report = applied(
        &mut list,
        &ls,
        &[
            add(
                "decision",
                "Pilot the rota with two plots",
                &["transcript:line-1"],
            ),
            add(
                "question",
                "Who signs off on the budget?",
                &["transcript:line-2"],
            ),
            add("action", "Draft the volunteer rota", &["transcript:line-3"]),
            add("topic", "Volunteer rota", &["transcript:line-3"]),
        ],
    );
    assert_eq!(
        report,
        Applied {
            applied: 1,
            dropped: 3
        }
    );
    assert_eq!(list.items()[0].section, Section::Topic);
}

#[test]
fn a_request_is_due_once_a_minute_and_a_quiet_minute_sends_nothing() {
    let mut list = LiveList::new(0).all_sections();
    assert!(!list.due(59_999));
    assert!(list.due(60_000));
    assert!(list.prepare(&[], 60_000, None, false).is_none());
    list.quiet(60_000);
    assert!(!list.due(64_999));
    assert!(list.due(65_000));
    let ls = lines(3, 0);
    let prepared = list.prepare(&ls, 65_000, None, false).unwrap();
    list.sent(65_000);
    assert!(!list.due(124_999));
    assert!(list.due(125_000));
    list.apply(&prepared, &reply(&[]), 66_000, &ls).unwrap();
    // Nothing new since: the next minute sends nothing.
    assert!(list.prepare(&ls, 125_000, None, false).is_none());
}

#[test]
fn each_request_sends_new_lines_with_eight_earlier_and_never_more_than_48() {
    let mut list = LiveList::new(0).all_sections();
    let first = lines(20, 0);
    let prepared = list.prepare(&first, 60_000, None, false).unwrap();
    assert_eq!(prepared.event_ids.len(), 20);
    list.apply(&prepared, &reply(&[]), 60_000, &first).unwrap();
    let second = lines(32, 0);
    let prepared = list.prepare(&second, 120_000, None, false).unwrap();
    let sent = input(&prepared);
    assert_eq!(sent["newFrom"], "transcript:line-21");
    assert_eq!(prepared.event_ids.first().unwrap(), "transcript:line-13");
    assert_eq!(prepared.event_ids.len(), 12 + OVERLAP_LINES);
    // A minute with more than 48 new lines: the newest 40 and 8 before.
    let mut list = LiveList::new(0).all_sections();
    let crowded = lines(60, 0);
    let prepared = list.prepare(&crowded, 60_000, None, false).unwrap();
    assert_eq!(prepared.event_ids.len(), MAX_EVENTS);
    assert_eq!(input(&prepared)["newFrom"], "transcript:line-21");
    list.apply(&prepared, &reply(&[]), 60_000, &crowded)
        .unwrap();
    // The lines left out are never filled in later.
    assert!(list.prepare(&crowded, 120_000, None, false).is_none());
}

#[test]
fn a_request_stays_within_16_kib_of_lines_by_dropping_the_oldest() {
    let mut list = LiveList::new(0).all_sections();
    let long = "word ".repeat(180);
    let ls: Vec<Line> = (1..=30).map(|n| line(n, n as u64 * 1_000, &long)).collect();
    let prepared = list.prepare(&ls, 60_000, None, false).unwrap();
    let events = serde_json::to_string(&input(&prepared)["events"]).unwrap();
    assert!(events.len() <= MAX_EVENTS_BYTES);
    assert_eq!(prepared.event_ids.last().unwrap(), "transcript:line-30");
}

#[test]
fn the_payload_holds_speaker_labels_only_and_never_says_who_owns_what() {
    let mut list = LiveList::new(0).all_sections();
    let mut ls = lines(4, 0);
    ls[0].speaker = LineSpeaker::You;
    ls[1].text = "I'll send the planting plan to Robin by Friday.".into();
    let mut action = add(
        "action",
        "Send the planting plan to Robin",
        &["transcript:line-2"],
    );
    action["ownerSpeakerOf"] = "transcript:line-2".into();
    action["due"] = "Friday".into();
    applied(&mut list, &ls, &[action]);
    let ls = lines(6, 0);
    let prepared = list.prepare(&ls, 120_000, Some("Mara"), false).unwrap();
    let sent = input(&prepared);
    let keys: Vec<&String> = sent.as_object().unwrap().keys().collect();
    assert_eq!(keys, ["closing", "events", "list", "newFrom", "userName"]);
    for event in sent["events"].as_array().unwrap() {
        assert_eq!(event["speaker"], "Speaker");
        assert_eq!(event.as_object().unwrap().len(), 3);
    }
    let item = &sent["list"][0];
    assert_eq!(item["owner"], SPEAKER_OF_EARLIER_LINE);
    assert_eq!(item["due"], "Friday");
    assert_eq!(sent["userName"], "Mara");
    // No cited line text, no times, no speaker ids.
    let text = prepared.input.clone();
    for absent in ["atMs", "sources", "speakerId", "Them", "\"You\""] {
        assert!(!text.contains(absent), "{absent} was sent");
    }
}

#[test]
fn adds_need_cited_lines_from_the_request_and_bounded_text() {
    let mut list = LiveList::new(0).all_sections();
    let ls = lines(5, 0);
    let report = applied(
        &mut list,
        &ls,
        &[
            add(
                "action",
                "Pilot the compost rota with two plots first",
                &["transcript:line-1"],
            ),
            add(
                "decision",
                "Cites a line it never saw",
                &["transcript:line-99"],
            ),
            add("decision", "Cites nothing", &[]),
            add(
                "topic",
                "A topic of far more than twelve words is never kept as one item here",
                &["transcript:line-2"],
            ),
            add("action", &"x".repeat(121), &["transcript:line-3"]),
            add("nonsense", "Unknown section", &["transcript:line-3"]),
        ],
    );
    assert_eq!(
        report,
        Applied {
            applied: 1,
            dropped: 5
        }
    );
    assert_eq!(list.items().len(), 1);
    assert_eq!(list.items()[0].sources, ["transcript:line-1"]);
}

#[test]
fn at_most_six_operations_apply_and_sections_switched_off_are_dropped() {
    let mut list = LiveList::new(0).all_sections();
    let ls = lines(10, 0);
    let ops: Vec<Value> = (1..=8)
        .map(|n| {
            add(
                "action",
                &format!(
                    "Task {}",
                    ["alpha", "bravo", "charlie", "delta", "echo", "foxtrot", "golf", "hotel"]
                        [n - 1]
                ),
                &[&format!("transcript:line-{n}")],
            )
        })
        .collect();
    let report = applied(&mut list, &ls, &ops);
    assert_eq!(report.applied, MAX_OPS);
    assert_eq!(report.dropped, 2);
}

#[test]
fn a_question_is_added_at_once_shown_as_asked_and_only_parked_retires_it() {
    let mut list = LiveList::new(0).all_sections();
    let ls = lines(4, 0);
    // Asked in the last line: added now (prompt v2 holds nothing back).
    applied(
        &mut list,
        &ls,
        &[add(
            "question",
            "Who signs off on the budget?",
            &["transcript:line-4"],
        )],
    );
    let more = lines(8, 0);
    let prepared = list.prepare(&more, 120_000, None, false).unwrap();
    let mut answer = op("answer");
    answer["id"] = "L1".into();
    answer["sourceIds"] = json!(["transcript:line-6"]);
    let mut reversed = op("retire");
    reversed["id"] = "L1".into();
    reversed["reason"] = "reversed".into();
    reversed["sourceIds"] = json!(["transcript:line-7"]);
    let mut parked = op("retire");
    parked["id"] = "L1".into();
    parked["reason"] = "parked".into();
    parked["sourceIds"] = json!(["transcript:line-8"]);
    let report = list
        .apply(
            &prepared,
            &reply(&[answer, reversed, parked]),
            120_000,
            &more,
        )
        .unwrap();
    assert_eq!(report.applied, 1);
    assert_eq!(
        list.items()[0].state,
        if QUESTION_ANSWERS_ON {
            ItemState::Answered
        } else {
            ItemState::Parked
        }
    );
}

#[test]
fn topics_stay_within_twelve_an_hour_by_folding_into_the_closest() {
    assert_eq!(topic_cap(60_000), MIN_TOPICS);
    assert_eq!(topic_cap(3_600_000), 12);
    assert_eq!(topic_cap(30 * 60_000), 6);
    let mut list = LiveList::new(0).all_sections();
    let ls = lines(10, 0);
    let names = [
        "Compost rota",
        "Seed budget",
        "Harvest fair venue",
        "Seed budget for spring",
    ];
    let ops: Vec<Value> = names
        .iter()
        .enumerate()
        .map(|(i, name)| add("topic", name, &[&format!("transcript:line-{}", i + 1)]))
        .collect();
    applied(&mut list, &ls, &ops);
    let topics: Vec<&str> = list.items().iter().map(|item| item.text.as_str()).collect();
    assert_eq!(
        topics,
        ["Compost rota", "Seed budget", "Harvest fair venue"]
    );
    assert_eq!(
        list.items()[1].sources,
        ["transcript:line-2", "transcript:line-4"]
    );
    assert_eq!(list.current_topic(), Some("L2"));
}

#[test]
fn a_repeated_add_updates_the_item_it_repeats() {
    let mut list = LiveList::new(0).all_sections();
    let ls = lines(6, 0);
    applied(
        &mut list,
        &ls,
        &[
            add(
                "decision",
                "Weekly check-in moves to Thursdays",
                &["transcript:line-1"],
            ),
            add(
                "decision",
                "The weekly check-in moves to Thursdays now",
                &["transcript:line-4"],
            ),
        ],
    );
    assert_eq!(list.items().len(), 1);
    assert_eq!(
        list.items()[0].sources,
        ["transcript:line-1", "transcript:line-4"]
    );
}

#[test]
fn updates_keep_the_newest_four_sources_and_unknown_ids_drop_alone() {
    let mut list = LiveList::new(0).all_sections();
    let ls = lines(8, 0);
    applied(
        &mut list,
        &ls,
        &[add(
            "topic",
            "Compost rota",
            &["transcript:line-1", "transcript:line-2"],
        )],
    );
    let ls = lines(16, 0);
    let prepared = list.prepare(&ls, 120_000, None, false).unwrap();
    let mut update = op("update");
    update["id"] = "L1".into();
    update["sourceIds"] = json!([
        "transcript:line-12",
        "transcript:line-13",
        "transcript:line-14"
    ]);
    let mut unknown = op("update");
    unknown["id"] = "L9".into();
    unknown["sourceIds"] = json!(["transcript:line-12"]);
    let report = list
        .apply(&prepared, &reply(&[unknown, update]), 120_000, &ls)
        .unwrap();
    assert_eq!(
        report,
        Applied {
            applied: 1,
            dropped: 1
        }
    );
    assert_eq!(
        list.items()[0].sources,
        [
            "transcript:line-2",
            "transcript:line-12",
            "transcript:line-13",
            "transcript:line-14"
        ]
    );
    assert_eq!(list.current_topic(), Some("L1"));
}

#[test]
fn retirement_follows_each_sections_rules_and_a_reversal_keeps_the_old_decision() {
    let mut list = LiveList::new(0).all_sections();
    let ls = lines(8, 0);
    applied(
        &mut list,
        &ls,
        &[
            add(
                "decision",
                "Launch the garden app in March",
                &["transcript:line-1"],
            ),
            add("action", "Book the community hall", &["transcript:line-2"]),
            add("topic", "Launch timing", &["transcript:line-3"]),
        ],
    );
    let ls = lines(16, 0);
    let prepared = list.prepare(&ls, 120_000, None, false).unwrap();
    let retire = |id: &str, reason: &str, source: &str| {
        let mut value = op("retire");
        value["id"] = id.into();
        value["reason"] = reason.into();
        value["sourceIds"] = json!([source]);
        value
    };
    let report = list
        .apply(
            &prepared,
            &reply(&[
                retire("L1", "reversed", "transcript:line-10"),
                add(
                    "decision",
                    "Launch the garden app in April instead",
                    &["transcript:line-10"],
                ),
                retire("L2", "reversed", "transcript:line-11"),
                retire("L2", "done", "transcript:line-11"),
                retire("L3", "done", "transcript:line-12"),
            ]),
            120_000,
            &ls,
        )
        .unwrap();
    assert_eq!(
        report,
        Applied {
            applied: 3,
            dropped: 2
        }
    );
    let state = |id: &str| {
        list.items()
            .iter()
            .find(|item| item.id == id)
            .unwrap()
            .state
    };
    assert_eq!(state("L1"), ItemState::Reversed);
    assert_eq!(state("L2"), ItemState::Done);
    // Topics are never retired.
    assert_eq!(state("L3"), ItemState::Open);
    let april = list
        .items()
        .iter()
        .find(|item| item.text.contains("April"))
        .unwrap();
    assert_eq!(april.replaces.as_deref(), Some("L1"));
    // Nothing is deleted.
    assert_eq!(list.items().len(), 4);
}

#[test]
fn a_merge_folds_a_duplicate_into_the_older_item() {
    let mut list = LiveList::new(0).all_sections();
    let ls = lines(8, 0);
    applied(
        &mut list,
        &ls,
        &[
            add("topic", "Supplier contract", &["transcript:line-1"]),
            add("topic", "Vendor agreement terms", &["transcript:line-5"]),
        ],
    );
    let ls = lines(10, 0);
    let prepared = list.prepare(&ls, 120_000, None, false).unwrap();
    let mut merge = op("merge");
    merge["id"] = "L2".into();
    merge["into"] = "L1".into();
    list.apply(&prepared, &reply(&[merge]), 120_000, &ls)
        .unwrap();
    assert_eq!(list.items().len(), 1);
    assert_eq!(
        list.items()[0].sources,
        ["transcript:line-1", "transcript:line-5"]
    );
}

#[test]
fn an_owner_name_must_be_said_in_a_cited_line() {
    let mut list = LiveList::new(0).all_sections();
    let mut ls = lines(4, 0);
    ls[0].text = "Dana, can you book the venue for the harvest fair?".into();
    let mut named = add(
        "action",
        "Book the harvest fair venue",
        &["transcript:line-1"],
    );
    named["ownerName"] = "Dana".into();
    let mut unsaid = add(
        "action",
        "Order seed packets for spring",
        &["transcript:line-2"],
    );
    unsaid["ownerName"] = "Sam".into();
    let mut speaker = add("action", "Draft the volunteer rota", &["transcript:line-3"]);
    speaker["ownerSpeakerOf"] = "transcript:line-3".into();
    let mut outside = add(
        "action",
        "Water the seedlings daily",
        &["transcript:line-4"],
    );
    outside["ownerSpeakerOf"] = "transcript:line-77".into();
    applied(&mut list, &ls, &[named, unsaid, speaker, outside]);
    let owners: Vec<Option<Owner>> = list.items().iter().map(|item| item.owner.clone()).collect();
    assert_eq!(
        owners,
        [
            Some(Owner::Named("Dana".into())),
            None,
            Some(Owner::SpeakerOf {
                line: "transcript:line-3".into(),
                speaker: LineSpeaker::Remote(Some(0))
            }),
            None,
        ]
    );
}

#[test]
fn three_skipped_minutes_stop_the_list_and_skipped_lines_go_again() {
    let mut list = LiveList::new(0).all_sections();
    let ls = lines(5, 0);
    let first = list.prepare(&ls, 60_000, None, false).unwrap();
    list.sent(60_000);
    list.fail(Failure::Skip);
    assert_eq!(list.status(), Status::Skipped);
    // The lines of the skipped minute are in the next request.
    let more = lines(9, 0);
    let second = list.prepare(&more, 120_000, None, false).unwrap();
    assert_eq!(second.event_ids.first(), first.event_ids.first());
    assert_eq!(
        list.apply(&second, "not json", 120_000, &more),
        Err(Failure::Skip)
    );
    list.fail(Failure::Cancelled);
    assert_eq!(list.status(), Status::Skipped);
    list.fail(Failure::Skip);
    assert_eq!(list.status(), Status::Stopped);
    assert_eq!(list.stop_reason(), Some(StopReason::ThreeFailures));
    assert!(!list.due(10_000_000));
    // Cues off and on again starts it afresh.
    list.restart(200_000);
    assert_eq!(list.status(), Status::Waiting);
    assert!(list.due(260_000));
}

#[test]
fn a_refused_key_or_a_limit_stops_at_once_and_a_good_reply_resets_the_count() {
    use crate::cue_evaluator::Failure as F;
    for (failure, reason) in [
        (F::SignIn, StopReason::KeyRejected),
        (F::Credentials, StopReason::KeyUnavailable),
        (F::UsageLimit, StopReason::RateLimited),
        (F::Billing, StopReason::Billing),
        (F::ModelUnavailable, StopReason::ModelUnavailable),
        (F::OtherModel, StopReason::OtherModel),
    ] {
        let mut list = LiveList::new(0).all_sections();
        list.fail(Failure::of(failure));
        assert_eq!(list.stop_reason(), Some(reason));
    }
    for failure in [
        F::Expired,
        F::Unreachable,
        F::InvalidDecision,
        F::WorkerUnavailable,
    ] {
        assert_eq!(Failure::of(failure), Failure::Skip);
    }
    let mut list = LiveList::new(0).all_sections();
    let ls = lines(3, 0);
    list.fail(Failure::Skip);
    list.fail(Failure::Skip);
    applied(&mut list, &ls, &[]);
    list.fail(Failure::Skip);
    list.fail(Failure::Skip);
    assert_eq!(list.status(), Status::Skipped);
}

#[test]
fn an_oversized_reply_skips_the_minute() {
    let mut list = LiveList::new(0).all_sections();
    let ls = lines(3, 0);
    let prepared = list.prepare(&ls, 60_000, None, false).unwrap();
    let big = format!("{{\"ops\":[],\"pad\":\"{}\"}}", "x".repeat(MAX_REPLY_BYTES));
    assert_eq!(list.apply(&prepared, &big, 60_000, &ls), Err(Failure::Skip));
    assert!(list.items().is_empty());
}

#[test]
fn the_dock_counts_changes_since_its_peek_was_last_open() {
    let mut list = LiveList::new(0).all_sections();
    let ls = lines(4, 0);
    applied(
        &mut list,
        &ls,
        &[
            add(
                "decision",
                "Pilot the rota with two plots",
                &["transcript:line-1"],
            ),
            add("topic", "Compost rota", &["transcript:line-2"]),
        ],
    );
    assert_eq!(list.unseen(), 2);
    list.mark_seen();
    assert_eq!(list.unseen(), 0);
}

#[test]
fn says_name_matches_whole_words_only() {
    assert!(says_name("Dana, can you take it?", "dana"));
    assert!(!says_name("Danalyn will take it", "Dana"));
    assert!(says_name("over to Zoë now", "Zoë"));
    assert!(overlap("Book the venue", "Book the venue today") >= DUPLICATE_SHARE);
    assert!(overlap("Book the venue", "Order the seeds") < DUPLICATE_SHARE);
}

#[test]
fn default_shipped_flags_keep_only_topics_and_drop_all_held_section_operations() {
    const {
        assert!(TOPICS_ON);
        assert!(!DECISIONS_ON);
        assert!(!ACTIONS_ON);
        assert!(!OPEN_QUESTIONS_ON);
        assert!(!QUESTION_ANSWERS_ON);
    }

    let mut list = LiveList::new(0);
    assert_eq!(list.sections(), vec![Section::Topic]);

    // A reply containing only held sections emits nothing and leaves unseen at 0.
    let first_lines = lines(4, 0);
    let report = applied(
        &mut list,
        &first_lines,
        &[
            add(
                "decision",
                "Fictional held decision",
                &["transcript:line-1"],
            ),
            add("action", "Fictional held action", &["transcript:line-2"]),
            add(
                "question",
                "Fictional held question?",
                &["transcript:line-3"],
            ),
        ],
    );
    assert_eq!(
        report,
        Applied {
            applied: 0,
            dropped: 3
        }
    );
    assert!(list.items().is_empty());
    assert_eq!(list.unseen(), 0);

    // A mixed reply keeps only the topic; held sections are dropped and never sent back.
    let more_lines = lines(8, 0);
    let prepared = list.prepare(&more_lines, 120_000, None, false).unwrap();
    list.sent(120_000);
    let mut answer = op("answer");
    answer["id"] = "L1".into();
    answer["sourceIds"] = json!(["transcript:line-5"]);
    let mut retire = op("retire");
    retire["id"] = "L1".into();
    retire["reason"] = "done".into();
    retire["sourceIds"] = json!(["transcript:line-6"]);
    let report = list
        .apply(
            &prepared,
            &reply(&[
                add("decision", "Another held decision", &["transcript:line-5"]),
                add("action", "Another held action", &["transcript:line-6"]),
                add("question", "Another held question?", &["transcript:line-7"]),
                add(
                    "topic",
                    "Fictional orchard irrigation",
                    &["transcript:line-8"],
                ),
                answer,
                retire,
            ]),
            120_000,
            &more_lines,
        )
        .unwrap();
    assert_eq!(
        report,
        Applied {
            applied: 1,
            dropped: 5
        }
    );
    assert_eq!(list.items().len(), 1);
    assert_eq!(list.items()[0].section, Section::Topic);
    assert_eq!(list.items()[0].text, "Fictional orchard irrigation");
    assert_eq!(list.unseen(), 1);

    // Subsequent prepare sends only the topic in `list`, never held sections.
    let next_lines = lines(10, 0);
    let next_prepared = list.prepare(&next_lines, 180_000, None, false).unwrap();
    let sent = input(&next_prepared);
    let sent_items = sent["list"].as_array().unwrap();
    assert_eq!(sent_items.len(), 1);
    assert_eq!(sent_items[0]["section"], "topic");
    assert_eq!(sent_items[0]["text"], "Fictional orchard irrigation");
}
