//! Provider-independent cue evaluation. No provider or app command starts this
//! worker. A development engine bridge uses fictional adapters in tests.
//! The caller supplies selected, bounded sources; the evaluator has
//! no engine, capture, file, or export handle. Validation establishes structure
//! and source membership, not semantic truth or usefulness.

use serde::{Deserialize, Serialize};
use std::{
    fmt,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender, TryRecvError},
        Arc,
    },
    time::{Duration, Instant},
};

mod selected_snapshot;
pub use selected_snapshot::{SELECTED_SNAPSHOT_FRAME_BYTES, SELECTED_SNAPSHOT_INPUT_BYTES};

pub const MAX_SOURCES: usize = 32;
pub const MAX_SOURCE_BYTES: usize = 4_096;
pub const MAX_CONTEXT_BYTES: usize = 32_768;
pub const MAX_REPLY_BYTES: usize = 4_096;
pub const MAX_BUDGET: Duration = Duration::from_secs(10);

#[derive(Clone, PartialEq, Eq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Provenance {
    Transcript {
        at_ms: u64,
        speaker: String,
    },
    PriorNote {
        provider: crate::context::Provider,
        date: String,
        title: String,
    },
}

#[derive(Clone, PartialEq, Eq, Serialize)]
pub struct Source {
    /// Unique within this request; the caller namespaces different inputs.
    pub id: String,
    pub revision: u64,
    pub provenance: Provenance,
    pub text: String,
}

impl fmt::Debug for Source {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Source").finish_non_exhaustive()
    }
}

#[derive(Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExistingCue {
    pub id: String,
    pub text: String,
    pub source_ids: Vec<String>,
    /// The engine's own "Asked you" cue, a question put to the user by name:
    /// the model may say it was answered, never withdraw or replace it.
    pub asked: bool,
}

/// Explicit session intent; never inferred from conversation content.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SessionMode {
    #[default]
    Meeting,
    Interview,
}
impl SessionMode {
    fn is_meeting(&self) -> bool {
        *self == Self::Meeting
    }
}

/// Immutable input. The context revision must change for topic, focus, pause,
/// dismissal, source or other eligibility changes; it is not a timer revision.
/// Compare the current request again while holding the lifecycle lock at poll.
#[derive(Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    session: u64,
    context_revision: u64,
    sources: Vec<Source>,
    existing_cue: Option<ExistingCue>,
    user_name: Option<String>,
    #[serde(skip_serializing_if = "SessionMode::is_meeting")]
    session_mode: SessionMode,
    /// Set only when the reviewed configuration has the optional running
    /// list on; sent as `"runningList":true`, which chooses the stricter
    /// reminder rule. Off sends nothing and changes nothing.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    running_list: bool,
    /// Set only with the lab's whole-utterance flag on: how many
    /// consecutive sources each event joins, in source order. Sent as
    /// `"utterances":true` with events that join more than one line carrying
    /// `ids` instead of `id`. Every line stays its own source, so citations,
    /// freshness and source checks are unchanged.
    #[serde(skip)]
    utterances: Option<Vec<usize>>,
    /// Set only with the lab's owner-or-date flag on; sent as
    /// `"ownerDateRule":true`, which chooses the stronger wording.
    #[serde(skip)]
    owner_date_rule: bool,
    earlier_cues: Vec<EarlierCue>,
    // Bytes of source text, ids and metadata, so the listener's name and
    // earlier cues are counted within the same aggregate limit.
    #[serde(skip)]
    bytes: usize,
}

/// How a cue this session showed ended, as the lab names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum CueEnd {
    Resolved,
    Withdrawn,
    /// Expired, or dismissed by the person.
    Expired,
}

/// A cue this session already showed, so the model does not repeat it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct EarlierCue {
    pub text: String,
    pub state: CueEnd,
    /// The lines that cue cited, so a later show citing only these is known
    /// as a repeat. Omitted from the wire when empty; they may have left
    /// the window.
    #[serde(rename = "sourceIds", skip_serializing_if = "Vec::is_empty")]
    pub source_ids: Vec<String>,
}

impl EarlierCue {
    fn bytes(&self) -> usize {
        self.text.len() + self.source_ids.iter().map(String::len).sum::<usize>()
    }
    fn is_valid(&self) -> bool {
        bounded_text(&self.text, 240)
            && self.source_ids.len() <= 4
            && self
                .source_ids
                .iter()
                .enumerate()
                .all(|(i, id)| bounded_text(id, 160) && !self.source_ids[..i].contains(id))
    }
}

/// At most this many lines are joined into one utterance: a cue may cite
/// every line of the utterance it rests on within the four-id limit.
pub const MAX_UTTERANCE_LINES: usize = 4;

/// At most this many earlier cues are sent, oldest first.
pub const MAX_EARLIER_CUES: usize = 4;

// Never expose meeting text, source IDs, cue text, or speaker metadata in logs.
impl fmt::Debug for Request {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Request")
            .field("source_count", &self.sources.len())
            .field("has_existing_cue", &self.existing_cue.is_some())
            .finish_non_exhaustive()
    }
}

fn bounded_text(text: &str, chars: usize) -> bool {
    !text.trim().is_empty()
        && text.chars().count() <= chars
        && !text
            .chars()
            .any(|c| c.is_control() && c != '\n' && c != '\t')
}

impl Request {
    pub fn new(
        session: u64,
        context_revision: u64,
        sources: Vec<Source>,
        existing_cue: Option<ExistingCue>,
    ) -> Result<Self, Failure> {
        if sources.is_empty() || sources.len() > MAX_SOURCES {
            return Err(Failure::InvalidInput);
        }
        let mut bytes = 0usize;
        for (index, source) in sources.iter().enumerate() {
            let metadata_bytes = match &source.provenance {
                Provenance::Transcript { speaker, .. } if bounded_text(speaker, 128) => {
                    speaker.len()
                }
                Provenance::PriorNote {
                    provider,
                    date,
                    title,
                } if (bounded_text(date, 128)
                    || (*provider == crate::context::Provider::File && date.is_empty()))
                    && bounded_text(title, crate::context::MAX_TITLE_CHARS) =>
                {
                    date.len() + title.len() + provider.id().len()
                }
                _ => return Err(Failure::InvalidInput),
            };
            // Space for a provider namespace around a validated 128-byte note ID.
            if !bounded_text(&source.id, 160)
                || source.text.trim().is_empty()
                || source.text.len() > MAX_SOURCE_BYTES
                || sources[..index]
                    .iter()
                    .any(|earlier| earlier.id == source.id)
            {
                return Err(Failure::InvalidInput);
            }
            bytes += source.text.len() + source.id.len() + metadata_bytes;
        }
        if bytes > MAX_CONTEXT_BYTES {
            return Err(Failure::InvalidInput);
        }
        let request = Self {
            session,
            context_revision,
            sources,
            existing_cue,
            user_name: None,
            session_mode: SessionMode::Meeting,
            running_list: false,
            utterances: None,
            owner_date_rule: false,
            earlier_cues: Vec::new(),
            bytes,
        };
        if let Some(cue) = &request.existing_cue {
            if !bounded_text(&cue.id, 128)
                || !bounded_text(&cue.text, 240)
                || !request.has_sources(&cue.source_ids)
            {
                return Err(Failure::InvalidInput);
            }
        }
        Ok(request)
    }

    /// Adds the listener's session name and the cues this session already
    /// showed. Both are bounded; too many or too long fails without truncation.
    pub fn with_listener(
        mut self,
        user_name: Option<String>,
        earlier_cues: Vec<EarlierCue>,
    ) -> Result<Self, Failure> {
        let added = user_name.as_ref().map_or(0, String::len)
            + earlier_cues.iter().map(EarlierCue::bytes).sum::<usize>();
        if self.bytes + added > MAX_CONTEXT_BYTES
            || user_name
                .as_deref()
                .is_some_and(|name| !bounded_text(name, 128))
            || earlier_cues.len() > MAX_EARLIER_CUES
            || earlier_cues.iter().any(|cue| !cue.is_valid())
        {
            return Err(Failure::InvalidInput);
        }
        self.user_name = user_name;
        self.earlier_cues = earlier_cues;
        Ok(self)
    }

    /// Marks a request built with the optional running list on.
    pub fn with_running_list(mut self, on: bool) -> Self {
        self.running_list = on;
        self
    }

    /// Joins consecutive sources into whole utterances on the wire:
    /// `groups` gives each event's line count, in source order. Fails unless
    /// the groups cover every source exactly, each joins at most
    /// [`MAX_UTTERANCE_LINES`] lines (so citing a whole utterance stays
    /// within the four-id limit), and only transcript lines are joined.
    pub fn with_utterances(mut self, groups: Vec<usize>) -> Result<Self, Failure> {
        let mut at = 0;
        for &size in &groups {
            let Some(group) = self.sources.get(at..at + size) else {
                return Err(Failure::InvalidInput);
            };
            if size == 0
                || size > MAX_UTTERANCE_LINES
                || (size > 1
                    && group
                        .iter()
                        .any(|s| !matches!(s.provenance, Provenance::Transcript { .. })))
            {
                return Err(Failure::InvalidInput);
            }
            at += size;
        }
        if at != self.sources.len() {
            return Err(Failure::InvalidInput);
        }
        self.utterances = Some(groups);
        Ok(self)
    }

    /// Marks a request built with the lab's owner-or-date flag on.
    pub fn with_owner_date_rule(mut self, on: bool) -> Self {
        self.owner_date_rule = on;
        self
    }

    pub fn session_mode(&self) -> SessionMode {
        self.session_mode
    }

    pub fn running_list(&self) -> bool {
        self.running_list
    }

    pub fn with_session_mode(mut self, mode: SessionMode) -> Result<Self, Failure> {
        let bytes = self.bytes - usize::from(self.session_mode == SessionMode::Interview) * 9
            + usize::from(mode == SessionMode::Interview) * 9;
        let listener_bytes = self.user_name.as_ref().map_or(0, String::len)
            + self
                .earlier_cues
                .iter()
                .map(EarlierCue::bytes)
                .sum::<usize>();
        if bytes + listener_bytes > MAX_CONTEXT_BYTES {
            return Err(Failure::InvalidInput);
        }
        self.bytes = bytes;
        self.session_mode = mode;
        Ok(self)
    }

    pub(crate) fn session_id(&self) -> u64 {
        self.session
    }
    #[cfg(any(test, feature = "lab-evaluator"))]
    #[allow(
        dead_code,
        reason = "native facade activation and API usage vary by build/test configuration"
    )]
    pub(crate) fn context_revision(&self) -> u64 {
        self.context_revision
    }

    pub fn sources(&self) -> &[Source] {
        &self.sources
    }
    pub fn existing_cue(&self) -> Option<&ExistingCue> {
        self.existing_cue.as_ref()
    }
    pub fn user_name(&self) -> Option<&str> {
        self.user_name.as_deref()
    }
    pub fn earlier_cues(&self) -> &[EarlierCue] {
        &self.earlier_cues
    }

    /// The model's input, in the shape and field order of the lab's
    /// app-style request (`buildPrompt` in scripts/cue-lab.mjs). Every line
    /// carries the one label "Speaker", as live transcripts do. Prior notes
    /// are not sent by this path; a request holding one fails closed.
    /// With whole utterances on, an event joining several lines carries
    /// their ids, oldest first, and their texts joined by one space
    /// (`utteranceEvents` in scripts/cue-utterances.mjs).
    pub fn prompt_input(&self) -> Result<String, Failure> {
        if self
            .sources
            .iter()
            .any(|source| !matches!(source.provenance, Provenance::Transcript { .. }))
        {
            return Err(Failure::InvalidInput);
        }
        let singles = vec![1; self.sources.len()];
        let groups = self.utterances.as_deref().unwrap_or(&singles);
        let mut events = Vec::new();
        let mut at = 0;
        for &size in groups {
            let group = &self.sources[at..at + size];
            at += size;
            if let [source] = group {
                events.push(serde_json::json!({
                    "id": source.id, "speaker": "Speaker", "text": source.text,
                }));
            } else {
                let ids: Vec<_> = group.iter().map(|source| source.id.as_str()).collect();
                let text: Vec<_> = group.iter().map(|source| source.text.as_str()).collect();
                events.push(serde_json::json!({
                    "ids": ids, "speaker": "Speaker", "text": text.join(" "),
                }));
            }
        }
        // Built by hand to keep the lab's field order: text, sourceIds, then
        // kind, which only an "Asked you" cue has.
        let cue = self.existing_cue.as_ref().map(|cue| {
            format!(
                "{{\"text\":{},\"sourceIds\":{}{}}}",
                serde_json::Value::from(cue.text.as_str()),
                serde_json::Value::from(cue.source_ids.clone()),
                if cue.asked { ",\"kind\":\"asked\"" } else { "" }
            )
        });
        let mut text = format!(
            "{{\"events\":{},\"existingCue\":{}",
            serde_json::Value::Array(events),
            cue.unwrap_or_else(|| "null".into())
        );
        if let Some(name) = &self.user_name {
            text += &format!(",\"userName\":{}", serde_json::Value::from(name.as_str()));
        }
        if !self.earlier_cues.is_empty() {
            text += &format!(
                ",\"earlierCues\":{}",
                serde_json::to_string(&self.earlier_cues).map_err(|_| Failure::InvalidInput)?
            );
        }
        if self.session_mode == SessionMode::Interview {
            text += ",\"sessionMode\":\"interview\"";
        }
        if self.running_list {
            text += ",\"runningList\":true";
        }
        if self.utterances.is_some() {
            text += ",\"utterances\":true";
        }
        if self.owner_date_rule {
            text += ",\"ownerDateRule\":true";
        }
        text.push('}');
        Ok(text)
    }

    fn has_sources(&self, ids: &[String]) -> bool {
        !ids.is_empty()
            && ids.len() <= 4
            && ids.iter().enumerate().all(|(i, id)| {
                !ids[..i].contains(id) && self.sources.iter().any(|source| source.id == *id)
            })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    Show,
    Quiet,
    Resolved,
    Withdraw,
}

/// The compact reply: exactly the three fields the app acts on. A reason
/// or any other field fails validation.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RawDecision {
    action: Action,
    // Value keeps this field required; an absent Option would deserialize as None.
    cue: serde_json::Value,
    source_ids: Vec<String>,
}

/// A checked proposal, never an instruction to the app. Rust still decides
/// whether to display it and how hold, dismissal, pause and cooldown apply.
#[derive(PartialEq, Eq)]
pub struct Decision {
    pub action: Action,
    pub cue: Option<String>,
    pub source_ids: Vec<String>,
}

impl fmt::Debug for Decision {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Decision")
            .field("action", &self.action)
            .field("source_count", &self.source_ids.len())
            .finish_non_exhaustive()
    }
}

fn validate(text: &str, request: &Request) -> Result<Decision, Failure> {
    if text.len() > MAX_REPLY_BYTES {
        return Err(Failure::InvalidDecision);
    }
    let raw: RawDecision = serde_json::from_str(text).map_err(|_| Failure::InvalidDecision)?;
    let cue = match (&raw.action, raw.cue) {
        (Action::Show, serde_json::Value::String(cue))
            if request.existing_cue.is_none() && bounded_text(&cue, 240) =>
        {
            Some(cue)
        }
        (Action::Quiet | Action::Resolved | Action::Withdraw, serde_json::Value::Null) => None,
        _ => return Err(Failure::InvalidDecision),
    };
    if !request.has_sources(&raw.source_ids)
        || (matches!(raw.action, Action::Resolved | Action::Withdraw)
            && request.existing_cue.is_none())
    {
        return Err(Failure::InvalidDecision);
    }
    Ok(Decision {
        action: raw.action,
        cue,
        source_ids: raw.source_ids,
    })
}

/// Fixed failure codes contain no provider messages or meeting content.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    InvalidInput,
    InvalidDecision,
    Busy,
    Cancelled,
    Expired,
    Stale,
    EvaluatorUnavailable,
    WorkerUnavailable,
    /// The backend is not installed, too old, or not signed in to a
    /// subscription.
    SignIn,
    /// An API key, provider switch, gateway or proxy setting was inherited.
    Credentials,
    /// A usage or rate limit was reached.
    UsageLimit,
    /// The account cannot pay for more requests: Anthropic answered 402,
    /// or refused the request for its credit balance.
    Billing,
    /// The model could not be reached, or the backend reported an error.
    Unreachable,
    /// The provider says the model is shut down or not available.
    ModelUnavailable,
    /// The reply names a different model than the one asked for. It is not
    /// used, and the request may be billed.
    OtherModel,
    /// The provider declined to answer this one request. A recorded
    /// non-decision for the lab; never a cue.
    Refused,
    /// The provider's reply reached its output limit before a decision. A
    /// recorded non-decision for the lab, like a refusal; never a cue.
    OutputLimit,
}

pub struct Cancellation {
    stopped: Arc<AtomicBool>,
    cancelled: Arc<AtomicBool>,
    deadline: Instant,
}

impl Cancellation {
    pub(crate) fn deadline(&self) -> Instant {
        self.deadline
    }

    /// Stopped or cancelled by the caller, as opposed to only past the
    /// deadline. The lab link retires an expired request but ends the run on
    /// a withdrawal.
    pub(crate) fn is_withdrawn(&self) -> bool {
        self.stopped.load(Ordering::Acquire) || self.cancelled.load(Ordering::Acquire)
    }

    pub fn is_cancelled(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
            || self.cancelled.load(Ordering::Acquire)
            || Instant::now() >= self.deadline
    }
}

/// Parsed enum-only metadata, never a response body or an assertion of validity.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ObservedAction {
    Quiet,
    Show,
    Resolved,
    Withdraw,
    #[default]
    Unknown,
}
impl ObservedAction {
    pub(crate) fn parse(value: Option<&str>) -> Self {
        match value {
            Some(v) if v.eq_ignore_ascii_case("quiet") => Self::Quiet,
            Some(v) if v.eq_ignore_ascii_case("show") => Self::Show,
            Some(v) if v.eq_ignore_ascii_case("resolved") => Self::Resolved,
            Some(v) if v.eq_ignore_ascii_case("withdraw") => Self::Withdraw,
            _ => Self::Unknown,
        }
    }
    pub(crate) fn index(self) -> usize {
        match self {
            Self::Quiet => 0,
            Self::Show => 1,
            Self::Resolved => 2,
            Self::Withdraw => 3,
            Self::Unknown => 4,
        }
    }
}
/// Fixed privacy-safe category for why a cue evaluation chose quiet.
/// Derived in memory from a short model reason string, then the raw string is
/// immediately discarded so no free text or transcript words are ever kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum QuietReasonCategory {
    GarbledTranscript,
    AlreadyAnswered,
    NothingActionable,
    TooEarly,
    Other,
}

impl QuietReasonCategory {
    /// Classify a short quiet reason string in memory into a fixed enum
    /// category. Never retains or returns any substring of `reason`.
    pub fn classify(reason: &str) -> Self {
        // Bound classification work on untrusted input while respecting UTF-8 boundaries.
        let bounded = match reason.char_indices().nth(512) {
            Some((idx, _)) => &reason[..idx],
            None => reason,
        };
        let lower = bounded.trim().to_ascii_lowercase();
        if lower.is_empty() {
            return Self::Other;
        }
        match lower.as_str() {
            "garbledtranscript" | "garbled_transcript" | "garbled" => {
                return Self::GarbledTranscript;
            }
            "alreadyanswered" | "already_answered" => return Self::AlreadyAnswered,
            "tooearly" | "too_early" => return Self::TooEarly,
            "nothingactionable" | "nothing_actionable" => return Self::NothingActionable,
            "other" => return Self::Other,
            _ => {}
        }
        if [
            "garbled",
            "unintelligible",
            "fragmented",
            "fragment",
            "inaudible",
            "gibberish",
            "corrupt",
            "asr",
            "transcription error",
            "transcript error",
            "echo",
            "crosstalk",
            "unclear audio",
            "cut off",
            "cutoff",
            "broken sentence",
            "mangled",
            "noisy",
            "noise",
            "mumbled",
        ]
        .iter()
        .any(|needle| lower.contains(needle))
        {
            return Self::GarbledTranscript;
        }
        if [
            "already answered",
            "already addressed",
            "already asked",
            "already resolved",
            "already covered",
            "already stated",
            "already confirmed",
            "already clarified",
            "already known",
            "already shown",
            "already mentioned",
            "answered",
            "resolved",
            "duplicate",
            "repeated",
            "repeat",
            "redundant",
        ]
        .iter()
        .any(|needle| lower.contains(needle))
        {
            return Self::AlreadyAnswered;
        }
        if [
            "too early",
            "stale",
            "outdated",
            "mid-sentence",
            "mid sentence",
            "partial sentence",
            "incomplete",
            "still speaking",
            "active explanation",
            "let them finish",
            "let answer develop",
            "developing",
            "in progress",
            "ongoing",
            "wait",
            "premature",
            "not finished",
            "unfinished",
            "recently asked",
            "just asked",
        ]
        .iter()
        .any(|needle| lower.contains(needle))
        {
            return Self::TooEarly;
        }
        if [
            "nothing actionable",
            "no actionable",
            "not actionable",
            "no cue",
            "no gap",
            "no conflict",
            "no commitment",
            "no issue",
            "no question",
            "small talk",
            "chitchat",
            "chit-chat",
            "greeting",
            "pleasantry",
            "routine",
            "status update",
            "brainstorm",
            "hypothetical",
            "tentative",
            "casual",
            "off-topic",
            "off topic",
            "unrelated",
            "irrelevant",
            "no help",
            "nothing to add",
            "not needed",
            "unnecessary",
            "normal conversation",
            "nothing urgent",
            "nothing consequential",
            "no contradiction",
            "no omission",
            "complete response",
        ]
        .iter()
        .any(|needle| lower.contains(needle))
        {
            return Self::NothingActionable;
        }
        Self::Other
    }
}

/// Extracts and removes an optional `quietReason` or `reason` field from a
/// `quiet` reply object, classifying it immediately into a fixed enum category
/// and discarding the raw string so no free text leaves normalization.
/// Rejects reason fields on non-quiet actions, duplicate reason keys, or
/// non-string/non-null values.
pub(crate) fn take_quiet_reason(
    object: &mut serde_json::Map<String, serde_json::Value>,
) -> Result<Option<QuietReasonCategory>, ()> {
    let has_quiet_reason = object.contains_key("quietReason");
    let has_reason = object.contains_key("reason");
    if !has_quiet_reason && !has_reason {
        return Ok(None);
    }
    let is_quiet = object.get("action").and_then(serde_json::Value::as_str) == Some("quiet");
    if !is_quiet || (has_quiet_reason && has_reason) {
        return Err(());
    }
    let key = if has_quiet_reason {
        "quietReason"
    } else {
        "reason"
    };
    let value = object.remove(key).expect("key checked");
    match value {
        serde_json::Value::String(raw) => Ok(Some(QuietReasonCategory::classify(&raw))),
        serde_json::Value::Null => Ok(None),
        _ => Err(()),
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ObservationSupport {
    #[default]
    Unavailable,
    Unsupported,
    Supported,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ReplyObservation {
    pub raw: ObservedAction,
    pub normalized: ObservedAction,
    /// Unavailable when retired without an adapter observation; never infer support.
    pub support: ObservationSupport,
    /// Fixed category derived in memory from an optional quiet reason string.
    pub quiet_reason: Option<QuietReasonCategory>,
}
impl ReplyObservation {
    pub(crate) fn unobserved() -> Self {
        Self {
            support: ObservationSupport::Supported,
            ..Self::default()
        }
    }
}

/// Runs only on the worker. An adapter must bound its transport/output and
/// cooperate with cancellation. This trait is not an OS sandbox for providers.
/// No credentials, retry loop, fallback provider, or model runtime is supplied.
pub trait Evaluator: Send + 'static {
    fn evaluate(&mut self, request: &Request, cancel: &Cancellation) -> Result<String, Failure>;
    /// Take metadata from exactly the evaluation just returned, including Err.
    /// The default cannot invent a raw action for legacy/fictional adapters.
    fn take_observation(&mut self) -> ReplyObservation {
        ReplyObservation {
            support: ObservationSupport::Unsupported,
            ..ReplyObservation::default()
        }
    }
}

/// Internal lab lifecycle: settlement keeps a broker lease held through Rust
/// validation. It never performs I/O under the engine lock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Settlement {
    Current,
    StaleSuccess,
    Failed,
    /// Past the per-request deadline: no decision in time. The run continues.
    Expired,
    /// The provider refused this request, or its reply hit the output limit,
    /// and the broker already ended it. A non-decision; nothing more is sent
    /// for it and the run continues.
    Retired,
}

pub(crate) trait EvaluationLifecycle: Send + Sync {
    fn required_note_count(&self) -> Option<usize> {
        None
    }
    fn approve_notes(&self, _session: u64, _notes: &[Source]) -> Result<(), Failure> {
        Ok(())
    }
    fn scope_ready(&self) -> bool {
        true
    }
    fn retire_scope(&self) {}
    fn terminal(&self) -> Option<Failure>;
    fn cancel(&self);
    /// Whether Pause, Dismiss and other controls that cancel the request in
    /// flight also end the run, as they do for the lab. The in-app
    /// connection cancels only the request.
    fn ends_run_on_control(&self) -> bool {
        true
    }
    fn settle(&self, request: &Request, verdict: Settlement) -> Result<(), Failure>;
}

struct Job {
    id: u64,
    request: Request,
    cancel: Cancellation,
}
struct Pending {
    id: u64,
    request: Request,
    cancelled: Arc<AtomicBool>,
    deadline: Instant,
}

struct WorkerExit(Arc<AtomicBool>);
impl Drop for WorkerExit {
    fn drop(&mut self) {
        // Also retire the worker if an adapter unwinds. Never report a dead
        // worker as merely busy or launch a replacement automatically.
        self.0.store(true, Ordering::Release);
    }
}

/// One evaluation at a time, with no waiting backlog or automatic retries.
/// Expiry/cancellation releases the caller immediately. An uncooperative
/// evaluator still occupies this worker until it returns; it is never replaced
/// with another thread to conceal a stall. Drop cancels without waiting.
pub struct Worker {
    jobs: Option<SyncSender<Job>>,
    replies: Receiver<(u64, Result<Decision, Failure>, ReplyObservation)>,
    observation: ReplyObservation,
    stopped: Arc<AtomicBool>,
    active: Arc<AtomicBool>,
    pending: Option<Pending>,
    next_id: u64,
    budget: Duration,
    // A reply that completed before the deadline but was read after it.
    // Never applied; kept only so its action can be logged.
    late: Option<Decision>,
    // The cancel flag of a request already read as Expired whose adapter may
    // still be running. Expiry does not set it, so the lab link can retire
    // the request without ending the run; a later Stop or withdrawal does.
    expired: Option<Arc<AtomicBool>>,
}

impl Worker {
    pub fn start<E: Evaluator>(mut evaluator: E, budget: Duration) -> Result<Self, Failure> {
        if budget.is_zero() || budget > MAX_BUDGET {
            return Err(Failure::InvalidInput);
        }
        let (jobs, input) = mpsc::sync_channel::<Job>(1);
        let (output, replies) = mpsc::sync_channel(1);
        let stopped = Arc::new(AtomicBool::new(false));
        let active = Arc::new(AtomicBool::new(false));
        let finished = active.clone();
        let worker_stopped = stopped.clone();
        std::thread::Builder::new()
            .name("talkqte-cue-evaluator".into())
            .spawn(move || {
                let _exit = WorkerExit(worker_stopped);
                while let Ok(job) = input.recv() {
                    let mut observation = ReplyObservation::default();
                    let result = if job.cancel.is_cancelled() {
                        Err(Failure::Cancelled)
                    } else {
                        let reply = evaluator.evaluate(&job.request, &job.cancel);
                        observation = evaluator.take_observation();
                        reply
                            // Keep a backend's fixed codes, so the person
                            // sees why; anything else is an unavailable backend.
                            .map_err(|failure| match failure {
                                Failure::SignIn
                                | Failure::Credentials
                                | Failure::UsageLimit
                                | Failure::Billing
                                | Failure::Unreachable
                                | Failure::ModelUnavailable
                                | Failure::OtherModel
                                | Failure::InvalidDecision
                                | Failure::Refused
                                | Failure::OutputLimit => failure,
                                _ => Failure::EvaluatorUnavailable,
                            })
                            .and_then(|text| {
                                // A reply past only the deadline is still
                                // validated so the expiry can log its action;
                                // poll checks the deadline before reading it,
                                // so it is never applied.
                                if job.cancel.is_withdrawn() {
                                    Err(Failure::Cancelled)
                                } else {
                                    validate(&text, &job.request)
                                }
                            })
                    };
                    // A job withdrawn while it was validating sends no decision.
                    let result = if job.cancel.is_withdrawn() && result.is_ok() {
                        Err(Failure::Cancelled)
                    } else {
                        result
                    };
                    // A bounded mailbox never blocks cancellation or caller teardown.
                    let _ = output.try_send((job.id, result, observation));
                    finished.store(false, Ordering::Release);
                }
            })
            .map_err(|_| Failure::WorkerUnavailable)?;
        Ok(Self {
            jobs: Some(jobs),
            replies,
            observation: ReplyObservation::default(),
            stopped,
            active,
            pending: None,
            next_id: 0,
            budget,
            late: None,
            expired: None,
        })
    }

    /// An occupied worker must not cause callers to build a request backlog.
    /// A stopped worker is not busy: submission reports its terminal failure.
    pub(crate) fn is_busy(&self) -> bool {
        !self.stopped.load(Ordering::Acquire)
            && (self.pending.is_some() || self.active.load(Ordering::Acquire))
    }

    pub fn submit(&mut self, request: Request) -> Result<(), Failure> {
        if self.stopped.load(Ordering::Acquire) {
            return Err(Failure::WorkerUnavailable);
        }
        if self.pending.is_some() || self.active.load(Ordering::Acquire) {
            return Err(Failure::Busy);
        }
        // Discard a cancelled/expired attempt's late completion before reuse.
        while self.replies.try_recv().is_ok() {}
        self.late = None;
        self.observation = ReplyObservation::default();
        self.expired = None;
        let id = self
            .next_id
            .checked_add(1)
            .ok_or(Failure::WorkerUnavailable)?;
        self.next_id = id;
        let deadline = Instant::now() + self.budget;
        let cancelled = Arc::new(AtomicBool::new(false));
        let job = Job {
            id,
            request: request.clone(),
            cancel: Cancellation {
                stopped: self.stopped.clone(),
                cancelled: cancelled.clone(),
                deadline,
            },
        };
        self.active.store(true, Ordering::Release);
        if self
            .jobs
            .as_ref()
            .ok_or(Failure::WorkerUnavailable)?
            .try_send(job)
            .is_err()
        {
            self.active.store(false, Ordering::Release);
            return Err(Failure::WorkerUnavailable);
        }
        self.pending = Some(Pending {
            id,
            request,
            cancelled,
            deadline,
        });
        Ok(())
    }

    pub fn cancel_pending(&mut self) {
        if let Some(pending) = &self.pending {
            pending.cancelled.store(true, Ordering::Release);
        } else if let Some(expired) = self.expired.take() {
            // Stop after an expiry: the adapter still running can no longer
            // hand back a decision, and one it already delivered is dropped,
            // so no reply text is kept after Stop.
            expired.store(true, Ordering::Release);
            while self.replies.try_recv().is_ok() {}
            self.late = None;
        }
    }

    /// Poll and apply under the same lifecycle lock. `current` must reflect the
    /// active session, eligibility revision, cue identity and selected sources.
    /// Whole-input comparison catches changed/removed text even if a producer
    /// accidentally reuses a revision. Stop/pause/dismiss must cancel the work.
    pub fn poll(&mut self, current: &Request) -> Option<Result<Decision, Failure>> {
        self.poll_at(current, Instant::now())
    }

    /// Collect the immutable submitted ticket for the explicit lab policy.
    /// This makes NO current-context claim. Engine must check freshness under
    /// its lock before applying, and settle failures even when input is stale.
    pub(crate) fn poll_submitted(&mut self) -> Option<Result<Decision, Failure>> {
        let request = self.pending.as_ref()?.request.clone();
        self.poll_at(&request, Instant::now())
    }

    /// Tests only: the adapter has returned and its reply is in the channel.
    #[cfg(test)]
    pub(crate) fn adapter_finished(&self) -> bool {
        !self.active.load(Ordering::Acquire)
    }

    /// Tests only: the deadline of the request in flight.
    #[cfg(test)]
    pub(crate) fn pending_deadline(&self) -> Option<Instant> {
        self.pending.as_ref().map(|pending| pending.deadline)
    }

    /// The decision of the request that just expired, if it had completed
    /// but was read too late. For the timing log only; never applied.
    pub(crate) fn take_late_decision(&mut self) -> Option<Decision> {
        self.late.take()
    }

    pub(crate) fn take_observation(&mut self) -> ReplyObservation {
        std::mem::take(&mut self.observation)
    }

    fn poll_at(&mut self, current: &Request, now: Instant) -> Option<Result<Decision, Failure>> {
        self.observation = ReplyObservation::default();
        let pending = self.pending.as_ref()?;
        let invalid = if pending.cancelled.load(Ordering::Acquire) {
            Some(Failure::Cancelled)
        } else if pending.request != *current {
            Some(Failure::Stale)
        } else if now >= pending.deadline {
            Some(Failure::Expired)
        } else {
            None
        };
        if let Some(error) = invalid {
            if error == Failure::Expired {
                let id = pending.id;
                self.expired = Some(pending.cancelled.clone());
                if let Ok((reply, Ok(decision), _)) = self.replies.try_recv() {
                    self.late = (reply == id).then_some(decision);
                }
            } else {
                // Expiry is not a withdrawal: the adapter already sees its
                // deadline, and the lab link retires only that request.
                self.cancel_pending();
            }
            self.pending = None;
            return Some(Err(error));
        }
        match self.replies.try_recv() {
            Ok((id, result, observation)) => {
                let expected = self.pending.take().expect("pending checked");
                Some(if id == expected.id {
                    self.observation = observation;
                    result
                } else {
                    Err(Failure::Stale)
                })
            }
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                self.stopped.store(true, Ordering::Release);
                self.pending = None;
                Some(Err(Failure::WorkerUnavailable))
            }
        }
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Release);
        self.cancel_pending();
        self.jobs.take();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::atomic::AtomicUsize;

    fn request(existing: bool) -> Request {
        Request::new(
            7,
            12,
            vec![
                Source {
                    id: "e1".into(),
                    revision: 1,
                    provenance: Provenance::Transcript {
                        at_ms: 1_000,
                        speaker: "Unknown".into(),
                    },
                    text: "Someone should send the garden checklist.".into(),
                },
                Source {
                    id: "e2".into(),
                    revision: 1,
                    provenance: Provenance::Transcript {
                        at_ms: 3_000,
                        speaker: "Robin".into(),
                    },
                    text: "I will send the checklist.".into(),
                },
            ],
            existing.then(|| ExistingCue {
                id: "cue-1".into(),
                text: "Who will send the garden checklist?".into(),
                source_ids: vec!["e1".into()],
                asked: false,
            }),
        )
        .unwrap()
    }

    #[test]
    fn interview_mode_changes_only_the_explicit_mode_not_sources_or_identity() {
        let original = request(false);
        let meeting: serde_json::Value =
            serde_json::from_str(&original.prompt_input().unwrap()).unwrap();
        assert!(meeting.get("sessionMode").is_none());
        let interview = original.with_session_mode(SessionMode::Interview).unwrap();
        let mut input: serde_json::Value =
            serde_json::from_str(&interview.prompt_input().unwrap()).unwrap();
        assert_eq!(
            input.as_object_mut().unwrap().remove("sessionMode"),
            Some(json!("interview"))
        );
        assert_eq!(input, meeting);
        let restored = interview.with_session_mode(SessionMode::Meeting).unwrap();
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&restored.prompt_input().unwrap()).unwrap(),
            meeting
        );
        assert!(serde_json::from_str::<SessionMode>(r#""unsupported""#).is_err());
    }

    fn reply(action: &str) -> String {
        json!({"action":action,"cue": if action == "show" {json!("Who will send the garden checklist?")} else {json!(null)},
            "sourceIds":["e1","e2"]}).to_string()
    }

    struct Fixed(Result<String, Failure>);
    impl Evaluator for Fixed {
        fn evaluate(&mut self, _: &Request, _: &Cancellation) -> Result<String, Failure> {
            self.0.clone()
        }
    }

    fn finish(worker: &mut Worker, current: &Request) -> Result<Decision, Failure> {
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            if let Some(result) = worker.poll(current) {
                return result;
            }
            assert!(
                Instant::now() < deadline,
                "fictional worker failed to complete"
            );
            std::thread::yield_now();
        }
    }

    struct Held {
        started: mpsc::Sender<()>,
        release: Receiver<()>,
        calls: Arc<AtomicUsize>,
    }
    impl Evaluator for Held {
        fn evaluate(&mut self, _: &Request, cancel: &Cancellation) -> Result<String, Failure> {
            self.calls.fetch_add(1, Ordering::Relaxed);
            self.started.send(()).unwrap();
            self.release.recv_timeout(Duration::from_secs(3)).unwrap();
            // Return a valid reply even after cancellation, exercising the
            // boundary against an adapter that did not stop its own operation.
            let _ = cancel.is_cancelled();
            Ok(reply("quiet"))
        }
    }
    type HeldWorker = (Worker, Receiver<()>, mpsc::Sender<()>, Arc<AtomicUsize>);
    fn held_worker() -> HeldWorker {
        held_worker_with_budget(MAX_BUDGET)
    }
    fn held_worker_with_budget(budget: Duration) -> HeldWorker {
        let (started, receipt) = mpsc::channel();
        let (release, wait) = mpsc::channel();
        let calls = Arc::new(AtomicUsize::new(0));
        let worker = Worker::start(
            Held {
                started,
                release: wait,
                calls: calls.clone(),
            },
            budget,
        )
        .unwrap();
        (worker, receipt, release, calls)
    }
    fn wait_idle(worker: &Worker) {
        let deadline = Instant::now() + Duration::from_secs(2);
        while worker.active.load(Ordering::Acquire) {
            assert!(Instant::now() < deadline);
            std::thread::yield_now();
        }
    }

    #[test]
    fn a_reply_finished_past_the_deadline_is_kept_for_the_log_unless_withdrawn() {
        let input = request(false);
        for withdrawn in [false, true] {
            // An already expired job never enters Held. Allow the same startup
            // window as the receipt, then cross the real adapter deadline
            // before releasing its reply (and before the first poll).
            let startup = Duration::from_secs(2);
            let (mut worker, started, release, _) = held_worker_with_budget(startup);
            worker.submit(input.clone()).unwrap();
            started.recv_timeout(startup).unwrap();
            if withdrawn {
                worker.cancel_pending();
            }
            let deadline = worker.pending_deadline().unwrap();
            std::thread::sleep(deadline.saturating_duration_since(Instant::now()));
            release.send(()).unwrap();
            wait_idle(&worker);
            let polled = worker.poll(&input);
            if withdrawn {
                assert_eq!(polled, Some(Err(Failure::Cancelled)));
            } else {
                assert_eq!(polled, Some(Err(Failure::Expired)));
            }
            assert_eq!(
                worker.take_late_decision().map(|d| d.action),
                (!withdrawn).then_some(Action::Quiet)
            );
        }
    }

    #[test]
    fn stop_after_an_expiry_keeps_no_late_reply() {
        let input = request(false);
        for finished_before_stop in [false, true] {
            let (mut worker, started, release, _) = held_worker();
            worker.submit(input.clone()).unwrap();
            started.recv_timeout(Duration::from_secs(2)).unwrap();
            // Expire the pending request while the adapter is still held.
            let deadline = worker.pending_deadline().unwrap();
            assert_eq!(
                worker.poll_at(&input, deadline),
                Some(Err(Failure::Expired))
            );
            assert!(worker.take_late_decision().is_none());
            if finished_before_stop {
                release.send(()).unwrap();
                wait_idle(&worker);
            }
            worker.cancel_pending();
            if !finished_before_stop {
                release.send(()).unwrap();
                wait_idle(&worker);
            }
            // No decision, and so no cue text, is left after Stop.
            assert!(!matches!(worker.replies.try_recv(), Ok((_, Ok(_), _))));
            assert!(worker.take_late_decision().is_none());
        }
    }

    #[test]
    fn live_input_does_not_identify_the_listener_from_source_speaker_labels() {
        let sources = ["You", "Speaker 1", "Fictional Mira"]
            .into_iter()
            .enumerate()
            .map(|(i, speaker)| Source {
                id: format!("transcript:line-{i}"),
                revision: 0,
                provenance: Provenance::Transcript {
                    at_ms: i as u64,
                    speaker: speaker.into(),
                },
                text: "When does the garden open?".into(),
            })
            .collect();
        let request = Request::new(1, 1, sources, None)
            .unwrap()
            .with_listener(Some("Mira".into()), vec![])
            .unwrap();
        let input: serde_json::Value =
            serde_json::from_str(&request.prompt_input().unwrap()).unwrap();
        assert_eq!(input["userName"], "Mira");
        for event in input["events"].as_array().unwrap() {
            assert_eq!(event["speaker"], "Speaker");
            assert_eq!(event.as_object().unwrap().len(), 3);
        }
        assert!(input.get("priorNotes").is_none());
    }

    #[test]
    fn all_decisions_are_compact_proposals_with_explicit_evidence() {
        for (action, existing, expected) in [
            ("show", false, Action::Show),
            ("quiet", false, Action::Quiet),
            ("resolved", true, Action::Resolved),
            ("withdraw", true, Action::Withdraw),
        ] {
            let input = request(existing);
            let mut worker = Worker::start(Fixed(Ok(reply(action))), MAX_BUDGET).unwrap();
            worker.submit(input.clone()).unwrap();
            let result = finish(&mut worker, &input).unwrap();
            assert_eq!(result.action, expected);
            assert_eq!(result.source_ids, ["e1", "e2"]);
            assert_eq!(result.cue.is_some(), action == "show");
        }
        // The lab's full five-field reply is not the app's reply.
        let mut value: serde_json::Value = serde_json::from_str(&reply("quiet")).unwrap();
        value["reason"] = json!("A fictional reason.");
        value["observedUse"] = json!("not_observed");
        assert_eq!(
            validate(&value.to_string(), &request(true)),
            Err(Failure::InvalidDecision)
        );
    }

    #[test]
    fn malformed_or_unsupported_output_cannot_become_a_cue() {
        let valid: serde_json::Value = serde_json::from_str(&reply("show")).unwrap();
        let mut bad = vec![
            "not JSON".into(),
            "[]".into(),
            "x".repeat(MAX_REPLY_BYTES + 1),
            reply("resolved"),
            reply("withdraw"),
        ];
        for (key, value) in [
            ("sourceIds", json!(["missing"])),
            ("sourceIds", json!(["e1", "e1"])),
            ("sourceIds", json!([])),
            ("cue", json!(null)),
            ("cue", json!(" ")),
            ("cue", json!("x".repeat(241))),
            ("reason", json!("An explanation nobody asked for.")),
            ("action", json!("execute")),
            ("observedUse", json!("possible")),
            ("capture", json!(true)),
            ("cue", json!("hidden\u{001b} instruction")),
        ] {
            let mut value_with_error = valid.clone();
            value_with_error[key] = value;
            bad.push(value_with_error.to_string());
        }
        let mut missing_cue = valid;
        missing_cue.as_object_mut().unwrap().remove("cue");
        bad.push(missing_cue.to_string());
        bad.push(reply("quiet").replacen("{", "{\"action\":\"show\",", 1));
        for raw in bad {
            assert_eq!(
                validate(&raw, &request(false)),
                Err(Failure::InvalidDecision)
            );
        }
        assert_eq!(
            validate(&reply("show"), &request(true)),
            Err(Failure::InvalidDecision),
            "an evaluator cannot replace a visible cue"
        );
    }

    #[test]
    fn requests_bound_selected_context_and_keep_note_provenance() {
        let original = request(false);
        let make = |sources| Request::new(1, 1, sources, None);
        assert_eq!(make(vec![]).unwrap_err(), Failure::InvalidInput);
        assert_eq!(
            make(vec![original.sources[0].clone(); 2]).unwrap_err(),
            Failure::InvalidInput
        );
        let mut large = original.sources.clone();
        large[0].text = "x".repeat(MAX_SOURCE_BYTES + 1);
        assert_eq!(make(large).unwrap_err(), Failure::InvalidInput);
        for (count, size) in [(MAX_SOURCES + 1, 1), (MAX_SOURCES, MAX_SOURCE_BYTES)] {
            let sources = (0..count)
                .map(|i| Source {
                    id: format!("e{i}"),
                    text: "x".repeat(size),
                    ..original.sources[0].clone()
                })
                .collect();
            assert_eq!(make(sources).unwrap_err(), Failure::InvalidInput);
        }
        let mut cue = request(true).existing_cue.unwrap();
        cue.source_ids = vec!["unselected-note".into()];
        assert_eq!(
            Request::new(1, 1, original.sources.clone(), Some(cue)).unwrap_err(),
            Failure::InvalidInput
        );
        let note = Source {
            id: "granola:fictional-note".into(),
            revision: 4,
            provenance: Provenance::PriorNote {
                provider: crate::context::Provider::Granola,
                date: "2026-11-01".into(),
                title: "Garden review".into(),
            },
            text: "Earlier garden notes, not current speech.".into(),
        };
        let input = make(vec![note.clone()]).unwrap();
        let encoded = serde_json::to_value(&input).unwrap();
        assert_eq!(encoded["sources"][0]["provenance"]["kind"], "priorNote");
        assert_eq!(encoded["sources"][0]["provenance"]["date"], "2026-11-01");
        assert_eq!(
            encoded["sources"][0]["provenance"]["title"],
            "Garden review"
        );
        let mut invalid = note.clone();
        invalid.id = "n".repeat(161);
        assert_eq!(make(vec![invalid]).unwrap_err(), Failure::InvalidInput);
        let mut invalid = note;
        if let Provenance::PriorNote { title, .. } = &mut invalid.provenance {
            *title = "t".repeat(crate::context::MAX_TITLE_CHARS + 1);
        }
        assert_eq!(make(vec![invalid]).unwrap_err(), Failure::InvalidInput);
        assert!(!format!("{input:?}").contains("garden"));
        assert!(
            !format!("{:?}", validate(&reply("show"), &original).unwrap()).contains("checklist")
        );
    }

    #[test]
    fn changed_session_sources_cue_or_context_rejects_a_late_result() {
        for change in 0..7 {
            let original = request(true);
            let (mut worker, started, release, _) = held_worker();
            worker.submit(original.clone()).unwrap();
            started.recv_timeout(Duration::from_secs(2)).unwrap();
            let mut current = original.clone();
            match change {
                0 => current.session += 1,
                1 => current.context_revision += 1,
                2 => current.sources[0].revision += 1,
                3 => current.sources[0].text = "Corrected fictional line.".into(),
                4 => {
                    current.sources.pop();
                }
                5 => current.existing_cue = None,
                _ => current.existing_cue.as_mut().unwrap().id = "replacement-cue".into(),
            }
            assert_eq!(worker.poll(&current), Some(Err(Failure::Stale)));
            release.send(()).unwrap();
            wait_idle(&worker);
            assert!(
                worker.poll(&current).is_none(),
                "no result can revive after invalidation"
            );
        }
    }

    #[test]
    fn cancellation_has_no_backlog_retry_or_replacement_thread() {
        let input = request(false);
        let (mut worker, started, release, calls) = held_worker();
        worker.submit(input.clone()).unwrap();
        started.recv_timeout(Duration::from_secs(2)).unwrap();
        for _ in 0..100 {
            assert_eq!(worker.submit(input.clone()), Err(Failure::Busy));
        }
        worker.cancel_pending();
        assert_eq!(worker.poll(&input), Some(Err(Failure::Cancelled)));
        assert_eq!(
            worker.submit(input.clone()),
            Err(Failure::Busy),
            "cancel cannot spawn overlapping evaluations"
        );
        release.send(()).unwrap();
        wait_idle(&worker);
        worker.submit(input.clone()).unwrap();
        started.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(
            worker.poll(&input).is_none(),
            "old completion cannot satisfy a newer request"
        );
        release.send(()).unwrap();
        assert_eq!(finish(&mut worker, &input).unwrap().action, Action::Quiet);
        assert_eq!(calls.load(Ordering::Relaxed), 2);
    }

    #[test]
    fn expired_or_completed_but_unread_results_never_display() {
        let input = request(false);
        for complete_first in [false, true] {
            let (mut worker, started, release, calls) = held_worker();
            worker.submit(input.clone()).unwrap();
            started.recv_timeout(Duration::from_secs(2)).unwrap();
            if complete_first {
                release.send(()).unwrap();
                wait_idle(&worker);
            }
            let deadline = worker.pending.as_ref().unwrap().deadline;
            assert_eq!(
                worker.poll_at(&input, deadline),
                Some(Err(Failure::Expired))
            );
            // A reply that completed in time but was read late is kept only
            // for the timing log; one that finished after the deadline is not.
            assert_eq!(
                worker.take_late_decision().map(|d| d.action),
                complete_first.then_some(Action::Quiet)
            );
            assert!(worker.take_late_decision().is_none());
            if !complete_first {
                release.send(()).unwrap();
                wait_idle(&worker);
            }
            assert!(worker.poll(&input).is_none());
            assert!(worker.take_late_decision().is_none());
            assert_eq!(calls.load(Ordering::Relaxed), 1);
        }
    }

    #[test]
    fn failure_is_quiet_and_drop_does_not_wait_for_an_adapter() {
        let input = request(false);
        let mut worker = Worker::start(Fixed(Err(Failure::InvalidInput)), MAX_BUDGET).unwrap();
        worker.submit(input.clone()).unwrap();
        assert_eq!(
            finish(&mut worker, &input),
            Err(Failure::EvaluatorUnavailable)
        );
        assert!(worker.poll(&input).is_none());
        let (mut worker, started, release, calls) = held_worker();
        worker.submit(input).unwrap();
        started.recv_timeout(Duration::from_secs(2)).unwrap();
        let active = worker.active.clone();
        drop(worker);
        assert!(
            active.load(Ordering::Acquire),
            "drop returns before the held adapter"
        );
        release.send(()).unwrap();
        assert_eq!(calls.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn a_failed_worker_stays_unavailable_without_an_automatic_restart() {
        struct Broken;
        impl Evaluator for Broken {
            fn evaluate(&mut self, _: &Request, _: &Cancellation) -> Result<String, Failure> {
                panic!("fictional adapter failure");
            }
        }
        let input = request(false);
        let mut worker = Worker::start(Broken, MAX_BUDGET).unwrap();
        worker.submit(input.clone()).unwrap();
        assert_eq!(finish(&mut worker, &input), Err(Failure::WorkerUnavailable));
        assert_eq!(worker.submit(input), Err(Failure::WorkerUnavailable));
        assert!(Worker::start(Fixed(Ok(reply("quiet"))), Duration::ZERO).is_err());
        assert!(Worker::start(
            Fixed(Ok(reply("quiet"))),
            MAX_BUDGET + Duration::from_millis(1)
        )
        .is_err());
    }
    struct ObservedFixed {
        result: Result<String, Failure>,
        observation: ReplyObservation,
    }
    impl Evaluator for ObservedFixed {
        fn evaluate(&mut self, _: &Request, _: &Cancellation) -> Result<String, Failure> {
            self.result.clone()
        }
        fn take_observation(&mut self) -> ReplyObservation {
            std::mem::take(&mut self.observation)
        }
    }
    #[test]
    fn diagnostic_observation_travels_with_success_and_failure_only_once() {
        for result in [Ok(reply("quiet")), Err(Failure::Refused)] {
            let observation = ReplyObservation {
                raw: ObservedAction::Show,
                normalized: ObservedAction::Quiet,
                support: ObservationSupport::Supported,
                quiet_reason: None,
            };
            let input = request(false);
            let mut worker = Worker::start(
                ObservedFixed {
                    result: result.clone(),
                    observation,
                },
                MAX_BUDGET,
            )
            .unwrap();
            worker.submit(input.clone()).unwrap();
            let output = finish(&mut worker, &input);
            match result {
                Ok(_) => assert_eq!(output.unwrap().action, Action::Quiet),
                Err(f) => assert_eq!(output, Err(f)),
            }
            assert_eq!(worker.take_observation(), observation);
            assert_eq!(worker.take_observation(), ReplyObservation::default());
        }
    }
    struct ObservedHeld {
        started: mpsc::Sender<()>,
        release: Receiver<()>,
    }
    impl Evaluator for ObservedHeld {
        fn evaluate(&mut self, _: &Request, _: &Cancellation) -> Result<String, Failure> {
            self.started.send(()).unwrap();
            self.release.recv_timeout(Duration::from_secs(3)).unwrap();
            Ok(reply("quiet"))
        }
        fn take_observation(&mut self) -> ReplyObservation {
            ReplyObservation {
                raw: ObservedAction::Show,
                normalized: ObservedAction::Quiet,
                support: ObservationSupport::Supported,
                quiet_reason: None,
            }
        }
    }
    #[test]
    fn retired_ticket_never_amends_observation_after_late_result() {
        let input = request(false);
        let (started_tx, started) = mpsc::channel();
        let (release, wait) = mpsc::channel();
        let mut worker = Worker::start(
            ObservedHeld {
                started: started_tx,
                release: wait,
            },
            MAX_BUDGET,
        )
        .unwrap();
        worker.submit(input.clone()).unwrap();
        started.recv_timeout(Duration::from_secs(2)).unwrap();
        worker.cancel_pending();
        assert_eq!(worker.poll(&input), Some(Err(Failure::Cancelled)));
        assert_eq!(worker.take_observation(), ReplyObservation::default());
        release.send(()).unwrap();
        wait_idle(&worker);
        assert_eq!(worker.poll(&input), None);
        assert_eq!(worker.take_observation(), ReplyObservation::default());
        worker.submit(input.clone()).unwrap();
        started.recv_timeout(Duration::from_secs(2)).unwrap();
        release.send(()).unwrap();
        assert_eq!(finish(&mut worker, &input).unwrap().action, Action::Quiet);
        assert_eq!(
            worker.take_observation(),
            ReplyObservation {
                raw: ObservedAction::Show,
                normalized: ObservedAction::Quiet,
                support: ObservationSupport::Supported,
                quiet_reason: None,
            }
        );
    }

    #[test]
    fn quiet_reason_classifier_maps_fixed_categories_and_discards_free_text() {
        use QuietReasonCategory as Q;
        for (raw, expected) in [
            ("garbledTranscript", Q::GarbledTranscript),
            ("garbled_transcript", Q::GarbledTranscript),
            (
                "Fragmented ASR audio with echo around FICTIONAL_SENTINEL",
                Q::GarbledTranscript,
            ),
            ("alreadyAnswered", Q::AlreadyAnswered),
            (
                "Question already answered by Priya in the previous line",
                Q::AlreadyAnswered,
            ),
            ("Duplicate of an earlier cue", Q::AlreadyAnswered),
            ("tooEarly", Q::TooEarly),
            (
                "Too early: partial sentence while speaker is still explaining",
                Q::TooEarly,
            ),
            ("Stale context from earlier topic", Q::TooEarly),
            ("nothingActionable", Q::NothingActionable),
            (
                "Small talk and routine update with no commitment or gap",
                Q::NothingActionable,
            ),
            ("", Q::Other),
            ("   ", Q::Other),
            (
                "FICTIONAL_PRIVATE_SENTINEL completely uncategorized text",
                Q::Other,
            ),
        ] {
            let category = Q::classify(raw);
            assert_eq!(category, expected, "raw: {raw:?}");
            let serialized = serde_json::to_string(&category).unwrap();
            assert!(!serialized.contains("SENTINEL"));
            assert!(!serialized.contains("Priya"));
        }
        // Long multi-byte input stays bounded and never panics.
        let long = format!("{} garbled", "é".repeat(600));
        assert_eq!(Q::classify(&long), Q::Other);
    }

    #[test]
    fn take_quiet_reason_strips_raw_text_and_rejects_misplaced_fields() {
        let mut quiet: serde_json::Map<String, serde_json::Value> = serde_json::from_str(
            r#"{"action":"quiet","cue":null,"sourceIds":["e1"],"quietReason":"Fragmented audio mentioning FICTIONAL_SENTINEL"}"#,
        )
        .unwrap();
        assert_eq!(
            take_quiet_reason(&mut quiet),
            Ok(Some(QuietReasonCategory::GarbledTranscript))
        );
        assert!(!quiet.contains_key("quietReason"));
        assert!(!serde_json::to_string(&quiet).unwrap().contains("SENTINEL"));

        let mut quiet_null: serde_json::Map<String, serde_json::Value> = serde_json::from_str(
            r#"{"action":"quiet","cue":null,"sourceIds":["e1"],"quietReason":null}"#,
        )
        .unwrap();
        assert_eq!(take_quiet_reason(&mut quiet_null), Ok(None));
        assert!(!quiet_null.contains_key("quietReason"));

        for invalid in [
            r#"{"action":"show","cue":"Who owns it?","sourceIds":["e1"],"quietReason":"nothing actionable"}"#,
            r#"{"action":"quiet","cue":null,"sourceIds":["e1"],"quietReason":"too early","reason":"duplicate"}"#,
            r#"{"action":"quiet","cue":null,"sourceIds":["e1"],"quietReason":42}"#,
        ] {
            let mut obj: serde_json::Map<String, serde_json::Value> =
                serde_json::from_str(invalid).unwrap();
            assert_eq!(take_quiet_reason(&mut obj), Err(()), "input: {invalid}");
        }
    }
}
