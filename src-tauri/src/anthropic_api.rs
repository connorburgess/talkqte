//! Cue decisions from the app itself: the Anthropic Messages API, called
//! directly with the person's own API key from the Keychain.
//!
//! The request is the lab's direct-API request (`buildAnthropicParams` in
//! `scripts/cue-lab-anthropic-core.mjs`): the same model settings, byte-stable
//! system prompt from `scripts/fixtures/cue-decision.json`, user message,
//! effort, structured-output schema chosen by the cue on screen, output bound
//! and streaming. `scripts/fixtures/anthropic-request.json` pins both to the
//! same requests. Replies are handled as the lab's adapter and broker handle
//! them: the same outcome classes, the same request-scoped non-decisions
//! (a refusal, a reply at its output bound, and fewer than three unusable
//! replies in a row), the same normalisation of a cue-on-screen reply, the
//! same spend estimate from the same price table, and the lab's settlement
//! rules in the engine (`InApp`). There is no retry, no other model and no
//! fallback service.
//!
//! Nothing is sent until the session review is approved. The key is read from
//! the Keychain for each request, sent only in the `x-api-key` header over
//! TLS with certificate validation, and never logged or returned. No provider
//! text reaches a log or the notebook: failures are fixed codes.

use crate::cue_evaluator::{Cancellation, Evaluator, Failure, Request};
use crate::provider_keys::{KeyError, Provider, Secret};
use serde_json::{json, Value};
use std::{
    io::{BufRead, BufReader, Read},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

/// The processor id the review and the engine know this connection by.
pub const PROCESSOR_ID: &str = "anthropic-api";
/// The model used unless the owner decides otherwise.
pub const MODEL: &str = "claude-haiku-5-5";
/// Each request's deadline, as in the lab.
pub const DEADLINE: Duration = Duration::from_secs(8);
/// The shortest time between two requests on the session clock, as in the lab.
pub const MIN_GAP_MS: u64 = 2_000;

const URL: &str = "https://api.anthropic.com/v1/messages";
const EFFORT: &str = "low";
/// Shared by adaptive thinking and the reply; reaching it is a non-decision.
const MAX_TOKENS: u64 = 2_048;
/// Reply text beyond this is a non-decision, as in the lab.
const MAX_TEXT_BYTES: usize = 4_096;
/// One server-sent event line.
const MAX_LINE_BYTES: usize = 64 * 1024;
/// The whole streamed response.
const MAX_RESPONSE_BYTES: u64 = 1 << 20;
/// The request body; the engine's input bounds keep it far below this.
const MAX_REQUEST_BYTES: usize = 64 * 1024;
/// Unusable replies in a row that stop cues, as the lab broker counts them.
const INVALID_REPLIES_IN_A_ROW: u32 = 3;

/// One of the three models the lab measured at effort low, with its
/// thinking setting and its price from [`crate::llm_provider::ANTHROPIC_MODELS`]
/// (the 5-minute cache write). A dollar per million tokens is a micro-dollar
/// per token.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Model {
    pub id: &'static str,
    thinking: Option<&'static str>,
    pub(crate) price: crate::llm_provider::Price,
}

pub const MODELS: [Model; 3] = [
    Model {
        id: "claude-opus-5-5",
        thinking: None,
        price: crate::llm_provider::ANTHROPIC_MODELS[0].price,
    },
    Model {
        id: "claude-sonnet-5-5",
        thinking: Some("between_tools"),
        price: crate::llm_provider::ANTHROPIC_MODELS[1].price,
    },
    Model {
        id: "claude-haiku-5-5",
        thinking: None,
        price: crate::llm_provider::ANTHROPIC_MODELS[2].price,
    },
];

pub fn model(id: &str) -> Option<Model> {
    MODELS.into_iter().find(|model| model.id == id)
}

/// The lab's live API system prompt for meeting mode: the live evaluator
/// prompt with the glance rule and the field notes always included. Never
/// changes, so the API can cache it. Interview mode has its own stable
/// variant (`crate::llm_provider::cue_interview_system_prompt`).
pub fn system_prompt() -> &'static str {
    crate::llm_provider::cue_system_prompt()
}

/// Which cue is on screen, which chooses the reply schema.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OnScreen {
    Nothing,
    Cue,
    /// TalkQTE's own "Asked you" cue: keep it or say it was answered.
    Asked,
}

impl OnScreen {
    fn of(request: &Request) -> Self {
        match request.existing_cue() {
            None => Self::Nothing,
            Some(cue) if cue.asked => Self::Asked,
            Some(_) => Self::Cue,
        }
    }
}

/// The lab's three fixed schemas (`anthropicSchemaFor`).
pub fn schema(on_screen: OnScreen) -> Value {
    let (actions, cue) = match on_screen {
        OnScreen::Nothing => (
            json!(["show", "quiet"]),
            json!({"anyOf": [{"type": "string"}, {"type": "null"}]}),
        ),
        OnScreen::Cue => (
            json!(["quiet", "resolved", "withdraw"]),
            json!({"type": "null"}),
        ),
        OnScreen::Asked => (json!(["quiet", "resolved"]), json!({"type": "null"})),
    };
    json!({
        "type": "object",
        "properties": {
            "action": {"type": "string", "enum": actions},
            "cue": cue,
            "sourceIds": {"type": "array", "minItems": 1, "items": {"type": "string"}},
        },
        "required": ["action", "cue", "sourceIds"],
        "additionalProperties": false,
    })
}

fn build_request_body(
    model_id: &str,
    thinking: Option<&str>,
    input: &str,
    on_screen: OnScreen,
) -> Value {
    let mut body = json!({
        "model": model_id,
        "max_tokens": MAX_TOKENS,
        "system": [{
            "type": "text",
            "text": crate::llm_provider::cue_system_prompt_for_input(input),
            "cache_control": {"type": "ephemeral"},
        }],
        "messages": [{"role": "user", "content": input}],
        "output_config": {
            "effort": EFFORT,
            "format": {"type": "json_schema", "schema": schema(on_screen)},
        },
        "stream": true,
    });
    if let Some(thinking) = thinking {
        body["thinking"] = json!({"type": thinking});
    }
    body
}

/// The request body for one evaluation: `input` is the lab's input JSON
/// (`Request::prompt_input`), sent verbatim as the user message.
pub fn body(model: Model, input: &str, on_screen: OnScreen) -> Value {
    build_request_body(model.id, model.thinking, input, on_screen)
}

fn worst_case_for_price(
    price: impl Into<crate::llm_provider::Price>,
    input: &str,
    on_screen: OnScreen,
) -> u64 {
    let bytes = crate::llm_provider::cue_system_prompt_for_input(input).len()
        + input.len()
        + schema(on_screen).to_string().len();
    crate::llm_provider::worst_case_micro_usd(price, bytes, MAX_TOKENS)
}

/// The lab's preflight worst case for one call (`worstCaseMicroUsd`): about
/// two bytes per token for the prompt, input and schema plus 1,500 tokens
/// for the structured-output prompt, at the higher of the input and
/// cache-write price, plus the whole output bound.
pub fn worst_case_micro_usd(model: Model, input: &str, on_screen: OnScreen) -> u64 {
    worst_case_for_price(model.price, input, on_screen)
}

/// Reported usage, as the lab charges it (`costMicroUsd`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TokenUsage {
    pub input: Option<u64>,
    pub cache_write: Option<u64>,
    pub cache_read: Option<u64>,
    pub output: Option<u64>,
}

impl TokenUsage {
    fn merge(&mut self, usage: &Value) {
        let read = |key: &str| usage.get(key).and_then(Value::as_u64);
        self.input = read("input_tokens").or(self.input);
        self.cache_write = read("cache_creation_input_tokens").or(self.cache_write);
        self.cache_read = read("cache_read_input_tokens").or(self.cache_read);
        self.output = read("output_tokens").or(self.output);
    }

    pub fn cost_micro_usd(self, model: Model) -> u64 {
        let n = |v: Option<u64>| v.unwrap_or(0) as f64;
        let prompt = n(self.input) + n(self.cache_write) + n(self.cache_read);
        let [input, write, read, output] = model.price.rates_for(prompt);
        (n(self.input) * input
            + n(self.cache_write) * write
            + n(self.cache_read) * read
            + n(self.output) * output)
            .ceil() as u64
    }
}

/// One HTTP exchange. The network transport posts to the Messages API;
/// tests script the reply.
/// No reply was received. No detail beyond whether the request could have
/// left the Mac.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoReply {
    /// Nothing was sent: the host name did not resolve, no connection or
    /// secure channel was made. Nothing reached Anthropic.
    Unsent,
    /// A connection was made, or may have been, and no reply came back.
    Lost,
}

impl NoReply {
    fn from_ureq(error: &ureq::Error) -> Self {
        use std::io::ErrorKind;
        match error {
            ureq::Error::HostNotFound
            | ureq::Error::ConnectionFailed
            | ureq::Error::Tls(_)
            | ureq::Error::Rustls(_)
            | ureq::Error::Timeout(ureq::Timeout::Resolve | ureq::Timeout::Connect) => Self::Unsent,
            ureq::Error::Io(io)
                if matches!(
                    io.kind(),
                    ErrorKind::ConnectionRefused
                        | ErrorKind::NotConnected
                        | ErrorKind::AddrNotAvailable
                        | ErrorKind::NetworkUnreachable
                        | ErrorKind::HostUnreachable
                ) =>
            {
                Self::Unsent
            }
            _ => Self::Lost,
        }
    }
}

pub trait Transport: Send + 'static {
    /// Posts `body` with the key, within `timeout`. Ok carries the status and
    /// a reader over the streamed body; Err means no reply was received.
    fn post(&mut self, key: &Secret, body: &[u8], timeout: Duration) -> Result<Reply, NoReply>;
}

pub struct Reply {
    pub status: u16,
    pub body: Box<dyn Read + Send>,
}

/// How much of a refusal is read to tell a billing refusal from another.
const REFUSAL_BYTES: u64 = 4 * 1024;

/// Whether a 400 is Anthropic refusing the request for the account's credit
/// balance ("Your credit balance is too low…"). Only the start of the body
/// is read and nothing of it is kept or shown.
fn refused_for_credit(body: Box<dyn Read + Send>) -> bool {
    let mut text = String::new();
    if body.take(REFUSAL_BYTES).read_to_string(&mut text).is_err() {
        return false;
    }
    text.to_ascii_lowercase().contains("credit balance")
}

/// The Messages API over HTTPS: ureq with rustls and the bundled web roots,
/// certificate validation on, no redirects, one overall timeout from the
/// request's deadline, and a bound on the response.
pub struct Network;

impl Transport for Network {
    fn post(&mut self, key: &Secret, body: &[u8], timeout: Duration) -> Result<Reply, NoReply> {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(timeout))
            .https_only(true)
            .http_status_as_error(false)
            .max_redirects(0)
            .user_agent("TalkQTE")
            .build()
            .into();
        let response = agent
            .post(URL)
            .header("x-api-key", key.expose())
            .header("anthropic-version", crate::provider_keys::ANTHROPIC_VERSION)
            .header("content-type", "application/json")
            .header("accept", "text/event-stream")
            .send(body)
            .map_err(|error| NoReply::from_ureq(&error))?;
        let status = response.status().as_u16();
        let body = response
            .into_body()
            .into_with_config()
            .limit(MAX_RESPONSE_BYTES)
            .reader();
        Ok(Reply {
            status,
            body: Box::new(body),
        })
    }
}

/// Requests sent and estimated spend for the current session, which the
/// notebook shows. Content-free.
#[derive(Debug, Default)]
pub struct Usage {
    requests: AtomicU64,
    spent_micro_usd: AtomicU64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageSnapshot {
    pub model: &'static str,
    pub requests: u64,
    pub request_cap: Option<u64>,
    pub spent_micro_usd: u64,
}

impl Usage {
    pub fn snapshot(&self, model: Model) -> UsageSnapshot {
        UsageSnapshot {
            model: model.id,
            requests: self.requests.load(Ordering::Acquire),
            request_cap: None,
            spent_micro_usd: self.spent_micro_usd.load(Ordering::Acquire),
        }
    }

    fn charge(&self, micro_usd: u64) {
        self.spent_micro_usd.fetch_add(micro_usd, Ordering::AcqRel);
    }
}

/// The latest session's usage, if a session has used this connection.
fn current() -> &'static Mutex<Option<Arc<Usage>>> {
    static CURRENT: Mutex<Option<Arc<Usage>>> = Mutex::new(None);
    &CURRENT
}

/// What the notebook shows: this session's requests and estimated spend,
/// or nothing before a session has registered this connection.
pub fn usage() -> Option<UsageSnapshot> {
    let model = model(MODEL)?;
    current()
        .lock()
        .ok()?
        .as_ref()
        .map(|usage| usage.snapshot(model))
}

type KeySource = Box<dyn FnMut() -> Result<Secret, KeyError> + Send>;
type OnRejected = Box<dyn FnMut() + Send>;

/// The adapter the cue worker runs.
pub struct AnthropicApi<T: Transport> {
    model: Model,
    resolved: Option<crate::llm_provider::ResolvedModel>,
    transport: T,
    key: KeySource,
    on_rejected: OnRejected,
    usage: Arc<Usage>,
    tracker: Option<Arc<crate::llm_provider::CueUsageTracker>>,
    invalid_in_a_row: u32,
    observation: crate::cue_evaluator::ReplyObservation,
}

impl<T: Transport> AnthropicApi<T> {
    pub fn new(
        model: Model,
        transport: T,
        key: KeySource,
        on_rejected: OnRejected,
        usage: Arc<Usage>,
    ) -> Self {
        Self {
            model,
            resolved: None,
            transport,
            key,
            on_rejected,
            usage,
            tracker: None,
            invalid_in_a_row: 0,
            observation: crate::cue_evaluator::ReplyObservation::unobserved(),
        }
    }

    pub(crate) fn for_resolved(
        resolved: crate::llm_provider::ResolvedModel,
        transport: T,
        key: KeySource,
        on_rejected: OnRejected,
        usage: Arc<Usage>,
        tracker: Arc<crate::llm_provider::CueUsageTracker>,
    ) -> Self {
        Self {
            model: model(MODEL).expect("default model"),
            resolved: Some(resolved),
            transport,
            key,
            on_rejected,
            usage,
            tracker: Some(tracker),
            invalid_in_a_row: 0,
            observation: crate::cue_evaluator::ReplyObservation::unobserved(),
        }
    }

    fn effective_model_id(&self) -> &str {
        self.resolved
            .as_ref()
            .map_or(self.model.id, |r| r.id.as_str())
    }

    fn effective_price(&self) -> Option<crate::llm_provider::Price> {
        match &self.resolved {
            Some(r) => r.price,
            None => Some(self.model.price),
        }
    }

    fn effective_thinking(&self) -> Option<&'static str> {
        match &self.resolved {
            Some(r) => r.thinking,
            None => self.model.thinking,
        }
    }

    fn charge(&self, micro_usd: u64) {
        if self.effective_price().is_some() {
            self.usage.charge(micro_usd);
            if let Some(tracker) = &self.tracker {
                tracker.charge(micro_usd);
            }
        }
    }
}

/// What a streamed reply came to, before its text is checked.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Outcome {
    Decision(String),
    Cancelled,
    Refusal,
    OutputLimit,
    ConfigurationMismatch,
    Protocol,
    Provider,
}

impl<T: Transport> Evaluator for AnthropicApi<T> {
    fn evaluate(&mut self, request: &Request, cancel: &Cancellation) -> Result<String, Failure> {
        self.observation = crate::cue_evaluator::ReplyObservation::unobserved();
        if cancel.is_cancelled() {
            return Err(Failure::Cancelled);
        }
        // Only exact native-approved prior snapshots may select the bounded note projection.
        let input = request.own_key_prompt_input()?;
        let on_screen = OnScreen::of(request);
        let model_id = self.effective_model_id().to_string();
        let thinking = self.effective_thinking();
        let price = self.effective_price();
        let body = build_request_body(&model_id, thinking, &input, on_screen).to_string();
        if body.len() > MAX_REQUEST_BYTES {
            return Err(Failure::InvalidInput);
        }
        // The worst case is charged if the reply does not report its usage.
        // There is no fixed request or spend cap; custom models never
        // fabricate dollar spend.
        let worst = price.map_or(0, |p| worst_case_for_price(p, &input, on_screen));
        // Request preparation can outlast the deadline. Avoid a Keychain
        // access prompt for work that has already been cancelled.
        if cancel.is_cancelled() {
            return Err(Failure::Cancelled);
        }
        let key = match (self.key)() {
            Ok(key) => key,
            // Removed from the Keychain, or the Keychain could not be read:
            // not a refusal by Anthropic.
            Err(_) => return Err(Failure::Credentials),
        };
        let timeout = cancel.deadline().saturating_duration_since(Instant::now());
        if cancel.is_cancelled() || timeout.is_zero() {
            return Err(Failure::Cancelled);
        }
        self.usage.requests.fetch_add(1, Ordering::AcqRel);
        if let Some(tracker) = &self.tracker {
            tracker.record_request();
        }
        let reply = self.transport.post(&key, body.as_bytes(), timeout);
        drop(key);
        let reply = match reply {
            Ok(reply) => reply,
            Err(no_reply) => {
                // Whatever reached the provider may still be billed; nothing
                // that never left is.
                if no_reply == NoReply::Lost {
                    self.charge(worst);
                }
                return Err(if cancel.is_cancelled() {
                    Failure::Cancelled
                } else {
                    Failure::Unreachable
                });
            }
        };
        match reply.status {
            200 => {}
            401 | 403 => {
                // Retired work cannot mark the key rejected for a resumed
                // or replacement session.
                if cancel.is_withdrawn() {
                    return Err(Failure::Cancelled);
                }
                (self.on_rejected)();
                return Err(Failure::SignIn);
            }
            429 => {
                self.charge(worst);
                return Err(Failure::UsageLimit);
            }
            // Nothing was generated, so nothing is charged.
            402 => return Err(Failure::Billing),
            400 if refused_for_credit(reply.body) => return Err(Failure::Billing),
            _ => {
                self.charge(worst);
                return Err(Failure::Unreachable);
            }
        }
        let (outcome, usage, complete) = if self.resolved.is_some() {
            read_bounded_stream_for_id(reply.body, &model_id, true, MAX_TEXT_BYTES, &|| {
                cancel.is_cancelled()
            })
        } else {
            read_stream(reply.body, self.model, cancel)
        };
        // Only a reply that reached message_stop with its usage is charged
        // what it reported; anything else is charged the worst case.
        if let Some(p) = price {
            let cost = if complete {
                crate::llm_provider::token_cost_micro_usd(
                    p,
                    usage.input,
                    usage.cache_write,
                    usage.cache_read,
                    usage.output,
                )
            } else {
                worst
            };
            self.charge(cost);
        }
        match outcome {
            Outcome::Decision(text) => self.checked(text, request, on_screen),
            Outcome::Cancelled => Err(Failure::Cancelled),
            Outcome::Refusal => Err(Failure::Refused),
            Outcome::OutputLimit => Err(Failure::OutputLimit),
            Outcome::ConfigurationMismatch => Err(Failure::OtherModel),
            Outcome::Protocol => Err(Failure::EvaluatorUnavailable),
            Outcome::Provider => Err(Failure::Unreachable),
        }
    }
    fn take_observation(&mut self) -> crate::cue_evaluator::ReplyObservation {
        std::mem::replace(
            &mut self.observation,
            crate::cue_evaluator::ReplyObservation::unobserved(),
        )
    }
}

impl<T: Transport> AnthropicApi<T> {
    /// The broker's handling of an API reply: a cue-on-screen `show`, or a
    /// `withdraw` of an "Asked you" cue, means keep it (quiet). A reply that
    /// still fails the checks is a non-decision for this request only,
    /// unless it is the third in a row, which stops cues.
    fn checked(
        &mut self,
        text: String,
        request: &Request,
        on_screen: OnScreen,
    ) -> Result<String, Failure> {
        match normalized_observed(&text, request, on_screen, &mut self.observation) {
            Some(reply) => {
                self.invalid_in_a_row = 0;
                Ok(reply)
            }
            None => {
                self.invalid_in_a_row += 1;
                Err(if self.invalid_in_a_row < INVALID_REPLIES_IN_A_ROW {
                    Failure::Refused
                } else {
                    Failure::InvalidDecision
                })
            }
        }
    }
}

#[cfg(test)]
fn normalized(text: &str, request: &Request, on_screen: OnScreen) -> Option<String> {
    normalized_observed(
        text,
        request,
        on_screen,
        &mut crate::cue_evaluator::ReplyObservation::unobserved(),
    )
}

fn normalized_observed(
    text: &str,
    request: &Request,
    on_screen: OnScreen,
    observation: &mut crate::cue_evaluator::ReplyObservation,
) -> Option<String> {
    *observation = crate::cue_evaluator::ReplyObservation::unobserved();
    let mut value: Value = serde_json::from_str(text).ok()?;
    let object = value.as_object_mut()?;
    observation.raw =
        crate::cue_evaluator::ObservedAction::parse(object.get("action").and_then(Value::as_str));
    // Enum casing is not guaranteed by the API.
    if let Some(action) = object.get("action").and_then(Value::as_str) {
        let action = action.to_lowercase();
        object.insert("action".into(), Value::String(action));
    }
    let quiet_reason = crate::cue_evaluator::take_quiet_reason(object).ok()?;
    let action = object.get("action").and_then(Value::as_str);
    let keep = matches!(
        (on_screen, action),
        (OnScreen::Cue | OnScreen::Asked, Some("show")) | (OnScreen::Asked, Some("withdraw"))
    );
    if keep {
        let sources = object.get("sourceIds").cloned()?;
        value = json!({"action": "quiet", "cue": null, "sourceIds": sources});
    }
    if reply_problem(&value, request) {
        None
    } else {
        observation.normalized = crate::cue_evaluator::ObservedAction::parse(
            value.get("action").and_then(Value::as_str),
        );
        observation.quiet_reason = quiet_reason;
        Some(value.to_string())
    }
}

/// The broker's `replyProblem`, as a yes/no: the exact three fields, a known
/// action, one to four distinct cited lines from this request, an action that
/// fits the cue on screen, a bounded cue only with `show`, and the glance rule.
fn reply_problem(value: &Value, request: &Request) -> bool {
    let Some(object) = value.as_object() else {
        return true;
    };
    if object.len() != 3
        || !["action", "cue", "sourceIds"]
            .iter()
            .all(|k| object.contains_key(*k))
    {
        return true;
    }
    let action = object["action"].as_str().unwrap_or("");
    if !["show", "quiet", "resolved", "withdraw"].contains(&action) {
        return true;
    }
    let Some(ids) = object["sourceIds"].as_array() else {
        return true;
    };
    let known = |id: &Value| {
        id.as_str()
            .is_some_and(|id| request.sources().iter().any(|source| source.id == id))
    };
    if ids.is_empty()
        || ids.len() > 4
        || !ids.iter().all(known)
        || ids.iter().enumerate().any(|(i, id)| ids[..i].contains(id))
    {
        return true;
    }
    let existing = request.existing_cue().is_some();
    if matches!(action, "resolved" | "withdraw") && !existing {
        return true;
    }
    if action == "show" && existing {
        return true;
    }
    match (action, &object["cue"]) {
        ("show", Value::String(cue)) => {
            cue.trim().is_empty()
                || cue.encode_utf16().count() > 240
                || cue.split_whitespace().count() > 10
        }
        ("show", _) => true,
        (_, Value::Null) => value.to_string().len() > MAX_TEXT_BYTES,
        _ => true,
    }
}

/// Reads the server-sent events of one reply, as the lab's
/// `runAnthropicRequest` does: the model echo, text deltas within the text
/// bound, the stop reason and usage. Returns the outcome, the usage seen and
/// whether the reply was complete enough to be charged its reported usage.
fn read_stream(
    body: Box<dyn Read + Send>,
    model: Model,
    cancel: &Cancellation,
) -> (Outcome, TokenUsage, bool) {
    read_bounded_stream(body, model, MAX_TEXT_BYTES, &|| cancel.is_cancelled())
}

/// [`read_stream`] with its own bound on the reply text and its own
/// cancellation check, for the one meeting-notes request.
pub(crate) fn read_bounded_stream(
    body: Box<dyn Read + Send>,
    model: Model,
    max_text_bytes: usize,
    cancelled: &dyn Fn() -> bool,
) -> (Outcome, TokenUsage, bool) {
    read_bounded_stream_for_id(body, model.id, false, max_text_bytes, cancelled)
}

pub(crate) fn read_bounded_stream_for_id(
    body: Box<dyn Read + Send>,
    model_id: &str,
    allow_snapshot_echo: bool,
    max_text_bytes: usize,
    cancelled: &dyn Fn() -> bool,
) -> (Outcome, TokenUsage, bool) {
    let mut reader = BufReader::new(body);
    let mut usage = TokenUsage::default();
    let mut text = String::new();
    let mut echo: Option<String> = None;
    let mut stop_reason: Option<String> = None;
    let mut stopped = false;
    let mut line = Vec::new();
    let outcome = loop {
        if cancelled() {
            break Some(Outcome::Cancelled);
        }
        line.clear();
        let read = (&mut reader)
            .take(MAX_LINE_BYTES as u64 + 1)
            .read_until(b'\n', &mut line);
        match read {
            Ok(0) => break None,
            Ok(_) if line.len() > MAX_LINE_BYTES => break Some(Outcome::Protocol),
            Ok(_) => {}
            Err(_) => {
                break Some(if cancelled() {
                    Outcome::Cancelled
                } else {
                    Outcome::Provider
                })
            }
        }
        let Some(data) = line.strip_prefix(b"data:") else {
            continue;
        };
        let Ok(event) = serde_json::from_slice::<Value>(data) else {
            break Some(Outcome::Protocol);
        };
        match event["type"].as_str() {
            Some("message_start") => {
                if echo.is_none() {
                    echo = event["message"]["model"].as_str().map(str::to_string);
                }
                usage.merge(&event["message"]["usage"]);
            }
            Some("content_block_delta") if event["delta"]["type"] == "text_delta" => {
                text.push_str(event["delta"]["text"].as_str().unwrap_or(""));
                if text.len() > max_text_bytes {
                    break Some(Outcome::OutputLimit);
                }
            }
            Some("message_delta") => {
                if let Some(reason) = event["delta"]["stop_reason"].as_str() {
                    stop_reason = Some(reason.to_string());
                }
                usage.merge(&event["usage"]);
            }
            Some("message_stop") => {
                stopped = true;
                break None;
            }
            Some("error") => break Some(Outcome::Provider),
            _ => {}
        }
    };
    let outcome = outcome.unwrap_or_else(|| {
        let model_matches = if allow_snapshot_echo {
            crate::llm_provider::model_echo_matches(model_id, echo.as_deref())
        } else {
            echo.as_deref() == Some(model_id)
        };
        if echo.is_none() {
            Outcome::Protocol
        } else if !model_matches {
            Outcome::ConfigurationMismatch
        } else if stop_reason.as_deref() == Some("refusal") {
            Outcome::Refusal
        } else if stop_reason.as_deref() == Some("max_tokens") {
            Outcome::OutputLimit
        } else if stop_reason.as_deref() != Some("end_turn") || !stopped {
            Outcome::Protocol
        } else {
            Outcome::Decision(std::mem::take(&mut text))
        }
    });
    let has_input =
        usage.input.is_some() || usage.cache_write.is_some() || usage.cache_read.is_some();
    // Another model's usage says nothing about this model's price.
    let complete = stopped
        && has_input
        && usage.output.is_some()
        && !matches!(
            outcome,
            Outcome::OutputLimit | Outcome::ConfigurationMismatch
        );
    (outcome, usage, complete)
}

/// What the review shows before anything is sent. Kept short: the
/// review's whole policy, with the transcription sentence, is bounded.
#[cfg(test)]
fn data_policy(model: Model) -> String {
    data_policy_for(model, "Deepgram")
}

#[cfg(test)]
fn data_policy_for(model: Model, audio_provider: &str) -> String {
    format!(
        "Sends to the Anthropic API (US), with your own Anthropic API key, billed to your Anthropic account per token: up to six recent transcript lines and any lines the cue on screen cites, the cue on screen, up to four earlier cues with how each ended, and your session name if you set one. It sends after new lines, at most once every two seconds and one request at a time, until you turn this off, stop the session, or a failure stops it, so nearly every transcript line is sent, a few at a time. No fixed per-session request or spend cap; spend so far is shown as an estimate, not your bill, and there is no daily cap. Pause and Off stop these requests but not the audio to {audio_provider}; only ending the session ends both. Model {}. It never sends Anthropic audio, the full transcript, your notes, imported notes or focus lines. Anthropic handles what is sent under your API account's terms (https://www.anthropic.com/legal/commercial-terms); lines already sent cannot be recalled. If it fails, no other service is used.",
        model.id
    )
}

/// The engine for a live session with this connection registered. Sends
/// nothing until the person reviews and approves the session.
pub fn connected_engine(sources: &crate::engine::SessionSources) -> crate::engine::Engine {
    let model = model(MODEL).expect("the default model is known");
    let resolved = crate::llm_provider::ResolvedModel::resolve(
        crate::llm_provider::CueProvider::Anthropic,
        Some(model.id),
        crate::llm_provider::default_cue_model(crate::llm_provider::CueProvider::Anthropic),
    );
    connected_engine_for(resolved, sources)
}

/// The engine for a live session with an explicit Anthropic model (curated or custom).
pub fn connected_engine_for(
    resolved: crate::llm_provider::ResolvedModel,
    sources: &crate::engine::SessionSources,
) -> crate::engine::Engine {
    let usage = Arc::new(Usage::default());
    if !resolved.custom {
        if let Ok(mut current) = current().lock() {
            *current = Some(usage.clone());
        }
    }
    let tracker = Arc::new(crate::llm_provider::CueUsageTracker::new(
        crate::llm_provider::CueProvider::Anthropic,
        &resolved.id,
        resolved.custom,
    ));
    crate::llm_provider::register_usage(tracker.clone());
    let model_id = resolved.id.clone();
    let custom = resolved.custom;
    let mut key_source = crate::provider_keys::global().request_key(Provider::Anthropic);
    let rejected_source = key_source.rejection_handler();
    let adapter = AnthropicApi::for_resolved(
        resolved,
        Network,
        Box::new(move || key_source.get()),
        Box::new(move || rejected_source.mark_rejected()),
        usage,
        tracker,
    );
    crate::llm_provider::register_cue_engine(
        adapter,
        crate::llm_provider::CueProvider::Anthropic,
        &model_id,
        custom,
        Some(EFFORT),
        crate::transcription::cloud::review_sentence(sources),
    )
}

/// The engine with an adapter registered under this connection's reviewed
/// configuration, gap and settlement rules (kept for existing tests).
#[cfg(test)]
fn registered<T: Transport>(
    adapter: AnthropicApi<T>,
    model: Model,
    transcription: Option<String>,
) -> crate::engine::Engine {
    registered_with(
        adapter,
        model,
        transcription,
        Some(
            crate::transcription::cloud::Provider::Deepgram
                .destination()
                .into(),
        ),
        "Deepgram",
    )
}

#[cfg(test)]
fn registered_with<T: Transport>(
    adapter: AnthropicApi<T>,
    model: Model,
    transcription: Option<String>,
    audio_destination: Option<String>,
    audio_provider: &str,
) -> crate::engine::Engine {
    use crate::engine::{ProcessingLocation, ProcessorConfiguration, ProcessorDisclosure};
    let base_policy = data_policy_for(model, audio_provider);
    let policy = match &transcription {
        Some(transcription) => format!("{base_policy} {transcription}"),
        None => base_policy,
    };
    let config = ProcessorConfiguration::new(
        PROCESSOR_ID.into(),
        1,
        model.id.into(),
        ProcessingLocation::Hosted {
            service: "the Anthropic API, with your own API key".into(),
        },
        "own-key-cues-v1".into(),
        ProcessorDisclosure::new("Claude (your Anthropic API key)".into(), policy)
            .expect("the fixed disclosure is within its bound"),
    )
    .expect("the fixed configuration is valid")
    .with_effort(EFFORT.into())
    .without_notes();
    let config = match (transcription, audio_destination) {
        (Some(_), Some(destination)) => config.with_audio_destination(destination),
        _ => config,
    };
    let worker = crate::cue_evaluator::Worker::start(adapter, DEADLINE)
        .expect("the deadline is within the worker's ceiling");
    crate::engine::Engine::live_with_evaluator(worker, config)
        .with_lab_lifecycle(Arc::new(crate::llm_provider::InApp))
        .with_min_gap_ms(MIN_GAP_MS)
        .with_short_trigger_skip(true)
}

#[cfg(test)]
#[path = "anthropic_api_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "sustained_tests.rs"]
mod sustained_tests;

#[cfg(test)]
mod decision_observation_tests {
    use super::*;
    use crate::cue_evaluator::{ExistingCue, ObservedAction, Provenance, ReplyObservation, Source};
    fn input(existing: bool) -> Request {
        Request::new(
            1,
            1,
            vec![Source {
                id: "fictional".into(),
                revision: 1,
                provenance: Provenance::Transcript {
                    at_ms: 10,
                    speaker: "Fictional".into(),
                },
                text: "The fictional garden delivery needs an owner.".into(),
            }],
            existing.then(|| ExistingCue {
                id: "fictional-cue".into(),
                text: "Who owns the delivery?".into(),
                source_ids: vec!["fictional".into()],
                asked: false,
            }),
        )
        .unwrap()
    }
    #[test]
    fn observation_preserves_exact_normalized_bytes_and_invalid_metadata() {
        for (existing, action, cue, raw, normal) in [
            (
                false,
                "QUIET",
                serde_json::Value::Null,
                ObservedAction::Quiet,
                ObservedAction::Quiet,
            ),
            (
                true,
                "show",
                serde_json::json!("Who owns the delivery?"),
                ObservedAction::Show,
                ObservedAction::Quiet,
            ),
            (
                false,
                "show",
                serde_json::json!("Who owns the delivery?"),
                ObservedAction::Show,
                ObservedAction::Show,
            ),
        ] {
            let request = input(existing);
            let screen = OnScreen::of(&request);
            let text = serde_json::json!({"action":action,"cue":cue,"sourceIds":["fictional"]})
                .to_string();
            let mut observation = ReplyObservation::default();
            let result = normalized_observed(&text, &request, screen, &mut observation);
            assert_eq!(result, normalized(&text, &request, screen));
            let expected=serde_json::json!({"action":if normal==ObservedAction::Show {"show"} else {"quiet"},"cue":if normal==ObservedAction::Show {serde_json::json!("Who owns the delivery?")} else {serde_json::Value::Null},"sourceIds":["fictional"]}).to_string();
            assert_eq!(result, Some(expected));
            assert_eq!(observation.raw, raw);
            assert_eq!(observation.normalized, normal);
            assert_eq!(
                observation.support,
                crate::cue_evaluator::ObservationSupport::Supported
            );
        }
        let request = input(false);
        let mut observation = ReplyObservation::default();
        let invalid = r#"{"action":"show","cue":null,"sourceIds":["fictional"]}"#;
        assert_eq!(
            normalized_observed(invalid, &request, OnScreen::Nothing, &mut observation),
            None
        );
        assert_eq!(observation.raw, ObservedAction::Show);
        assert_eq!(observation.normalized, ObservedAction::Unknown);
        assert_eq!(
            normalized_observed("not JSON", &request, OnScreen::Nothing, &mut observation),
            None
        );
        assert_eq!(observation.raw, ObservedAction::Unknown);
    }

    #[test]
    fn normalized_observed_classifies_quiet_reason_and_strips_raw_text() {
        use crate::cue_evaluator::QuietReasonCategory;
        let request = input(false);
        let mut observation = ReplyObservation::default();
        let raw_reply = serde_json::json!({
            "action": "quiet",
            "cue": null,
            "sourceIds": ["fictional"],
            "quietReason": "Garbled transcript around FICTIONAL_SECRET_SENTINEL"
        })
        .to_string();
        let normalized =
            normalized_observed(&raw_reply, &request, OnScreen::Nothing, &mut observation)
                .expect("quiet reply with reason normalizes");
        assert!(!normalized.contains("SENTINEL"));
        assert!(!normalized.contains("quietReason"));
        assert_eq!(
            observation.quiet_reason,
            Some(QuietReasonCategory::GarbledTranscript)
        );
        assert_eq!(observation.normalized, ObservedAction::Quiet);

        // Reason field on a show action is rejected.
        let bad_show = serde_json::json!({
            "action": "show",
            "cue": "Who owns the delivery?",
            "sourceIds": ["fictional"],
            "reason": "FICTIONAL_SECRET_SENTINEL"
        })
        .to_string();
        assert_eq!(
            normalized_observed(&bad_show, &request, OnScreen::Nothing, &mut observation),
            None
        );
        assert_eq!(observation.quiet_reason, None);
    }
}
