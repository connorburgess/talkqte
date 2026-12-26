//! The quiet live list: decisions, actions, open questions and topics,
//! kept beside cues and never interrupting. Once a minute of session time,
//! when new speech arrived, one request sends the new transcript lines
//! (labelled only "Speaker"), up to 8 earlier lines, the list so far and the
//! listener's name to the cue provider; the reply is a list of operations the
//! engine checks before it applies any. The list never feeds cue requests and
//! cues never feed the list: separate requests, failure counts and status.
//!
//! This module holds no engine, capture, file or network handle. The engine
//! supplies eligible lines and resolves owners on this Mac; `net` sends.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashSet};

pub mod net;

/// Which sections ship. A section that has not passed the lab test ships
/// off: its operations are dropped and it is not shown or sent back to the
/// model. Round 2 of the lab (6 December 2026, prompt v2) graded every
/// section REVISE; Topics and Actions are closest and are on, Decisions
/// (overstated proposals) and Open questions (wrong answered states) off.
pub const DECISIONS_ON: bool = false;
pub const ACTIONS_ON: bool = false;
pub const OPEN_QUESTIONS_ON: bool = false;
pub const TOPICS_ON: bool = true;
/// Whether an open question may be marked answered. Off: round 2 found the
/// answered state right only half the time, so questions show as asked
/// and only "parked" retires one.
pub const QUESTION_ANSWERS_ON: bool = false;

/// The fixed system prompt: prompt v2 of the live-list lab, unchanged.
pub const SYSTEM_PROMPT: &str = include_str!("live_list/prompt.md");

/// One request per this much session time, and only with new speech.
pub const CADENCE_MS: u64 = 60_000;
/// After a minute with no new line, look again this much later.
pub const QUIET_RECHECK_MS: u64 = 5_000;
/// Earlier lines sent again as overlap before the new ones.
pub const OVERLAP_LINES: usize = 8;
/// Most lines in one request.
pub const MAX_EVENTS: usize = 48;
/// With more new lines than `MAX_EVENTS`, only the newest this many go.
pub const MAX_NEW_WHEN_OVER: usize = 40;
/// Serialized `events` bound.
pub const MAX_EVENTS_BYTES: usize = 16 * 1024;
/// Reply bound.
pub const MAX_REPLY_BYTES: usize = 4_096;
/// Operations applied from one reply; the rest are dropped.
pub const MAX_OPS: usize = 6;
/// Live items in a session; past it only updates, answers, retirements and
/// merges apply.
pub const MAX_ITEMS: usize = 60;
/// Sources kept per item, newest first kept.
pub const MAX_SOURCES: usize = 4;
pub const MAX_TEXT_CHARS: usize = 120;
pub const MAX_TEXT_WORDS: usize = 12;
/// Topics kept per meeting hour; past it a new topic folds into the
/// closest one already listed (round 2 suggestion). Never fewer than
/// `MIN_TOPICS` early in a meeting.
pub const TOPICS_PER_HOUR: u64 = 12;
pub const MIN_TOPICS: usize = 3;
/// Retired items older than this are not sent back to the model.
pub const RETIRED_SENT_FOR_MS: u64 = 10 * 60_000;
/// Skipped minutes in a row that stop the list for the session.
pub const FAILURES_TO_STOP: u8 = 3;
/// An item added or changed this recently shows the "New" marker.
pub const NEW_FOR_MS: u64 = 2 * 60_000;
/// Content-word share above which an add repeats an existing item.
pub const DUPLICATE_SHARE: f64 = 0.7;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Section {
    Decision,
    Action,
    Question,
    Topic,
}

impl Section {
    pub fn on(self) -> bool {
        match self {
            Self::Decision => DECISIONS_ON,
            Self::Action => ACTIONS_ON,
            Self::Question => OPEN_QUESTIONS_ON,
            Self::Topic => TOPICS_ON,
        }
    }

    fn parse(value: &str) -> Option<Self> {
        match value {
            "decision" => Some(Self::Decision),
            "action" => Some(Self::Action),
            "question" => Some(Self::Question),
            "topic" => Some(Self::Topic),
            _ => None,
        }
    }
}

/// The sections this build shows, in the notebook's order.
pub fn sections_on() -> Vec<Section> {
    [
        Section::Decision,
        Section::Action,
        Section::Question,
        Section::Topic,
    ]
    .into_iter()
    .filter(|section| section.on())
    .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ItemState {
    Open,
    Done,
    Cancelled,
    Reversed,
    Parked,
    Answered,
}

/// Who said a line, as this Mac knows it. Never sent anywhere.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineSpeaker {
    /// The microphone, in a session with both sources.
    You,
    /// The call, with the diarized speaker if the service gave one.
    Remote(Option<u32>),
    /// One source only: who spoke cannot be told.
    Unknown,
}

/// A transcript line the list may send: final, not an echo, and past the
/// echo hold. The engine builds these from the session's own lines.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub id: String,
    pub at_ms: u64,
    pub text: String,
    pub speaker: LineSpeaker,
}

/// An action's owner as the reply gave it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Owner {
    /// A name said in a cited line.
    Named(String),
    /// Whoever said this line; resolved on this Mac, never sent.
    SpeakerOf { line: String, speaker: LineSpeaker },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub id: String,
    pub section: Section,
    pub text: String,
    pub owner: Option<Owner>,
    pub due: Option<String>,
    pub state: ItemState,
    /// Cited line ids, oldest first, at most `MAX_SOURCES`.
    pub sources: Vec<String>,
    pub added_ms: u64,
    pub changed_ms: u64,
    /// For a decision added in the same reply that reversed another: the
    /// reversed item's id, shown struck through under this one.
    pub replaces: Option<String>,
}

/// Why the list stopped for the session.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum StopReason {
    ThreeFailures,
    KeyRejected,
    KeyUnavailable,
    RateLimited,
    Billing,
    ModelUnavailable,
    OtherModel,
}

impl StopReason {
    pub fn sentence(self) -> &'static str {
        match self {
            Self::ThreeFailures => "the provider did not answer three times.",
            Self::KeyRejected => "the provider refused the API key.",
            Self::KeyUnavailable => {
                concat!(
                    "the API key could not be read from ",
                    crate::platform::key_store!(),
                    "."
                )
            }
            Self::RateLimited => "the provider is limiting requests.",
            Self::Billing => "the provider account cannot pay for more requests.",
            Self::ModelUnavailable => {
                "the provider does not offer the chosen model. Choose another in Settings."
            }
            Self::OtherModel => {
                "the provider answered with a different model. The request may be billed."
            }
        }
    }
}

/// What a failed request does to the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    /// A timeout, an invalid or oversized reply, or the provider failing:
    /// the minute is skipped and its lines go again next time.
    Skip,
    /// Stops the list at once, as it stops cues.
    Stop(StopReason),
    /// Cancelled by the person or the session; neither counts.
    Cancelled,
}

impl Failure {
    pub fn of(failure: crate::cue_evaluator::Failure) -> Self {
        use crate::cue_evaluator::Failure as F;
        match failure {
            F::SignIn => Self::Stop(StopReason::KeyRejected),
            F::Credentials => Self::Stop(StopReason::KeyUnavailable),
            F::UsageLimit => Self::Stop(StopReason::RateLimited),
            F::Billing => Self::Stop(StopReason::Billing),
            F::ModelUnavailable => Self::Stop(StopReason::ModelUnavailable),
            // Trying again would only be billed again.
            F::OtherModel => Self::Stop(StopReason::OtherModel),
            F::Cancelled | F::Stale | F::Busy => Self::Cancelled,
            _ => Self::Skip,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    /// No update yet this session.
    Waiting,
    Updated,
    /// The last minute was skipped; earlier items stay.
    Skipped,
    Stopped,
}

/// One prepared request: its input JSON and what it covers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Prepared {
    pub input: String,
    /// Every line id in `events`.
    pub event_ids: Vec<String>,
    /// Lines this request covers once it succeeds: the new lines sent and
    /// any older new lines left out over the cap (never sent later).
    covers: Vec<String>,
    pub closing: bool,
}

#[derive(Serialize)]
struct WireLine<'a> {
    id: &'a str,
    speaker: &'static str,
    text: &'a str,
}

#[derive(Serialize)]
struct WireItem<'a> {
    id: &'a str,
    section: Section,
    text: &'a str,
    owner: Option<&'a str>,
    due: Option<&'a str>,
    state: ItemState,
}

/// What the model is told about an owner: a name it already saw in a line,
/// or that whoever spoke an earlier line owns it. Never who that was.
pub const SPEAKER_OF_EARLIER_LINE: &str = "speaker of an earlier line";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawReply {
    ops: Vec<serde_json::Value>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawOp {
    op: String,
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    into: Option<String>,
    #[serde(default)]
    section: Option<String>,
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    owner_name: Option<String>,
    #[serde(default)]
    owner_speaker_of: Option<String>,
    #[serde(default)]
    due: Option<String>,
    #[serde(default)]
    reason: Option<String>,
    #[serde(default)]
    source_ids: Vec<String>,
}

/// What one reply did, for tests and the content-free log.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Applied {
    pub applied: usize,
    pub dropped: usize,
}

#[derive(Default)]
struct ReplyLinks {
    reversed: Vec<String>,
    added_decisions: Vec<String>,
}

/// The live list of one session. Memory only; the engine keeps the final
/// list with a meeting the person keeps.
#[derive(Clone, Debug)]
pub struct LiveList {
    items: Vec<Item>,
    next_id: u64,
    /// Lines a successful request covered.
    covered: HashSet<String>,
    next_due_ms: u64,
    failures_in_row: u8,
    status: Status,
    stop: Option<StopReason>,
    updated_ms: Option<u64>,
    current_topic: Option<String>,
    /// Items added or changed since the dock peek was last open.
    unseen: BTreeSet<String>,
    requests: u64,
    /// The sections this list keeps: the shipped switches, or all four in
    /// the rule tests.
    sections: [bool; 4],
}

impl Default for LiveList {
    fn default() -> Self {
        Self::new(0)
    }
}

fn words(text: &str) -> HashSet<String> {
    text.split(|c: char| !(c.is_alphanumeric() || c == '\''))
        .filter(|word| word.chars().count() > 2)
        .map(str::to_lowercase)
        .collect()
}

/// Shared content words over the smaller item's: 1.0 when one repeats the
/// other. A check of model output, like the cue echo-overlap guard.
pub fn overlap(a: &str, b: &str) -> f64 {
    let (a, b) = (words(a), words(b));
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    a.intersection(&b).count() as f64 / a.len().min(b.len()) as f64
}

/// Whether `name` is said as a whole word in `text`, ignoring case.
pub fn says_name(text: &str, name: &str) -> bool {
    let name = name.trim().to_lowercase();
    if name.is_empty() {
        return false;
    }
    let text = text.to_lowercase();
    let mut start = 0;
    while let Some(found) = text[start..].find(&name) {
        let at = start + found;
        let end = at + name.len();
        let before = text[..at].chars().next_back();
        let after = text[end..].chars().next();
        if !before.is_some_and(char::is_alphabetic) && !after.is_some_and(char::is_alphabetic) {
            return true;
        }
        start = at + name.len().max(1);
        while !text.is_char_boundary(start) {
            start += 1;
        }
    }
    false
}

/// Topics allowed by `now_ms` of meeting time: 12 an hour, at least 3.
pub fn topic_cap(now_ms: u64) -> usize {
    let cap = (now_ms * TOPICS_PER_HOUR).div_ceil(3_600_000);
    usize::try_from(cap).unwrap_or(usize::MAX).max(MIN_TOPICS)
}

fn valid_text(text: &str) -> bool {
    let trimmed = text.trim();
    !trimmed.is_empty()
        && trimmed.chars().count() <= MAX_TEXT_CHARS
        && trimmed.split_whitespace().count() <= MAX_TEXT_WORDS
        && !trimmed.chars().any(char::is_control)
}

fn bounded(value: Option<String>, chars: usize) -> Option<String> {
    value
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty() && v.chars().count() <= chars && !v.chars().any(char::is_control))
}

impl LiveList {
    /// A list for a session starting at `now_ms`; its first request is due
    /// a minute later.
    pub fn new(now_ms: u64) -> Self {
        Self {
            items: Vec::new(),
            next_id: 1,
            covered: HashSet::new(),
            next_due_ms: now_ms.saturating_add(CADENCE_MS),
            failures_in_row: 0,
            status: Status::Waiting,
            stop: None,
            updated_ms: None,
            current_topic: None,
            unseen: BTreeSet::new(),
            requests: 0,
            sections: [DECISIONS_ON, ACTIONS_ON, OPEN_QUESTIONS_ON, TOPICS_ON],
        }
    }

    /// Tests only: a list keeping every section, so each section's rules
    /// are checked whatever ships.
    #[cfg(test)]
    pub(crate) fn all_sections(mut self) -> Self {
        self.sections = [true; 4];
        self
    }

    fn on(&self, section: Section) -> bool {
        self.sections[section as usize]
    }

    /// The sections this list keeps, in order.
    pub fn sections(&self) -> Vec<Section> {
        [
            Section::Decision,
            Section::Action,
            Section::Question,
            Section::Topic,
        ]
        .into_iter()
        .filter(|section| self.on(*section))
        .collect()
    }

    pub fn items(&self) -> &[Item] {
        &self.items
    }
    pub fn status(&self) -> Status {
        self.status
    }
    pub fn stop_reason(&self) -> Option<StopReason> {
        self.stop
    }
    pub fn updated_ms(&self) -> Option<u64> {
        self.updated_ms
    }
    pub fn current_topic(&self) -> Option<&str> {
        self.current_topic.as_deref()
    }
    pub fn requests(&self) -> u64 {
        self.requests
    }
    pub fn stopped(&self) -> bool {
        self.status == Status::Stopped
    }
    /// Items added or changed since the dock peek was last open.
    pub fn unseen(&self) -> usize {
        self.unseen
            .iter()
            .filter(|id| self.items.iter().any(|item| &item.id == *id))
            .count()
    }
    /// The person opened the dock peek: everything is seen.
    pub fn mark_seen(&mut self) {
        self.unseen.clear();
    }

    /// Whether a request is due on the session clock. The caller still
    /// needs a new line, a free worker and the session's approval.
    pub fn due(&self, now_ms: u64) -> bool {
        !self.stopped() && now_ms >= self.next_due_ms
    }

    /// No new line this minute: look again shortly.
    pub fn quiet(&mut self, now_ms: u64) {
        self.next_due_ms = now_ms.saturating_add(QUIET_RECHECK_MS);
    }

    /// Cues were turned off and on again: a stopped list starts afresh with
    /// its items, and the next request is a minute away.
    pub fn restart(&mut self, now_ms: u64) {
        if self.stopped() {
            self.stop = None;
            self.status = if self.updated_ms.is_some() {
                Status::Updated
            } else {
                Status::Waiting
            };
        }
        self.failures_in_row = 0;
        self.next_due_ms = now_ms.saturating_add(CADENCE_MS);
    }

    /// The request for `lines` (the session's eligible lines, in order), or
    /// `None` when no line is new. `closing` is the last request, at Stop.
    pub fn prepare(
        &mut self,
        lines: &[Line],
        now_ms: u64,
        user_name: Option<&str>,
        closing: bool,
    ) -> Option<Prepared> {
        let new: Vec<usize> = lines
            .iter()
            .enumerate()
            .filter(|(_, line)| !self.covered.contains(&line.id))
            .map(|(index, _)| index)
            .collect();
        let first_new = *new.first()?;
        let last = *new.last().expect("non-empty");
        // Over the cap, only the newest lines go; the rest are covered
        // without being sent and never filled in later.
        let mut new_start = if new.len() > MAX_EVENTS {
            new[new.len() - MAX_NEW_WHEN_OVER]
        } else {
            first_new
        };
        let mut overlap_start = new_start.saturating_sub(OVERLAP_LINES);
        let size = |from: usize| -> (usize, usize) {
            let lines = &lines[from..=last];
            let bytes = serde_json::to_string(
                &lines
                    .iter()
                    .map(|line| WireLine {
                        id: &line.id,
                        speaker: "Speaker",
                        text: &line.text,
                    })
                    .collect::<Vec<_>>(),
            )
            .map_or(usize::MAX, |text| text.len());
            (lines.len(), bytes)
        };
        let too_big =
            |(count, bytes): (usize, usize)| count > MAX_EVENTS || bytes > MAX_EVENTS_BYTES;
        while too_big(size(overlap_start)) && overlap_start < new_start {
            overlap_start += 1;
        }
        while too_big(size(overlap_start)) && new_start < last {
            new_start += 1;
            overlap_start = new_start;
        }
        let sent = &lines[overlap_start..=last];
        let events: Vec<WireLine> = sent
            .iter()
            .map(|line| WireLine {
                id: &line.id,
                speaker: "Speaker",
                text: &line.text,
            })
            .collect();
        let list: Vec<WireItem> = self
            .items
            .iter()
            .filter(|item| self.on(item.section))
            .filter(|item| {
                item.state == ItemState::Open
                    || now_ms.saturating_sub(item.changed_ms) < RETIRED_SENT_FOR_MS
            })
            .map(|item| WireItem {
                id: &item.id,
                section: item.section,
                text: &item.text,
                owner: match &item.owner {
                    Some(Owner::Named(name)) => Some(name.as_str()),
                    Some(Owner::SpeakerOf { .. }) => Some(SPEAKER_OF_EARLIER_LINE),
                    None => None,
                },
                due: item.due.as_deref(),
                state: item.state,
            })
            .collect();
        let mut input = serde_json::json!({
            "events": events,
            "newFrom": lines[new_start].id,
            "list": list,
        });
        if let Some(name) = user_name.filter(|name| !name.trim().is_empty()) {
            input["userName"] = name.into();
        }
        input["closing"] = closing.into();
        let covers = new
            .iter()
            .copied()
            .filter(|index| *index <= last)
            .map(|index| lines[index].id.clone())
            .collect();
        Some(Prepared {
            input: input.to_string(),
            event_ids: sent.iter().map(|line| line.id.clone()).collect(),
            covers,
            closing,
        })
    }

    /// The request was handed to the worker at `now_ms`.
    pub fn sent(&mut self, now_ms: u64) {
        self.requests = self.requests.saturating_add(1);
        self.next_due_ms = now_ms.saturating_add(CADENCE_MS);
    }

    /// A request failed: skip the minute, or stop.
    pub fn fail(&mut self, failure: Failure) {
        match failure {
            Failure::Cancelled => {}
            Failure::Skip => {
                self.failures_in_row = self.failures_in_row.saturating_add(1);
                if self.failures_in_row >= FAILURES_TO_STOP {
                    self.stop(StopReason::ThreeFailures);
                } else if !self.stopped() {
                    self.status = Status::Skipped;
                }
            }
            Failure::Stop(reason) => self.stop(reason),
        }
    }

    fn stop(&mut self, reason: StopReason) {
        self.status = Status::Stopped;
        self.stop = Some(reason);
    }

    fn item_index(&self, id: Option<&str>) -> Option<usize> {
        let id = id?;
        self.items.iter().position(|item| item.id == id)
    }

    fn topics(&self) -> usize {
        self.items
            .iter()
            .filter(|item| item.section == Section::Topic)
            .count()
    }

    fn live_count(&self) -> usize {
        self.items.len()
    }

    fn touch(&mut self, index: usize, sources: &[String], now_ms: u64) {
        let item = &mut self.items[index];
        for source in sources {
            if !item.sources.contains(source) {
                item.sources.push(source.clone());
            }
        }
        while item.sources.len() > MAX_SOURCES {
            item.sources.remove(0);
        }
        item.changed_ms = now_ms;
        let id = item.id.clone();
        if item.section == Section::Topic {
            self.current_topic = Some(id.clone());
        }
        self.unseen.insert(id);
    }

    /// Applies a reply to `prepared`. A reply that is not one bounded JSON
    /// object of operations fails whole and skips the minute; inside a
    /// valid reply, each invalid operation is dropped alone.
    pub fn apply(
        &mut self,
        prepared: &Prepared,
        reply: &str,
        now_ms: u64,
        lines: &[Line],
    ) -> Result<Applied, Failure> {
        if reply.len() > MAX_REPLY_BYTES {
            self.fail(Failure::Skip);
            return Err(Failure::Skip);
        }
        let Ok(raw) = serde_json::from_str::<RawReply>(reply) else {
            self.fail(Failure::Skip);
            return Err(Failure::Skip);
        };
        self.failures_in_row = 0;
        if !self.stopped() {
            self.status = Status::Updated;
        }
        self.updated_ms = Some(now_ms);
        for id in &prepared.covers {
            self.covered.insert(id.clone());
        }
        let mut report = Applied::default();
        report.dropped += raw.ops.len().saturating_sub(MAX_OPS);
        let mut links = ReplyLinks::default();
        for value in raw.ops.into_iter().take(MAX_OPS) {
            let applied = serde_json::from_value::<RawOp>(value)
                .ok()
                .is_some_and(|op| self.apply_op(op, prepared, now_ms, lines, &mut links));
            if applied {
                report.applied += 1;
            } else {
                report.dropped += 1;
            }
        }
        // A decision reversed and a decision added in the same reply: the
        // new one replaces the old, which is shown struck through under it.
        for (old, new) in links.reversed.iter().zip(&links.added_decisions) {
            if let Some(item) = self.items.iter_mut().find(|item| &item.id == new) {
                item.replaces = Some(old.clone());
            }
        }
        Ok(report)
    }

    fn apply_op(
        &mut self,
        op: RawOp,
        prepared: &Prepared,
        now_ms: u64,
        lines: &[Line],
        touched: &mut ReplyLinks,
    ) -> bool {
        // Every cited line must be in this request; one that is not drops
        // the operation, and the rest of the reply still applies.
        let sources = op.source_ids.clone();
        let cites_valid = sources.len() <= MAX_SOURCES
            && sources.iter().all(|id| prepared.event_ids.contains(id))
            && sources
                .iter()
                .enumerate()
                .all(|(i, id)| !sources[..i].contains(id));
        if !cites_valid {
            return false;
        }
        let line = |id: &str| lines.iter().find(|line| line.id == id);
        let owner = |section: Section| -> Option<Owner> {
            if section != Section::Action {
                return None;
            }
            if let Some(id) = op.owner_speaker_of.as_deref() {
                if prepared.event_ids.iter().any(|event| event == id) {
                    if let Some(found) = line(id) {
                        return Some(Owner::SpeakerOf {
                            line: id.to_string(),
                            speaker: found.speaker,
                        });
                    }
                }
            }
            // A name the cited lines do not say is removed; the item stays.
            let name = bounded(op.owner_name.clone(), 80)?;
            sources
                .iter()
                .filter_map(|id| line(id))
                .any(|line| says_name(&line.text, &name))
                .then_some(Owner::Named(name))
        };
        match op.op.as_str() {
            "add" => {
                let Some(section) = op.section.as_deref().and_then(Section::parse) else {
                    return false;
                };
                let Some(text) = op.text.as_deref().filter(|text| valid_text(text)) else {
                    return false;
                };
                if !self.on(section) || sources.is_empty() {
                    return false;
                }
                let text = text.trim().to_string();
                if let Some(index) = self.items.iter().position(|item| {
                    item.section == section
                        && item.state == ItemState::Open
                        && overlap(&item.text, &text) >= DUPLICATE_SHARE
                }) {
                    // A repeat becomes an update of the item it repeats.
                    if section == Section::Action {
                        if let Some(owner) = owner(section) {
                            self.items[index].owner = Some(owner);
                        }
                        if let Some(due) = bounded(op.due.clone(), 60) {
                            self.items[index].due = Some(due);
                        }
                    }
                    self.touch(index, &sources, now_ms);
                    return true;
                }
                if section == Section::Topic && self.topics() >= topic_cap(now_ms) {
                    // Over the hourly topic cap: the closest topic listed
                    // gains the line instead of a new, narrower one.
                    let closest = self
                        .items
                        .iter()
                        .enumerate()
                        .filter(|(_, item)| item.section == Section::Topic)
                        .max_by(|(_, a), (_, b)| {
                            overlap(&a.text, &text)
                                .total_cmp(&overlap(&b.text, &text))
                                .then_with(|| a.changed_ms.cmp(&b.changed_ms))
                        })
                        .map(|(index, _)| index);
                    if let Some(index) = closest {
                        self.touch(index, &sources, now_ms);
                        return true;
                    }
                    return false;
                }
                if self.live_count() >= MAX_ITEMS {
                    return false;
                }
                let id = format!("L{}", self.next_id);
                self.next_id += 1;
                let owner = owner(section);
                self.items.push(Item {
                    id: id.clone(),
                    section,
                    text,
                    owner,
                    due: (section == Section::Action)
                        .then(|| bounded(op.due.clone(), 60))
                        .flatten(),
                    state: ItemState::Open,
                    sources: Vec::new(),
                    added_ms: now_ms,
                    changed_ms: now_ms,
                    replaces: None,
                });
                let index = self.items.len() - 1;
                if section == Section::Decision {
                    touched.added_decisions.push(id);
                }
                self.touch(index, &sources, now_ms);
                true
            }
            "update" => {
                let Some(index) = self.item_index(op.id.as_deref()) else {
                    return false;
                };
                let section = self.items[index].section;
                if !self.on(section) || sources.is_empty() {
                    return false;
                }
                if let Some(text) = op.text.as_deref().filter(|text| valid_text(text)) {
                    self.items[index].text = text.trim().to_string();
                }
                if section == Section::Action {
                    if let Some(owner) = owner(section) {
                        self.items[index].owner = Some(owner);
                    }
                    if let Some(due) = bounded(op.due.clone(), 60) {
                        self.items[index].due = Some(due);
                    }
                }
                self.touch(index, &sources, now_ms);
                true
            }
            "answer" => {
                let Some(index) = self.item_index(op.id.as_deref()) else {
                    return false;
                };
                let item = &self.items[index];
                if !QUESTION_ANSWERS_ON
                    || item.section != Section::Question
                    || !self.on(item.section)
                    || item.state != ItemState::Open
                    || sources.is_empty()
                {
                    return false;
                }
                self.items[index].state = ItemState::Answered;
                self.touch(index, &sources, now_ms);
                true
            }
            "retire" => {
                let Some(index) = self.item_index(op.id.as_deref()) else {
                    return false;
                };
                let item = &self.items[index];
                let state = match (item.section, op.reason.as_deref()) {
                    (Section::Decision, Some("reversed")) => ItemState::Reversed,
                    (Section::Action, Some("done")) => ItemState::Done,
                    (Section::Action, Some("cancelled")) => ItemState::Cancelled,
                    (Section::Question, Some("parked")) => ItemState::Parked,
                    // Topics are never retired.
                    _ => return false,
                };
                if !self.on(item.section) || item.state != ItemState::Open || sources.is_empty() {
                    return false;
                }
                self.items[index].state = state;
                if state == ItemState::Reversed {
                    touched.reversed.push(self.items[index].id.clone());
                }
                self.touch(index, &sources, now_ms);
                true
            }
            "merge" => {
                let (Some(index), Some(into)) = (
                    self.item_index(op.id.as_deref()),
                    self.item_index(op.into.as_deref()),
                ) else {
                    return false;
                };
                if index == into
                    || self.items[index].section != self.items[into].section
                    || !self.on(self.items[into].section)
                {
                    return false;
                }
                let duplicate = self.items.remove(index);
                let into = if into > index { into - 1 } else { into };
                self.unseen.remove(&duplicate.id);
                if self.current_topic.as_deref() == Some(duplicate.id.as_str()) {
                    self.current_topic = Some(self.items[into].id.clone());
                }
                let mut sources = duplicate.sources;
                sources.retain(|id| !self.items[into].sources.contains(id));
                self.touch(into, &sources, now_ms);
                true
            }
            _ => false,
        }
    }
}

#[cfg(test)]
#[path = "live_list/tests.rs"]
mod tests;
