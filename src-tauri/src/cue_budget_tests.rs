//! The own-key session's request cap and a cue's time on screen, measured on
//! the production registration (`llm_provider::register_cue_engine`) against
//! fictional scripted meetings on the session clock. A scripted evaluator
//! stands in for the provider: no key, network, audio or real meeting is used.
use crate::{
    cue_evaluator::{Cancellation, Evaluator, Failure, Request},
    engine::{Engine, EvaluationOutcome, EvaluationStatus, Segment},
    llm_provider::{self, CueProvider, REQUEST_CAP},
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
/// `MODEL_MS` after it went out, until the request cap stops cues or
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
fn short_turns_no_longer_spend_the_request_cap_in_a_busy_meeting() {
    let minutes = |run: &Run| run.cap_reached_ms.map(|ms| ms as f64 / 60_000.0);
    let before = busy_meeting(false, 60);
    let after = busy_meeting(true, 60);
    eprintln!(
        "busy meeting, 18 turns a minute: before, {} requests ({} on a short newest line), \
         cap reached at {:?} min; after, {} requests ({} on a short newest line), \
         cap reached at {:?} min",
        before.requests,
        before.short_newest,
        minutes(&before),
        after.requests,
        after.short_newest,
        minutes(&after),
    );
    // Before: every turn that is not on the filler list starts a request,
    // about 14 a minute, and the cap ends cues before half an hour.
    assert_eq!(before.requests, REQUEST_CAP);
    let before_min = minutes(&before).expect("the cap ends cues within the hour");
    assert!((27.5..=30.0).contains(&before_min), "{before_min}");
    assert!(
        (130..=155).contains(&before.short_newest),
        "about a third of requests went out for a turn of two words or fewer: {}",
        before.short_newest
    );
    // After: only the nine longer turns a minute do. The cap, unchanged,
    // now lasts about three quarters of an hour.
    assert_eq!(after.requests, REQUEST_CAP);
    let after_min = minutes(&after).expect("the cap still ends cues within the hour");
    assert!((43.5..=46.0).contains(&after_min), "{after_min}");
    assert_eq!(after.short_newest, 0);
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
// engine. Before 30 November 2026 it ran from when the line began; each test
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
