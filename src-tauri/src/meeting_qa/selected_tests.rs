//! Every reply here is authored and every transport is a counter: no test
//! can reach a provider. Meetings and people are fictional.
use super::*;
use crate::engine::{Engine, LineOrigin, Segment, SessionSources};
use crate::meeting_history::{Label, Sources, Store};
use crate::meeting_qa_commands::{self as commands, SavedRef};
use crate::provider_keys;
use std::sync::Mutex;

const ORCHARD: [&str; 3] = [
    "Now the orchard budget.",
    "Shall we settle on 450 pounds?",
    "Yes, 450 pounds it is.",
];
const QUESTION: &str = "What amount did we settle on?";

/// Two budgets in one call; the second exchange is lines 1 to 3.
fn said() -> Vec<Segment> {
    [
        ("Ada Park", "The printing budget is 300 pounds."),
        ("Ben Ortiz", ORCHARD[0]),
        ("Ben Ortiz", ORCHARD[1]),
        ("Cleo Marsh", ORCHARD[2]),
        ("Ada Park", "The venue costs 900 pounds."),
    ]
    .iter()
    .enumerate()
    .map(|(i, (speaker, text))| Segment {
        end_ms: None,
        id: format!("line-{i}"),
        at_ms: i as u64 * 1_000,
        speaker: (*speaker).into(),
        speaker_id: None,
        text: (*text).into(),
    })
    .collect()
}

fn live_engine() -> Engine {
    let mut engine = Engine::live();
    engine.start().unwrap();
    engine.advance(5_000);
    for line in said() {
        engine.ingest(engine.session(), line).unwrap();
    }
    engine.state.notes = "private-note-marker".into();
    engine
        .set_focus(vec!["private-focus-marker".into()])
        .unwrap();
    engine
}

struct Offline;
impl provider_keys::Probe for Offline {
    fn check(
        &self,
        _: provider_keys::Provider,
        _: &provider_keys::Secret,
    ) -> provider_keys::ProbeResult {
        panic!("a selected question must not probe a provider");
    }
}

/// A meeting being asked about, live or saved, with a counting transport.
struct Desk {
    engine: Arc<Mutex<Engine>>,
    store: Arc<Store>,
    questions: Arc<SavedQuestions>,
    saved: Option<SavedRef>,
    folder: std::path::PathBuf,
    target: ResolvedModel,
    keys: Arc<provider_keys::Keys>,
    /// The body of every request that reached the transport.
    sent: Arc<Mutex<Vec<Value>>>,
}
impl Drop for Desk {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}
impl Desk {
    fn new(saved: bool, target: ResolvedModel) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let folder = std::env::temp_dir().join(format!(
            "talkqte-selected-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let store = Store::open(Some(folder.clone()), false);
        let mut engine = live_engine();
        let saved = saved.then(|| {
            engine.end();
            let mut content = engine.keepable_meeting(false).unwrap();
            content.sources = Sources::Both;
            content.application = Some("private-app-marker".into());
            for line in &mut content.transcript {
                line.label = Some(Label::You);
            }
            // A likely echo sits between the first two orchard lines.
            let mut echo = content.transcript[1].clone();
            echo.echo = true;
            content.transcript.insert(2, echo);
            let kept = store.keep("private-title-marker", content).unwrap();
            let revision = store.open_meeting(&kept.id).unwrap().revision;
            SavedRef {
                id: kept.id,
                revision,
            }
        });
        Self {
            engine: Arc::new(Mutex::new(engine)),
            store: Arc::new(store),
            questions: Arc::default(),
            saved,
            folder,
            target,
            keys: Arc::new(fictional_keys()),
            sent: Arc::default(),
        }
    }
    fn both() -> [Self; 2] {
        [false, true].map(|saved| Self::new(saved, model(0)))
    }
    fn ids(&self) -> Vec<String> {
        let ids: &[&str] = if self.saved.is_some() {
            &["saved-line-1", "saved-line-3", "saved-line-4"]
        } else {
            &["line-1", "line-2", "line-3"]
        };
        ids.iter().map(|id| id.to_string()).collect()
    }
    fn session(&self) -> String {
        self.engine.lock().unwrap().state.session.clone()
    }
    fn review(&self, ids: &[String]) -> Result<Scope, String> {
        match &self.saved {
            Some(saved) => commands::selected_saved_scope(
                &self.store,
                &self.questions,
                saved,
                ids,
                self.target.clone(),
            ),
            None => {
                let session = self.session();
                self.engine
                    .lock()
                    .unwrap()
                    .selected_scope(&session, ids, self.target.clone())
            }
        }
    }
    /// `during` runs while the request is out.
    fn ask_while(
        &self,
        ticket: &str,
        reply: Value,
        during: impl FnOnce() + Send + 'static,
    ) -> Result<Answer, String> {
        self.ask_around(ticket, reply, || {}, during)
    }
    /// The command's own path. `before` runs after Send is accepted, while
    /// the key is read; `during` runs once the request is out.
    fn ask_around(
        &self,
        ticket: &str,
        reply: Value,
        before: impl FnOnce() + Send + 'static,
        during: impl FnOnce() + Send + 'static,
    ) -> Result<Answer, String> {
        let (sent, vault) = (self.sent.clone(), self.keys.clone());
        let send = move |p: &Prepared| {
            commands::carry(
                p,
                || {
                    before();
                    vault
                        .get_with_revision(p.target.provider.key_provider())
                        .ok()
                },
                |_| {
                    sent.lock().unwrap().push(p.body().clone());
                    during();
                    provider_reply(p, &reply)
                },
            )
        };
        let (target, ticket) = (self.target.clone(), ticket.to_string());
        let keys = self.keys.clone();
        tauri::async_runtime::block_on(async {
            if let Some(saved) = self.saved.clone() {
                let (store, questions) = (self.store.clone(), self.questions.clone());
                let (store2, questions2, saved2) =
                    (store.clone(), questions.clone(), saved.clone());
                commands::send_once(
                    move || {
                        commands::begin_selected_saved(
                            &store, &questions, &saved, &ticket, QUESTION, &target,
                        )
                    },
                    send,
                    move |p, outcome| {
                        commands::finish_selected_saved(
                            &store2,
                            &questions2,
                            &saved2,
                            p,
                            QUESTION.into(),
                            outcome,
                            &keys,
                        )
                    },
                )
                .await
            } else {
                let session = self.session();
                let (engine, engine2) = (self.engine.clone(), self.engine.clone());
                commands::send_once(
                    move || {
                        engine
                            .lock()
                            .unwrap()
                            .begin_selected_question(&session, &ticket, QUESTION, &target)
                    },
                    send,
                    move |p, outcome| {
                        commands::finish_selected_live(
                            &mut engine2.lock().unwrap(),
                            p,
                            QUESTION.into(),
                            outcome,
                            &keys,
                        )
                    },
                )
                .await
            }
        })
    }
    fn ask(&self, ticket: &str, reply: Value) -> Result<Answer, String> {
        self.ask_while(ticket, reply, || {})
    }
    fn record<T>(&self, work: impl FnOnce(&mut Record) -> T) -> T {
        if self.saved.is_some() {
            work(&mut self.questions.0.lock().unwrap())
        } else {
            work(&mut self.engine.lock().unwrap().meeting_qa)
        }
    }
    /// Requests out, sends counted and money reserved.
    fn spent(&self) -> (usize, u8, u64) {
        let out = self.sent.lock().unwrap().len();
        self.record(|r| (out, r.count, r.reserved))
    }
    fn refuses(&self, ticket: &str, expected: &str) {
        let before = self.spent();
        let error = self.ask(ticket, good()).unwrap_err();
        assert!(error.contains(expected), "{error}");
        assert_eq!(self.spent(), before, "a refusal sent or spent something");
    }
    /// Ordinary Ask over the whole transcript, answered.
    fn ordinary(&self, question: &str) -> (Scope, Value) {
        let target = self.target.clone();
        let scope = self.whole_scope();
        self.record(|r| {
            r.last = None;
            let p = r.begin(&scope.ticket, question, &target).unwrap();
            let answer = Answer {
                answer: format!("whole-answer to {question}"),
                insufficient: false,
                citations: vec![p.scope.lines[0].id.clone()],
                checks: vec![],
            };
            assert!(r.finish(&p, question.into(), &Ok(answer)));
            (p.scope.clone(), p.body().clone())
        })
    }
    fn whole_scope(&self) -> Scope {
        let target = self.target.clone();
        let (lines, source): (Vec<Line>, _) = match &self.saved {
            Some(saved) => (
                saved_lines(&self.store.open_meeting(&saved.id).unwrap()).collect(),
                Source::Saved {
                    id: saved.id.clone(),
                    revision: saved.revision,
                },
            ),
            None => (
                said().iter().map(Line::from).collect(),
                Source::Current {
                    session: self.session(),
                },
            ),
        };
        self.record(|r| r.prepare_source(lines, source, false, target).unwrap())
    }
}

fn model(provider: usize) -> ResolvedModel {
    ResolvedModel::from_curated(
        [
            &llm_provider::ANTHROPIC_MODELS[0],
            &llm_provider::OPENAI_MODELS[0],
            &llm_provider::GEMINI_MODELS[0],
        ][provider],
    )
}

fn good() -> Value {
    cites(&["selected-line-3"])
}
fn cites(ids: &[&str]) -> Value {
    json!({"answer":"You settled on 450 pounds.","insufficient":false,"citations":ids})
}

fn fictional_keys() -> provider_keys::Keys {
    let keys = provider_keys::Keys::new(
        Box::<provider_keys::MemoryStore>::default(),
        Box::new(Offline),
    );
    for (n, text) in [
        "sk-ant-api03-FICTIONALfictional0123456789abcdefghij-_XYZ",
        "sk-proj-FICTIONALfictional0123456789abcdefghij-_XYZ",
        "AIzaSyFICTIONALfictional0123456789abcdef",
    ]
    .iter()
    .enumerate()
    {
        keys.set(model(n).provider.key_provider(), text).unwrap();
    }
    keys
}

/// The provider's whole request for a question, written out in full.
fn written_out(target: &ResolvedModel, system: &str, user: &str) -> Value {
    match target.provider {
        CueProvider::Anthropic => json!({
            "model":target.id,"max_tokens":1200,"system":system,
            "messages":[{"role":"user","content":user}],
            "output_config":{"effort":"low","format":{"type":"json_schema","schema":schema()}},
            "stream":true
        }),
        CueProvider::OpenAi => json!({
            "model":target.id,"instructions":system,"input":user,
            "max_output_tokens":1200,"reasoning":{"effort":"low"},"store":false,"stream":true,
            "text":{"format":{"type":"json_schema","name":"talkqte_meeting_notes","strict":true,"schema":schema()}}
        }),
        CueProvider::Gemini => json!({
            "systemInstruction":{"parts":[{"text":system}]},
            "contents":[{"role":"user","parts":[{"text":user}]}],
            "generationConfig":{"maxOutputTokens":1200,"responseMimeType":"application/json","responseJsonSchema":schema(),"thinkingConfig":{"thinkingLevel":"LOW"}}
        }),
    }
}

/// An authored reply in the provider's own stream format, read by the real
/// reader and checker.
fn provider_reply(p: &Prepared, reply: &Value) -> NetworkResult {
    let (id, text) = (&p.target.id, reply.to_string());
    let events = match p.target.provider {
        CueProvider::Anthropic => vec![
            json!({"type":"message_start","message":{"model":id,"usage":{"input_tokens":100,"output_tokens":1}}}),
            json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":text}}),
            json!({"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":100}}),
            json!({"type":"message_stop"}),
        ],
        CueProvider::OpenAi => vec![
            json!({"type":"response.created","response":{"model":id,"status":"in_progress"}}),
            json!({"type":"response.output_text.delta","delta":text}),
            json!({"type":"response.completed","response":{"model":id,"status":"completed","usage":{"input_tokens":100,"output_tokens":100}}}),
        ],
        CueProvider::Gemini => vec![
            json!({"modelVersion":id,"candidates":[{"content":{"parts":[{"text":text}]},"finishReason":"STOP"}],"usageMetadata":{"promptTokenCount":100,"candidatesTokenCount":100}}),
        ],
    };
    let data: String = events.iter().map(|e| format!("data: {e}\n\n")).collect();
    process_reply(
        p,
        Ok(crate::anthropic_api::Reply {
            status: 200,
            body: Box::new(std::io::Cursor::new(data.into_bytes())),
        }),
        |body| parse_stream(p, body),
        validate,
    )
}

#[test]
fn a_question_asks_for_low_effort_only_where_the_model_takes_it() {
    let lines: Vec<Line> = said().iter().map(Line::from).collect();
    let mut asked = Vec::new();
    for curated in CueProvider::ALL
        .into_iter()
        .flat_map(llm_provider::curated_models)
    {
        let target = ResolvedModel::from_curated(curated);
        for (system, body) in [
            (SYSTEM, request_body(&target, &lines, QUESTION)),
            (
                super::super::SYSTEM,
                super::super::request_body(&target, &lines, &[], QUESTION),
            ),
        ] {
            // Without the setting, it is the request every other use sends.
            let mut plain = body.clone();
            let effort = match target.provider {
                CueProvider::Anthropic => plain["output_config"]
                    .as_object_mut()
                    .unwrap()
                    .remove("effort"),
                CueProvider::OpenAi => plain
                    .as_object_mut()
                    .unwrap()
                    .remove("reasoning")
                    .map(|reasoning| reasoning["effort"].clone()),
                CueProvider::Gemini => plain["generationConfig"]
                    .as_object_mut()
                    .unwrap()
                    .remove("thinkingConfig")
                    .map(|thinking| thinking["thinkingLevel"].clone()),
            };
            let user = match target.provider {
                CueProvider::Anthropic => &body["messages"][0]["content"],
                CueProvider::OpenAi => &body["input"],
                CueProvider::Gemini => &body["contents"][0]["parts"][0]["text"],
            };
            let user = user.as_str().unwrap().to_string();
            assert_eq!(plain, envelope(&target, system, user, schema()));
            asked.push((curated.id, effort));
        }
    }
    asked.dedup();
    let low = Some(json!("low"));
    let level = Some(json!("LOW"));
    assert_eq!(
        asked,
        [
            ("claude-opus-5-5", low.clone()),
            ("claude-sonnet-5-5", low.clone()),
            ("claude-haiku-5-5", low.clone()),
            ("gpt-6-luna", low.clone()),
            ("gpt-6.2-sol", low.clone()),
            ("gpt-6.3-astra", low),
            ("gemini-3.5-flash-lite", level.clone()),
            ("gemini-helium", level.clone()),
            ("gemini-4-carbon", level),
        ]
    );
    // An earlier choice that takes no level, and a typed ID, get no setting.
    for (provider, id) in [
        (CueProvider::Gemini, "gemini-2.5-flash-lite"),
        (CueProvider::OpenAi, "gpt-5.4-codex"),
    ] {
        let target = ResolvedModel::resolve(
            provider,
            Some(id),
            llm_provider::default_cue_model(provider),
        );
        let body = request_body(&target, &lines, QUESTION);
        assert!(body.get("reasoning").is_none(), "{id}");
        assert!(
            body["generationConfig"].get("thinkingConfig").is_none(),
            "{id}"
        );
    }
}

#[test]
fn another_models_answer_and_a_shut_down_model_are_named_and_never_shown() {
    for provider in 0..3 {
        let desk = Desk::new(false, model(provider));
        let scope = desk.review(&desk.ids()).unwrap();
        let (target, source) = (desk.target.clone(), scope.source.clone());
        let lines = scope.lines.clone();
        let p = desk
            .record(|r| r.begin_selected(&scope.ticket, QUESTION, &target, &source, lines))
            .unwrap();
        let events = match target.provider {
            CueProvider::Anthropic => vec![
                json!({"type":"message_start","message":{"model":"another-model","usage":{"input_tokens":100,"output_tokens":1}}}),
                json!({"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":100}}),
                json!({"type":"message_stop"}),
            ],
            CueProvider::OpenAi => vec![
                json!({"type":"response.created","response":{"model":"another-model","status":"in_progress"}}),
                json!({"type":"response.completed","response":{"model":"another-model","status":"completed"}}),
            ],
            CueProvider::Gemini => vec![
                json!({"modelVersion":"another-model","candidates":[{"content":{"parts":[{"text":"{}"}]},"finishReason":"STOP"}]}),
            ],
        };
        let data: String = events.iter().map(|e| format!("data: {e}\n\n")).collect();
        let missing = r#"{"error":{"code":"model_not_found","status":"NOT_FOUND"}}"#;
        let failure = |status, body: String| {
            process_reply(
                &p,
                Ok(crate::anthropic_api::Reply {
                    status,
                    body: Box::new(std::io::Cursor::new(body.into_bytes())),
                }),
                |body| parse_stream(&p, body),
                validate,
            )
            .answer
            .unwrap_err()
        };
        let other = failure(200, data);
        assert!(other.contains("a different model"), "{other}");
        assert!(other.contains("may be billed"), "{other}");
        let gone = failure(404, missing.into());
        // Anthropic's own wording for this was not checked.
        assert_eq!(
            gone.contains("Choose another cue model"),
            target.provider != CueProvider::Anthropic,
            "{gone}"
        );
        assert!(!failure(404, "{}".into()).contains("Choose another"));
    }
}

#[test]
fn a_reply_cut_off_at_the_limit_says_no_answer_came_and_may_be_billed() {
    let half = r#"{"answer":"You settled on"#;
    for provider in 0..3 {
        let desk = Desk::new(false, model(provider));
        let scope = desk.review(&desk.ids()).unwrap();
        let (target, source) = (desk.target.clone(), scope.source.clone());
        let lines = scope.lines.clone();
        let p = desk
            .record(|r| r.begin_selected(&scope.ticket, QUESTION, &target, &source, lines))
            .unwrap();
        let id = &target.id;
        // Cut off part way through the answer, or while still thinking.
        for text in [half, ""] {
            let limit = match target.provider {
                CueProvider::Anthropic => vec![
                    json!({"type":"message_start","message":{"model":id,"usage":{"input_tokens":100,"output_tokens":1}}}),
                    json!({"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":text}}),
                    json!({"type":"message_delta","delta":{"stop_reason":"max_tokens"},"usage":{"output_tokens":1200}}),
                    json!({"type":"message_stop"}),
                ],
                CueProvider::OpenAi => vec![
                    json!({"type":"response.created","response":{"model":id,"status":"in_progress"}}),
                    json!({"type":"response.output_text.delta","delta":text}),
                    json!({"type":"response.incomplete","response":{"model":id,"status":"incomplete","incomplete_details":{"reason":"max_output_tokens"},"usage":{"input_tokens":100,"output_tokens":1200}}}),
                ],
                CueProvider::Gemini => vec![
                    json!({"modelVersion":id,"candidates":[{"content":{"parts":[{"text":text}]},"finishReason":"MAX_TOKENS"}],"usageMetadata":{"promptTokenCount":100,"candidatesTokenCount":10,"thoughtsTokenCount":1190}}),
                ],
            };
            let read = |p: &Prepared, events: &[Value]| {
                let data: String = events.iter().map(|e| format!("data: {e}\n\n")).collect();
                let reply = crate::anthropic_api::Reply {
                    status: 200,
                    body: Box::new(std::io::Cursor::new(data.into_bytes())),
                };
                process_reply(p, Ok(reply), |body| parse_stream(p, body), validate)
                    .answer
                    .unwrap_err()
            };
            let error = read(&p, &limit);
            assert!(error.starts_with("No answer came"), "{id}: {error}");
            assert!(error.contains("output limit"), "{id}: {error}");
            assert!(error.contains("may still be billed"), "{id}: {error}");
            // A stream that just stops says it may be billed too.
            let error = read(&p, &limit[..limit.len() / 2]);
            assert!(
                error.contains("No complete, checked answer"),
                "{id}: {error}"
            );
            assert!(error.contains("may still be billed"), "{id}: {error}");
            // A draft from marks has no question to ask again or to narrow.
            let mut draft = p.clone();
            draft.scope.draft = true;
            for events in [&limit[..], &limit[..limit.len() / 2]] {
                let error = read(&draft, events);
                assert!(
                    error.contains("draft") && error.contains("marks"),
                    "{error}"
                );
                assert!(error.contains("may still be billed"), "{id}: {error}");
                assert!(
                    !error.contains("answer") && !error.contains("question"),
                    "{error}"
                );
            }
        }
    }
}

#[test]
fn live_and_saved_questions_send_only_the_selection_to_each_provider_and_check_the_reply() {
    for saved in [false, true] {
        for provider in 0..3 {
            let desk = Desk::new(saved, model(provider));
            // Earlier ordinary questions must not travel with a selection.
            desk.ordinary("whole-question-marker?");
            let ids = desk.ids();
            let user = json!({"question":QUESTION,"selectedLines":[
                {"id":"selected-line-1","atMs":1000,"text":ORCHARD[0]},
                {"id":"selected-line-2","atMs":2000,"text":ORCHARD[1]},
                {"id":"selected-line-3","atMs":3000,"text":ORCHARD[2]},
            ]})
            .to_string();
            let expected = written_out(&desk.target, SYSTEM, &user).to_string();
            for (reply, n) in [
                (good(), 1),
                // The fourth was never sent; the page's own ID never left this Mac.
                (
                    cites(&[
                        "selected-line-4",
                        "selected-line-0",
                        "selected-line-03",
                        &ids[2],
                    ]),
                    2,
                ),
                (
                    json!({"answer":"The selected lines don't say.","insufficient":true,"citations":[]}),
                    3,
                ),
            ] {
                desk.record(|r| r.last = None);
                let scope = desk.review(&ids).unwrap();
                assert_eq!(desk.sent.lock().unwrap().len(), n - 1, "review sent");
                let result = desk.ask(&scope.ticket, reply);
                let sent = desk.sent.lock().unwrap();
                assert_eq!(sent.len(), n, "one request per Send");
                assert_eq!(sent[n - 1].to_string(), expected);
                match n {
                    1 => {
                        let answer = result.unwrap();
                        assert_eq!(answer.citations, [ids[2].clone()]);
                        assert!(answer.checks.is_empty());
                    }
                    2 => {
                        let error = result.unwrap_err();
                        assert!(error.starts_with(UNCHECKED), "{error}");
                        assert!(error.contains("lines you selected"), "{error}");
                    }
                    _ => {
                        let answer = result.unwrap();
                        assert!(answer.insufficient && answer.citations.is_empty());
                        assert_eq!(answer.answer, "The selected lines don't say.");
                    }
                }
            }
        }
    }
}

#[test]
fn an_outside_citation_beside_a_good_one_is_removed_and_said() {
    for desk in Desk::both() {
        let ids = desk.ids();
        let scope = desk.review(&ids).unwrap();
        let answer = desk
            .ask(
                &scope.ticket,
                cites(&["selected-line-3", "selected-line-4"]),
            )
            .unwrap();
        assert_eq!(answer.citations, [ids[2].clone()]);
        assert_eq!(
            answer.checks,
            ["1 cited line was not in your selection and was removed."]
        );
    }
}

#[test]
fn only_an_exact_unbroken_run_of_lines_can_be_reviewed() {
    for desk in Desk::both() {
        let ids = desk.ids();
        let pick = |order: &[usize]| order.iter().map(|&i| ids[i].clone()).collect::<Vec<_>>();
        assert!(desk.review(&[]).unwrap_err().contains("at least one"));
        for wrong in [
            pick(&[0, 2]),
            pick(&[1, 0]),
            pick(&[1, 1]),
            vec![ids[0].clone(), "no-such-line".into()],
            vec!["no-such-line".into()],
        ] {
            assert_eq!(desk.review(&wrong).unwrap_err(), SELECTION_CHANGED);
        }
        assert_eq!(desk.spent(), (0, 0, 0));
    }
    // A likely echo is refused by name, never quietly left out.
    let saved = Desk::new(true, model(0));
    let with_echo = ["saved-line-1", "saved-line-2", "saved-line-3"].map(String::from);
    assert_eq!(saved.review(&with_echo).unwrap_err(), SELECTION_CHANGED);
}

const COPIED: &str = "The fictional orchard rota moves to Saturday morning.";

fn heard(engine: &mut Engine, origin: LineOrigin, id: &str, at_ms: u64) {
    let line = Segment {
        end_ms: None,
        id: id.into(),
        at_ms,
        speaker: "Speaker".into(),
        speaker_id: None,
        text: COPIED.into(),
    };
    engine.ingest_from(engine.session(), origin, line).unwrap();
}

/// A call whose one microphone line, `mic-0`, turns out to be an echo as
/// soon as the call's own line arrives.
fn desk_before_an_echo() -> Desk {
    let mut engine = Engine::live();
    engine.start().unwrap();
    engine.set_sources(SessionSources::system_audio());
    engine.advance(3_000);
    heard(&mut engine, LineOrigin::Microphone, "mic-0", 1_000);
    let mut desk = Desk::new(false, model(0));
    desk.engine = Arc::new(Mutex::new(engine));
    desk
}

fn echo_arrives(engine: &Mutex<Engine>) {
    heard(
        &mut engine.lock().unwrap(),
        LineOrigin::Application,
        "app-0",
        1_100,
    );
}

#[test]
fn a_live_line_that_becomes_an_echo_stops_the_question() {
    let ids = ["mic-0".to_string()];
    let desk = desk_before_an_echo();
    let scope = desk.review(&ids).unwrap();
    echo_arrives(&desk.engine);
    desk.refuses(&scope.ticket, "marked as a likely echo");
    desk.refuses(&scope.ticket, "expired");
    assert_eq!(desk.review(&ids).unwrap_err(), SELECTION_CHANGED);

    // After Send but before dispatch nothing goes out; after it, the answer
    // is withheld. The person is told which.
    for out in [false, true] {
        let desk = desk_before_an_echo();
        let scope = desk.review(&ids).unwrap();
        let engine = desk.engine.clone();
        let change = move || echo_arrives(&engine);
        let error = if out {
            desk.ask_while(&scope.ticket, cites(&["selected-line-1"]), change)
        } else {
            desk.ask_around(&scope.ticket, cites(&["selected-line-1"]), change, || {})
        }
        .unwrap_err();
        assert!(error.contains("marked as a likely echo"), "{error}");
        assert_eq!(error.contains("Nothing was sent"), !out, "{error}");
        assert_eq!(error.contains("already have been sent"), out, "{error}");
        assert_eq!(desk.sent.lock().unwrap().len(), usize::from(out));
        assert!(desk.record(|r| r.active.is_none()));
    }
}

/// Two microphone lines at 1 s and 4 s. The call's lines for the time
/// between them arrive later, as they do from a second stream.
fn two_sided() -> (Desk, impl Fn(&str, u64)) {
    let mut engine = Engine::live();
    engine.start().unwrap();
    engine.set_sources(SessionSources::system_audio());
    engine.advance(9_000);
    let mut desk = Desk::new(false, model(0));
    desk.engine = Arc::new(Mutex::new(engine));
    let engine = desk.engine.clone();
    let say = move |id: &str, at_ms| {
        let (origin, text) = match id {
            "mic-0" => (LineOrigin::Microphone, "Is the orchard budget settled?"),
            "mic-1" => (LineOrigin::Microphone, "Then I will tell the gardeners."),
            "app-0" => (LineOrigin::Application, "No, wait for the auditor."),
            _ => (LineOrigin::Application, "She comes tomorrow afternoon."),
        };
        let line = Segment {
            end_ms: None,
            id: id.into(),
            at_ms,
            speaker: "Speaker".into(),
            speaker_id: None,
            text: text.into(),
        };
        let mut engine = engine.lock().unwrap();
        let session = engine.session();
        engine.ingest_from(session, origin, line).unwrap();
    };
    say("mic-0", 1_000);
    say("mic-1", 4_000);
    (desk, say)
}

#[test]
fn live_lines_are_taken_in_the_order_the_page_shows() {
    let names = |ids: &[&str]| ids.iter().map(|id| id.to_string()).collect::<Vec<_>>();
    // A back-and-forth exchange, with two lines at the same time.
    let (desk, say) = two_sided();
    say("app-0", 2_500);
    say("app-1", 4_000);
    let shown = names(&["mic-0", "app-0", "mic-1", "app-1"]);
    let scope = desk.review(&shown).unwrap();
    let sent: Vec<_> = scope.lines.iter().map(|line| line.id.clone()).collect();
    assert_eq!(sent, shown);
    // The second is the call's line, though it arrived third.
    let answer = desk
        .ask(&scope.ticket, cites(&["selected-line-2"]))
        .unwrap();
    assert_eq!(answer.citations, ["app-0"]);
    for arrival in [
        names(&["mic-0", "mic-1", "app-0"]),
        names(&["app-1", "mic-1"]),
    ] {
        assert_eq!(desk.review(&arrival).unwrap_err(), SELECTION_CHANGED);
    }

    // A late line lands between two reviewed ones: before Send, and after
    // Send but before dispatch.
    for after_send in [false, true] {
        let (desk, say) = two_sided();
        let scope = desk.review(&names(&["mic-0", "mic-1"])).unwrap();
        if after_send {
            let error = desk
                .ask_around(
                    &scope.ticket,
                    cites(&["selected-line-1"]),
                    move || say("app-0", 2_500),
                    || {},
                )
                .unwrap_err();
            assert!(error.contains("another line arrived between"), "{error}");
            assert!(error.contains("Nothing was sent"), "{error}");
            assert!(desk.sent.lock().unwrap().is_empty());
        } else {
            say("app-0", 2_500);
            desk.refuses(&scope.ticket, "another line arrived between");
        }
    }
    // A line after the selection changes nothing, even while waiting.
    let (desk, say) = two_sided();
    let scope = desk.review(&names(&["mic-0", "mic-1"])).unwrap();
    desk.ask_around(
        &scope.ticket,
        cites(&["selected-line-1"]),
        move || say("app-0", 5_000),
        || {},
    )
    .unwrap();
}

#[test]
fn a_new_session_or_stop_ends_a_reviewed_selection() {
    let desk = Desk::new(false, model(0));
    let scope = desk.review(&desk.ids()).unwrap();
    let old = desk.session();
    {
        let mut engine = desk.engine.lock().unwrap();
        engine.end();
        engine.start().unwrap();
        engine.advance(5_000);
        // The new session reuses the same line IDs.
        let session = engine.session();
        for line in said() {
            engine.ingest(session, line).unwrap();
        }
        assert_eq!(
            engine
                .selected_scope(&old, &["line-1".into()], model(0))
                .unwrap_err(),
            "These lines belong to an earlier session. Nothing was sent. Select lines from this session."
        );
    }
    desk.refuses(&scope.ticket, "expired");

    let scope = desk.review(&desk.ids()).unwrap();
    desk.engine.lock().unwrap().begin_live_stop();
    desk.refuses(&scope.ticket, "expired");
    let error = desk.review(&desk.ids()).unwrap_err();
    assert!(error.contains("Start a live session"), "{error}");
}

#[test]
fn a_review_needs_ask_to_be_free_and_the_lines_to_fit() {
    for desk in Desk::both() {
        let scope = desk.review(&desk.ids()).unwrap();
        let (target, source) = (desk.target.clone(), scope.source.clone());
        let lines = scope.lines.clone();
        let request = desk
            .record(|r| r.begin_selected(&scope.ticket, QUESTION, &target, &source, lines))
            .unwrap();
        assert_eq!(
            desk.review(&desk.ids()).unwrap_err(),
            "An answer is already in progress."
        );
        assert!(desk.record(|r| r.accepts(&request)));
    }
    let lines: Vec<Line> = (0..140)
        .map(|n| Line {
            id: format!("line-{n}"),
            at_ms: n,
            text: "a".repeat(4_000),
        })
        .collect();
    let ids: Vec<String> = lines.iter().map(|line| line.id.clone()).collect();
    let source = Source::Current {
        session: "fictional".into(),
    };
    let mut record = Record::default();
    let error = record
        .prepare_selected(&ids, lines.clone(), source.clone(), model(1))
        .unwrap_err();
    assert!(error.contains("512 KiB"), "{error}");
    assert_eq!((record.count, record.reserved), (0, 0));
    // Fewer of the same lines fit.
    record
        .prepare_selected(&ids[..100], lines, source, model(1))
        .unwrap();
}

#[test]
fn a_ticket_holds_only_for_its_model_and_its_source() {
    for mut desk in Desk::both() {
        // Another provider, then another model of the same one.
        for other in [
            model(1),
            ResolvedModel::from_curated(&llm_provider::ANTHROPIC_MODELS[1]),
        ] {
            let scope = desk.review(&desk.ids()).unwrap();
            let reviewed = std::mem::replace(&mut desk.target, other);
            desk.refuses(&scope.ticket, "Provider or model changed");
            desk.target = reviewed;
            desk.refuses(&scope.ticket, "expired");
        }
        // The same lines and ticket, named as from somewhere else.
        let scope = desk.review(&desk.ids()).unwrap();
        let elsewhere = Source::Saved {
            id: "fictional-other".into(),
            revision: 1,
        };
        let (target, lines) = (desk.target.clone(), scope.lines.clone());
        let error = desk
            .record(|r| r.begin_selected(&scope.ticket, QUESTION, &target, &elsewhere, lines))
            .err();
        assert_eq!(error.as_deref(), Some(EXPIRED));
        assert_eq!(desk.spent(), (0, 0, 0));
    }
}

#[test]
fn ordinary_ask_work_cannot_touch_a_selected_question_in_progress() {
    for desk in Desk::both() {
        let scope = desk.review(&desk.ids()).unwrap();
        let whole = desk.whole_scope();
        let (target, source) = (desk.target.clone(), scope.source.clone());
        let lines = scope.lines.clone();
        let request = desk
            .record(|r| r.begin_selected(&scope.ticket, QUESTION, &target, &source, lines))
            .unwrap();
        // A selection's ticket names no ordinary question.
        desk.record(|r| r.cancel_ticket(&scope.ticket));
        assert!(desk.record(|r| r.plan.is_some()));
        if let Some(saved) = &desk.saved {
            let meeting = desk.store.open_meeting(&saved.id).unwrap();
            assert!(desk.record(|r| r.matches_saved(&meeting)));
        }
        // Closing ordinary Ask leaves the selected question waiting.
        desk.record(|r| r.close_ticket(&whole.conversation_ticket));
        assert!(desk.record(|r| r.plan.is_none() && r.accepts(&request)));
    }
}

#[test]
fn ordinary_ask_still_sends_the_same_bytes() {
    for saved in [false, true] {
        for provider in 0..3 {
            let desk = Desk::new(saved, model(provider));
            desk.ordinary("First?");
            let (scope, body) = desk.ordinary("Second?");
            let lines: Vec<Value> = scope
                .lines
                .iter()
                .map(|line| json!({"id":line.id,"atMs":line.at_ms,"text":line.text}))
                .collect();
            assert_eq!(lines.len(), 5);
            let user = json!({
                "question":"Second?",
                "scope":"Whole available selected transcript",
                "priorConversation":[{"question":"First?","modelAnswer":"whole-answer to First?"}],
                "transcript":lines
            })
            .to_string();
            let expected = written_out(&desk.target, super::super::SYSTEM, &user);
            assert_eq!(body.to_string(), expected.to_string());
        }
    }
}

#[test]
fn an_edited_or_deleted_saved_meeting_sends_nothing() {
    for delete in [false, true] {
        let desk = Desk::new(true, model(0));
        let id = desk.saved.as_ref().unwrap().id.clone();
        let scope = desk.review(&desk.ids()).unwrap();
        if delete {
            desk.store.delete(&id).unwrap();
        } else {
            desk.store.rename(&id, "Fictional new title").unwrap();
        }
        desk.refuses(&scope.ticket, "edited or deleted");
        let error = desk.review(&desk.ids()).unwrap_err();
        assert!(error.contains("Nothing was sent"), "{error}");
        assert!(desk.record(|r| r.selected_plan.is_none()));
    }
}

#[test]
fn an_edit_deletion_or_cancel_after_send_withdraws_the_question() {
    for what in ["edit", "delete", "delete all", "cancel"] {
        for out in [false, true] {
            let desk = Desk::new(true, model(0));
            let scope = desk.review(&desk.ids()).unwrap();
            let (store, questions) = (desk.store.clone(), desk.questions.clone());
            let (id, ticket) = (
                desk.saved.as_ref().unwrap().id.clone(),
                scope.ticket.clone(),
            );
            let change = move || match what {
                "edit" => drop(store.rename(&id, "Fictional new title").unwrap()),
                "delete" => store.delete(&id).unwrap(),
                "delete all" => drop(store.delete_all().unwrap()),
                _ => assert!(questions.0.lock().unwrap().cancel_selected(&ticket)),
            };
            let error = if out {
                desk.ask_while(&scope.ticket, good(), change)
            } else {
                desk.ask_around(&scope.ticket, good(), change, || {})
            }
            .unwrap_err();
            let reason = if what == "cancel" {
                "cancelled"
            } else {
                "edited or deleted"
            };
            assert!(error.contains(reason), "{what}: {error}");
            assert_eq!(error.contains("Nothing was sent"), !out, "{what}: {error}");
            assert_eq!(desk.sent.lock().unwrap().len(), usize::from(out), "{what}");
            assert!(desk.record(|r| r.active.is_none()));
        }
    }
}

#[test]
fn a_used_replaced_or_foreign_ticket_sends_nothing() {
    for desk in Desk::both() {
        let ids = desk.ids();
        let replaced = desk.review(&ids).unwrap();
        let scope = desk.review(&ids[..2]).unwrap();
        assert_eq!(scope.lines.len(), 2);
        desk.refuses(&replaced.ticket, "expired");
        // An ordinary Ask ticket never sends a selection, nor the reverse.
        let whole = desk.whole_scope();
        desk.refuses(&whole.ticket, "expired");
        let target = desk.target.clone();
        assert!(desk
            .record(|r| r.begin(&scope.ticket, QUESTION, &target))
            .is_err());
        assert_eq!(desk.spent(), (0, 0, 0));
        let reply = cites(&["selected-line-2"]);
        desk.ask(&scope.ticket, reply).unwrap();
        desk.record(|r| r.last = None);
        desk.refuses(&scope.ticket, "expired");
    }
}

#[test]
fn one_allowance_covers_both_kinds_of_ask() {
    for desk in Desk::both() {
        let (whole, _) = desk.ordinary("What was discussed?");
        desk.record(|r| r.last = None);
        let ids = desk.ids();
        let scope = desk.review(&ids).unwrap();
        desk.ask(&scope.ticket, good()).unwrap();
        let total = whole.worst_micro_usd + scope.worst_micro_usd;
        assert_eq!(desk.spent(), (1, 2, total));
        // The two-second gap is shared too.
        let next = desk.review(&ids).unwrap();
        desk.refuses(&next.ticket, "Wait a moment");
        // A limit reached after the review, by either kind, stops the send.
        for (count, reserved) in [(20, total), (2, SESSION_CAP)] {
            desk.record(|r| (r.count, r.reserved, r.last) = (2, total, None));
            let next = desk.review(&ids).unwrap();
            desk.record(|r| (r.count, r.reserved) = (count, reserved));
            desk.refuses(&next.ticket, "limit");
            assert!(desk.review(&ids).unwrap_err().contains("limit"));
        }
    }
}

#[test]
fn neither_kind_of_ask_sees_or_closes_the_other() {
    for desk in Desk::both() {
        let (whole, _) = desk.ordinary("whole-question-marker?");
        desk.record(|r| r.last = None);
        let ids = desk.ids();
        let scope = desk.review(&ids).unwrap();
        assert_eq!((scope.prior_pairs, scope.omitted_pairs), (0, 0));
        // Leaving ordinary Ask closes its conversation, not the selection.
        desk.record(|r| r.close_ticket(&whole.conversation_ticket));
        let reply = json!({"answer":"selected-answer-marker","insufficient":false,"citations":["selected-line-1"]});
        desk.ask(&scope.ticket, reply).unwrap();
        assert!(desk.record(|r| r.history()).is_empty());
        let (after, body) = desk.ordinary("What else?");
        assert_eq!((after.prior_pairs, after.omitted_pairs), (0, 0));
        assert!(!body.to_string().contains("selected-answer-marker"));
        assert!(!body.to_string().contains(QUESTION));
        // Cancelling a selection keeps the ordinary conversation.
        let scope = desk.review(&ids).unwrap();
        assert!(desk.record(|r| r.cancel_selected(&scope.ticket)));
        assert!(!desk.record(|r| r.cancel_selected(&after.ticket)));
        assert_eq!(desk.record(|r| r.history()).len(), 1);
        desk.record(|r| r.last = None);
        desk.refuses(&scope.ticket, "expired");
    }
}

#[test]
fn stopping_the_session_withdraws_a_selected_question_and_live_questions_are_counted() {
    let desk = Desk::new(false, model(0));
    let ids = desk.ids();
    let scope = desk.review(&ids).unwrap();
    let engine = desk.engine.clone();
    let error = desk
        .ask_while(&scope.ticket, good(), move || {
            engine.lock().unwrap().begin_live_stop()
        })
        .unwrap_err();
    assert!(error.contains("its session ended"), "{error}");
    assert!(error.contains("already have been sent"), "{error}");
    let mut engine = desk.engine.lock().unwrap();
    assert_eq!(engine.questions_asked(), 1);
    assert!(engine.meeting_qa.active.is_none());
    engine.end();
}

#[test]
fn the_source_and_lines_must_be_named() {
    // A page that forgets the lines or the source gets an error, not the
    // whole transcript.
    for bad in [json!(null), json!({}), json!({"kind":"saved"})] {
        assert!(serde_json::from_value::<Source>(bad).is_err());
    }
    let sent = Source::Saved {
        id: "fictional".into(),
        revision: 3,
    };
    let page = serde_json::to_value(&sent).unwrap();
    assert_eq!(serde_json::from_value::<Source>(page).unwrap(), sent);
}
