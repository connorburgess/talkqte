//! "Asked you" and "Mentioned you" on the shapes streamed transcription
//! produces, through the engine: one stream or two, fragments, echoes. All
//! names and lines are fictional.
use super::*;

const NAME: &str = "Mara";

/// A live session for `NAME`, microphone only (every line labelled
/// "Speaker") or with an application as well (microphone lines are "You").
fn start(both: bool, mentions: bool) -> (Engine, u64) {
    let mut e = Engine::live();
    e.start().unwrap();
    if both {
        e.set_sources(SessionSources::both(("Fictional Call", "fictional-call")));
    }
    e.set_user_name(Some(NAME.into())).unwrap();
    e.set_mention_cues(mentions);
    let session = e.session();
    if both {
        e.application_attached(session);
    }
    (e, session)
}

/// A line said at `at_ms`, reaching the engine a second later.
fn say(
    e: &mut Engine,
    session: u64,
    origin: LineOrigin,
    id: &str,
    at_ms: u64,
    text: &str,
) -> Result<(), String> {
    let now = e.state.elapsed_ms;
    e.advance((at_ms + 1_000).saturating_sub(now));
    e.ingest_from(
        session,
        origin,
        Segment {
            end_ms: None,
            id: id.into(),
            at_ms,
            speaker: "Speaker".into(),
            speaker_id: None,
            text: text.into(),
        },
    )
}

fn kind(e: &Engine) -> Option<&str> {
    e.state.cue.as_ref().map(|cue| cue.kind.as_str())
}

/// Plays `lines` (one second apart, one speaker) on the microphone alone.
fn spoken(lines: &[&str], mentions: bool) -> Engine {
    let (mut e, session) = start(false, mentions);
    for (n, line) in lines.iter().enumerate() {
        say(
            &mut e,
            session,
            LineOrigin::Microphone,
            &format!("s{n}"),
            10_000 + n as u64 * 1_500,
            line,
        )
        .unwrap();
    }
    e
}

#[test]
fn questions_and_requests_as_transcribed_are_asked_of_the_listener() {
    for lines in [
        &["Mara can you send that over"][..],
        &["mara can you send that over"],
        &["Marra can you send that over"],
        &["Mahra, how many came to the party?"],
        &["what do you think Mara"],
        &["any thoughts Mara"],
        &["the supplier moved the date Mara can you confirm it"],
        &["Mara I need the numbers by Friday"],
        &["Mara please send the deck after this"],
        &["Hey Mara what's the status on the venue"],
        // The name and its question in separate fragments.
        &["so Mara", "can you send that over"],
        &["Mara", "do you have the latest numbers"],
        &["Thanks Mara.", "Could you share the deck?"],
        &["Mara can you", "send the numbers over"],
    ] {
        for mentions in [false, true] {
            let e = spoken(lines, mentions);
            assert_eq!(kind(&e), Some(ASKED), "{lines:?}");
        }
    }
    // Read across both fragments, and quoted whole.
    let e = spoken(&["so Mara", "can you send that over"], true);
    assert_eq!(
        e.state.cue.as_ref().unwrap().question,
        "so Mara can you send that over"
    );
}

#[test]
fn mentions_others_and_lookalikes_are_not_asked() {
    for line in [
        "Mara did that last week",
        "Alex can you send that to Mara",
        "Did you ask Mara about the venue",
        "Mara from finance can you send the invoice",
        "the other Mara can you check the van",
        "Marathon training starts Monday, can you join?",
        "Tamara can you send that over",
        "Idris, do you know whether the urn still works?",
    ] {
        let e = spoken(&[line], false);
        assert_ne!(kind(&e), Some(ASKED), "{line}");
    }
    // Too far apart to be one question, or from two speakers.
    let (mut e, session) = start(false, false);
    say(
        &mut e,
        session,
        LineOrigin::Microphone,
        "s1",
        10_000,
        "Mara",
    )
    .unwrap();
    say(
        &mut e,
        session,
        LineOrigin::Microphone,
        "s2",
        17_000,
        "can you send that over",
    )
    .unwrap();
    assert_ne!(kind(&e), Some(ASKED));
}

#[test]
fn with_two_sources_only_the_application_line_counts() {
    // The microphone hears the call through the speakers before the
    // application line arrives: the "You" copy raises nothing, and the
    // remote speaker's line raises the cue once.
    let (mut e, session) = start(true, true);
    say(
        &mut e,
        session,
        LineOrigin::Microphone,
        "m1",
        10_000,
        "Mara can you send that over",
    )
    .unwrap();
    assert_eq!(kind(&e), None, "the listener's own or echoed line");
    say(
        &mut e,
        session,
        LineOrigin::Application,
        "a1",
        10_000,
        "Mara can you send that over",
    )
    .unwrap();
    assert_eq!(kind(&e), Some(ASKED));
    let id = e.state.cue.as_ref().unwrap().id.clone();
    // The other order: the application line first, its echo dropped.
    let late_echo = say(
        &mut e,
        session,
        LineOrigin::Microphone,
        "m2",
        10_000,
        "Mara can you send that over",
    );
    assert!(late_echo.is_err() || kind(&e) == Some(ASKED));
    assert_eq!(e.state.cue.as_ref().unwrap().id, id, "shown once");
    // A plain mention on the microphone alone raises nothing either.
    let (mut e, session) = start(true, true);
    say(
        &mut e,
        session,
        LineOrigin::Microphone,
        "m1",
        10_000,
        "Mara has the keys to the hall",
    )
    .unwrap();
    assert_eq!(kind(&e), None);
}

#[test]
fn a_statement_to_the_listener_by_name_raises_mentioned_you_once() {
    // The owner's shape, in fictional words: a remote speaker tells the
    // listener by name how something they are waiting for stands, then
    // makes a soft commitment with no firm date. The microphone heard both
    // lines through the speakers too.
    let (mut e, session) = start(true, true);
    let first = "Mara, I am trying to get the figures; the supplier is busy with other work.";
    let second = "I will call them today and see what they can do, maybe tomorrow.";
    say(&mut e, session, LineOrigin::Microphone, "m1", 10_000, first).unwrap();
    assert_eq!(kind(&e), None);
    say(
        &mut e,
        session,
        LineOrigin::Application,
        "a1",
        10_000,
        first,
    )
    .unwrap();
    let cue = e.state.cue.clone().expect("mentioned");
    assert_eq!(cue.kind, MENTIONED);
    assert_eq!(cue.question, first);
    assert_eq!(cue.total_ms, MENTION_MS);
    let _ = say(
        &mut e,
        session,
        LineOrigin::Microphone,
        "m2",
        14_000,
        second,
    );
    let _ = say(
        &mut e,
        session,
        LineOrigin::Application,
        "a2",
        14_000,
        second,
    );
    // One cue for the moment: the commitment line does not raise another.
    assert_eq!(e.state.cue.as_ref().unwrap().id, cue.id);
    // Off by default: an engine not turned on raises nothing for it.
    let (mut off, session) = start(true, false);
    say(
        &mut off,
        session,
        LineOrigin::Application,
        "a1",
        10_000,
        first,
    )
    .unwrap();
    assert_eq!(kind(&off), None);
}

#[test]
fn mentioned_you_is_short_rate_limited_and_leaves_no_pause() {
    let (mut e, session) = start(false, true);
    let cooldown = e.cooldown_until;
    say(
        &mut e,
        session,
        LineOrigin::Microphone,
        "s1",
        10_000,
        "Mara, the posters are in the hall.",
    )
    .unwrap();
    assert_eq!(kind(&e), Some(MENTIONED));
    // Gone after ten seconds, with no pause left behind.
    e.advance(MENTION_MS);
    assert_eq!(kind(&e), None);
    assert_eq!(e.cooldown_until, cooldown);
    // A second mention within three minutes raises nothing.
    say(
        &mut e,
        session,
        LineOrigin::Microphone,
        "s2",
        60_000,
        "Mara, I printed more posters.",
    )
    .unwrap();
    assert_eq!(kind(&e), None);
    // After three minutes it may again.
    say(
        &mut e,
        session,
        LineOrigin::Microphone,
        "s3",
        200_000,
        "Mara I have the keys to the hall.",
    )
    .unwrap();
    assert_eq!(kind(&e), Some(MENTIONED));
    // Dismissing it leaves no pause either.
    let id = e.state.cue.as_ref().unwrap().id.clone();
    let before = e.cooldown_until;
    e.respond(&id, Response::Dismiss).unwrap();
    assert_eq!(e.cooldown_until, before);
    // A name inside another word, and another Mara, are not mentions.
    for line in ["Marathon training is fun.", "The other Mara has the keys."] {
        let e = spoken(&[line], true);
        assert_eq!(kind(&e), None, "{line}");
    }
}

#[test]
fn a_question_replaces_an_unread_mention_of_the_listener() {
    let e = spoken(
        &[
            "Mara, the posters are in the hall.",
            "Mara can you print more",
        ],
        true,
    );
    assert_eq!(kind(&e), Some(ASKED));
}

#[test]
fn a_respelled_name_counts_but_a_different_name_does_not() {
    // A transcriber's respelling of the listener (Maddy for Maddie) counts;
    // before 1 December 2026 it did not.
    let (mut e, session) = start(false, false);
    e.set_user_name(Some("Maddie".into())).unwrap();
    say(
        &mut e,
        session,
        LineOrigin::Microphone,
        "s1",
        10_000,
        "Maddy, how many came to the party?",
    )
    .unwrap();
    assert_eq!(kind(&e), Some(ASKED));
    let (mut e, session) = start(false, false);
    e.set_user_name(Some("Maddie".into())).unwrap();
    say(
        &mut e,
        session,
        LineOrigin::Microphone,
        "s1",
        10_000,
        "Maddox, how many came to the party?",
    )
    .unwrap();
    assert_ne!(kind(&e), Some(ASKED));
}

#[test]
fn a_question_already_asked_in_one_fragment_is_not_asked_again_from_the_next() {
    // The question was read when its line arrived (a held cue kept it off
    // the screen); an unrelated next line from the same speaker does not
    // raise it again.
    let (mut e, session) = start(false, false);
    say(
        &mut e,
        session,
        LineOrigin::Microphone,
        "s1",
        10_000,
        "Mara can you check the van",
    )
    .unwrap();
    let asked = e.state.cue.clone().expect("asked");
    e.inspect_cue(&asked.id).unwrap();
    e.respond(&asked.id, Response::Dismiss).unwrap();
    say(
        &mut e,
        session,
        LineOrigin::Microphone,
        "s2",
        11_500,
        "Prices go on the sign.",
    )
    .unwrap();
    assert_ne!(kind(&e), Some(ASKED));
}

// ---------------------------------------------------------------------------
// After blind judging on real transcripts (December 2026): fewer, better
// cards. All lines fictional.
// ---------------------------------------------------------------------------

#[test]
fn greetings_presence_checks_and_imagined_speech_are_not_asked() {
    for line in [
        "Hi Mara, how are you?",
        "Hey Mara how's it going",
        "Mara, are you there?",
        "Mara are you on",
        "Mara can you hear us",
        "Good morning Mara",
        "Is Mara here yet?",
        "For example Mara, can you send the deck?",
        "He wrote \"Mara, can you send the deck?\" in the chat.",
        "If Mara wanted to, could she send the deck?",
    ] {
        for mentions in [false, true] {
            let e = spoken(&[line], mentions);
            assert_ne!(kind(&e), Some(ASKED), "{line}");
            assert_ne!(kind(&e), Some(MENTIONED), "{line}");
        }
    }
    // A real question after the greeting still counts.
    let e = spoken(&["Hi Mara, can you send the deck before noon?"], false);
    assert_eq!(kind(&e), Some(ASKED));
}

#[test]
fn a_question_to_the_listener_and_one_other_person_is_asked() {
    for line in [
        "Mara and Dana, can you check the van?",
        "Dana and Mara can you check the van",
    ] {
        let e = spoken(&[line], false);
        assert_eq!(kind(&e), Some(ASKED), "{line}");
    }
    // Two people named in a statement, then a question to no one, is not.
    let e = spoken(
        &["Mara and Dana were both at the site visit. Can you tell us how it went?"],
        false,
    );
    assert_ne!(kind(&e), Some(ASKED));
}

#[test]
fn a_mention_never_keeps_a_question_off_the_screen() {
    // An opened mention card gives way to a question.
    let (mut e, session) = start(false, true);
    say(
        &mut e,
        session,
        LineOrigin::Microphone,
        "s1",
        10_000,
        "Mara, the posters are in the hall.",
    )
    .unwrap();
    let mention = e.state.cue.clone().expect("mentioned");
    e.inspect_cue(&mention.id).unwrap();
    say(
        &mut e,
        session,
        LineOrigin::Microphone,
        "s2",
        12_000,
        "Mara can you print more",
    )
    .unwrap();
    assert_eq!(kind(&e), Some(ASKED));
    // Nor does the mention limit: a question a minute after a mention shows.
    let (mut e, session) = start(false, true);
    say(
        &mut e,
        session,
        LineOrigin::Microphone,
        "s1",
        10_000,
        "Mara, the posters are in the hall.",
    )
    .unwrap();
    e.advance(MENTION_MS);
    say(
        &mut e,
        session,
        LineOrigin::Microphone,
        "s2",
        70_000,
        "Mara can you print more",
    )
    .unwrap();
    assert_eq!(kind(&e), Some(ASKED));
}

#[test]
fn no_card_while_the_listener_is_talking_and_their_answer_clears_one() {
    // The listener was speaking just before the question: no card.
    let (mut e, session) = start(true, true);
    say(
        &mut e,
        session,
        LineOrigin::Microphone,
        "m1",
        10_000,
        "Yes that sounds fine to me.",
    )
    .unwrap();
    say(
        &mut e,
        session,
        LineOrigin::Application,
        "a1",
        11_000,
        "Mara can you send the deck",
    )
    .unwrap();
    assert_eq!(kind(&e), None);
    // Nor a mention.
    say(
        &mut e,
        session,
        LineOrigin::Microphone,
        "m2",
        20_000,
        "Sounds fine to me as well.",
    )
    .unwrap();
    say(
        &mut e,
        session,
        LineOrigin::Application,
        "a2",
        21_000,
        "Mara, the projector is booked.",
    )
    .unwrap();
    assert_eq!(kind(&e), None);
    // Asked while quiet: the card shows, and their answer clears it once
    // the cue engine sees their line.
    let (mut e, session) = start(true, false);
    say(
        &mut e,
        session,
        LineOrigin::Application,
        "a1",
        10_000,
        "Mara can you send the deck",
    )
    .unwrap();
    assert_eq!(kind(&e), Some(ASKED));
    say(
        &mut e,
        session,
        LineOrigin::Microphone,
        "m1",
        12_000,
        "Yes, I will send it after this.",
    )
    .unwrap();
    assert_eq!(
        kind(&e),
        Some(ASKED),
        "still on screen while the line is held"
    );
    e.advance(ECHO_HOLD_MS + 100);
    assert_eq!(kind(&e), None, "answered");
}

#[test]
fn mentioned_you_is_only_for_a_statement_put_to_the_listener() {
    for line in [
        "Mara, the supplier is busy with other work.",
        "Mara I am still chasing the figures",
        "I'll send you the deck later Mara",
    ] {
        let e = spoken(&[line], true);
        assert_eq!(kind(&e), Some(MENTIONED), "{line}");
    }
    for line in [
        "Mara did that last week",
        "As Mara said, the hall is booked from ten",
        "Thanks to Mara the posters are done",
        "Great job Mara",
        "Mara, great work on the deck",
        "Thank you Mara.",
        "Say Mara books the hall, then what?",
        "The slides are Mara's",
    ] {
        let e = spoken(&[line], true);
        assert_ne!(kind(&e), Some(MENTIONED), "{line}");
    }
}

/// The call's line `id`, said from `at_ms` to `end_ms`, reaching the engine
/// at `arrives_ms`.
fn call_line(
    e: &mut Engine,
    session: u64,
    id: &str,
    (at_ms, end_ms, arrives_ms): (u64, u64, u64),
    text: &str,
) {
    let now = e.state.elapsed_ms;
    e.advance(arrives_ms.saturating_sub(now));
    e.ingest_from(
        session,
        LineOrigin::Application,
        Segment {
            end_ms: Some(end_ms),
            id: id.into(),
            at_ms,
            speaker: "Speaker".into(),
            speaker_id: None,
            text: text.into(),
        },
    )
    .unwrap();
}

#[test]
fn an_answer_already_under_way_keeps_the_card_off() {
    // The question ends at 12.0 s and its final line arrives at 13.5 s; the
    // listener's microphone began a turn at 12.4 s and is still forming.
    let (mut e, session) = start(true, false);
    e.advance(12_400);
    assert!(!e.forming_from(
        session,
        LineOrigin::Microphone,
        Some((12_400, "Yes I can".into(), None))
    ));
    call_line(
        &mut e,
        session,
        "a1",
        (10_000, 12_000, 13_500),
        "Mara can you send the deck",
    );
    assert_eq!(kind(&e), None, "answer under way");

    // A microphone turn that began before the question ended is more likely
    // its echo: the card shows.
    let (mut e, session) = start(true, false);
    e.advance(11_000);
    e.forming_from(
        session,
        LineOrigin::Microphone,
        Some((10_200, "Mara can you".into(), None)),
    );
    call_line(
        &mut e,
        session,
        "a1",
        (10_000, 12_000, 12_500),
        "Mara can you send the deck",
    );
    assert_eq!(kind(&e), Some(ASKED));

    // One that the call is forming a turn beside is too.
    let (mut e, session) = start(true, false);
    e.advance(12_400);
    e.forming_from(
        session,
        LineOrigin::Application,
        Some((12_300, "And another thing".into(), None)),
    );
    e.forming_from(
        session,
        LineOrigin::Microphone,
        Some((12_400, "And another thing here".into(), None)),
    );
    call_line(
        &mut e,
        session,
        "a1",
        (10_000, 12_000, 13_500),
        "Mara can you send the deck",
    );
    assert_eq!(kind(&e), Some(ASKED));

    // A stale microphone turn (no update for over two seconds) does not count.
    let (mut e, session) = start(true, false);
    e.advance(12_400);
    e.forming_from(
        session,
        LineOrigin::Microphone,
        Some((12_400, "Yes".into(), None)),
    );
    call_line(
        &mut e,
        session,
        "a1",
        (10_000, 12_000, 15_000),
        "Mara can you send the deck",
    );
    assert_eq!(kind(&e), Some(ASKED));
}

// ---------------------------------------------------------------------------
// Shapes from the blind-judged re-count (December 2026). Every line is
// invented; only the shape of the judged moment is kept.
// ---------------------------------------------------------------------------

const A1: &str = "Um, Mara, it would be great if you asked Dana for a quote to get the van in before she leaves. I know we can do that. Yeah. Um,";
const A2: &str = "Mara, you can share your list of suppliers here. We'll sort the stall plan after, but also as a backup for the fair.";
const A3: &str =
    "… then I'd like you to check the hall with me. Anyway, Mara, you you brought the keys.";
const A4: &str = "You know, Mara, that kind of stall we saw at the fair, just that we're, you know, keeping the budget on the posters, don't you think she wants the bigger banner, is that a";
const A5: &str = "Oh, yeah. So, sort the tables. I had this plan for the hall. So, Mara, what we'll want to do is the posters.";
const A6: &str = "Yeah. I think this is ready, we could start at ten, but I'm passing it to Mara and Dana, you could take this banner. How far along are we on the posters?";

#[test]
fn tasks_put_to_the_listener_in_the_judged_shapes_are_asked() {
    // A1 indirect request, A2 "you can", A3 a request to "you" earlier in a
    // line that then turns to the listener by name, A4 "you know" before the
    // name and a "don't you" later, A5 "what we'll want to do", A6 the
    // listener and another person named mid-sentence, then "you could".
    for line in [A1, A2, A3, A4, A5, A6] {
        let e = spoken(&[line], false);
        assert_eq!(kind(&e), Some(ASKED), "{line}");
    }
}

#[test]
fn a_backchannel_just_before_is_not_the_listener_talking() {
    // A2's moment: the listener said "yeah" 0.3 s before the question.
    let (mut e, session) = start(true, false);
    say(
        &mut e,
        session,
        LineOrigin::Microphone,
        "m1",
        9_700,
        "Yeah.",
    )
    .unwrap();
    say(&mut e, session, LineOrigin::Application, "a1", 10_000, A2).unwrap();
    assert_eq!(kind(&e), Some(ASKED));
    // A real turn just before still holds the card back.
    let (mut e, session) = start(true, false);
    say(
        &mut e,
        session,
        LineOrigin::Microphone,
        "m1",
        9_700,
        "Yes I can look at that later.",
    )
    .unwrap();
    say(&mut e, session, LineOrigin::Application, "a1", 10_000, A2).unwrap();
    assert_eq!(kind(&e), None);
    // A one-word turn in progress is not an answer under way either.
    let (mut e, session) = start(true, false);
    e.advance(12_400);
    e.forming_from(
        session,
        LineOrigin::Microphone,
        Some((12_400, "Yeah".into(), None)),
    );
    call_line(
        &mut e,
        session,
        "a1",
        (10_000, 12_000, 13_500),
        "Mara can you send the deck",
    );
    assert_eq!(kind(&e), Some(ASKED));
}

#[test]
fn thanks_or_a_bare_question_word_beside_the_name_is_not_asked() {
    for line in [
        "Yeah. Yeah, okay, cool. Thanks again for what, Mara? Yes.",
        "Well, yeah. I don't know. I saw the bill and I'm like, 'what the …?' Dana, what now, Mara?",
    ] {
        let e = spoken(&[line], false);
        assert_ne!(kind(&e), Some(ASKED), "{line}");
    }
}

#[test]
fn shapes_left_to_other_rules_stay_quiet() {
    // A7 and A8 put a task to someone else with the listener as its object;
    // A9 names the listener between commas mid-sentence, the same shape as
    // an appositive ("the new lead, Mara, who starts Monday"). Not covered.
    for line in [
        "So, about that, Dana. I tried it for a week. So, follow up with Mara to get it set up on the projector.",
        "I need a plan so that we can get this Mara to have our banner on Saturday's stall.",
        "But that's the part I think the printer would be the one place Dana needs to check, Mara, to make sure it's sorted at the hall,",
    ] {
        let e = spoken(&[line], false);
        assert_ne!(kind(&e), Some(ASKED), "{line}");
    }
}

#[test]
fn u3_u4_punctuationless_case_positions_and_other_addressee_rules() {
    let spoken_for = |user: &str, lines: &[&str]| {
        let (mut e, session) = start(false, false);
        e.set_user_name(Some(user.into())).unwrap();
        for (n, line) in lines.iter().enumerate() {
            say(
                &mut e,
                session,
                LineOrigin::Microphone,
                &format!("u{n}"),
                10_000 + n as u64 * 1_500,
                line,
            )
            .unwrap();
        }
        e
    };

    // Punctuationless streamed transcripts: start, middle, end, case differences, and split fragments.
    for lines in [
        &["Ada can you check the northwind schedule"][..],
        &["ada can you check the northwind schedule"],
        &["ADA can you check the northwind schedule"],
        &["the northwind timeline moved Ada can you confirm it"],
        &["what do you think Ada"],
        &["any thoughts Ada"],
        &["so Ada", "can you check the northwind schedule"],
        &["Ada.", "Send me the northwind deck."],
    ] {
        let e = spoken_for("Ada Park", lines);
        assert_eq!(kind(&e), Some(ASKED), "{lines:?}");
    }

    // Questions clearly addressed to another participant by name stay quiet.
    for line in [
        "Samira, can you remind Ada?",
        "Hey Samira, did you contact Ada?",
        "Samira, can you take the first draft?",
        "Ada Chen can you send the northwind deck",
    ] {
        let e = spoken_for("Ada Park", &[line]);
        assert_eq!(kind(&e), None, "{line}");
    }
}

#[test]
fn asked_you_stays_for_45_seconds_without_model_and_expires_cleanly() {
    let (mut e, session) = start(true, false);
    e.set_user_name(Some("Ada Park".into())).unwrap();
    say(
        &mut e,
        session,
        LineOrigin::Application,
        "a1",
        10_000,
        "Ada can you confirm the northwind schedule",
    )
    .unwrap();
    let cue = e.state.cue.as_ref().expect("asked");
    assert_eq!(cue.kind, ASKED);
    assert_eq!(cue.total_ms, ASKED_MS);
    assert_eq!(ASKED_MS, 45_000);

    // At 44,999 ms after the segment (elapsed_ms = 54,999), the cue is still up.
    let before_expiry = 10_000 + ASKED_MS - 1;
    e.advance(before_expiry - e.state.elapsed_ms);
    assert_eq!(kind(&e), Some(ASKED));

    // At 45,000 ms (elapsed_ms = 55,000), it expires cleanly; a direct question
    // immediately afterward still skips the pause.
    e.advance(1);
    assert_eq!(kind(&e), None);
    say(
        &mut e,
        session,
        LineOrigin::Application,
        "a2",
        56_000,
        "Ada can you share the contoso notes",
    )
    .unwrap();
    assert_eq!(kind(&e), Some(ASKED));
}

#[test]
fn user_reply_clears_unread_mention_respects_held_asked_and_ignores_older_mic_lines() {
    // An unread "Mentioned you" card clears when the listener replies, with no pause.
    let (mut e, session) = start(true, true);
    e.set_user_name(Some("Samira Chen".into())).unwrap();
    let cooldown = e.cooldown_until;
    say(
        &mut e,
        session,
        LineOrigin::Application,
        "a1",
        10_000,
        "Samira, I sent the northwind draft.",
    )
    .unwrap();
    assert_eq!(kind(&e), Some(MENTIONED));
    say(
        &mut e,
        session,
        LineOrigin::Microphone,
        "m1",
        12_000,
        "Thanks, I see it now.",
    )
    .unwrap();
    e.advance(ECHO_HOLD_MS + 100);
    assert_eq!(kind(&e), None);
    assert_eq!(e.cooldown_until, cooldown);

    // An inspected (held) "Asked you" card stays on screen when the listener speaks.
    let (mut e, session) = start(true, false);
    e.set_user_name(Some("Samira Chen".into())).unwrap();
    say(
        &mut e,
        session,
        LineOrigin::Application,
        "a1",
        10_000,
        "Samira can you confirm the northwind schedule",
    )
    .unwrap();
    let id = e.state.cue.as_ref().unwrap().id.clone();
    e.inspect_cue(&id).unwrap();
    say(
        &mut e,
        session,
        LineOrigin::Microphone,
        "m1",
        12_000,
        "Yes, I will confirm it right after this.",
    )
    .unwrap();
    e.advance(ECHO_HOLD_MS + 100);
    assert_eq!(kind(&e), Some(ASKED));

    // A delayed microphone line stamped before the question does not clear the newer cue.
    let (mut e, session) = start(true, false);
    e.set_user_name(Some("Samira Chen".into())).unwrap();
    say(
        &mut e,
        session,
        LineOrigin::Application,
        "a1",
        20_000,
        "Samira can you confirm the northwind schedule",
    )
    .unwrap();
    assert_eq!(kind(&e), Some(ASKED));
    e.ingest_from(
        session,
        LineOrigin::Microphone,
        Segment {
            end_ms: None,
            id: "m-early".into(),
            at_ms: 15_000,
            speaker: "Speaker".into(),
            speaker_id: None,
            text: "An earlier line that arrived late.".into(),
        },
    )
    .unwrap();
    e.advance(ECHO_HOLD_MS + 100);
    assert_eq!(kind(&e), Some(ASKED));
}
