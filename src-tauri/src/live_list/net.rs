//! Sending a live-list request: one worker thread, one request at a time,
//! a 20 s deadline, no retry. The network adapter posts to the cue provider
//! the person already uses, with the same key, and counts each request in
//! the session's cue usage.

use crate::cue_evaluator::Failure;
use crate::llm_provider::{with_effort, CueProvider, Effort, ResolvedModel};
use serde_json::{json, Value};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender, TryRecvError},
        Arc,
    },
    time::{Duration, Instant},
};

/// Each list request's deadline.
pub const DEADLINE: Duration = Duration::from_secs(20);
/// Output bound asked of the model.
pub const MAX_OUTPUT_TOKENS: u64 = 2_048;
/// Request body bound.
pub const MAX_REQUEST_BYTES: usize = 64 * 1024;
/// Effort asked of Anthropic models, as in the lab; the others get the same.
const EFFORT: &str = "low";

/// Sends one prepared input and returns the reply text. Runs only on the
/// worker; must give up by `deadline` and when `cancelled` is set.
pub trait ListEvaluator: Send + 'static {
    fn evaluate(
        &mut self,
        input: &str,
        deadline: Instant,
        cancelled: &AtomicBool,
    ) -> Result<String, Failure>;
}

struct Job {
    reply: SyncSender<Result<String, Failure>>,
    input: String,
    deadline: Instant,
    cancelled: Arc<AtomicBool>,
}

struct Pending {
    reply: Receiver<Result<String, Failure>>,
    deadline: Instant,
    cancelled: Arc<AtomicBool>,
}

/// One list request at a time on its own thread, apart from the cue worker,
/// so neither ever waits for the other.
pub struct ListWorker {
    jobs: Option<SyncSender<Job>>,
    pending: Option<Pending>,
    budget: Duration,
    stopped: Arc<AtomicBool>,
}

impl ListWorker {
    pub fn start<E: ListEvaluator>(mut evaluator: E, budget: Duration) -> Option<Self> {
        let (jobs, input) = mpsc::sync_channel::<Job>(1);
        let stopped = Arc::new(AtomicBool::new(false));
        let exit = stopped.clone();
        std::thread::Builder::new()
            .name("talkqte-live-list".into())
            .spawn(move || {
                struct Exit(Arc<AtomicBool>);
                impl Drop for Exit {
                    fn drop(&mut self) {
                        self.0.store(true, Ordering::Release);
                    }
                }
                let _exit = Exit(exit);
                while let Ok(job) = input.recv() {
                    let result = if job.cancelled.load(Ordering::Acquire) {
                        Err(Failure::Cancelled)
                    } else {
                        evaluator.evaluate(&job.input, job.deadline, &job.cancelled)
                    };
                    let _ = job.reply.try_send(result);
                }
            })
            .ok()?;
        Some(Self {
            jobs: Some(jobs),
            pending: None,
            budget,
            stopped,
        })
    }

    pub fn busy(&self) -> bool {
        self.pending.is_some()
    }

    pub fn submit(&mut self, input: String) -> Result<(), Failure> {
        if self.pending.is_some() {
            return Err(Failure::Busy);
        }
        if self.stopped.load(Ordering::Acquire) {
            return Err(Failure::WorkerUnavailable);
        }
        // A cancelled update can finish after Stop queues its replacement.
        // Dropping Pending retires only that request's reply slot.
        let (send, reply) = mpsc::sync_channel(1);
        let deadline = Instant::now() + self.budget;
        let cancelled = Arc::new(AtomicBool::new(false));
        self.jobs
            .as_ref()
            .ok_or(Failure::WorkerUnavailable)?
            .try_send(Job {
                reply: send,
                input,
                deadline,
                cancelled: cancelled.clone(),
            })
            .map_err(|_| Failure::WorkerUnavailable)?;
        self.pending = Some(Pending {
            reply,
            deadline,
            cancelled,
        });
        Ok(())
    }

    /// The reply of the request in flight, once there is one. Past the
    /// deadline the request expires and a late reply is never applied.
    pub fn poll(&mut self) -> Option<Result<String, Failure>> {
        self.poll_at(Instant::now())
    }

    pub(crate) fn poll_at(&mut self, now: Instant) -> Option<Result<String, Failure>> {
        let pending = self.pending.as_ref()?;
        match pending.reply.try_recv() {
            Ok(result) => {
                self.pending = None;
                Some(result)
            }
            Err(TryRecvError::Empty) if now >= pending.deadline => {
                pending.cancelled.store(true, Ordering::Release);
                self.pending = None;
                Some(Err(Failure::Expired))
            }
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                self.pending = None;
                Some(Err(Failure::WorkerUnavailable))
            }
        }
    }

    pub fn cancel(&mut self) {
        if let Some(pending) = self.pending.take() {
            pending.cancelled.store(true, Ordering::Release);
        }
    }
}

impl Drop for ListWorker {
    fn drop(&mut self) {
        self.cancel();
        self.jobs.take();
    }
}

fn nullable(kind: &str) -> Value {
    json!({ "type": [kind, "null"] })
}

/// The reply's shape, as in the lab: every field present, null where it
/// does not apply.
pub fn schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["ops"],
        "properties": {
            "ops": {
                "type": "array",
                "items": {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["op", "id", "into", "section", "text", "ownerName",
                                 "ownerSpeakerOf", "due", "reason", "sourceIds"],
                    "properties": {
                        "op": {"type": "string", "enum": ["add", "update", "answer", "retire", "merge"]},
                        "id": nullable("string"),
                        "into": nullable("string"),
                        "section": {"anyOf": [
                            {"type": "string", "enum": ["decision", "action", "question", "topic"]},
                            {"type": "null"}
                        ]},
                        "text": nullable("string"),
                        "ownerName": nullable("string"),
                        "ownerSpeakerOf": nullable("string"),
                        "due": nullable("string"),
                        "reason": {"anyOf": [
                            {"type": "string", "enum": ["done", "cancelled", "reversed", "parked"]},
                            {"type": "null"}
                        ]},
                        "sourceIds": {"type": "array", "items": {"type": "string"}}
                    }
                }
            }
        }
    })
}

/// The provider request body for one list input. The system prompt is the
/// fixed `SYSTEM_PROMPT`; `input` goes verbatim as the user message.
pub fn body(model: &ResolvedModel, input: &str) -> Value {
    let system = super::SYSTEM_PROMPT;
    match model.provider {
        CueProvider::Anthropic => {
            let mut body = json!({
                "model": model.id,
                "max_tokens": MAX_OUTPUT_TOKENS,
                "system": [{
                    "type": "text",
                    "text": system,
                    "cache_control": {"type": "ephemeral"},
                }],
                "messages": [{"role": "user", "content": input}],
                "output_config": {
                    "effort": EFFORT,
                    "format": {"type": "json_schema", "schema": schema()},
                },
                "stream": true,
            });
            if let Some(thinking) = model.thinking {
                body["thinking"] = json!({"type": thinking});
            }
            body
        }
        CueProvider::OpenAi => {
            let body = json!({
            "model": model.id,
            "instructions": system,
            "input": input,
            "max_output_tokens": MAX_OUTPUT_TOKENS,
            "store": false,
            "text": {
                "format": {
                    "type": "json_schema",
                    "name": "talkqte_live_list",
                    "strict": true,
                    "schema": schema(),
                }
            },
            "stream": true,
            });
            with_effort(model, body, Effort::Low)
        }
        CueProvider::Gemini => with_effort(
            model,
            crate::gemini_api::notes_body(system, input, &schema(), MAX_OUTPUT_TOKENS),
            Effort::Low,
        ),
    }
}

type KeySource =
    Box<dyn FnMut() -> Result<crate::provider_keys::Secret, crate::provider_keys::KeyError> + Send>;
type OnRejected = Box<dyn FnMut() + Send>;

/// Posts list requests to the person's cue provider with their own key.
pub struct Network {
    model: ResolvedModel,
    key: KeySource,
    on_rejected: OnRejected,
    tracker: Option<Arc<crate::llm_provider::CueUsageTracker>>,
}

impl Network {
    pub fn new(
        model: ResolvedModel,
        key: KeySource,
        on_rejected: OnRejected,
        tracker: Option<Arc<crate::llm_provider::CueUsageTracker>>,
    ) -> Self {
        Self {
            model,
            key,
            on_rejected,
            tracker,
        }
    }

    fn charge(&self, micro_usd: u64) {
        if let Some(tracker) = &self.tracker {
            tracker.charge(micro_usd);
        }
    }
}

fn unsent(no_reply: crate::llm_provider::NoReply) -> crate::anthropic_api::NoReply {
    match no_reply {
        crate::llm_provider::NoReply::Unsent => crate::anthropic_api::NoReply::Unsent,
        crate::llm_provider::NoReply::Lost => crate::anthropic_api::NoReply::Lost,
    }
}

impl ListEvaluator for Network {
    fn evaluate(
        &mut self,
        input: &str,
        deadline: Instant,
        cancelled: &AtomicBool,
    ) -> Result<String, Failure> {
        use crate::anthropic_api::Transport as _;
        let is_cancelled = || cancelled.load(Ordering::Acquire) || Instant::now() >= deadline;
        let body = body(&self.model, input).to_string();
        if body.len() > MAX_REQUEST_BYTES {
            return Err(Failure::InvalidInput);
        }
        let worst =
            crate::llm_provider::cue_worst_case(self.model.price, body.len(), MAX_OUTPUT_TOKENS);
        if is_cancelled() {
            return Err(Failure::Cancelled);
        }
        let key = (self.key)().map_err(|_| Failure::Credentials)?;
        let timeout = deadline.saturating_duration_since(Instant::now());
        if is_cancelled() || timeout.is_zero() {
            return Err(Failure::Cancelled);
        }
        if let Some(tracker) = &self.tracker {
            tracker.record_list_request();
        }
        let provider = self.model.provider;
        let model_id = self.model.id.clone();
        let reply = match provider {
            CueProvider::Anthropic => {
                crate::anthropic_api::Network.post(&key, body.as_bytes(), timeout)
            }
            CueProvider::OpenAi => crate::openai_api::Transport::post(
                &mut crate::openai_api::Network,
                &key,
                body.as_bytes(),
                timeout,
            )
            .map(|r| crate::anthropic_api::Reply {
                status: r.status,
                body: r.body,
            })
            .map_err(unsent),
            CueProvider::Gemini => crate::gemini_api::Transport::post(
                &mut crate::gemini_api::Network,
                &model_id,
                &key,
                body.as_bytes(),
                timeout,
            )
            .map(|r| crate::anthropic_api::Reply {
                status: r.status,
                body: r.body,
            })
            .map_err(unsent),
        };
        drop(key);
        self.settle(reply, worst, deadline, cancelled)
    }
}

impl Network {
    /// What one posted request came to, and its charge.
    fn settle(
        &mut self,
        reply: Result<crate::anthropic_api::Reply, crate::anthropic_api::NoReply>,
        worst: u64,
        deadline: Instant,
        cancelled: &AtomicBool,
    ) -> Result<String, Failure> {
        use crate::anthropic_api::NoReply;
        let is_cancelled = || cancelled.load(Ordering::Acquire) || Instant::now() >= deadline;
        let provider = self.model.provider;
        let model_id = self.model.id.clone();
        let reply = match reply {
            Ok(reply) => reply,
            Err(no_reply) => {
                if no_reply == NoReply::Lost {
                    self.charge(worst);
                }
                return Err(if cancelled.load(Ordering::Acquire) {
                    Failure::Cancelled
                } else {
                    Failure::Unreachable
                });
            }
        };
        match reply.status {
            200 => {}
            401 | 403 => {
                if !cancelled.load(Ordering::Acquire) {
                    (self.on_rejected)();
                }
                return Err(Failure::SignIn);
            }
            404 => {
                self.charge(worst);
                return Err(
                    if crate::llm_provider::model_unavailable(provider, reply.body) {
                        Failure::ModelUnavailable
                    } else {
                        Failure::Unreachable
                    },
                );
            }
            400 if provider == CueProvider::Gemini
                && crate::gemini_api::is_invalid_api_key_400(reply.body) =>
            {
                if !cancelled.load(Ordering::Acquire) {
                    (self.on_rejected)();
                }
                return Err(Failure::SignIn);
            }
            402 => return Err(Failure::Billing),
            429 => {
                self.charge(worst);
                return Err(Failure::UsageLimit);
            }
            _ => {
                self.charge(worst);
                return Err(Failure::Unreachable);
            }
        }
        let max = super::MAX_REPLY_BYTES;
        let (outcome, cost) = match provider {
            CueProvider::Anthropic => {
                let (outcome, usage, complete) = crate::anthropic_api::read_bounded_stream_for_id(
                    reply.body,
                    &model_id,
                    true,
                    max,
                    &is_cancelled,
                );
                let cost = complete
                    .then(|| {
                        self.model.price.map(|p| {
                            crate::llm_provider::token_cost_micro_usd(
                                p,
                                usage.input,
                                usage.cache_write,
                                usage.cache_read,
                                usage.output,
                            )
                        })
                    })
                    .flatten();
                (
                    match outcome {
                        crate::anthropic_api::Outcome::Decision(text) => Ok(text),
                        crate::anthropic_api::Outcome::Cancelled => Err(Failure::Cancelled),
                        crate::anthropic_api::Outcome::ConfigurationMismatch => {
                            Err(Failure::OtherModel)
                        }
                        _ => Err(Failure::InvalidDecision),
                    },
                    cost,
                )
            }
            CueProvider::OpenAi => {
                let (outcome, usage, complete) = crate::openai_api::read_bounded_stream(
                    reply.body,
                    &model_id,
                    max,
                    &is_cancelled,
                );
                (
                    llm_outcome(outcome),
                    complete
                        .then(|| self.model.price.map(|p| usage.cost_micro_usd(p)))
                        .flatten(),
                )
            }
            CueProvider::Gemini => {
                let (outcome, usage, complete) = crate::gemini_api::read_bounded_stream(
                    reply.body,
                    &model_id,
                    max,
                    &is_cancelled,
                );
                (
                    llm_outcome(outcome),
                    complete
                        .then(|| self.model.price.map(|p| usage.cost_micro_usd(p)))
                        .flatten(),
                )
            }
        };
        self.charge(cost.unwrap_or(worst));
        outcome
    }
}

fn llm_outcome(outcome: crate::llm_provider::Outcome) -> Result<String, Failure> {
    match outcome {
        crate::llm_provider::Outcome::Decision(text) => Ok(text),
        crate::llm_provider::Outcome::Cancelled => Err(Failure::Cancelled),
        crate::llm_provider::Outcome::ConfigurationMismatch => Err(Failure::OtherModel),
        _ => Err(Failure::InvalidDecision),
    }
}

/// The adapter for the person's cue provider, model and key, or `None` if
/// the worker thread could not start.
pub fn worker_for(
    model: ResolvedModel,
    tracker: Option<Arc<crate::llm_provider::CueUsageTracker>>,
) -> Option<ListWorker> {
    let mut key_source = crate::provider_keys::global().request_key(model.provider.key_provider());
    let rejected = key_source.rejection_handler();
    ListWorker::start(
        Network::new(
            model,
            Box::new(move || key_source.get()),
            Box::new(move || rejected.mark_rejected()),
            tracker,
        ),
        DEADLINE,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    struct HeldUpdate {
        started: SyncSender<()>,
        release: Receiver<()>,
    }

    impl ListEvaluator for HeldUpdate {
        fn evaluate(
            &mut self,
            input: &str,
            _: Instant,
            cancelled: &AtomicBool,
        ) -> Result<String, Failure> {
            if input == "periodic" {
                self.started.send(()).unwrap();
                self.release.recv_timeout(DEADLINE).unwrap();
                assert!(cancelled.load(Ordering::Acquire));
                return Err(Failure::Cancelled);
            }
            Ok(input.to_owned())
        }
    }

    fn check_replacement(expire: bool) {
        let (started, entered) = mpsc::sync_channel(1);
        let (resume, release) = mpsc::sync_channel(1);
        let mut worker = ListWorker::start(HeldUpdate { started, release }, DEADLINE).unwrap();
        worker.submit("periodic".into()).unwrap();
        entered.recv_timeout(DEADLINE).unwrap();
        if expire {
            assert!(matches!(
                worker.poll_at(Instant::now() + DEADLINE),
                Some(Err(Failure::Expired))
            ));
        } else {
            worker.cancel();
        }
        worker.submit("closing".into()).unwrap();
        // Stop accepting jobs and wait for evaluator drop. Both results must
        // have been offered before the engine polls, without a timing sleep.
        worker.jobs.take();
        resume.send(()).unwrap();
        assert!(matches!(
            entered.recv_timeout(DEADLINE),
            Err(mpsc::RecvTimeoutError::Disconnected)
        ));
        // Allow a poll to discard a stale reply before reading the final one.
        let reply = worker.poll().or_else(|| worker.poll());
        assert_eq!(reply, Some(Ok("closing".into())));
        assert!(!worker.busy());
        assert!(worker.poll().is_none());
    }

    /// The reply of `model` to a list request, with its usage.
    fn list_reply(provider: CueProvider, model: &str) -> String {
        let events = match provider {
            CueProvider::Anthropic => vec![
                json!({"type": "message_start", "message": {"model": model, "usage": {"input_tokens": 900, "output_tokens": 1}}}),
                json!({"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": "{}"}}),
                json!({"type": "message_delta", "delta": {"stop_reason": "end_turn"}, "usage": {"output_tokens": 20}}),
                json!({"type": "message_stop"}),
            ],
            CueProvider::OpenAi => vec![
                json!({"type": "response.output_text.delta", "delta": "{}"}),
                json!({"type": "response.completed", "response": {"model": model, "status": "completed", "usage": {"input_tokens": 900, "output_tokens": 20}}}),
            ],
            CueProvider::Gemini => vec![json!({
                "modelVersion": model,
                "candidates": [{"content": {"parts": [{"text": "{}"}]}, "finishReason": "STOP"}],
                "usageMetadata": {"promptTokenCount": 900, "candidatesTokenCount": 20}
            })],
        };
        events.iter().map(|e| format!("data: {e}\n\n")).collect()
    }

    #[test]
    fn a_missing_or_wrong_model_is_named_counts_the_worst_case_and_stops_the_list() {
        use crate::live_list::{Failure as ListFailure, LiveList, StopReason};
        const WORST: u64 = 7_654_321;
        for provider in CueProvider::ALL {
            let used = crate::llm_provider::default_cue_model(provider);
            let missing = match provider {
                CueProvider::Anthropic => None,
                CueProvider::OpenAi => Some(r#"{"error":{"code":"model_not_found"}}"#),
                CueProvider::Gemini => Some(r#"{"error":{"code":404,"status":"NOT_FOUND"}}"#),
            };
            let other = crate::llm_provider::default_notes_model(provider).id;
            let settle = |status: u16, body: String| {
                let tracker = Arc::new(crate::llm_provider::CueUsageTracker::new(
                    provider, used.id, false,
                ));
                let mut network = Network::new(
                    ResolvedModel::from_curated(used),
                    Box::new(|| panic!("the reply is already here")),
                    Box::new(|| panic!("the key is fine")),
                    Some(tracker.clone()),
                );
                let result = network.settle(
                    Ok(crate::anthropic_api::Reply {
                        status,
                        body: Box::new(std::io::Cursor::new(body.into_bytes())),
                    }),
                    WORST,
                    Instant::now() + DEADLINE,
                    &AtomicBool::new(false),
                );
                (result, tracker.snapshot().spent_micro_usd)
            };

            let (answer, spent) = settle(200, list_reply(provider, used.id));
            assert_eq!(answer, Ok("{}".into()), "{provider:?}");
            assert!(spent.unwrap() < 1_000, "{provider:?}: {spent:?}");

            let mut failures = vec![(
                settle(200, list_reply(provider, other)),
                StopReason::OtherModel,
            )];
            if let Some(missing) = missing {
                failures.push((settle(404, missing.into()), StopReason::ModelUnavailable));
                let (answer, _) = settle(404, "{}".into());
                assert_eq!(answer, Err(Failure::Unreachable), "{provider:?}");
            }
            for ((answer, spent), reason) in failures {
                assert_eq!(spent, Some(WORST), "{provider:?} {reason:?}");
                let mut list = LiveList::new(0);
                assert!(list.due(600_000));
                list.fail(ListFailure::of(answer.unwrap_err()));
                assert_eq!(list.stop_reason(), Some(reason), "{provider:?}");
                assert!(!list.due(600_000), "{provider:?}: no second request");
            }
        }
    }

    #[test]
    fn a_list_request_asks_offered_models_for_low_effort_and_typed_ones_for_nothing() {
        for provider in CueProvider::ALL {
            for offered in crate::llm_provider::curated_models(provider) {
                let body = super::body(&ResolvedModel::from_curated(offered), "{}");
                let effort = match provider {
                    CueProvider::Anthropic => &body["output_config"]["effort"],
                    CueProvider::OpenAi => &body["reasoning"]["effort"],
                    CueProvider::Gemini => {
                        &body["generationConfig"]["thinkingConfig"]["thinkingLevel"]
                    }
                };
                let low = if provider == CueProvider::Gemini {
                    "LOW"
                } else {
                    "low"
                };
                assert_eq!(effort, low, "{}", offered.id);
            }
        }
        for (provider, id) in [
            (CueProvider::OpenAi, "gpt-5.4-codex"),
            (CueProvider::Gemini, "gemini-2.5-flash-lite"),
        ] {
            let fallback = crate::llm_provider::default_cue_model(provider);
            let target = ResolvedModel::resolve(provider, Some(id), fallback);
            let body = super::body(&target, "{}");
            assert!(body.get("reasoning").is_none(), "{id}");
            assert!(
                body["generationConfig"].get("thinkingConfig").is_none(),
                "{id}"
            );
        }
    }

    #[test]
    fn closing_reply_survives_a_cancelled_update_between_polls() {
        check_replacement(false);
    }

    #[test]
    fn closing_reply_survives_an_expired_update_between_polls() {
        check_replacement(true);
    }
}
