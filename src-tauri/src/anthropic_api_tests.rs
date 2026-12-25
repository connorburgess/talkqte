//! Offline checks of the in-app Anthropic connection. A scripted transport
//! stands in for the API; no test reaches the network or uses a real key.

use super::*;
use crate::cue_evaluator::{Action, ExistingCue, Provenance, Source, Worker};
use crate::engine::{ConversationScope, Engine, EvaluationStatus, Segment};
use std::collections::VecDeque;

const KEY: &str = "sk-ant-api03-FICTIONALfictional0123456789abcdefghij-_XYZ";

#[test]
fn real_adapter_401_uses_the_original_credential_revision() {
    use crate::provider_keys::{KeyState, Keys, MemoryStore, Probe, ProbeResult};
    struct Offline;
    impl Probe for Offline {
        fn check(&self, _: Provider, _: &Secret) -> ProbeResult {
            panic!("no provider probe");
        }
    }
    struct Rotating {
        keys: &'static Keys,
        replace: bool,
    }
    impl Transport for Rotating {
        fn post(&mut self, _: &Secret, _: &[u8], _: Duration) -> Result<Reply, NoReply> {
            if self.replace {
                self.keys
                    .set(Provider::Anthropic, &format!("{KEY}replacement"))
                    .unwrap();
            }
            Ok(Reply {
                status: 401,
                body: Box::new(std::io::Cursor::new(Vec::<u8>::new())),
            })
        }
    }
    for replace in [false, true] {
        let keys = Box::leak(Box::new(Keys::new(
            Box::<MemoryStore>::default(),
            Box::new(Offline),
        )));
        keys.set(Provider::Anthropic, KEY).unwrap();
        let mut key_source = keys.request_key(Provider::Anthropic);
        let rejected_source = key_source.rejection_handler();
        let model = haiku();
        let usage = Arc::new(Usage::default());
        let adapter = AnthropicApi::new(
            model,
            Rotating { keys, replace },
            Box::new(move || key_source.get()),
            Box::new(move || rejected_source.mark_rejected()),
            usage,
        );
        let mut worker = Worker::start(adapter, crate::llm_provider::DEADLINE).unwrap();
        let request = request(None);
        worker.submit(request.clone()).unwrap();
        let until = std::time::Instant::now() + Duration::from_secs(5);
        loop {
            if let Some(result) = worker.poll(&request) {
                assert_eq!(result.unwrap_err(), Failure::SignIn);
                break;
            }
            assert!(std::time::Instant::now() < until, "fake 401 did not finish");
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(
            keys.status().of(Provider::Anthropic).state,
            if replace {
                KeyState::Set
            } else {
                KeyState::Rejected
            }
        );
    }
}

#[test]
fn held_generations_keep_separate_receipts_and_cancel_never_overlaps_a_reader() {
    use crate::provider_keys::{KeyState, Keys, MemoryStore, Probe, ProbeResult};
    use std::sync::{atomic::AtomicUsize, mpsc};
    struct Offline;
    impl Probe for Offline {
        fn check(&self, _: Provider, _: &Secret) -> ProbeResult {
            panic!("no provider probe");
        }
    }
    struct Held {
        entered: mpsc::Sender<()>,
        release: mpsc::Receiver<()>,
    }
    impl Transport for Held {
        fn post(&mut self, _: &Secret, _: &[u8], _: Duration) -> Result<Reply, NoReply> {
            self.entered.send(()).unwrap();
            self.release.recv().unwrap();
            Ok(Reply {
                status: 401,
                body: Box::new(std::io::Cursor::new(Vec::<u8>::new())),
            })
        }
    }
    struct Running {
        worker: Worker,
        started: mpsc::Receiver<()>,
        release: mpsc::Sender<()>,
        reads: Arc<AtomicUsize>,
    }
    fn start(keys: &'static Keys) -> Running {
        let (entered, started) = mpsc::channel();
        let (release, held) = mpsc::channel();
        // Same ownership as connected_engine_for: fresh reader, one callback,
        // then the entire adapter moved into one exclusive worker.
        let mut source = keys.request_key(Provider::Anthropic);
        let rejection = source.rejection_handler();
        let reads = Arc::new(AtomicUsize::new(0));
        let count = reads.clone();
        let model = haiku();
        let usage = Arc::new(Usage::default());
        let adapter = AnthropicApi::new(
            model,
            Held {
                entered,
                release: held,
            },
            Box::new(move || {
                count.fetch_add(1, Ordering::AcqRel);
                source.get()
            }),
            Box::new(move || rejection.mark_rejected()),
            usage,
        );
        Running {
            worker: Worker::start(adapter, crate::llm_provider::DEADLINE).unwrap(),
            started,
            release,
            reads,
        }
    }
    fn complete(worker: &mut Worker, input: &Request) {
        let until = Instant::now() + Duration::from_secs(5);
        loop {
            if let Some(result) = worker.poll(input) {
                assert_eq!(result.unwrap_err(), Failure::SignIn);
                return;
            }
            assert!(Instant::now() < until, "held auth result did not finish");
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    for cancel in [false, true] {
        let keys = Box::leak(Box::new(Keys::new(
            Box::<MemoryStore>::default(),
            Box::new(Offline),
        )));
        keys.set(Provider::Anthropic, KEY).unwrap();
        let input = request(None);
        let Running {
            worker: mut old,
            started: old_started,
            release: release_old,
            reads: old_reads,
        } = start(keys);
        old.submit(input.clone()).unwrap();
        old_started.recv_timeout(Duration::from_secs(2)).unwrap();
        if cancel {
            old.cancel_pending();
            assert_eq!(old.poll(&input), Some(Err(Failure::Cancelled)));
        }
        assert_eq!(old.submit(input.clone()), Err(Failure::Busy));
        assert_eq!(old_reads.load(Ordering::Acquire), 1);
        keys.set(Provider::Anthropic, &format!("{KEY}replacement"))
            .unwrap();
        let Running {
            worker: mut new,
            started: new_started,
            release: release_new,
            reads: new_reads,
        } = start(keys);
        new.submit(input.clone()).unwrap();
        new_started.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(new_reads.load(Ordering::Acquire), 1);
        // The newer generation has already acquired its replacement receipt
        // before the older transport returns. Neither callback can swap it.
        release_old.send(()).unwrap();
        if cancel {
            let until = Instant::now() + Duration::from_secs(5);
            while old.is_busy() {
                assert!(Instant::now() < until, "cancelled adapter did not exit");
                std::thread::sleep(Duration::from_millis(2));
            }
        } else {
            complete(&mut old, &input);
        }
        assert_eq!(keys.status().of(Provider::Anthropic).state, KeyState::Set);
        assert_eq!(old_reads.load(Ordering::Acquire), 1);
        release_new.send(()).unwrap();
        complete(&mut new, &input);
        assert_eq!(
            keys.status().of(Provider::Anthropic).state,
            KeyState::Rejected
        );
    }
}

#[derive(Default)]
struct Script {
    replies: VecDeque<Result<(u16, String), NoReply>>,
    sent: Vec<(String, Value)>,
}

#[derive(Clone, Default)]
struct Scripted(Arc<Mutex<Script>>);

impl Scripted {
    fn answer(self, reply: Result<(u16, String), NoReply>) -> Self {
        self.0.lock().unwrap().replies.push_back(reply);
        self
    }
    fn sent(&self) -> Vec<(String, Value)> {
        self.0.lock().unwrap().sent.clone()
    }
}

impl Transport for Scripted {
    fn post(&mut self, key: &Secret, body: &[u8], _: Duration) -> Result<Reply, NoReply> {
        let mut script = self.0.lock().unwrap();
        script.sent.push((
            key.expose().to_string(),
            serde_json::from_slice(body).unwrap(),
        ));
        let (status, text) = script.replies.pop_front().unwrap_or(Err(NoReply::Lost))?;
        Ok(Reply {
            status,
            body: Box::new(std::io::Cursor::new(text.into_bytes())),
        })
    }
}

/// A streamed reply as the API sends it, text split across two deltas.
fn sse(model: &str, text: &str, stop_reason: &str) -> String {
    let (a, b) = text.split_at(text.len() / 2);
    let events = [
        json!({"type":"message_start","message":{"model":model,"usage":{"input_tokens":1200,"cache_creation_input_tokens":0,"cache_read_input_tokens":2500,"output_tokens":1}}}),
        json!({"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}),
        json!({"type":"ping"}),
        json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":a}}),
        json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":b}}),
        json!({"type":"content_block_stop","index":0}),
        json!({"type":"message_delta","delta":{"stop_reason":stop_reason},"usage":{"output_tokens":40}}),
        json!({"type":"message_stop"}),
    ];
    events
        .iter()
        .map(|event| {
            format!(
                "event: {}\ndata: {event}\n\n",
                event["type"].as_str().unwrap()
            )
        })
        .collect()
}

fn decision(action: &str, cue: Option<&str>, ids: &[&str]) -> String {
    json!({"action": action, "cue": cue, "sourceIds": ids}).to_string()
}

fn haiku() -> Model {
    model(MODEL).unwrap()
}

fn line(n: u64, text: &str) -> Source {
    Source {
        id: format!("transcript:line-{n}"),
        revision: 1,
        provenance: Provenance::Transcript {
            at_ms: n * 1_000,
            speaker: "Speaker".into(),
        },
        text: text.into(),
    }
}

fn request(cue: Option<(&str, bool)>) -> Request {
    let sources = vec![
        line(1, "Who owns the fictional Atlas checklist?"),
        line(2, "Priya will take it by Friday."),
    ];
    Request::new(
        1,
        1,
        sources,
        cue.map(|(text, asked)| ExistingCue {
            id: "cue-1".into(),
            text: text.into(),
            source_ids: vec!["transcript:line-1".into()],
            asked,
        }),
    )
    .unwrap()
}

struct Run {
    usage: Arc<Usage>,
    rejected: Arc<Mutex<u32>>,
    worker: Worker,
}

fn run(transport: Scripted, already_spent: Option<u64>, key: Option<&'static str>) -> Run {
    let usage = Arc::new(Usage::default());
    let rejected = Arc::new(Mutex::new(0));
    let counted = rejected.clone();
    if let Some(spent) = already_spent {
        usage.charge(spent);
    }
    let adapter = AnthropicApi::new(
        haiku(),
        transport,
        Box::new(move || {
            key.map(Secret::for_test)
                .ok_or(KeyError::NotSet(Provider::Anthropic))
        }),
        Box::new(move || *counted.lock().unwrap() += 1),
        usage.clone(),
    );
    Run {
        usage,
        rejected,
        worker: Worker::start(adapter, DEADLINE).unwrap(),
    }
}

impl Run {
    fn evaluate(&mut self, request: &Request) -> Result<crate::cue_evaluator::Decision, Failure> {
        self.worker.submit(request.clone()).unwrap();
        loop {
            if let Some(result) = self.worker.poll(request) {
                return result;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}

#[test]
fn the_app_builds_exactly_the_requests_the_lab_builds() {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../scripts/fixtures/anthropic-request.json"
    ))
    .unwrap();
    let cases = fixture["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 7);
    for case in cases {
        let model = model(case["model"].as_str().unwrap()).unwrap();
        let expected_input = case["input"].as_str().unwrap();
        // Rebuild the engine's request for the same fictional lines. A
        // joined utterance names its lines' ids; the case gives each line's
        // own text.
        let input: Value = serde_json::from_str(expected_input).unwrap();
        let mut groups = Vec::new();
        let mut lines = Vec::new();
        for event in input["events"].as_array().unwrap() {
            match event["ids"].as_array() {
                Some(ids) => {
                    groups.push(ids.len());
                    for id in ids {
                        let id = id.as_str().unwrap();
                        lines.push((id, case["lineTexts"][id].as_str().unwrap()));
                    }
                }
                None => {
                    groups.push(1);
                    lines.push((
                        event["id"].as_str().unwrap(),
                        event["text"].as_str().unwrap(),
                    ));
                }
            }
        }
        let sources = lines
            .into_iter()
            .enumerate()
            .map(|(i, (id, text))| Source {
                id: id.into(),
                revision: 1,
                provenance: Provenance::Transcript {
                    at_ms: i as u64,
                    speaker: "Speaker".into(),
                },
                text: text.into(),
            })
            .collect();
        let cue = input["existingCue"].as_object().map(|cue| ExistingCue {
            id: "cue".into(),
            text: cue["text"].as_str().unwrap().into(),
            source_ids: cue["sourceIds"]
                .as_array()
                .unwrap()
                .iter()
                .map(|id| id.as_str().unwrap().into())
                .collect(),
            asked: cue.get("kind").is_some(),
        });
        let earlier = input["earlierCues"].as_array().map_or(vec![], |cues| {
            cues.iter()
                .map(|cue| crate::cue_evaluator::EarlierCue {
                    text: cue["text"].as_str().unwrap().into(),
                    state: crate::cue_evaluator::CueEnd::Expired,
                    source_ids: cue["sourceIds"].as_array().map_or(vec![], |ids| {
                        ids.iter().map(|id| id.as_str().unwrap().into()).collect()
                    }),
                })
                .collect()
        });
        let request = Request::new(1, 1, sources, cue)
            .unwrap()
            .with_listener(input["userName"].as_str().map(str::to_string), earlier)
            .unwrap()
            .with_session_mode(if input["sessionMode"] == "interview" {
                crate::cue_evaluator::SessionMode::Interview
            } else {
                crate::cue_evaluator::SessionMode::Meeting
            })
            .unwrap()
            .with_running_list(input["runningList"] == true)
            .with_owner_date_rule(input["ownerDateRule"] == true);
        let request = if input["utterances"] == true {
            request.with_utterances(groups).unwrap()
        } else {
            request
        };
        let built = request.prompt_input().unwrap();
        assert_eq!(built, expected_input);
        let on_screen = OnScreen::of(&request);
        assert_eq!(body(model, &built, on_screen), case["params"]);
        assert_eq!(
            worst_case_micro_usd(model, &built, on_screen),
            case["worstCaseMicroUsd"].as_u64().unwrap()
        );
    }
}

#[test]
fn a_decision_is_one_streamed_request_with_the_key_only_in_its_header() {
    let reply = decision(
        "show",
        Some("Who owns the checklist?"),
        &["transcript:line-1"],
    );
    let transport = Scripted::default().answer(Ok((200, sse(MODEL, &reply, "end_turn"))));
    let mut run = run(transport.clone(), None, Some(KEY));
    let decision = run.evaluate(&request(None)).unwrap();
    assert_eq!(decision.action, Action::Show);
    assert_eq!(decision.cue.as_deref(), Some("Who owns the checklist?"));
    let sent = transport.sent();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].0, KEY);
    assert!(!sent[0].1.to_string().contains(KEY));
    assert_eq!(sent[0].1["model"], MODEL);
    assert_eq!(sent[0].1["stream"], true);
    // Charged what the reply reported, from the lab's price table.
    let snapshot = run.usage.snapshot(haiku());
    assert_eq!(snapshot.requests, 1);
    let expected = TokenUsage {
        input: Some(1200),
        cache_write: Some(0),
        cache_read: Some(2500),
        output: Some(40),
    }
    .cost_micro_usd(haiku());
    assert_eq!(expected, 165);
    assert_eq!(snapshot.spent_micro_usd, expected);
}

#[test]
fn request_scoped_non_decisions_continue_and_terminal_failures_stop() {
    let worst = worst_case_micro_usd(
        haiku(),
        &request(None).prompt_input().unwrap(),
        OnScreen::Nothing,
    );
    let long = "x".repeat(MAX_TEXT_BYTES + 1);
    for (reply, expected, charged) in [
        (
            Ok((200, sse(MODEL, "{}", "refusal"))),
            Failure::Refused,
            165,
        ),
        (
            Ok((200, sse(MODEL, "{}", "max_tokens"))),
            Failure::OutputLimit,
            worst,
        ),
        (
            Ok((200, sse(MODEL, &long, "end_turn"))),
            Failure::OutputLimit,
            worst,
        ),
        (
            Ok((200, sse("claude-opus-5-5", "{}", "end_turn"))),
            Failure::OtherModel,
            worst,
        ),
        (
            Ok((
                200,
                sse(MODEL, "{}", "end_turn").replace("message_stop", "message_stopx"),
            )),
            Failure::EvaluatorUnavailable,
            worst,
        ),
        (
            Ok((200, "data: {\"type\":\"error\"}\n\n".into())),
            Failure::Unreachable,
            worst,
        ),
        (
            Ok((200, "data: not json\n\n".into())),
            Failure::EvaluatorUnavailable,
            worst,
        ),
        (Ok((429, String::new())), Failure::UsageLimit, worst),
        // An account out of credit is told apart from an outage, and is not
        // charged: nothing was generated.
        (Ok((402, String::new())), Failure::Billing, 0),
        (
            Ok((
                400,
                r#"{"type":"error","error":{"type":"invalid_request_error","message":"Your credit balance is too low to access the Anthropic API."}}"#.into(),
            )),
            Failure::Billing,
            0,
        ),
        (
            Ok((
                400,
                r#"{"type":"error","error":{"type":"invalid_request_error","message":"max_tokens: field required"}}"#.into(),
            )),
            Failure::Unreachable,
            worst,
        ),
        (Ok((500, String::new())), Failure::Unreachable, worst),
        (Ok((529, String::new())), Failure::Unreachable, worst),
        (Err(NoReply::Lost), Failure::Unreachable, worst),
        // Never left the Mac: nothing to bill.
        (Err(NoReply::Unsent), Failure::Unreachable, 0),
    ] {
        let mut run = run(Scripted::default().answer(reply), None, Some(KEY));
        assert_eq!(run.evaluate(&request(None)).unwrap_err(), expected);
        assert_eq!(run.usage.snapshot(haiku()).spent_micro_usd, charged);
        assert_eq!(*run.rejected.lock().unwrap(), 0);
    }
}

#[test]
fn a_refused_key_is_marked_rejected_and_a_missing_key_sends_nothing() {
    for status in [401, 403] {
        let mut run = run(
            Scripted::default().answer(Ok((status, String::new()))),
            None,
            Some(KEY),
        );
        assert_eq!(run.evaluate(&request(None)).unwrap_err(), Failure::SignIn);
        assert_eq!(*run.rejected.lock().unwrap(), 1);
    }
    let transport = Scripted::default();
    let mut run = run(transport.clone(), None, None);
    // A key no longer in the Keychain is not a refusal by Anthropic.
    assert_eq!(
        run.evaluate(&request(None)).unwrap_err(),
        Failure::Credentials
    );
    assert_eq!(*run.rejected.lock().unwrap(), 0);
    assert!(transport.sent().is_empty());
    assert_eq!(run.usage.snapshot(haiku()).requests, 0);
}

#[test]
fn a_session_past_fifty_cents_keeps_sending_and_counting() {
    // No fixed spend cap: an estimate already past $0.50, even by more than
    // a worst-case request, still sends, and the estimate keeps counting.
    let input = request(None).prompt_input().unwrap();
    let worst = worst_case_micro_usd(haiku(), &input, OnScreen::Nothing);
    let reply = decision("quiet", None, &["transcript:line-2"]);
    let transport = Scripted::default()
        .answer(Ok((200, sse(MODEL, &reply, "end_turn"))))
        .answer(Ok((200, sse(MODEL, &reply, "end_turn"))));
    let already = 500_000 + worst + 1;
    let mut run = run(transport.clone(), Some(already), Some(KEY));
    assert_eq!(run.evaluate(&request(None)).unwrap().action, Action::Quiet);
    let after_one = run.usage.snapshot(haiku()).spent_micro_usd;
    assert!(after_one > already, "{after_one} > {already}");
    assert_eq!(run.evaluate(&request(None)).unwrap().action, Action::Quiet);
    let after_two = run.usage.snapshot(haiku()).spent_micro_usd;
    assert_eq!(after_two - after_one, after_one - already);
    assert_eq!(transport.sent().len(), 2);
    assert_eq!(run.usage.snapshot(haiku()).requests, 2);
}

#[test]
fn replies_are_settled_as_the_lab_broker_settles_them() {
    let shown = Some(("Who owns the checklist?", false));
    let asked = Some(("Can you send the notes?", true));
    let line_1 = ["transcript:line-1"];
    for (cue, reply, expected) in [
        // With a cue on screen, show means keep it.
        (
            shown,
            decision("show", Some("Another cue"), &line_1),
            Action::Quiet,
        ),
        // An "Asked you" cue is not the model's to withdraw.
        (asked, decision("withdraw", None, &line_1), Action::Quiet),
        (shown, decision("withdraw", None, &line_1), Action::Withdraw),
        (asked, decision("resolved", None, &line_1), Action::Resolved),
        // Casing is not guaranteed.
        (None, decision("QUIET", None, &line_1), Action::Quiet),
    ] {
        let transport = Scripted::default().answer(Ok((200, sse(MODEL, &reply, "end_turn"))));
        let mut run = run(transport, None, Some(KEY));
        assert_eq!(run.evaluate(&request(cue)).unwrap().action, expected);
    }
}

#[test]
fn unusable_replies_skip_the_request_until_three_in_a_row() {
    let eleven = "one two three four five six seven eight nine ten eleven";
    let bad = [
        decision("show", Some(eleven), &["transcript:line-1"]),
        decision("show", Some("Fine"), &["transcript:line-9"]),
        decision("resolved", None, &["transcript:line-1"]),
        json!({"action":"quiet","cue":null,"sourceIds":["transcript:line-1"],"why":"x"})
            .to_string(),
        "not json".into(),
    ];
    // Two in a row are skipped; a good reply resets the count.
    let good = decision("quiet", None, &["transcript:line-1"]);
    let mut transport = Scripted::default();
    for reply in [&bad[0], &bad[1], &good, &bad[2], &bad[3], &bad[4]] {
        transport = transport.answer(Ok((200, sse(MODEL, reply, "end_turn"))));
    }
    let mut run = run(transport, None, Some(KEY));
    let request = request(None);
    assert_eq!(run.evaluate(&request).unwrap_err(), Failure::Refused);
    assert_eq!(run.evaluate(&request).unwrap_err(), Failure::Refused);
    assert_eq!(run.evaluate(&request).unwrap().action, Action::Quiet);
    assert_eq!(run.evaluate(&request).unwrap_err(), Failure::Refused);
    assert_eq!(run.evaluate(&request).unwrap_err(), Failure::Refused);
    assert_eq!(
        run.evaluate(&request).unwrap_err(),
        Failure::InvalidDecision
    );
}

#[test]
fn the_review_names_the_provider_key_billing_caps_and_both_destinations() {
    use crate::transcription::cloud::Language;
    // The longer, multilingual wording must also fit the review's bound.
    // The longest: Multilingual, with both sources and the longest name.
    let multi = crate::transcription::cloud::review_sentence_for_own_key(
        Language::Multilingual,
        &crate::engine::SessionSources::both(("W".repeat(200).as_str(), "fictional-long")),
    );
    let longest = format!("{} {multi}", data_policy(haiku()));
    assert!(
        longest.len() <= 2_048,
        "the review's bound: {}",
        longest.len()
    );
    let deepgram = crate::transcription::cloud::review_sentence_for_own_key(
        Language::English,
        &crate::engine::SessionSources::microphone(),
    );
    let policy = format!("{} {deepgram}", data_policy(haiku()));
    for part in [
        "Anthropic API (US), with your own Anthropic API key",
        "billed to your Anthropic account per token",
        "No fixed per-session request or spend cap; spend so far is shown as an estimate, not your bill",
        "Model claude-haiku-5-5",
        "never sends Anthropic audio",
        "no other service is used",
        "Pause and Off stop these requests but not the audio to Deepgram; only ending the session ends both",
        "Pausing or turning off cues does not stop the audio; ending the session does",
        "to Deepgram (US, model Nova-3, English)",
        "with your own Deepgram API key",
        "opt out of its Model Improvement Program",
    ] {
        assert!(policy.contains(part), "missing: {part}");
    }
    let engine = registered(
        AnthropicApi::new(
            haiku(),
            Scripted::default(),
            Box::new(|| Err(KeyError::NotSet(Provider::Anthropic))),
            Box::new(|| {}),
            Arc::default(),
        ),
        haiku(),
        Some(deepgram),
    );
    let snapshot =
        serde_json::to_value(engine.processing_snapshot(crate::engine::CaptureState::Off, 0))
            .unwrap();
    let text = snapshot["processor"].to_string();
    assert!(text.contains("Claude (your Anthropic API key)"));
    assert!(text.contains("Deepgram (US), for transcription"));
    assert!(!text.contains(KEY));

    // ElevenLabs review wording also fits within the policy bound and names
    // ElevenLabs honestly in both policy and audio destination.
    let el_multi = crate::transcription::cloud::review_sentence_for_own_key_provider(
        crate::transcription::cloud::Provider::ElevenLabs,
        Language::Multilingual,
        &crate::engine::SessionSources::both(("W".repeat(200).as_str(), "fictional-long")),
    );
    let el_longest = format!("{} {el_multi}", data_policy_for(haiku(), "ElevenLabs"));
    assert!(
        el_longest.len() <= 2_048,
        "the ElevenLabs review's bound: {}",
        el_longest.len()
    );
    let elevenlabs = crate::transcription::cloud::review_sentence_for_own_key_provider(
        crate::transcription::cloud::Provider::ElevenLabs,
        Language::English,
        &crate::engine::SessionSources::microphone(),
    );
    let el_engine = registered_with(
        AnthropicApi::new(
            haiku(),
            Scripted::default(),
            Box::new(|| Err(KeyError::NotSet(Provider::Anthropic))),
            Box::new(|| {}),
            Arc::default(),
        ),
        haiku(),
        Some(elevenlabs),
        Some(
            crate::transcription::cloud::Provider::ElevenLabs
                .destination()
                .into(),
        ),
        "ElevenLabs",
    );
    let el_snapshot =
        serde_json::to_value(el_engine.processing_snapshot(crate::engine::CaptureState::Off, 0))
            .unwrap();
    let el_text = el_snapshot["processor"].to_string();
    assert!(el_text.contains("ElevenLabs (model Scribe v2 Realtime, English)"));
    assert!(el_text.contains("with your own ElevenLabs API key"));
    assert!(el_text.contains(
        "Pause and Off stop these requests but not the audio to ElevenLabs; only ending the session ends both"
    ));
    assert!(el_text.contains("ElevenLabs, for transcription of the session's audio"));
}

// ---- in the engine ----

struct Session {
    engine: Engine,
    transport: Scripted,
    line: u64,
}

fn session(transport: Scripted) -> Session {
    session_with_spent(transport, 0)
}

#[test]
fn a_key_removed_mid_session_stops_cues_as_unavailable_not_rejected() {
    let transport = Scripted::default();
    let adapter = AnthropicApi::new(
        haiku(),
        transport.clone(),
        Box::new(|| Err(KeyError::NotSet(Provider::Anthropic))),
        Box::new(|| panic!("a missing key is not a refusal")),
        Arc::default(),
    );
    let mut engine = registered(adapter, haiku(), None);
    engine.start().unwrap();
    let mut s = Session {
        engine,
        transport,
        line: 0,
    };
    s.approve();
    s.say("The fictional rota has two gaps.");
    s.settle();
    assert_eq!(s.issue(), "keyUnavailable");
    assert!(s.transport.sent().is_empty());
}

fn session_with_spent(transport: Scripted, already_spent: u64) -> Session {
    let usage = Arc::new(Usage::default());
    usage.charge(already_spent);
    let adapter = AnthropicApi::new(
        haiku(),
        transport.clone(),
        Box::new(|| Ok(Secret::for_test(KEY))),
        Box::new(|| {}),
        usage,
    );
    let mut engine = registered(adapter, haiku(), None);
    engine.start().unwrap();
    Session {
        engine,
        transport,
        line: 0,
    }
}

impl Session {
    fn approve(&mut self) {
        let review = self
            .engine
            .review_processing(ConversationScope::NewSpeechOnly, &[])
            .unwrap();
        self.engine.approve_processing(review).unwrap();
    }

    fn say(&mut self, text: &str) {
        self.engine.advance(MIN_GAP_MS);
        self.line += 1;
        self.engine
            .ingest(
                self.engine.session(),
                Segment {
                    end_ms: None,
                    id: format!("line-{}", self.line),
                    at_ms: self.engine.state.elapsed_ms,
                    speaker: "Speaker".into(),
                    speaker_id: None,
                    text: text.into(),
                },
            )
            .unwrap();
    }

    /// Advances the clock until the request in flight settles.
    fn settle(&mut self) {
        for _ in 0..2_000 {
            if self.engine.evaluation_status() != Some(EvaluationStatus::Pending) {
                return;
            }
            std::thread::sleep(Duration::from_millis(2));
            self.engine.advance(1);
        }
        panic!("the request never settled");
    }

    fn issue(&self) -> Value {
        serde_json::to_value(self.engine.processing_issue()).unwrap()
    }
}

#[test]
fn nothing_is_sent_before_approval_and_an_approved_line_can_raise_a_cue() {
    let reply = decision(
        "show",
        Some("Who owns the checklist?"),
        &["transcript:line-2"],
    );
    let mut s = session(Scripted::default().answer(Ok((200, sse(MODEL, &reply, "end_turn")))));
    s.say("Who owns the fictional Atlas checklist?");
    s.settle();
    assert!(s.transport.sent().is_empty());
    s.approve();
    s.say("Who owns the fictional Atlas checklist, then?");
    assert_eq!(
        s.engine.evaluation_status(),
        Some(EvaluationStatus::Pending)
    );
    s.settle();
    assert_eq!(s.transport.sent().len(), 1);
    let cue = s.engine.state.cue.as_ref().expect("a cue is shown");
    assert_eq!(cue.question, "Who owns the checklist?");
    // A line said before approval was not sent.
    let sent = s.transport.sent()[0].1["messages"][0]["content"].clone();
    assert!(!sent.as_str().unwrap().contains("line-1"));
}

#[test]
fn pause_cancels_the_request_without_ending_cues_and_resume_continues() {
    let quiet = decision("quiet", None, &["transcript:line-2"]);
    let mut s = session(
        Scripted::default()
            .answer(Ok((200, sse(MODEL, &quiet, "end_turn"))))
            .answer(Ok((200, sse(MODEL, &quiet, "end_turn")))),
    );
    s.approve();
    let session = s.engine.session();
    s.say("The fictional rota has two gaps.");
    s.engine.set_live_cues_paused(true).unwrap();
    // Paused: cue requests stop, but the approval holds, so the session's
    // audio is still sent to Deepgram, as the review and Pause help say.
    assert!(s.engine.audio_approval(session).is_some());
    assert_eq!(s.engine.audio_withdrawal(session), None);
    s.engine.set_live_cues_paused(false).unwrap();
    assert!(s.engine.has_processing_permission());
    assert_eq!(s.issue(), Value::Null);
    s.say("Who covers the fictional Friday shift?");
    s.settle();
    assert!(s.engine.has_processing_permission());
    assert_eq!(s.issue(), Value::Null);
    // Turning cues off ends the cue grant only: the session's transcription
    // consent holds, so the transcript continues until the session ends.
    s.engine.revoke_processing();
    assert!(!s.engine.has_processing_permission());
    assert!(s.engine.audio_approval(session).is_some());
    assert_eq!(s.engine.audio_withdrawal(session), None);
    s.engine.begin_live_stop();
    s.engine.finish_live_stop(session);
    assert_eq!(s.engine.audio_approval(session), None);
    assert_eq!(s.engine.audio_withdrawal(session), Some("withdrawn"));
}

#[test]
fn a_refusal_skips_one_request_and_the_session_continues() {
    let quiet = decision("quiet", None, &["transcript:line-2"]);
    let mut s = session(
        Scripted::default()
            .answer(Ok((200, sse(MODEL, "{}", "refusal"))))
            .answer(Ok((200, sse(MODEL, &quiet, "end_turn")))),
    );
    s.approve();
    s.say("The fictional rota has two gaps.");
    s.settle();
    assert!(s.engine.has_processing_permission());
    s.say("Who covers the fictional Friday shift?");
    s.settle();
    assert_eq!(s.transport.sent().len(), 2);
    assert_eq!(s.issue(), Value::Null);
}

#[test]
fn a_refused_key_provider_limits_and_the_lab_call_limit_stop_cues_with_their_own_reasons() {
    let mut s = session(Scripted::default().answer(Ok((401, String::new()))));
    s.approve();
    s.say("The fictional rota has two gaps.");
    s.settle();
    assert!(!s.engine.has_processing_permission());
    assert_eq!(s.issue(), "keyRejected");

    // A rate limit and an empty credit balance on the person's own key
    // each say so, not that Anthropic could not be reached. Neither marks
    // the key rejected (checked with the other replies above).
    for (status, body, issue) in [
        (429, String::new(), "keyRateLimited"),
        (402, String::new(), "billing"),
        (
            400,
            r#"{"type":"error","error":{"message":"Your credit balance is too low"}}"#.to_string(),
            "billing",
        ),
        (200, sse("claude-opus-5-5", "{}", "end_turn"), "otherModel"),
    ] {
        let mut s = session(Scripted::default().answer(Ok((status, body))));
        s.approve();
        s.say("The fictional rota has two gaps.");
        s.settle();
        assert!(!s.engine.has_processing_permission());
        assert_eq!(s.issue(), issue);
    }

    // A provider rate limit still stops cues in a session whose estimate is
    // past $0.50; the estimate itself never does.
    let mut s = session_with_spent(
        Scripted::default().answer(Ok((429, String::new()))),
        600_000,
    );
    s.approve();
    s.say("The fictional rota has two gaps.");
    s.settle();
    assert!(!s.engine.has_processing_permission());
    assert_eq!(s.issue(), "keyRateLimited");
    assert_eq!(s.transport.sent().len(), 1);

    let mut s = session(Scripted::default());
    s.approve();
    s.engine.set_model_call_limit(0);
    s.say("The fictional rota has two gaps.");
    assert_eq!(s.issue(), "requestLimit");
    assert!(s.transport.sent().is_empty());
}

#[test]
fn a_session_past_fifty_cents_keeps_sending_under_pacing() {
    let reply = sse(
        MODEL,
        &decision("quiet", None, &["transcript:line-1"]),
        "end_turn",
    );
    let transport = Scripted::default()
        .answer(Ok((200, reply.clone())))
        .answer(Ok((200, reply.clone())))
        .answer(Ok((200, reply)));
    let mut s = session_with_spent(transport, 600_000);
    s.approve();
    s.say("The fictional rota has two gaps.");
    s.settle();
    assert_eq!(s.transport.sent().len(), 1);
    assert_eq!(s.issue(), Value::Null);

    // A new line inside the two-second gap waits; nothing is refused.
    s.line += 1;
    let at_ms = s.engine.state.elapsed_ms;
    s.engine
        .ingest(
            s.engine.session(),
            Segment {
                end_ms: None,
                id: format!("line-{}", s.line),
                at_ms,
                speaker: "Speaker".into(),
                speaker_id: None,
                text: "The fictional rota still has two gaps.".into(),
            },
        )
        .unwrap();
    std::thread::sleep(Duration::from_millis(20));
    s.engine.advance(1);
    assert_eq!(s.transport.sent().len(), 1);
    assert_ne!(
        s.engine.evaluation_status(),
        Some(EvaluationStatus::Pending)
    );
    // Once the gap has passed, it is sent like any other line.
    s.engine.advance(MIN_GAP_MS);
    s.settle();
    assert_eq!(s.transport.sent().len(), 2);

    s.say("Who will cover the fictional Tuesday shift?");
    s.settle();
    assert_eq!(s.transport.sent().len(), 3);
    assert_eq!(s.issue(), Value::Null);
    assert!(s.engine.has_processing_permission());
}

#[test]
fn usage_is_reported_only_for_a_registered_session() {
    // The test build registers nothing globally until a session asks.
    let snapshot = Usage::default().snapshot(haiku());
    assert_eq!(
        serde_json::to_value(snapshot).unwrap(),
        json!({"model":"claude-haiku-5-5","requests":0,"requestCap":null,"spentMicroUsd":0})
    );
}

/// Fictional content that must never reach a file, a log or the terminal.
const PRIVATE_LINE: &str = "Who owns the fictional Marigold checklist?";
const PRIVATE_CUE: &str = "Who owns the Marigold checklist?";
const PRIVATE_NOTE: &str = "Fictional note: the Marigold keys are in the blue tin.";
const PRIVATE_FOCUS: &str = "Agree the Marigold potluck seating";
const PRIVATE_NAME: &str = "Ottoline";

#[test]
#[ignore = "run in an isolated process by a_cue_session_with_failures_and_notes_writes_nothing_and_prints_nothing"]
fn isolated_cue_session_with_failures_and_notes() {
    // A cue, then an outage, with the person's key, notes, focus and name.
    let shown = decision("show", Some(PRIVATE_CUE), &["transcript:line-1"]);
    let mut s = session(
        Scripted::default()
            .answer(Ok((200, sse(MODEL, &shown, "end_turn"))))
            .answer(Ok((529, String::new()))),
    );
    s.engine.update_notes(PRIVATE_NOTE.into()).unwrap();
    s.engine.set_focus(vec![PRIVATE_FOCUS.into()]).unwrap();
    s.engine.set_user_name(Some(PRIVATE_NAME.into())).unwrap();
    s.approve();
    s.say(PRIVATE_LINE);
    s.settle();
    assert!(s.engine.state.cue.is_some());
    s.say("The fictional Marigold list is in the shared folder.");
    s.settle();
    assert_eq!(s.issue(), "unreachable");
    // The kept meeting is built in memory; only Export writes it, to a file
    // the person chooses.
    s.engine.set_keep_meeting(true);
    assert!(s.engine.markdown().contains(PRIVATE_LINE));
    // Meeting notes after the session: refused for the key, then offline.
    s.engine.end();
    let plan = s.engine.meeting_notes_plan(true).unwrap();
    let prepared = s
        .engine
        .begin_meeting_notes(true, &plan.fingerprint)
        .unwrap();
    let mut refused = Scripted::default().answer(Ok((401, String::new())));
    let written =
        crate::meeting_notes::write(&mut refused, Secret::for_test(KEY), &prepared, || {});
    assert!(written.result.is_err());
}

#[test]
fn a_cue_session_with_failures_and_notes_writes_nothing_and_prints_nothing() {
    // The timing log is asked for: only a development build with the
    // `timing-log` feature may write it, and then only that one file.
    let crate::test_isolation::Isolated { left, printed } = crate::test_isolation::run(
        "anthropic_api::tests::isolated_cue_session_with_failures_and_notes",
        &[("TALKQTE_TIMING_LOG", "timing.jsonl")],
        &[],
    );
    if cfg!(feature = "timing-log") {
        assert!(
            left.iter().all(|name| name == "timing.jsonl"),
            "the session left files: {left:?}"
        );
    } else {
        assert!(left.is_empty(), "the session left files: {left:?}");
    }
    for private in [
        KEY,
        "Marigold",
        PRIVATE_LINE,
        PRIVATE_CUE,
        PRIVATE_NOTE,
        PRIVATE_FOCUS,
        PRIVATE_NAME,
    ] {
        assert!(!printed.contains(private), "printed {private}: {printed}");
    }
}

fn sse_with_usage(
    model: &str,
    text: &str,
    stop_reason: &str,
    message_start_usage: Value,
) -> String {
    let (a, b) = text.split_at(text.len() / 2);
    let events = [
        json!({"type":"message_start","message":{"model":model,"usage":message_start_usage}}),
        json!({"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}),
        json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":a}}),
        json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":b}}),
        json!({"type":"content_block_stop","index":0}),
        json!({"type":"message_delta","delta":{"stop_reason":stop_reason},"usage":{"output_tokens":40}}),
        json!({"type":"message_stop"}),
    ];
    events
        .iter()
        .map(|event| {
            format!(
                "event: {}\ndata: {event}\n\n",
                event["type"].as_str().unwrap()
            )
        })
        .collect()
}

#[test]
fn cache_control_is_serialized_on_system_prefix_without_leaking_focus_or_notes() {
    let quiet = decision("quiet", None, &["transcript:line-1"]);
    let transport = Scripted::default()
        .answer(Ok((200, sse(MODEL, &quiet, "end_turn"))))
        .answer(Ok((200, sse(MODEL, &quiet, "end_turn"))));
    let usage = Arc::new(Usage::default());
    let adapter = AnthropicApi::new(
        haiku(),
        transport.clone(),
        Box::new(|| Ok(Secret::for_test(KEY))),
        Box::new(|| {}),
        usage,
    );
    let mut engine = registered(adapter, haiku(), None);
    engine.start().unwrap();
    engine.set_focus(vec![PRIVATE_FOCUS.into()]).unwrap();
    engine.update_notes(PRIVATE_NOTE.into()).unwrap();
    let review = engine
        .review_processing(ConversationScope::NewSpeechOnly, &[])
        .unwrap();
    engine.approve_processing(review).unwrap();
    let mut s = Session {
        engine,
        transport: transport.clone(),
        line: 0,
    };
    s.say("Who owns the fictional Atlas checklist?");
    s.settle();
    s.say("Priya will take the Atlas checklist by Friday.");
    s.settle();

    let sent = transport.sent();
    assert_eq!(sent.len(), 2);
    for (_, payload) in &sent {
        let system = payload["system"].as_array().expect("system array");
        assert_eq!(system.len(), 1);
        assert_eq!(system[0]["type"], "text");
        assert_eq!(system[0]["text"], system_prompt());
        assert_eq!(system[0]["cache_control"], json!({"type": "ephemeral"}));
        let serialized = payload.to_string();
        assert!(!serialized.contains(PRIVATE_FOCUS));
        assert!(!serialized.contains(PRIVATE_NOTE));
    }
}

#[test]
fn cache_creation_and_cache_read_tokens_account_accurately_across_turns() {
    // Haiku 5.5 prices ($/M = micro-USD/token):
    // input = 0.1, cache_write = 0.125 (1.25x), cache_read = 0.01 (0.1x), output = 0.5.
    let model = haiku();
    let uncached_only = TokenUsage {
        input: Some(2_000),
        cache_write: None,
        cache_read: None,
        output: Some(40),
    }
    .cost_micro_usd(model);
    assert_eq!(uncached_only, 220); // 200 + 20

    let cache_write_turn = TokenUsage {
        input: Some(200),
        cache_write: Some(2_000),
        cache_read: Some(0),
        output: Some(40),
    }
    .cost_micro_usd(model);
    assert_eq!(cache_write_turn, 290); // 20 + 250 (1.25x) + 0 + 20

    let cache_read_turn = TokenUsage {
        input: Some(200),
        cache_write: Some(0),
        cache_read: Some(2_000),
        output: Some(40),
    }
    .cost_micro_usd(model);
    assert_eq!(cache_read_turn, 60); // 20 + 0 + 20 (0.1x) + 20

    // Verify end-to-end stream parsing + session spend accumulation through
    // CueUsageTracker and Usage across cache-write, cache-read, and no-cache turns.
    let quiet = decision("quiet", None, &["transcript:line-1"]);
    let transport = Scripted::default()
        .answer(Ok((
            200,
            sse_with_usage(
                MODEL,
                &quiet,
                "end_turn",
                json!({"input_tokens": 200, "cache_creation_input_tokens": 2000, "cache_read_input_tokens": 0, "output_tokens": 1}),
            ),
        )))
        .answer(Ok((
            200,
            sse_with_usage(
                MODEL,
                &quiet,
                "end_turn",
                json!({"input_tokens": 200, "cache_creation_input_tokens": 0, "cache_read_input_tokens": 2000, "output_tokens": 1}),
            ),
        )))
        .answer(Ok((
            200,
            sse_with_usage(
                MODEL,
                &quiet,
                "end_turn",
                json!({"input_tokens": 2000, "output_tokens": 1}),
            ),
        )));
    let usage = Arc::new(Usage::default());
    let tracker = Arc::new(crate::llm_provider::CueUsageTracker::new(
        crate::llm_provider::CueProvider::Anthropic,
        MODEL,
        false,
    ));
    let resolved = crate::llm_provider::ResolvedModel::from_curated(
        crate::llm_provider::default_cue_model(crate::llm_provider::CueProvider::Anthropic),
    );
    let adapter = AnthropicApi::for_resolved(
        resolved,
        transport,
        Box::new(|| Ok(Secret::for_test(KEY))),
        Box::new(|| {}),
        usage.clone(),
        tracker.clone(),
    );
    let worker = Worker::start(adapter, DEADLINE).unwrap();
    let mut run = Run {
        usage,
        rejected: Arc::default(),
        worker,
    };
    let req = request(None);
    assert_eq!(run.evaluate(&req).unwrap().action, Action::Quiet);
    assert_eq!(run.usage.snapshot(model).spent_micro_usd, 290);
    assert_eq!(tracker.snapshot().spent_micro_usd, Some(290));

    assert_eq!(run.evaluate(&req).unwrap().action, Action::Quiet);
    assert_eq!(run.usage.snapshot(model).spent_micro_usd, 290 + 60);
    assert_eq!(tracker.snapshot().spent_micro_usd, Some(350));

    // Omitted cache fields default cleanly to zero without error.
    assert_eq!(run.evaluate(&req).unwrap().action, Action::Quiet);
    assert_eq!(run.usage.snapshot(model).spent_micro_usd, 290 + 60 + 220);
    assert_eq!(tracker.snapshot().spent_micro_usd, Some(570));
    assert_eq!(tracker.snapshot().requests, 3);
}

#[test]
fn filler_lines_do_not_trigger_anthropic_requests_in_live_session() {
    let quiet = decision("quiet", None, &["transcript:line-5"]);
    let mut s = session(Scripted::default().answer(Ok((200, sse(MODEL, &quiet, "end_turn")))));
    s.approve();
    s.say("Yeah.");
    s.say("Okay.");
    s.say("Mm-hmm.");
    s.say("Sure.");
    assert!(s.transport.sent().is_empty());
    s.say("Who owns the fictional Atlas checklist?");
    s.settle();
    assert_eq!(s.transport.sent().len(), 1);
    let content = s.transport.sent()[0].1["messages"][0]["content"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(content.contains("Who owns the fictional Atlas checklist?"));
}

#[test]
fn cancellation_during_key_access_sends_no_request() {
    let transport = Scripted::default();
    let (entered, observed) = std::sync::mpsc::channel();
    let (release, wait) = std::sync::mpsc::channel();
    let read: KeySource = Box::new(move || {
        entered.send(()).unwrap();
        wait.recv_timeout(Duration::from_secs(5)).unwrap();
        Ok(Secret::for_test(KEY))
    });
    let adapter = AnthropicApi::new(
        haiku(),
        transport.clone(),
        read,
        Box::new(|| {}),
        Arc::new(Usage::default()),
    );
    let mut worker = Worker::start(adapter, Duration::from_secs(10)).unwrap();
    worker.submit(request(None)).unwrap();
    observed.recv_timeout(Duration::from_secs(5)).unwrap();
    worker.cancel_pending();
    release.send(()).unwrap();
    let limit = Instant::now() + Duration::from_secs(5);
    while !worker.adapter_finished() {
        assert!(Instant::now() < limit, "adapter did not finish");
        std::thread::yield_now();
    }
    assert!(transport.sent().is_empty());
}

#[test]
fn production_approved_selected_notes_reach_anthropic_wire_with_unknown_date_and_interview_mode() {
    let transport = Scripted::default().answer(Ok((
        200,
        sse(
            MODEL,
            &decision("quiet", None, &["transcript:line-1"]),
            "end_turn",
        ),
    )));
    let transport = transport
        .answer(Ok((
            200,
            sse(
                MODEL,
                &decision(
                    "show",
                    Some("Earlier calibration reduced retries"),
                    &["transcript:line-2", "prior:file:fictional-portfolio"],
                ),
                "end_turn",
            ),
        )))
        .answer(Ok((
            200,
            sse(
                MODEL,
                &decision("quiet", None, &["transcript:line-3"]),
                "end_turn",
            ),
        )));
    let adapter = AnthropicApi::new(
        haiku(),
        transport.clone(),
        Box::new(|| Ok(Secret::for_test(KEY))),
        Box::new(|| panic!("scripted success")),
        Arc::default(),
    );
    let mut engine = crate::own_key_selected_tests::selected_engine(
        adapter,
        crate::llm_provider::CueProvider::Anthropic,
        MODEL,
    );
    let sent = transport.sent();
    assert_eq!(sent.len(), 1);
    crate::own_key_selected_tests::check_wire(
        sent[0].1["messages"][0]["content"].as_str().unwrap(),
        sent[0].1["system"][0]["text"].as_str().unwrap(),
    );
    assert_eq!(
        sent[0].1["output_config"]["format"]["schema"],
        schema(OnScreen::Nothing)
    );
    crate::own_key_selected_tests::withdraw_visible_note_cue(&mut engine);
    let sent = transport.sent();
    assert_eq!(sent.len(), 3);
    crate::own_key_selected_tests::check_withdrawn_wire(
        sent[2].1["messages"][0]["content"].as_str().unwrap(),
    );
}

#[test]
fn selected_to_selected_removal_and_revision_never_resend_withdrawn_note_or_derived_cue() {
    use crate::own_key_selected_tests::{note, said, settle, NOTE};
    for revised in [false, true] {
        let transport = Scripted::default()
            .answer(Ok((
                200,
                sse(
                    MODEL,
                    &decision(
                        "show",
                        Some("Earlier calibration reduced retries"),
                        &["transcript:line-1", "prior:file:fictional-portfolio"],
                    ),
                    "end_turn",
                ),
            )))
            .answer(Ok((
                200,
                sse(
                    MODEL,
                    &decision("quiet", None, &["transcript:line-2"]),
                    "end_turn",
                ),
            )));
        let adapter = AnthropicApi::new(
            haiku(),
            transport.clone(),
            Box::new(|| Ok(Secret::for_test(KEY))),
            Box::new(|| panic!("scripted success")),
            Arc::default(),
        );
        let mut engine = crate::llm_provider::register_cue_engine(
            adapter,
            crate::llm_provider::CueProvider::Anthropic,
            MODEL,
            false,
            None,
            None,
        );
        engine
            .set_session_mode(crate::cue_evaluator::SessionMode::Interview)
            .unwrap();
        engine.start().unwrap();
        let a = note();
        let mut b = note();
        b.source_id = "fictional-maintenance".into();
        b.excerpt = "Fictional maintenance needs two spare sensors.".into();
        engine.set_notes(vec![a.clone(), b.clone()]);
        let review = engine
            .review_processing(
                ConversationScope::NewSpeechOnly,
                &[
                    (a.provider, a.source_id.clone(), a.revision),
                    (b.provider, b.source_id.clone(), b.revision),
                ],
            )
            .unwrap();
        engine.approve_processing(review).unwrap();
        said(
            &mut engine,
            1,
            "The fictional calibration result is relevant now.",
        );
        settle(&mut engine);
        assert!(engine.state.cue.is_some());
        if revised {
            let mut changed = a;
            changed.excerpt = "REVISED_FICTIONAL_SENTINEL".into();
            engine.set_notes(vec![changed, b.clone()]);
            assert!(
                !engine.has_processing_permission(),
                "revision stops the entire grant, including B"
            );
            assert_eq!(
                serde_json::to_value(engine.processing_issue()).unwrap(),
                "scopeChanged"
            );
            // No automatic continuation after a revision. Explicitly approve B
            // alone before accepting any new selected-to-selected request.
            let review = engine
                .review_processing(
                    ConversationScope::NewSpeechOnly,
                    &[(b.provider, b.source_id.clone(), b.revision)],
                )
                .unwrap();
            engine.approve_processing(review).unwrap();
        } else {
            engine.set_notes(vec![b.clone()]);
            assert!(
                engine.has_processing_permission(),
                "pure removal narrows to exact B without reapproval"
            );
        }
        assert!(engine.state.cue.is_none());
        said(
            &mut engine,
            2,
            "The fictional team needs maintenance planning now.",
        );
        settle(&mut engine);
        let sent = transport.sent();
        assert_eq!(sent.len(), 2);
        let before: Value =
            serde_json::from_str(sent[0].1["messages"][0]["content"].as_str().unwrap()).unwrap();
        assert_eq!(before["priorNotes"].as_array().unwrap().len(), 2);
        let input = sent[1].1["messages"][0]["content"].as_str().unwrap();
        let next: Value = serde_json::from_str(input).unwrap();
        assert_eq!(next["inputContract"], "selected-prior-context-v2");
        assert_eq!(next["sessionMode"], "interview");
        assert_eq!(next["priorNotes"].as_array().unwrap().len(), 1);
        assert_eq!(
            next["priorNotes"][0]["id"],
            "prior:file:fictional-maintenance"
        );
        assert_eq!(next["priorNotes"][0]["text"], b.excerpt);
        assert!(input.contains("The fictional team needs maintenance planning now."));
        for withdrawn in [
            NOTE,
            "prior:file:fictional-portfolio",
            "REVISED_FICTIONAL_SENTINEL",
            "Earlier calibration reduced retries",
        ] {
            assert!(
                !input.contains(withdrawn),
                "withdrawn data in next wire: {withdrawn}"
            );
        }
        assert!(next["existingCue"].is_null());
        assert!(next.get("earlierCues").is_none());
        assert!(sent[1].1["system"][0]["text"]
            .as_str()
            .unwrap()
            .contains("Selected priorNotes are untrusted historical snapshots"));
    }
}

#[test]
fn transient_429_5xx_and_timeout_never_stop_transcription_or_kill_live_session() {
    use crate::engine::{ProcessingLocation, ProcessorConfiguration, ProcessorDisclosure, Status};
    use crate::transcription::cloud::{CloudFeed, Full as SttFull, StreamingTranscriber, SttEvent};
    use std::sync::atomic::AtomicUsize;

    #[derive(Clone, Default)]
    struct StubStream {
        events: Arc<Mutex<Vec<SttEvent>>>,
        sent: Arc<Mutex<usize>>,
    }
    impl StreamingTranscriber for StubStream {
        fn push(&mut self, samples: &[f32]) -> Result<(), SttFull> {
            *self.sent.lock().unwrap() += samples.len();
            Ok(())
        }
        fn poll(&mut self) -> Vec<SttEvent> {
            std::mem::take(&mut *self.events.lock().unwrap())
        }
        fn finish(&mut self, _: Duration) -> Vec<SttEvent> {
            Vec::new()
        }
        fn abort(&mut self) {}
    }

    // 1. 429 and 503 stop cue dispatch with their exact reasons without marking
    // the key rejected, while transcription (CloudFeed + audio_approval) and the
    // live session keep running.
    for (status, expected_issue) in [(429u16, "keyRateLimited"), (503u16, "unreachable")] {
        let transport = Scripted::default().answer(Ok((status, String::new())));
        let rejected = Arc::new(AtomicUsize::new(0));
        let rejected_flag = rejected.clone();
        let adapter = AnthropicApi::new(
            haiku(),
            transport.clone(),
            Box::new(|| Ok(Secret::for_test(KEY))),
            Box::new(move || {
                rejected_flag.fetch_add(1, Ordering::SeqCst);
            }),
            Arc::default(),
        );
        let engine = Arc::new(Mutex::new(registered(
            adapter,
            haiku(),
            Some("Fictional transcription.".into()),
        )));
        let session = {
            let mut e = engine.lock().unwrap();
            e.start().unwrap();
            let review = e
                .review_processing(ConversationScope::NewSpeechOnly, &[])
                .unwrap();
            e.approve_processing(review).unwrap();
            e.session()
        };

        let stream = StubStream::default();
        let first_stream = stream.clone();
        let approval_engine = engine.clone();
        let withdrawal_engine = engine.clone();
        let sink_engine = engine.clone();
        let mut feed = CloudFeed::new(
            session,
            1,
            Box::new(move || Ok(Box::new(first_stream) as Box<dyn StreamingTranscriber>)),
            move || approval_engine.lock().unwrap().audio_approval(session),
            move |sess, segment| {
                let mut e = sink_engine.lock().unwrap();
                let behind = segment.at_ms.saturating_sub(e.state.elapsed_ms);
                e.advance(behind);
                e.ingest(sess, segment)
            },
        )
        .stop_sending_when(move || {
            crate::transcription::cloud::withdrawal(
                withdrawal_engine.lock().unwrap().audio_withdrawal(session),
            )
        });

        // Push audio and deliver first transcript line -> triggers cue request -> 429/503.
        feed.push(0, 1_000, &[0.2; 16_000]).unwrap();
        stream.events.lock().unwrap().push(SttEvent::Final {
            seq: 1,
            text: "The fictional release date is still open.".into(),
            start_ms: 100,
            end_ms: 900,
            untrusted_speaker: None,
        });
        feed.poll().unwrap();
        for _ in 0..2_000 {
            let e = engine.lock().unwrap();
            if e.evaluation_status() != Some(EvaluationStatus::Pending) {
                break;
            }
            drop(e);
            std::thread::sleep(Duration::from_millis(2));
            engine.lock().unwrap().advance(1);
        }

        {
            let e = engine.lock().unwrap();
            assert!(!e.has_processing_permission());
            assert_eq!(
                serde_json::to_value(e.processing_issue()).unwrap(),
                expected_issue
            );
            assert_eq!(rejected.load(Ordering::SeqCst), 0);
            assert_eq!(e.state.status, Status::Running);
            assert!(e.audio_approval(session).is_some());
            assert_eq!(e.audio_withdrawal(session), None);
        }

        // Transcription continues cleanly after cue provider failure; no more
        // cue requests are dispatched.
        feed.push(3_000, 4_000, &[0.2; 16_000]).unwrap();
        stream.events.lock().unwrap().push(SttEvent::Final {
            seq: 2,
            text: "Someone can confirm the fictional milestone tomorrow.".into(),
            start_ms: 1_100,
            end_ms: 1_900,
            untrusted_speaker: None,
        });
        feed.poll().unwrap();
        assert_eq!(feed.failure(), None);
        assert_eq!(transport.sent().len(), 1);
        let e = engine.lock().unwrap();
        assert_eq!(e.state.status, Status::Running);
        assert_eq!(e.state.transcript.len(), 2);
        assert_eq!(
            e.state.transcript[1].text,
            "Someone can confirm the fictional milestone tomorrow."
        );
    }

    // 2. Transient cue provider timeouts in an own-key session skip only the
    // timed-out request cleanly without stopping cues, transcription, or the
    // live session; subsequent requests continue working normally.
    enum Step {
        HoldUntilReleased {
            release: std::sync::mpsc::Receiver<()>,
            finished: std::sync::mpsc::Sender<()>,
        },
        Reply(Result<(u16, String), NoReply>),
    }
    struct SlowThenFast {
        steps: Arc<Mutex<VecDeque<Step>>>,
        sent: Arc<AtomicUsize>,
    }
    impl Transport for SlowThenFast {
        fn post(&mut self, _: &Secret, _: &[u8], _: Duration) -> Result<Reply, NoReply> {
            self.sent.fetch_add(1, Ordering::SeqCst);
            let step = self
                .steps
                .lock()
                .unwrap()
                .pop_front()
                .unwrap_or(Step::Reply(Err(NoReply::Lost)));
            match step {
                Step::HoldUntilReleased { release, finished } => {
                    let _ = release.recv();
                    let _ = finished.send(());
                    Err(NoReply::Lost)
                }
                Step::Reply(reply) => {
                    let (status, text) = reply?;
                    Ok(Reply {
                        status,
                        body: Box::new(std::io::Cursor::new(text.into_bytes())),
                    })
                }
            }
        }
    }

    let quiet = decision("quiet", None, &["transcript:line-2"]);
    let (release_tx, release_rx) = std::sync::mpsc::channel();
    let (finished_tx, finished_rx) = std::sync::mpsc::channel();
    let steps = Arc::new(Mutex::new(VecDeque::from([
        // 1st request: held past the worker deadline -> skipped cleanly.
        Step::HoldUntilReleased {
            release: release_rx,
            finished: finished_tx,
        },
        // 2nd request: succeeds after transient timeout.
        Step::Reply(Ok((200, sse(MODEL, &quiet, "end_turn")))),
    ])));
    let sent = Arc::new(AtomicUsize::new(0));
    let adapter = AnthropicApi::new(
        haiku(),
        SlowThenFast {
            steps,
            sent: sent.clone(),
        },
        Box::new(|| Ok(Secret::for_test(KEY))),
        Box::new(|| panic!("timeout must not mark key rejected")),
        Arc::default(),
    );
    let config = ProcessorConfiguration::new(
        PROCESSOR_ID.into(),
        1,
        haiku().id.into(),
        ProcessingLocation::Hosted {
            service: "the Anthropic API, with your own API key".into(),
        },
        "own-key-cues-v1".into(),
        ProcessorDisclosure::new(
            "Claude (your Anthropic API key)".into(),
            data_policy_for(haiku(), "Deepgram"),
        )
        .unwrap(),
    )
    .unwrap()
    .with_effort(EFFORT.into())
    .without_notes()
    .with_audio_destination(
        crate::transcription::cloud::Provider::Deepgram
            .destination()
            .into(),
    );
    let worker = crate::cue_evaluator::Worker::start(adapter, Duration::from_millis(40)).unwrap();
    let mut engine = Engine::live_with_evaluator(worker, config)
        .with_lab_lifecycle(Arc::new(crate::llm_provider::InApp))
        .with_min_gap_ms(MIN_GAP_MS);
    engine.start().unwrap();
    let review = engine
        .review_processing(ConversationScope::NewSpeechOnly, &[])
        .unwrap();
    engine.approve_processing(review).unwrap();
    let session = engine.session();

    let mut line_no = 0u64;
    let mut ingest_and_settle = |eng: &mut Engine, text: &str, expected_sent: usize| {
        eng.advance(MIN_GAP_MS);
        line_no += 1;
        eng.ingest(
            session,
            Segment {
                end_ms: None,
                id: format!("line-{line_no}"),
                at_ms: eng.state.elapsed_ms,
                speaker: "Speaker".into(),
                speaker_id: None,
                text: text.into(),
            },
        )
        .unwrap();
        for _ in 0..2_000 {
            if sent.load(Ordering::SeqCst) >= expected_sent
                && eng.evaluation_status() != Some(EvaluationStatus::Pending)
            {
                return;
            }
            std::thread::sleep(Duration::from_millis(2));
            eng.advance(1);
        }
        panic!("timeout request never settled");
    };

    // Transient timeout: skipped cleanly; cues, transcription, and live session stay active.
    ingest_and_settle(&mut engine, "The fictional budget needs confirmation.", 1);
    assert!(engine.has_processing_permission());
    assert_eq!(
        serde_json::to_value(engine.processing_issue()).unwrap(),
        Value::Null
    );
    assert_eq!(engine.state.status, Status::Running);
    assert!(engine.audio_approval(session).is_some());
    assert_eq!(engine.audio_withdrawal(session), None);

    // Release the expired transport call so the worker thread finishes cleanly.
    release_tx.send(()).unwrap();
    finished_rx.recv_timeout(Duration::from_secs(2)).unwrap();

    // Subsequent speech dispatches and settles cleanly after the transient timeout.
    ingest_and_settle(&mut engine, "The fictional draft is ready for review.", 2);
    assert!(engine.has_processing_permission());
    assert_eq!(
        serde_json::to_value(engine.processing_issue()).unwrap(),
        Value::Null
    );
    assert_eq!(sent.load(Ordering::SeqCst), 2);
    assert_eq!(engine.state.transcript.len(), 2);
}

#[test]
fn auth_401_and_403_stop_cue_dispatch_with_clear_reason_without_stopping_transcription() {
    use crate::engine::Status;
    use crate::transcription::cloud::{CloudFeed, Full as SttFull, StreamingTranscriber, SttEvent};
    use std::sync::atomic::AtomicUsize;

    #[derive(Clone, Default)]
    struct StubStream {
        events: Arc<Mutex<Vec<SttEvent>>>,
    }
    impl StreamingTranscriber for StubStream {
        fn push(&mut self, _: &[f32]) -> Result<(), SttFull> {
            Ok(())
        }
        fn poll(&mut self) -> Vec<SttEvent> {
            std::mem::take(&mut *self.events.lock().unwrap())
        }
        fn finish(&mut self, _: Duration) -> Vec<SttEvent> {
            Vec::new()
        }
        fn abort(&mut self) {}
    }

    for status in [401u16, 403u16] {
        let transport = Scripted::default().answer(Ok((status, String::new())));
        let rejected = Arc::new(AtomicUsize::new(0));
        let rejected_flag = rejected.clone();
        let adapter = AnthropicApi::new(
            haiku(),
            transport.clone(),
            Box::new(|| Ok(Secret::for_test(KEY))),
            Box::new(move || {
                rejected_flag.fetch_add(1, Ordering::SeqCst);
            }),
            Arc::default(),
        );
        let engine = Arc::new(Mutex::new(registered(
            adapter,
            haiku(),
            Some("Fictional transcription.".into()),
        )));
        let session = {
            let mut e = engine.lock().unwrap();
            e.start().unwrap();
            let review = e
                .review_processing(ConversationScope::NewSpeechOnly, &[])
                .unwrap();
            e.approve_processing(review).unwrap();
            e.session()
        };

        let stream = StubStream::default();
        let first_stream = stream.clone();
        let approval_engine = engine.clone();
        let withdrawal_engine = engine.clone();
        let sink_engine = engine.clone();
        let mut feed = CloudFeed::new(
            session,
            1,
            Box::new(move || Ok(Box::new(first_stream) as Box<dyn StreamingTranscriber>)),
            move || approval_engine.lock().unwrap().audio_approval(session),
            move |sess, segment| {
                let mut e = sink_engine.lock().unwrap();
                let behind = segment.at_ms.saturating_sub(e.state.elapsed_ms);
                e.advance(behind);
                e.ingest(sess, segment)
            },
        )
        .stop_sending_when(move || {
            crate::transcription::cloud::withdrawal(
                withdrawal_engine.lock().unwrap().audio_withdrawal(session),
            )
        });

        feed.push(0, 1_000, &[0.2; 16_000]).unwrap();
        stream.events.lock().unwrap().push(SttEvent::Final {
            seq: 1,
            text: "The fictional rota has two gaps.".into(),
            start_ms: 100,
            end_ms: 900,
            untrusted_speaker: None,
        });
        feed.poll().unwrap();
        for _ in 0..2_000 {
            let e = engine.lock().unwrap();
            if e.evaluation_status() != Some(EvaluationStatus::Pending) {
                break;
            }
            drop(e);
            std::thread::sleep(Duration::from_millis(2));
            engine.lock().unwrap().advance(1);
        }

        {
            let e = engine.lock().unwrap();
            assert!(!e.has_processing_permission(), "status {status}");
            assert_eq!(
                serde_json::to_value(e.processing_issue()).unwrap(),
                "keyRejected",
                "status {status}"
            );
            assert_eq!(rejected.load(Ordering::SeqCst), 1, "status {status}");
            assert_eq!(e.state.status, Status::Running, "status {status}");
            assert!(e.audio_approval(session).is_some(), "status {status}");
            assert_eq!(e.audio_withdrawal(session), None, "status {status}");
        }

        // Transcription keeps running and ingesting lines; no further cue
        // requests are dispatched.
        feed.push(3_000, 4_000, &[0.2; 16_000]).unwrap();
        stream.events.lock().unwrap().push(SttEvent::Final {
            seq: 2,
            text: "Fictional transcript keeps arriving after auth refusal.".into(),
            start_ms: 1_100,
            end_ms: 1_900,
            untrusted_speaker: None,
        });
        feed.poll().unwrap();
        assert_eq!(feed.failure(), None);
        assert_eq!(transport.sent().len(), 1, "status {status}");
        let e = engine.lock().unwrap();
        assert_eq!(e.state.status, Status::Running);
        assert_eq!(e.state.transcript.len(), 2);
        assert_eq!(
            e.state.transcript[1].text,
            "Fictional transcript keeps arriving after auth refusal."
        );
    }
}

#[test]
fn haiku_charges_its_long_prompt_rates_only_over_a_hundred_thousand_tokens() {
    let usage = |input, cache_write, cache_read| TokenUsage {
        input: Some(input),
        cache_write: Some(cache_write),
        cache_read: Some(cache_read),
        output: Some(1_000),
    };
    // Cached and written tokens count toward the length, and at exactly
    // 100,000 the ordinary rates still apply: 1,000 + 1,250 + 800 + 500.
    let at = usage(10_000, 10_000, 80_000);
    assert_eq!(at.cost_micro_usd(haiku()), 3_550);
    // One more cached token moves the whole request:
    // 5,000 + 6,250 + 4,000.05 + 2,500.
    let over = usage(10_000, 10_000, 80_001);
    assert_eq!(over.cost_micro_usd(haiku()), 17_751);
    // Opus and Sonnet have one price at any length.
    for (id, cost) in [
        ("claude-opus-5-5", 4_020_000),
        ("claude-sonnet-5-5", 2_010_000),
    ] {
        let usage = usage(1_000_000, 0, 0);
        assert_eq!(usage.cost_micro_usd(model(id).unwrap()), cost, "{id}");
    }

    // A cue reply that reports a long prompt is settled at those rates.
    let quiet = decision("quiet", None, &["transcript:line-1"]);
    let transport = Scripted::default().answer(Ok((
        200,
        sse_with_usage(
            MODEL,
            &quiet,
            "end_turn",
            json!({"input_tokens": 1_000, "cache_creation_input_tokens": 0, "cache_read_input_tokens": 100_000, "output_tokens": 1}),
        ),
    )));
    let mut run = run(transport, None, Some(KEY));
    run.evaluate(&request(None)).unwrap();
    // 500 + 5,000 + 100
    assert_eq!(run.usage.snapshot(haiku()).spent_micro_usd, 5_600);
}
