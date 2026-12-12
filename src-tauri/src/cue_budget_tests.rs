//! The own-key session's cue pacing and a cue's time on screen, measured on
//! the production registration (`llm_provider::register_cue_engine`) against
//! fictional scripted meetings on the session clock. A scripted evaluator
//! stands in for the provider: no key, network, audio or real meeting is used.
use crate::{
    cue_evaluator::{Cancellation, Evaluator, Failure, Request},
    engine::{
        Engine, EvaluationOutcome, EvaluationStatus, LineOrigin, Segment, SessionSources, YOU,
    },
    llm_provider::{self, CueProvider},
    own_key_selected_tests::approve,
};
use serde_json::json;
use std::{
    collections::HashSet,
    sync::mpsc,
    time::{Duration, Instant},
};

struct Scripted {
    sent: mpsc::Sender<Request>,
    reply: mpsc::Receiver<String>,
}
impl Evaluator for Scripted {
    fn evaluate(&mut self, request: &Request, _: &Cancellation) -> Result<String, Failure> {
        self.sent
            .send(request.clone())
            .map_err(|_| Failure::EvaluatorUnavailable)?;
        self.reply
            .recv_timeout(Duration::from_secs(5))
            .map_err(|_| Failure::Expired)
    }
}

struct Live {
    engine: Engine,
    requests: mpsc::Receiver<Request>,
    answer: mpsc::Sender<String>,
    next_line: u64,
}

/// The engine an own-key Anthropic session runs, approved for new speech.
/// `short_skip: false` restores the trigger rule before this change.
fn production(short_skip: bool) -> Live {
    let (sent, requests) = mpsc::channel();
    let (answer, reply) = mpsc::channel();
    let provider = CueProvider::Anthropic;
    let mut engine = llm_provider::register_cue_engine(
        Scripted { sent, reply },
        provider,
        llm_provider::default_cue_model(provider).id,
        false,
        None,
        None,
    )
    .with_short_trigger_skip(short_skip);
    engine.start().unwrap();
    approve(&mut engine, false);
    Live {
        engine,
        requests,
        answer,
        next_line: 0,
    }
}

fn line_number(id: &str) -> Option<u64> {
    id.strip_prefix("transcript:line-")?.parse().ok()
}

/// The newest transcript line a request carries.
fn newest(request: &Request) -> String {
    request
        .sources()
        .iter()
        .filter(|source| line_number(&source.id).is_some())
        .max_by_key(|source| line_number(&source.id))
        .expect("a transcript line")
        .id
        .clone()
}

fn decision(action: &str, cue: Option<&str>, ids: &[&str]) -> String {
    json!({"action": action, "cue": cue, "sourceIds": ids}).to_string()
}

impl Live {
    /// Moves the session clock forward to `at_ms`, if it is not past it.
    fn until(&mut self, at_ms: u64) {
        let now = self.engine.state.elapsed_ms;
        self.engine.advance(at_ms.saturating_sub(now));
    }

    /// A line said at `said_ms` that reaches the engine at `arrives_ms`.
    fn said(&mut self, said_ms: u64, arrives_ms: u64, text: &str) -> String {
        self.until(arrives_ms);
        self.next_line += 1;
        let id = format!("line-{}", self.next_line);
        let session = self.engine.session();
        self.engine
            .ingest(
                session,
                Segment {
                    end_ms: None,
                    id: id.clone(),
                    at_ms: said_ms,
                    speaker: "Speaker".into(),
                    speaker_id: None,
                    text: text.into(),
                },
            )
            .unwrap();
        format!("transcript:{id}")
    }

    fn request(&self) -> Request {
        self.requests
            .recv_timeout(Duration::from_secs(2))
            .expect("a request went out")
    }

    fn no_request(&mut self) {
        // Past the two-second gap, so a waiting request would have gone.
        let now = self.engine.state.elapsed_ms;
        self.until(now + 3_000);
        assert!(
            self.requests
                .recv_timeout(Duration::from_millis(100))
                .is_err(),
            "no request should go out"
        );
    }

    /// Answers the request in flight and waits until the engine has read the
    /// reply; returns the next request if reading it sent one at once.
    fn answer(&mut self, reply: String) -> Option<Request> {
        self.answer.send(reply).unwrap();
        let limit = Instant::now() + Duration::from_secs(5);
        loop {
            std::thread::sleep(Duration::from_micros(200));
            self.engine.advance(1);
            if let Ok(next) = self.requests.try_recv() {
                return Some(next);
            }
            if self.engine.evaluation_status() != Some(EvaluationStatus::Pending) {
                return None;
            }
            assert!(Instant::now() < limit, "the scripted reply did not settle");
        }
    }
}

// ---------------------------------------------------------------------------
// The request cap in a busy meeting
// ---------------------------------------------------------------------------

/// One fictional minute of a busy stock-take meeting: 18 turns, about 95
/// words, half of them two words or fewer. Four short turns are on the
/// existing filler list; five ("Exactly.", "Friday morning.") are not.
/// Offsets are when each line reaches the engine.
const MINUTE: [(u64, &str); 18] = [
    (
        0,
        "The fictional depot inventory is due at the end of the month.",
    ),
    (3_800, "Right."),
    (
        6_200,
        "We moved the count to the second Thursday this time.",
    ),
    (10_500, "Exactly."),
    (12_400, "The scanners were late from the supplier again."),
    (16_900, "Mm-hmm."),
    (19_000, "So the night shift will do aisles one to six."),
    (23_600, "Makes sense."),
    (25_500, "The day shift picks up the rest on Friday morning."),
    (30_200, "Friday morning."),
    (
        32_000,
        "Then the totals go to the regional office by Monday.",
    ),
    (36_800, "Totally."),
    (38_700, "We still need someone to check the cold room."),
    (43_500, "The freezers."),
    (45_600, "Last time the cold room count took three hours."),
    (50_200, "Okay."),
    (52_300, "Let's book an extra person for that shift."),
    (57_000, "Good idea."),
];
/// The script starts this far into the session.
const START_MS: u64 = 5_000;
/// A line began this long before it reached the engine.
const SAID_BEFORE_ARRIVAL_MS: u64 = 2_000;
/// The scripted model answers this long after each request.
const MODEL_MS: u64 = 1_900;
const TICK_MS: u64 = 100;

struct Run {
    requests: u64,
    cap_reached_ms: Option<u64>,
    /// Requests whose newest line was two words or fewer.
    short_newest: u64,
}

/// Plays the fictional minute on repeat, answering every request quiet
/// `MODEL_MS` after it went out, until `requestLimit` stops cues or
/// `minutes` have passed.
fn busy_meeting(short_skip: bool, minutes: u64) -> Run {
    let mut live = production(short_skip);
    let mut script = (0..minutes)
        .flat_map(|minute| {
            MINUTE
                .iter()
                .map(move |(offset, text)| (START_MS + minute * 60_000 + offset, *text))
        })
        .peekable();
    let end = START_MS + minutes * 60_000;
    let mut short_lines = HashSet::new();
    let (mut in_flight, mut held): (Option<u64>, Option<Request>) = (None, None);
    let mut run = Run {
        requests: 0,
        cap_reached_ms: None,
        short_newest: 0,
    };
    while live.engine.state.elapsed_ms < end && run.cap_reached_ms.is_none() {
        live.engine.advance(TICK_MS);
        if in_flight.is_some_and(|due| live.engine.state.elapsed_ms >= due) {
            let request = held.take().unwrap_or_else(|| live.request());
            let newest = newest(&request);
            run.requests += 1;
            if short_lines.contains(&newest) {
                run.short_newest += 1;
            }
            in_flight = None;
            if let Some(next) = live.answer(decision("quiet", None, &[newest.as_str()])) {
                held = Some(next);
                in_flight = Some(live.engine.state.elapsed_ms + MODEL_MS);
            }
        }
        while let Some((arrives, text)) =
            script.next_if(|(arrives, _)| *arrives <= live.engine.state.elapsed_ms)
        {
            let id = live.said(arrives - SAID_BEFORE_ARRIVAL_MS, arrives, text);
            if text.split_whitespace().count() <= 2 {
                short_lines.insert(id);
            }
        }
        if in_flight.is_none() && live.engine.evaluation_status() == Some(EvaluationStatus::Pending)
        {
            in_flight = Some(live.engine.state.elapsed_ms + MODEL_MS);
        }
        if serde_json::to_value(live.engine.processing_issue()).unwrap() == "requestLimit" {
            run.cap_reached_ms = Some(live.engine.state.elapsed_ms);
        }
    }
    run
}

#[test]
fn short_turns_reduce_requests_and_own_key_sessions_have_no_request_cap_in_a_busy_meeting() {
    let before = busy_meeting(false, 60);
    let after = busy_meeting(true, 60);
    eprintln!(
        "busy meeting, 18 turns a minute over 60 min: before, {} requests ({} on a short newest line), \
         after, {} requests ({} on a short newest line)",
        before.requests,
        before.short_newest,
        after.requests,
        after.short_newest,
    );
    // Own-key live sessions have no fixed per-session request cap, so both
    // runs continue past 400 requests for the full 60 minutes without stopping.
    assert_eq!(before.cap_reached_ms, None);
    assert_eq!(after.cap_reached_ms, None);
    assert!(before.requests > 400, "before: {}", before.requests);
    assert!(after.requests > 400, "after: {}", after.requests);
    assert!(
        before.short_newest >= 250,
        "roughly a third of requests went out for a turn of two words or fewer: {}",
        before.short_newest
    );
    // Short-turn skipping still drops short-newest requests to zero and cuts total volume.
    assert_eq!(after.short_newest, 0);
    assert!(
        after.requests < before.requests,
        "after={} should be less than before={}",
        after.requests,
        before.requests
    );
}

#[test]
fn explicit_model_call_limit_still_stops_cues_with_request_limit() {
    let mut live = production(true);
    live.engine.set_model_call_limit(2);
    for n in 1..=2 {
        let now = (n - 1) * 5_000 + 3_000;
        let _ = live.said(
            now - 500,
            now,
            "We still need someone to check the cold room.",
        );
        let req = live.request();
        live.until(now + MODEL_MS);
        assert!(live
            .answer(decision("quiet", None, &[newest(&req).as_str()]))
            .is_none());
    }
    let third = 13_000;
    let _ = live.said(
        third - 500,
        third,
        "Let's book an extra person for that shift.",
    );
    live.until(third + 3_000);
    assert!(live.requests.try_recv().is_err());
    assert_eq!(
        serde_json::to_value(live.engine.processing_issue()).unwrap(),
        "requestLimit"
    );
}

#[test]
fn a_burst_of_short_fragments_after_a_line_costs_no_second_request() {
    for (short_skip, expected) in [(false, 2), (true, 1)] {
        let mut live = production(short_skip);
        live.said(
            3_000,
            5_000,
            "We still need someone to check the cold room.",
        );
        let first = live.request();
        // Three fragments arrive while the model answers.
        live.said(5_100, 5_600, "Exactly.");
        live.said(5_700, 6_200, "The freezers.");
        live.said(6_300, 6_800, "Good idea.");
        live.until(6_900);
        let mut sent = 1;
        let mut next = live.answer(decision("quiet", None, &[newest(&first).as_str()]));
        live.until(12_000);
        while let Some(request) = next
            .take()
            .or_else(|| live.requests.recv_timeout(Duration::from_millis(200)).ok())
        {
            sent += 1;
            // The follow-up carries all three fragments.
            assert_eq!(newest(&request), "transcript:line-4");
            next = live.answer(decision("quiet", None, &[newest(&request).as_str()]));
            live.until(live.engine.state.elapsed_ms + 3_000);
        }
        assert_eq!(sent, expected, "short_skip: {short_skip}");
    }
}

#[test]
fn a_short_turn_still_asks_when_it_may_answer_a_cue_or_a_question() {
    // On its own, a short turn waits for the next longer one.
    let mut live = production(true);
    live.said(3_000, 5_000, "The fictional depot count moves to Thursday.");
    let request = live.request();
    live.until(6_900);
    assert!(live
        .answer(decision("quiet", None, &[newest(&request).as_str()]))
        .is_none());
    live.said(8_000, 9_000, "Friday morning.");
    live.no_request();
    live.said(12_500, 14_000, "The scanners arrive on Wednesday.");
    let request = live.request();
    let texts: Vec<_> = request.sources().iter().map(|s| s.text.as_str()).collect();
    assert!(
        texts.contains(&"Friday morning."),
        "kept for the next request"
    );

    // A cue on screen: the short turn may answer it.
    let mut live = production(true);
    let moment = live.said(
        3_000,
        5_000,
        "We still need someone to check the cold room.",
    );
    live.request();
    live.until(6_900);
    live.answer(decision(
        "show",
        Some("Who checks the cold room?"),
        &[moment.as_str()],
    ));
    assert!(live.engine.state.cue.is_some(), "the cue was shown");
    live.said(8_000, 9_000, "Priya will.");
    let request = live.request();
    assert_eq!(newest(&request), "transcript:line-2");
    assert!(request.existing_cue().is_some());

    // The line before asked a question: the short turn may answer it.
    let mut live = production(true);
    live.said(3_000, 5_000, "When does the cold room count start?");
    let request = live.request();
    live.until(6_900);
    live.answer(decision("quiet", None, &[newest(&request).as_str()]));
    live.said(8_000, 9_000, "Friday morning.");
    assert_eq!(newest(&live.request()), "transcript:line-2");

    // A short question asks on its own.
    let mut live = production(true);
    live.said(3_000, 5_000, "Friday?");
    assert_eq!(newest(&live.request()), "transcript:line-1");
}

// ---------------------------------------------------------------------------
// A cue's time on screen: 18 s from when its newest cited line reached the
// engine. Before 12 December 2026 it ran from when the line began; each test
// gives the old figure beside the new one.
// ---------------------------------------------------------------------------

/// Shows a cue citing `cited` from a reply read at `reply_ms`, and returns
/// how long it is then on screen before it expires on its own.
fn on_screen_ms(live: &mut Live, reply_ms: u64, cited: &[&str]) -> u64 {
    live.request();
    live.until(reply_ms);
    live.answer(decision("show", Some("Who tells the night shift?"), cited));
    let cue = live
        .engine
        .state
        .cue
        .clone()
        .expect("the scripted cue was shown");
    let shown_at = live.engine.state.elapsed_ms;
    // It leaves exactly when its time runs out, not before.
    live.until(shown_at + cue.remaining_ms - 1);
    assert!(live.engine.state.cue.is_some());
    live.until(shown_at + cue.remaining_ms);
    assert!(live.engine.state.cue.is_none());
    cue.remaining_ms
}

fn close_to(measured: u64, expected: u64) -> bool {
    // Reading a reply moves the session clock a few milliseconds.
    measured <= expected && expected - measured < 50
}

const LINE: &str = "The night shift count moves to the second Thursday.";

#[test]
fn time_on_screen_runs_18_seconds_from_the_cited_lines_arrival() {
    // A three-second line said at 10.0 s reaches the engine 1.5 s after it
    // ends (14.5 s); its cue may live until 32.5 s (28.0 s before).

    // Prompt: the model answers in 1.9 s; on screen 16.1 s (was 11.6 s).
    let mut live = production(true);
    let id = live.said(10_000, 14_500, LINE);
    let prompt = on_screen_ms(&mut live, 16_400, &[id.as_str()]);
    assert!(close_to(prompt, 16_100), "{prompt}");

    // Slow: the model answers in 6.0 s, inside the 8 s deadline; 12.0 s
    // (was 7.5 s).
    let mut live = production(true);
    let id = live.said(10_000, 14_500, LINE);
    let slow = on_screen_ms(&mut live, 20_500, &[id.as_str()]);
    assert!(close_to(slow, 12_000), "{slow}");

    // A long line: eight seconds of speech, 1.9 s model; 16.1 s (was 6.6 s).
    let mut live = production(true);
    let id = live.said(10_000, 19_500, LINE);
    let long = on_screen_ms(&mut live, 21_400, &[id.as_str()]);
    assert!(close_to(long, 16_100), "{long}");

    // Late-cited: the first request for the moment came back quiet; the next
    // line's request shows a cue citing only the earlier line; 11.6 s (was
    // 7.1 s). Citing the newer line as well runs from its arrival at 19.0 s;
    // 16.1 s (was 12.1 s).
    let late_cited = |with_newer: bool| {
        let mut live = production(true);
        let moment = live.said(10_000, 14_500, LINE);
        live.request();
        live.until(16_400);
        live.answer(decision("quiet", None, &[moment.as_str()]));
        let newer = live.said(
            15_000,
            19_000,
            "The day shift takes the rest of the aisles.",
        );
        let cited: Vec<&str> = if with_newer {
            vec![moment.as_str(), newer.as_str()]
        } else {
            vec![moment.as_str()]
        };
        on_screen_ms(&mut live, 20_900, &cited)
    };
    let late = late_cited(false);
    assert!(close_to(late, 11_600), "{late}");
    let both = late_cited(true);
    assert!(close_to(both, 16_100), "{both}");

    eprintln!(
        "on screen, 18 s from arrival (ms): prompt {prompt}, slow {slow}, long line {long}, \
         late-cited {late}, late-cited with the newer line {both}"
    );
}

#[test]
fn an_answer_begun_within_about_ten_seconds_of_a_prompt_cue_can_resolve_it() {
    // Prompt cue as above: shown at 16.4 s, gone at 32.5 s. A three-second
    // answer reaches the engine 4.5 s after it begins and its reply is read
    // 1.9 s later, so an answer begun by about 26.1 s can resolve it, 9.7 s
    // after the cue appeared (5.2 s before, when the cue went at 28.0 s).
    for (answer_said, resolves) in [(23_000, true), (25_500, true), (27_000, false)] {
        let mut live = production(true);
        let id = live.said(10_000, 14_500, LINE);
        live.request();
        live.until(16_400);
        live.answer(decision(
            "show",
            Some("Who tells the night shift?"),
            &[id.as_str()],
        ));
        assert!(live.engine.state.cue.is_some());
        let answer = live.said(
            answer_said,
            answer_said + 4_500,
            "Dana tells them at the Monday briefing.",
        );
        assert!(live.request().existing_cue().is_some());
        live.until(answer_said + 4_500 + 1_900);
        assert_eq!(
            live.engine.state.cue.is_some(),
            resolves,
            "still on screen when the reply is read"
        );
        live.answer(decision("resolved", None, &[answer.as_str()]));
        assert_eq!(
            live.engine.evaluation_status()
                == Some(EvaluationStatus::Decided(EvaluationOutcome::Resolved)),
            resolves,
            "answer begun at {answer_said} ms"
        );
        assert!(live.engine.state.cue.is_none());
    }
}

#[test]
fn a_cue_still_cannot_first_appear_late_and_leaves_18_seconds_after_its_line_arrived() {
    // An eight-second line said at 10.0 s, reaching the engine at 19.5 s.
    // A reply read just before 28.0 s (18 s after the line began) still
    // shows the cue, which then stays until 37.5 s: never longer than 18 s
    // after the line reached the engine, 27.5 s after it began.
    let mut live = production(true);
    let id = live.said(10_000, 19_500, LINE);
    let remaining = on_screen_ms(&mut live, 27_900, &[id.as_str()]);
    assert!(close_to(remaining, 9_600), "{remaining}");
    assert_eq!(live.engine.state.elapsed_ms, 37_500);

    // A reply read at 28.0 s or later is refused, as before, however long
    // the line took to arrive: the first-appearance limit runs from its start.
    let mut live = production(true);
    let id = live.said(10_000, 19_500, LINE);
    live.request();
    live.until(28_000);
    live.answer(decision(
        "show",
        Some("Who tells the night shift?"),
        &[id.as_str()],
    ));
    assert!(live.engine.state.cue.is_none());

    // An opened cue still does not expire.
    let mut live = production(true);
    let id = live.said(10_000, 14_500, LINE);
    live.request();
    live.until(16_400);
    live.answer(decision(
        "show",
        Some("Who tells the night shift?"),
        &[id.as_str()],
    ));
    let cue = live.engine.state.cue.clone().unwrap();
    live.engine.inspect_cue(&cue.id).unwrap();
    live.until(60_000);
    assert_eq!(live.engine.state.cue.as_ref().map(|c| &c.id), Some(&cue.id));
}

#[test]
fn a_line_the_echo_guard_held_counts_from_when_the_cue_engine_saw_it() {
    // With the call's sound captured too, a microphone line said at 10.0 s
    // that reaches the app at 14.5 s waits out the echo hold before the cue
    // engine sees it, at 20.5 s. A reply read at 22.4 s shows a cue that
    // stays until 38.5 s, 18 s after the hold let the line through.
    let mut live = production(true);
    live.engine.set_sources(SessionSources::system_audio());
    live.until(14_500);
    let session = live.engine.session();
    live.engine
        .ingest_from(
            session,
            LineOrigin::Microphone,
            Segment {
                end_ms: None,
                id: "line-1".into(),
                at_ms: 10_000,
                speaker: "Speaker".into(),
                speaker_id: None,
                text: LINE.into(),
            },
        )
        .unwrap();
    live.until(14_500 + crate::engine::ECHO_HOLD_MS);
    let remaining = on_screen_ms(&mut live, 22_400, &["transcript:line-1"]);
    assert!(close_to(remaining, 16_100), "{remaining}");
    assert_eq!(live.engine.state.elapsed_ms, 38_500);
}

// ---------------------------------------------------------------------------
// A call heard on laptop speakers: doubled and fragmented lines
// ---------------------------------------------------------------------------

/// Who said a scripted turn: a remote speaker by diarization label, or the
/// person at this Mac.
#[derive(Clone, Copy, PartialEq)]
enum Voice {
    Remote(u32),
    Listener,
}

/// One fictional minute of a call: remote speakers carry most of it, the
/// listener speaks three times, once over a remote turn. (Start in the
/// minute, voice, words.) Words are 350 ms apart.
const CALL_MINUTE: [(u64, Voice, &str); 10] = [
    (
        0,
        Voice::Remote(0),
        "Thanks for joining, the fictional depot review is first on the list today.",
    ),
    (
        5_200,
        Voice::Remote(0),
        "We moved the stock count to the second Thursday of the month.",
    ),
    (
        10_000,
        Voice::Remote(1),
        "The scanners came late from the supplier again, so the night shift starts on aisle four.",
    ),
    (
        16_600,
        Voice::Listener,
        "Can the regional office take the totals on Monday?",
    ),
    (
        21_000,
        Voice::Remote(1),
        "Monday works if the cold room count is finished by Friday afternoon.",
    ),
    (
        26_200,
        Voice::Remote(0),
        "Last time the cold room took three hours, so we should book an extra person.",
    ),
    (
        28_000,
        Voice::Listener,
        "I will ask the harbour team about cover.",
    ),
    (
        32_400,
        Voice::Remote(1),
        "The freezer log also needs a second signature before it goes out.",
    ),
    (
        38_000,
        Voice::Remote(0),
        "Then the next item is the training plan for the new loaders in spring.",
    ),
    (
        50_000,
        Voice::Listener,
        "Let's keep the training plan for next week then.",
    ),
];
const WORD_MS: u64 = 350;
/// A final reaches the engine this long after its last word.
const FINAL_LAG_MS: u64 = 500;
/// The microphone's copy of the speakers' sound: its words are timed this
/// much later and its finals reach the engine this much later again.
const COPY_SHIFT_MS: u64 = 120;
const COPY_LAG_MS: u64 = 300;

/// One line as a stream delivers it.
struct Heard {
    arrives_ms: u64,
    at_ms: u64,
    origin: LineOrigin,
    speaker_id: Option<u32>,
    text: String,
    /// A microphone copy of remote speech, and what the listener said.
    copy: bool,
    listener: bool,
}

/// Splits `words` into lines of the given sizes in turn.
fn cut<'a>(words: &[&'a str], sizes: &[usize]) -> Vec<(usize, Vec<&'a str>)> {
    let mut out = Vec::new();
    let mut at = 0;
    let mut n = 0;
    while at < words.len() {
        let size = sizes[n % sizes.len()].min(words.len() - at);
        out.push((at, words[at..at + size].to_vec()));
        at += size;
        n += 1;
    }
    out
}

/// The lines both streams deliver for `minutes` of the call: `fragments`
/// as the build on the call cut them (a final every three to five words,
/// the microphone's copy cut at other places and with a word misheard now
/// and then), otherwise one line per turn, with a word misheard in the
/// microphone's copy of a longer turn.
fn call_lines(minutes: u64, fragments: bool) -> Vec<Heard> {
    let mut lines = Vec::new();
    for minute in 0..minutes {
        // While the listener speaks, the microphone transcribes them, not
        // the quieter sound from the speakers.
        let listener: Vec<(u64, u64)> = CALL_MINUTE
            .iter()
            .filter(|(_, voice, _)| *voice == Voice::Listener)
            .map(|(offset, _, text)| {
                let start = START_MS + minute * 60_000 + offset;
                (start, start + text.split(' ').count() as u64 * WORD_MS)
            })
            .collect();
        for (offset, voice, text) in CALL_MINUTE {
            let start = START_MS + minute * 60_000 + offset;
            let words: Vec<&str> = text.split(' ').collect();
            let (own, copy_sizes): (&[usize], &[usize]) = if fragments {
                (&[4, 3, 5], &[3, 5, 4])
            } else {
                (&[usize::MAX], &[usize::MAX])
            };
            let mut push = |origin, pieces: Vec<(usize, Vec<&str>)>, shift, lag, copy| {
                for (n, (first, mut piece)) in pieces.into_iter().enumerate() {
                    if copy && piece.len() >= 4 && (!fragments || n % 2 == 1) {
                        // The copy through the speakers mishears one word.
                        let index = piece.len() / 2;
                        piece[index] = "uh";
                    }
                    let at_ms = start + first as u64 * WORD_MS + shift;
                    let end = at_ms + piece.len() as u64 * WORD_MS;
                    if copy && listener.iter().any(|(from, to)| at_ms < *to && *from < end) {
                        continue;
                    }
                    lines.push(Heard {
                        arrives_ms: end + lag,
                        at_ms,
                        origin,
                        speaker_id: match (origin, voice) {
                            (LineOrigin::Application, Voice::Remote(id)) => Some(id),
                            _ => None,
                        },
                        text: piece.join(" "),
                        copy,
                        listener: voice == Voice::Listener,
                    });
                }
            };
            match voice {
                Voice::Remote(_) => {
                    push(
                        LineOrigin::Application,
                        cut(&words, own),
                        0,
                        FINAL_LAG_MS,
                        false,
                    );
                    push(
                        LineOrigin::Microphone,
                        cut(&words, copy_sizes),
                        COPY_SHIFT_MS,
                        FINAL_LAG_MS + COPY_LAG_MS,
                        true,
                    );
                }
                Voice::Listener => push(
                    LineOrigin::Microphone,
                    cut(&words, own),
                    0,
                    FINAL_LAG_MS,
                    false,
                ),
            }
        }
    }
    // Each stream's lines arrive in order; the two interleave.
    lines.sort_by_key(|line| (line.arrives_ms, line.at_ms));
    lines
}

struct CallRun {
    lines: usize,
    requests: u64,
    stale: u64,
    quiet: u64,
    /// Microphone copies of remote speech left in the transcript as "You".
    copies_as_you: usize,
    copies_marked: usize,
    /// Lines the listener said that were marked as an echo: must be none.
    listener_marked: usize,
    /// Requests whose lines included a microphone copy as the listener's.
    requests_with_copies: u64,
    minutes: u64,
}

impl CallRun {
    fn per_minute(&self) -> f64 {
        self.requests as f64 / self.minutes as f64
    }
    fn stale_share(&self) -> f64 {
        self.stale as f64 / self.requests.max(1) as f64
    }
}

/// Plays the call through the own-key engine with both sources, answering
/// every request quiet `MODEL_MS` after it went out.
fn heard_call(minutes: u64, fragments: bool, pooled_guard: bool) -> CallRun {
    let mut live = production(true);
    live.engine.set_sources(SessionSources::system_audio());
    if !pooled_guard {
        live.engine.echo_guard_one_line_only();
    }
    let script = call_lines(minutes, fragments);
    let mut ids = Vec::new();
    let mut copy_ids = HashSet::new();
    let mut listener_ids = HashSet::new();
    let end = START_MS + minutes * 60_000;
    let mut next = 0;
    let (mut in_flight, mut held): (Option<u64>, Option<Request>) = (None, None);
    let mut requests = 0;
    let mut requests_with_copies = 0;
    while live.engine.state.elapsed_ms < end || next < script.len() {
        live.engine.advance(TICK_MS);
        if in_flight.is_some_and(|due| live.engine.state.elapsed_ms >= due) {
            let request = held.take().unwrap_or_else(|| live.request());
            requests += 1;
            if request.sources().iter().any(|source| {
                source
                    .id
                    .strip_prefix("transcript:")
                    .is_some_and(|id| copy_ids.contains(id))
            }) {
                requests_with_copies += 1;
            }
            in_flight = None;
            if let Some(again) = live.answer(decision("quiet", None, &[newest(&request).as_str()]))
            {
                held = Some(again);
                in_flight = Some(live.engine.state.elapsed_ms + MODEL_MS);
            }
        }
        while next < script.len() && script[next].arrives_ms <= live.engine.state.elapsed_ms {
            let line = &script[next];
            next += 1;
            live.next_line += 1;
            let id = format!("line-{}", live.next_line);
            if line.copy {
                copy_ids.insert(id.clone());
            }
            if line.listener {
                listener_ids.insert(id.clone());
            }
            let session = live.engine.session();
            // A copy the guard holds back is refused as an echo, by design.
            let _ = live.engine.ingest_from(
                session,
                line.origin,
                Segment {
                    end_ms: None,
                    id: id.clone(),
                    at_ms: line.at_ms,
                    speaker: "Speaker".into(),
                    speaker_id: line.speaker_id,
                    text: line.text.clone(),
                },
            );
            ids.push(id);
        }
        if in_flight.is_none() && live.engine.evaluation_status() == Some(EvaluationStatus::Pending)
        {
            in_flight = Some(live.engine.state.elapsed_ms + MODEL_MS);
        }
        assert!(
            live.engine.state.elapsed_ms < end + 60_000,
            "the call settles"
        );
    }
    let marked: HashSet<String> = live
        .engine
        .state
        .sources
        .as_ref()
        .map(|status| status.echoes.iter().map(|e| e.line.id.clone()).collect())
        .unwrap_or_default();
    let outcomes = live.engine.cue_outcomes();
    CallRun {
        lines: ids.len(),
        requests,
        stale: outcomes.stale,
        quiet: outcomes.quiet,
        copies_as_you: live
            .engine
            .state
            .transcript
            .iter()
            .filter(|line| copy_ids.contains(&line.id) && line.speaker == YOU)
            .count(),
        copies_marked: copy_ids.iter().filter(|id| marked.contains(*id)).count(),
        listener_marked: listener_ids
            .iter()
            .filter(|id| marked.contains(*id))
            .count(),
        requests_with_copies,
        minutes,
    }
}

#[test]
fn a_call_on_laptop_speakers_no_longer_doubles_its_lines_or_its_requests() {
    let minutes = 10;
    let before = heard_call(minutes, true, false);
    let guard_only = heard_call(minutes, true, true);
    let after = heard_call(minutes, false, true);
    let row = |name: &str, run: &CallRun| {
        format!(
            "| {name} | {} | {:.1} | {} ({:.0}%) | {} | {} | {} | {} | {} |",
            run.lines,
            run.per_minute(),
            run.stale,
            run.stale_share() * 100.0,
            run.quiet,
            run.copies_as_you,
            run.copies_marked,
            run.listener_marked,
            run.requests_with_copies,
        )
    };
    let table = [
        "| case | lines | requests/min | stale | quiet | copies as You | copies marked | listener lines marked | requests carrying a copy |".to_string(),
        row("before: fragments, one-line guard", &before),
        row("guard only: fragments, pooled guard", &guard_only),
        row("after: turns, pooled guard", &after),
    ]
    .join("\n");
    eprintln!("{table}");
    // Measured on hosted CI (macOS, run 46530061698), with microphone lines
    // held from the cue engine for ECHO_HOLD_MS:
    // | before: fragments, one-line guard   | 570 | 24.9 | 0 | 249 | 80 | 150 | 0 | 118 |
    // | guard only: fragments, pooled guard | 570 | 21.9 | 0 | 219 | 10 | 220 | 0 |  20 |
    // | after: turns, pooled guard          | 160 |  9.9 | 0 |  99 |  0 |  60 | 0 |   0 |
    // Before: about 24 requests a minute, as in the real call, and copies
    // left as the listener's still reach requests once their hold passes.
    assert!(before.per_minute() >= 20.0, "{table}");
    assert!(before.copies_as_you >= 60, "{table}");
    assert!(before.requests_with_copies > 0, "{table}");
    // The pooled guard alone catches some fragments; most fragments the two
    // streams cut differently are too short or misheard to match safely.
    assert!(guard_only.copies_as_you < before.copies_as_you, "{table}");
    assert!(
        guard_only.requests_with_copies < before.requests_with_copies,
        "{table}"
    );
    // After: one request per turn, no copy left as the listener's, none sent.
    assert!(after.per_minute() <= 11.0, "{table}");
    assert_eq!(after.copies_as_you, 0, "{table}");
    assert_eq!(after.requests_with_copies, 0, "{table}");
    // Nothing the listener said is marked, in any case.
    for run in [&before, &guard_only, &after] {
        assert_eq!(run.listener_marked, 0, "{table}");
    }
}

#[test]
fn a_microphone_line_reaches_cue_requests_only_after_the_echo_hold_and_never_as_an_echo() {
    let mut live = production(true);
    live.engine.set_sources(SessionSources::system_audio());
    let session = live.engine.session();
    let line = |id: &str, at_ms: u64, text: &str, speaker_id: Option<u32>| Segment {
        end_ms: None,
        id: id.into(),
        at_ms,
        speaker: "Speaker".into(),
        speaker_id,
        text: text.into(),
    };
    let copy = "The fictional depot count moves to Thursday this month.";
    // The microphone's copy of the call arrives before the call's own line.
    live.until(10_000);
    live.engine
        .ingest_from(
            session,
            LineOrigin::Microphone,
            line("line-1", 9_000, copy, None),
        )
        .unwrap();
    live.until(11_000);
    assert!(
        live.requests
            .recv_timeout(Duration::from_millis(300))
            .is_err(),
        "a microphone line is held from the cue engine"
    );
    // The original arrives: the copy is marked, and the request that goes
    // out carries the original only.
    live.engine
        .ingest_from(
            session,
            LineOrigin::Application,
            line("line-2", 8_900, copy, Some(0)),
        )
        .unwrap();
    let request = live.request();
    let ids: Vec<&str> = request.sources().iter().map(|s| s.id.as_str()).collect();
    assert!(ids.contains(&"transcript:line-2"), "{ids:?}");
    assert!(!ids.contains(&"transcript:line-1"), "{ids:?}");
    let _ = live.answer(decision("quiet", None, &["transcript:line-2"]));
    // Past its hold, the marked copy never asks.
    live.until(10_000 + crate::engine::ECHO_HOLD_MS + 2_000);
    assert!(live
        .requests
        .recv_timeout(Duration::from_millis(300))
        .is_err());
    // What the listener says asks for a cue once its hold has passed.
    let arrived = live.engine.state.elapsed_ms;
    live.engine
        .ingest_from(
            session,
            LineOrigin::Microphone,
            line(
                "line-3",
                arrived - 500,
                "Can the regional office take the totals on Monday?",
                None,
            ),
        )
        .unwrap();
    live.until(arrived + 2_000);
    assert!(
        live.requests
            .recv_timeout(Duration::from_millis(300))
            .is_err(),
        "still held"
    );
    live.until(arrived + crate::engine::ECHO_HOLD_MS + 100);
    assert_eq!(newest(&live.request()), "transcript:line-3");
}

#[test]
fn a_forming_line_never_starts_or_enters_a_cue_request() {
    let mut live = production(true);
    let session = live.engine.session();
    live.until(5_000);
    live.engine.set_companion_transcript_peek(true).unwrap();
    assert!(live.engine.forming_from(
        session,
        LineOrigin::Microphone,
        Some((
            4_000,
            "Can the fictional depot take the totals on Monday".into(),
            None
        )),
    ));
    live.until(9_000);
    assert!(
        live.requests
            .recv_timeout(Duration::from_millis(300))
            .is_err(),
        "a forming line asks for nothing"
    );
    let id = live.said(
        8_000,
        9_000,
        "Can the fictional depot take the totals on Monday?",
    );
    let request = live.request();
    assert!(request
        .sources()
        .iter()
        .all(|source| !source.id.contains("forming")));
    assert_eq!(newest(&request), id);
}
