//! The lab's whole-utterance and owner-or-date flags: fictional lines only.
//! These pin how lines are written and that citations, freshness and the
//! request stay as they were; they say nothing about whether a model cues
//! better with them.
use super::*;

fn flagged(processor: ProcessorConfiguration) -> Harness {
    let mut h = Harness::unapproved(processor, Duration::from_secs(5));
    let review = h
        .engine
        .review_processing(ConversationScope::NewSpeechOnly, &[])
        .unwrap();
    h.engine.approve_processing(review).unwrap();
    h
}

fn joined() -> Harness {
    flagged(fictional_processor().with_utterances())
}

/// Three lines from one speaker, the first two unfinished, then another
/// speaker's line, all fresh.
fn seed(h: &mut Harness) {
    let line = |id: &str, at_ms: u64, speaker: &str, speaker_id, text: &str| Segment {
        end_ms: None,
        id: id.into(),
        at_ms,
        speaker: speaker.into(),
        speaker_id,
        text: text.into(),
    };
    h.engine.state.transcript = vec![
        line(
            "a",
            1_000,
            "Them",
            Some(1),
            "so for the fictional Atlas launch we",
        ),
        line(
            "b",
            3_500,
            "Them",
            Some(1),
            "still need someone to draft the",
        ),
        line(
            "c",
            6_000,
            "Them",
            Some(1),
            "release checklist by Thursday.",
        ),
        line("d", 7_000, "Them", Some(2), "I can look at it"),
    ];
    h.engine.state.elapsed_ms = 8_000;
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
fn flags_are_off_unless_the_reviewed_processor_opts_in() {
    let processor = fictional_processor();
    assert!(!processor.utterances && !processor.owner_date_rule);
    // The app opts in to whole utterances by default; the owner-or-date
    // wording stays a lab flag.
    assert!(crate::llm_provider::Preferences::default().cue_utterances);
    assert!(!crate::llm_provider::Preferences::default().cue_owner_date_rule);
    // A flag is part of the reviewed configuration: a review of one cannot
    // approve the other.
    assert_ne!(processor.clone().with_utterances(), processor);
    assert_ne!(processor.clone().with_owner_date_rule(), processor);
}

#[test]
fn whole_utterances_join_one_speakers_split_sentence_and_keep_every_line_a_source() {
    let mut off = Harness::new();
    seed(&mut off);
    let mut on = joined();
    seed(&mut on);
    let plain = off.engine.evaluation_request().unwrap().unwrap();
    let request = on.engine.evaluation_request().unwrap().unwrap();
    // The same lines, each its own source with its own id and time.
    assert_eq!(request.sources(), plain.sources());
    assert_eq!(request.sources().len(), 4);
    assert_eq!(
        input(&on),
        concat!(
            r#"{"events":[{"ids":["transcript:a","transcript:b","transcript:c"],"speaker":"Speaker","#,
            r#""text":"so for the fictional Atlas launch we still need someone to draft the release checklist by Thursday."},"#,
            r#"{"id":"transcript:d","speaker":"Speaker","text":"I can look at it"}],"existingCue":null,"utterances":true}"#
        )
    );
    // Off: today's request, byte for byte.
    assert_eq!(
        input(&off),
        concat!(
            r#"{"events":[{"id":"transcript:a","speaker":"Speaker","text":"so for the fictional Atlas launch we"},"#,
            r#"{"id":"transcript:b","speaker":"Speaker","text":"still need someone to draft the"},"#,
            r#"{"id":"transcript:c","speaker":"Speaker","text":"release checklist by Thursday."},"#,
            r#"{"id":"transcript:d","speaker":"Speaker","text":"I can look at it"}],"existingCue":null}"#
        )
    );
}

#[test]
fn another_speakers_line_between_them_ends_the_utterance() {
    let mut h = joined();
    seed(&mut h);
    // A line from someone else between b and c ends the utterance at b;
    // c starts its own, even though its speaker matches. (Lines that are
    // not next to each other in the transcript never join: the shared
    // fixture pins that case.)
    h.engine.state.transcript.insert(
        2,
        Segment {
            end_ms: None,
            id: "x".into(),
            at_ms: 3_600,
            speaker: "You".into(),
            speaker_id: None,
            text: "Mm.".into(),
        },
    );
    let request = h.engine.evaluation_request().unwrap().unwrap();
    assert_eq!(request.sources().len(), 5);
    let value: serde_json::Value = serde_json::from_str(&input(&h)).unwrap();
    let events = value["events"].as_array().unwrap();
    assert_eq!(events.len(), 4);
    assert_eq!(
        events[0]["ids"],
        serde_json::json!(["transcript:a", "transcript:b"])
    );
    assert_eq!(events[1]["id"], "transcript:x");
    assert_eq!(events[2]["id"], "transcript:c");
}

#[test]
fn a_cue_citing_a_joined_utterance_shows_with_its_lines_and_the_freshness_gate_still_applies() {
    let mut h = joined();
    h.line("so who is going to draft the");
    let first = h.request();
    h.line("fictional release checklist");
    h.line("before the Thursday review?");
    // The first request went before the rest arrived; the next carries all
    // three lines as one utterance.
    assert_eq!(first.sources().len(), 1);
    h.reply("quiet", None, &["transcript:line-1"]);
    let next = next_scheduled_request(&mut h);
    let wire: serde_json::Value = serde_json::from_str(&next.prompt_input().unwrap()).unwrap();
    let ids = serde_json::json!([
        "transcript:line-1",
        "transcript:line-2",
        "transcript:line-3"
    ]);
    assert_eq!(wire["events"][0]["ids"], ids);
    assert_eq!(wire["utterances"], true);
    h.reply(
        "show",
        Some("Who drafts the checklist?"),
        &[
            "transcript:line-1",
            "transcript:line-2",
            "transcript:line-3",
        ],
    );
    let cue = h.engine.state.cue.as_ref().expect("the cue shows");
    assert_eq!(cue.sources.len(), 3);
    assert_eq!(cue.source_id, "transcript:line-1");

    // The same utterance once every line is past the fresh window: dropped
    // as stale, exactly as a plain line would be.
    let mut h = joined();
    h.line("so who is going to draft the");
    let _ = h.request();
    h.line("fictional release checklist");
    h.reply("quiet", None, &["transcript:line-1"]);
    let _ = next_scheduled_request(&mut h);
    h.engine.advance(CUE_MS);
    h.reply(
        "show",
        Some("Who drafts the checklist?"),
        &["transcript:line-1", "transcript:line-2"],
    );
    assert!(h.engine.state.cue.is_none());
}

#[test]
fn the_owner_or_date_flag_adds_only_its_field() {
    let mut off = Harness::new();
    seed(&mut off);
    let mut on = flagged(fictional_processor().with_owner_date_rule());
    seed(&mut on);
    let plain = input(&off);
    assert_eq!(
        input(&on),
        format!("{},\"ownerDateRule\":true}}", &plain[..plain.len() - 1])
    );
    // Both flags together: each adds its own part, nothing else.
    let mut both = flagged(
        fictional_processor()
            .with_utterances()
            .with_owner_date_rule(),
    );
    seed(&mut both);
    let mut j = joined();
    seed(&mut j);
    let joined_only = input(&j);
    assert_eq!(
        input(&both),
        format!(
            "{},\"ownerDateRule\":true}}",
            &joined_only[..joined_only.len() - 1]
        )
    );
}

#[test]
fn utterance_groups_must_cover_every_source_and_stay_within_four_lines() {
    let mut h = Harness::new();
    seed(&mut h);
    let request = h.engine.evaluation_request().unwrap().unwrap();
    assert!(request.clone().with_utterances(vec![4]).is_ok());
    assert!(request.clone().with_utterances(vec![3, 1]).is_ok());
    assert!(request.clone().with_utterances(vec![3]).is_err());
    assert!(request.clone().with_utterances(vec![3, 2]).is_err());
    assert!(request.clone().with_utterances(vec![0, 4]).is_err());
    let mut h = Harness::new();
    seed(&mut h);
    h.engine.state.transcript.push(Segment {
        end_ms: None,
        id: "e".into(),
        at_ms: 7_500,
        speaker: "Them".into(),
        speaker_id: Some(2),
        text: "and".into(),
    });
    let five = h.engine.evaluation_request().unwrap().unwrap();
    assert_eq!(five.sources().len(), 5);
    assert!(five.with_utterances(vec![5]).is_err());
}
