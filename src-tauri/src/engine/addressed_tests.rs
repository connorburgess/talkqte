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
        "Mara did the posters last year.",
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
        "The posters Mara made are in the hall.",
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
        "Mara has the keys to the hall.",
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
        &["Mara did the posters last year.", "Mara can you print more"],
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
