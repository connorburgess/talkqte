//! In-memory permission only. Configurations come from trusted Rust adapter
//! registration, never an executable, URL or credential supplied by a webview.
use super::*;
use sha2::{Digest, Sha256};
use std::{fmt, sync::Arc};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProcessingLocation {
    OnDevice,
    Hosted { service: String },
}

/// Bounded display text supplied by trusted native adapter registration. It
/// describes the adapter's declared policy, not independent verification of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProcessorDisclosure {
    pub(super) name: String,
    pub(super) data_policy: String,
}

impl ProcessorDisclosure {
    pub fn new(name: String, data_policy: String) -> Result<Self, ProcessingError> {
        if !valid_label(&name, 256) || !valid_label(&data_policy, 2_048) {
            return Err(ProcessingError::InvalidScope);
        }
        Ok(Self { name, data_policy })
    }
}

/// What the review adds when the running list is on.
pub(crate) const RUNNING_LIST_DISCLOSURE: &str = " Running list on: each request also sends up to 8 earlier lines of this session that state a date, commitment, decision or number, picked in the app by fixed word rules.";

/// What the review adds when the live list is on.
/// Names what the list keeps: keep in step with `live_list::sections_on`.
pub(crate) const LIVE_LIST_DISCLOSURE: &str = " Live list on: about once a minute, and once more when the session stops, a separate request sends the lines since the last list request plus up to 8 earlier lines (at most 48, labelled only Speaker), the list so far and the session name, if you set one, to keep a quiet list of the topics talked about beside the cues.";

fn valid_label(value: &str, limit: usize) -> bool {
    !value.trim().is_empty() && value.len() <= limit && !value.chars().any(char::is_control)
}

/// Identifies the complete reviewed adapter configuration. This is not a
/// provider implementation or proof of its declared data-handling policy.
/// Deliberately not deserializable from IPC.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProcessorConfiguration {
    pub(super) id: String,
    pub(super) revision: u64,
    pub(super) model: String,
    pub(super) location: ProcessingLocation,
    policy_revision: String,
    pub(super) disclosure: ProcessorDisclosure,
    /// The effort asked of the model, for the development timing log.
    effort: Option<String>,
    /// Whether this backend may be sent approved prior notes.
    pub(super) accepts_notes: bool,
    pub(super) required_note_count: Option<usize>,
    /// Where the session's audio goes for transcription once this review is
    /// approved, when a cloud transcription service is selected. Part of the
    /// reviewed configuration, so the review names it as a destination.
    pub(super) audio_destination: Option<String>,
    /// Opt-in transcript-only projection, bound to this reviewed configuration.
    pub(super) bounded_history: bool,
    /// Opt-in running list of older qualifying session lines, bound to this
    /// reviewed configuration and named in its disclosure.
    pub(super) running_list: bool,
    /// The quiet live list's once-a-minute requests to this same backend,
    /// bound to this reviewed configuration and named in its disclosure.
    pub(super) live_list: bool,
    /// Lab flag: requests join fragmented lines into whole utterances. Off
    /// unless set; it changes how the same lines are written, not which.
    pub(super) utterances: bool,
    /// Lab flag: requests ask for the stronger owner-or-date wording. Off
    /// unless set.
    pub(super) owner_date_rule: bool,
}

impl ProcessorConfiguration {
    pub fn new(
        id: String,
        revision: u64,
        model: String,
        location: ProcessingLocation,
        policy_revision: String,
        disclosure: ProcessorDisclosure,
    ) -> Result<Self, ProcessingError> {
        let valid = |s: &str| valid_label(s, 256);
        if !valid(&id)
            || !valid(&model)
            || !valid(&policy_revision)
            || matches!(&location, ProcessingLocation::Hosted { service } if !valid(service))
        {
            return Err(ProcessingError::InvalidScope);
        }
        Ok(Self {
            id,
            revision,
            model,
            location,
            policy_revision,
            disclosure,
            effort: None,
            accepts_notes: true,
            required_note_count: None,
            audio_destination: None,
            bounded_history: false,
            running_list: false,
            live_list: false,
            utterances: false,
            owner_date_rule: false,
        })
    }

    /// A backend that is never sent prior notes: a review that selects one
    /// is refused, so the review cannot say a note will be sent.
    pub fn without_notes(mut self) -> Self {
        self.accepts_notes = false;
        self
    }

    /// An explicit diagnostic count, displayed before the owner prepares review.
    #[cfg(any(
        all(test, unix),
        all(
            debug_assertions,
            target_os = "macos",
            feature = "native-audio-spike",
            feature = "lab-evaluator"
        )
    ))]
    pub(crate) fn with_required_note_count(mut self, count: Option<usize>) -> Self {
        self.required_note_count = count;
        self
    }

    /// Opt into bounded transcript history for a transcript-only adapter.
    /// This changes the complete reviewed configuration and its disclosure;
    /// existing grants/reviews cannot authorize it. Default-off explicit API lab
    /// selection requires expanded session review.
    pub fn with_bounded_transcript_history(mut self) -> Result<Self, ProcessingError> {
        if self.running_list {
            return Err(ProcessingError::InvalidScope);
        }
        const DISCLOSURE: &str = " Transcript context: up to 24 segments from the last 90 seconds, subject to a 16384-byte serialized input limit and the approved speech scope. Visible cue evidence may be older. No prior notes.";
        if !self.bounded_history {
            self.disclosure.data_policy.push_str(DISCLOSURE);
        }
        if !valid_label(&self.disclosure.data_policy, 2_048) {
            return Err(ProcessingError::InvalidScope);
        }
        self.bounded_history = true;
        self.accepts_notes = false;
        Ok(self)
    }

    /// Opt into the running list: each request may also carry up to eight
    /// older lines from this session that state a date, a commitment, a
    /// decision or a numeric constraint, chosen by fixed phrase rules with no
    /// model call. This changes the complete reviewed configuration and its
    /// disclosure, so no existing grant or review can authorize it. Not
    /// combined with bounded history.
    pub fn with_running_list(mut self) -> Result<Self, ProcessingError> {
        if self.bounded_history {
            return Err(ProcessingError::InvalidScope);
        }
        if !self.running_list {
            self.disclosure
                .data_policy
                .push_str(RUNNING_LIST_DISCLOSURE);
        }
        if !valid_label(&self.disclosure.data_policy, 2_048) {
            return Err(ProcessingError::InvalidScope);
        }
        self.running_list = true;
        Ok(self)
    }

    /// Opt into whole utterances: each request joins consecutive lines one
    /// speaker said close together, ending without closing punctuation,
    /// into one event that lists every joined line's id. The same lines are
    /// sent as before, so the disclosure is unchanged; the flag is still
    /// part of the reviewed configuration, so a change waits for the next
    /// session.
    pub fn with_utterances(mut self) -> Self {
        self.utterances = true;
        self
    }

    /// Opt into the stronger owner-or-date wording of the cue prompt. The
    /// same lines are sent as before, so the disclosure is unchanged.
    pub fn with_owner_date_rule(mut self) -> Self {
        self.owner_date_rule = true;
        self
    }

    /// Opt into the live list: a separate request about once a minute, and
    /// once more at Stop, to this same backend. This changes the reviewed
    /// configuration and its disclosure, so no existing grant covers it.
    pub fn with_live_list(mut self) -> Result<Self, ProcessingError> {
        if !self.live_list {
            self.disclosure.data_policy.push_str(LIVE_LIST_DISCLOSURE);
        }
        if !valid_label(&self.disclosure.data_policy, 2_048) {
            return Err(ProcessingError::InvalidScope);
        }
        self.live_list = true;
        Ok(self)
    }

    /// Names the service the session's audio is sent to for transcription
    /// once this processor's review is approved.
    pub fn with_audio_destination(mut self, destination: String) -> Self {
        self.audio_destination = Some(destination);
        self
    }

    /// Names the effort a model backend asks for, so the development log
    /// can say which settings a run used.
    pub(super) fn diagnostic_effort(&self) -> &'static str {
        match self.effort.as_deref() {
            Some("low") => "low",
            Some("medium") => "medium",
            Some("high") => "high",
            Some("xhigh") => "xhigh",
            Some("max") => "max",
            Some("none") => "none",
            _ => "unknown",
        }
    }

    pub fn with_effort(mut self, effort: String) -> Self {
        self.effort = Some(effort);
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ConversationScope {
    NewSpeechOnly,
    RecentAndNewSpeech,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProcessingError {
    Unavailable,
    SessionInactive,
    InvalidScope,
    StaleReview,
}

/// Opaque, single-use review. Note fingerprints bind exact content and metadata
/// without retaining another excerpt copy in an outstanding review. Neither
/// this token nor a grant is persisted or serialized.
pub struct ProcessingReview {
    owner: Arc<()>,
    session: u64,
    generation: u64,
    processor: ProcessorConfiguration,
    conversation: ConversationScope,
    notes: Vec<[u8; 32]>,
}

impl fmt::Debug for ProcessingReview {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProcessingReview").finish_non_exhaustive()
    }
}

pub(super) struct Permission {
    pub(super) processor: ProcessorConfiguration,
    owner: Arc<()>,
    pub(super) generation: u64,
    pub(super) grant: Option<Grant>,
}

/// The transcription consent a session's own review gave: the session it
/// belongs to, the session time it was given (cloud transcription never sends
/// audio captured before it) and the transcription service the review named.
/// It is separate from the cue grant on purpose. The review states the two
/// independently: turning cues off ends what goes to the cue provider, while
/// transcription continues until the session ends. Never set by a launch
/// setting, so audio is never sent without a review shown in the app.
pub(in crate::engine) struct AudioConsent {
    session: u64,
    approved_at_ms: u64,
    destination: Option<String>,
}

pub(super) struct Grant {
    session: u64,
    /// The session time the grant was made. Cloud transcription never sends
    /// audio captured before it.
    approved_at_ms: u64,
    processor: ProcessorConfiguration,
    pub(super) after_ms: Option<u64>,
    pub(super) notes: Vec<Source>,
}

impl Permission {
    pub(super) fn new(processor: ProcessorConfiguration) -> Self {
        Self {
            processor,
            owner: Arc::new(()),
            generation: 0,
            grant: None,
        }
    }

    pub(super) fn revoke(&mut self) {
        self.generation = self
            .generation
            .checked_add(1)
            .expect("permission generation exhausted");
        self.grant = None;
    }

    pub(super) fn valid(&self, session: u64, notes: &[NoteTerms]) -> bool {
        self.grant.as_ref().is_some_and(|grant| {
            grant.session == session
                && grant.processor == self.processor
                && notes_match(&grant.notes, notes)
        })
    }
}

fn notes_match(approved: &[Source], notes: &[NoteTerms]) -> bool {
    approved
        .iter()
        .all(|source| notes.iter().any(|note| matches_note(&note.item, source)))
}

fn fingerprint(source: &Source) -> [u8; 32] {
    // Source contains only serializable strings, integers and tagged enums.
    Sha256::digest(serde_json::to_vec(source).expect("source serialization")).into()
}

// Recomputed only when the validated context changes, never on every native
// clock/status poll. Order alone is not a different processing scope.
pub(in crate::engine) fn context_fingerprint(notes: &[NoteTerms]) -> [u8; 32] {
    let mut fingerprints: Vec<_> = notes
        .iter()
        .map(|note| fingerprint(&note_source(&note.item)))
        .collect();
    fingerprints.sort_unstable();
    Sha256::digest(fingerprints.concat()).into()
}

impl Engine {
    /// Prepare exact sources from the current selected store. Unknown IDs,
    /// revisions, duplicates and oversized scope fail as a whole, never a
    /// partial grant. An imported note is not automatically approved here.
    pub fn review_processing(
        &self,
        conversation: ConversationScope,
        notes: &[(crate::context::Provider, String, u64)],
    ) -> Result<ProcessingReview, ProcessingError> {
        let state = self
            .evaluation
            .as_ref()
            .ok_or(ProcessingError::Unavailable)?;
        if !self.state.live
            || self.state.status != Status::Running
            || self.state.cues_paused
            || self.live_stopping
        {
            return Err(ProcessingError::SessionInactive);
        }
        if state.misconfigured || state.lab_terminal || self.model_calls_exhausted() {
            return Err(ProcessingError::Unavailable);
        }
        if state
            .lab
            .as_ref()
            .and_then(|lab| lab.required_note_count())
            .is_some_and(|count| count != notes.len())
            || notes.len() > crate::context::MAX_ITEMS
            || (!notes.is_empty() && !state.permission.processor.accepts_notes)
        {
            return Err(ProcessingError::InvalidScope);
        }
        let mut sources = Vec::new();
        for (provider, id, revision) in notes {
            let note = self
                .notes
                .iter()
                .find(|note| {
                    note.item.provider == *provider
                        && note.item.source_id == *id
                        && note.item.revision == *revision
                })
                .ok_or(ProcessingError::InvalidScope)?;
            sources.push(note_source(&note.item));
        }
        if !sources.is_empty() {
            let mut probe = sources.clone();
            // No conversation is read/sent for this size check. Reserve a tiny
            // serialized speech anchor so note metadata cannot exceed the
            // selected-input ceiling before approval. Actual speech is checked
            // atomically again before every dispatch, never silently trimmed.
            probe.push(Source {
                id: "transcript:scope-bound".into(),
                revision: 0,
                provenance: Provenance::Transcript {
                    at_ms: 0,
                    speaker: "Speaker".into(),
                },
                text: "Scope size check".into(),
            });
            let probe = Request::new(self.generation, 0, probe, None)
                .and_then(|r| r.with_session_mode(self.state.session_mode))
                .and_then(|r| r.with_listener(self.state.user_name.clone(), vec![]))
                .map_err(|_| ProcessingError::InvalidScope)?;
            if self.is_own_key() {
                probe
                    .own_key_prompt_input()
                    .map_err(|_| ProcessingError::InvalidScope)?;
            }
        }
        Ok(ProcessingReview {
            owner: Arc::clone(&state.permission.owner),
            session: self.generation,
            generation: state.permission.generation,
            processor: state.permission.processor.clone(),
            conversation,
            notes: sources.iter().map(fingerprint).collect(),
        })
    }

    fn reviewed_sources(&self, review: &ProcessingReview) -> Result<Vec<Source>, ProcessingError> {
        let permission = &self
            .evaluation
            .as_ref()
            .ok_or(ProcessingError::Unavailable)?
            .permission;
        if !self.state.live
            || self.state.status != Status::Running
            || self.state.cues_paused
            || self.live_stopping
        {
            return Err(ProcessingError::SessionInactive);
        }
        if !Arc::ptr_eq(&review.owner, &permission.owner)
            || review.session != self.generation
            || review.generation != permission.generation
            || review.processor != permission.processor
        {
            return Err(ProcessingError::StaleReview);
        }
        let mut notes = Vec::new();
        for expected in &review.notes {
            let source = self
                .notes
                .iter()
                .map(|note| note_source(&note.item))
                .find(|source| fingerprint(source) == *expected)
                .ok_or(ProcessingError::StaleReview)?;
            notes.push(source);
        }
        Ok(notes)
    }

    /// Native review ownership can discard invalid tokens without consuming a
    /// valid one or granting permission as a side effect of checking it.
    pub(crate) fn processing_review_is_current(&self, review: &ProcessingReview) -> bool {
        self.reviewed_sources(review).is_ok()
    }

    /// Bind a pending review to the available source set, including content
    /// changes with a reused revision. Reordering alone is not a scope change.
    /// Only a digest leaves this module; no extra excerpt copy is retained.
    pub(crate) fn processing_context_fingerprint(&self) -> [u8; 32] {
        self.processing_context_digest
    }

    /// Commit a reviewed scope under the engine lock. This never starts capture
    /// or constructs a provider; a native UI/adapter remains a separate gate.
    pub fn approve_processing(&mut self, review: ProcessingReview) -> Result<(), ProcessingError> {
        self.approve_processing_with_origin(review, false)
    }

    pub(crate) fn approve_processing_with_origin(
        &mut self,
        review: ProcessingReview,
        by_setting: bool,
    ) -> Result<(), ProcessingError> {
        // Existing launch settings acknowledge only the current fresh slice.
        // History requires an explicit review; no old setting can widen it.
        if by_setting && (review.processor.bounded_history || review.processor.running_list) {
            return Err(ProcessingError::InvalidScope);
        }
        if self.model_calls_exhausted() {
            return Err(ProcessingError::Unavailable);
        }
        let notes = self.reviewed_sources(&review)?;
        if self
            .evaluation
            .as_ref()
            .and_then(|s| s.lab.as_ref())
            .and_then(|lab| lab.required_note_count())
            .is_some_and(|count| count != notes.len())
        {
            return Err(ProcessingError::InvalidScope);
        }
        self.revoke_processing();
        if self.evaluation.as_ref().is_some_and(|s| s.lab_terminal) {
            return Err(ProcessingError::Unavailable);
        }
        self.evaluation.as_mut().unwrap().permission.grant = Some(Grant {
            session: review.session,
            approved_at_ms: self.state.elapsed_ms,
            processor: review.processor,
            after_ms: match review.conversation {
                ConversationScope::NewSpeechOnly => Some(self.state.elapsed_ms),
                ConversationScope::RecentAndNewSpeech => None,
            },
            notes: notes.clone(),
        });
        if let Some(lab) = self.evaluation.as_ref().and_then(|s| s.lab.as_ref()) {
            if lab.approve_notes(self.generation, &notes).is_err() {
                self.revoke_processing();
                return Err(ProcessingError::Unavailable);
            }
        }
        // The first review approved in this session also gives the
        // session's transcription consent. A later approval keeps it, so
        // turning cues back on never replaces an open transcription stream.
        if !by_setting {
            let session = self.generation;
            let at_ms = self.state.elapsed_ms;
            let state = self.evaluation.as_mut().unwrap();
            let destination = state.permission.processor.audio_destination.clone();
            if state
                .audio
                .as_ref()
                .is_none_or(|audio| audio.session != session || audio.destination != destination)
            {
                state.audio = Some(AudioConsent {
                    session,
                    approved_at_ms: at_ms,
                    destination,
                });
            }
        }
        // A new grant starts afresh: no run of timeouts, and no earlier cues
        // drawn from speech the new grant may not cover.
        if let Some(state) = &mut self.evaluation {
            state.approval_by_setting = by_setting;
            state.timeouts_in_row = 0;
            state.shown = None;
            state.earlier.clear();
        }
        self.record_connection("on");
        // Capture the new list boundary before another final or Stop can
        // arrive, even when the next clock tick is still pending.
        self.refresh_live_list_view();
        if review.conversation == ConversationScope::RecentAndNewSpeech {
            self.submit_evaluation();
        }
        Ok(())
    }

    /// The development timing log's record of the connection turning on or
    /// off. Names the backend and its settings, never an account or path.
    fn record_connection(&self, state: &'static str) {
        if !crate::timing_log::enabled() {
            return;
        }
        let Some(evaluation) = &self.evaluation else {
            return;
        };
        let processor = &evaluation.permission.processor;
        crate::timing_log::record(crate::timing_log::Event::Evaluator {
            session: self.generation,
            state,
            approval: if evaluation.approval_by_setting {
                "launchSetting"
            } else {
                "review"
            },
            backend: processor.id.clone(),
            model: processor.model.clone(),
            effort: processor.effort.clone(),
            running_list: processor.running_list,
            elapsed_ms: self.state.elapsed_ms,
        });
    }

    /// Disable evaluated processing, release grant/cue copies and cancel work.
    /// Transcript capture and ordinary notebook contents are not stopped here.
    pub fn revoke_processing(&mut self) {
        self.meeting_qa.cancel();
        if self.evaluation.is_none() {
            return;
        }
        let was_on = self
            .evaluation
            .as_ref()
            .is_some_and(|state| state.permission.grant.is_some());
        if was_on {
            if let Some(lab) = self.evaluation.as_ref().and_then(|s| s.lab.as_ref()) {
                lab.retire_scope();
            }
        }
        self.invalidate_evaluation();
        self.evaluation.as_mut().unwrap().permission.revoke();
        if was_on {
            self.record_connection("off");
        }
        self.set_evaluation_status(EvaluationStatus::Idle);
        self.evaluated_cue = None;
        self.state.cue = None;
        self.unshown = None;
        self.changed();
    }

    /// Rewords the reviewed transcription sentence `from` as `to` while
    /// nothing is approved yet, so the review names only what is captured.
    /// Any review already prepared goes stale. Changes nothing once a cue
    /// grant or the transcription consent was given, or when the reviewed
    /// text does not hold `from`. Returns whether the review changed.
    pub(crate) fn narrow_audio_review(&mut self, from: &str, to: &str) -> bool {
        let Some(state) = self.evaluation.as_mut() else {
            return false;
        };
        if state.permission.grant.is_some() || state.audio.is_some() || from == to {
            return false;
        }
        let disclosure = &state.permission.processor.disclosure;
        if !disclosure.data_policy.contains(from) {
            return false;
        }
        let Ok(narrowed) = ProcessorDisclosure::new(
            disclosure.name.clone(),
            disclosure.data_policy.replacen(from, to, 1),
        ) else {
            return false;
        };
        state.permission.processor.disclosure = narrowed;
        state.permission.revoke();
        true
    }

    /// Whether this engine's connection was configured with the live list,
    /// so its review names it.
    pub(crate) fn live_list_configured(&self) -> bool {
        self.evaluation
            .as_ref()
            .is_some_and(|state| state.permission.processor.live_list)
    }

    /// Whether the session's current approval covers the live list's
    /// requests: approved, the reviewed configuration names the list, and
    /// cues are not stopped. Never true after Stop begins.
    pub(crate) fn live_list_approved(&self) -> bool {
        self.has_processing_permission() && self.live_list_configured()
    }

    pub fn has_processing_permission(&self) -> bool {
        !self.live_stopping
            && self.state.status == Status::Running
            && self.evaluation.as_ref().is_some_and(|state| {
                !state.lab_terminal && state.permission.valid(self.generation, &self.notes)
            })
    }

    /// Cloud transcription's gate for `session`'s stream: the session time of
    /// the transcription consent the person gave in that session's own
    /// review. It holds while the session runs, whether or not cues are on:
    /// turning cues off, a cue provider failure, a request limit or a changed
    /// note scope ends the cue grant only. A grant from a launch setting never
    /// opens it, a later session's consent never opens an earlier session's
    /// stream, and in a lab run the lab's own scope still gates it.
    pub fn audio_approval(&self, session: u64) -> Option<u64> {
        if session != self.generation || self.live_stopping || self.state.status != Status::Running
        {
            return None;
        }
        let state = self.evaluation.as_ref()?;
        if state.lab_terminal || state.lab.as_ref().is_some_and(|lab| !lab.scope_ready()) {
            return None;
        }
        let audio = state.audio.as_ref()?;
        (audio.session == session
            && audio.destination == state.permission.processor.audio_destination)
            .then_some(audio.approved_at_ms)
    }

    /// Why an open cloud stream must stop sending now, if it must: the lab
    /// run ended, or the session's transcription consent no longer holds (a
    /// different session, or the session ended). A Stop in progress keeps it
    /// sending, so the last captured audio is transcribed.
    pub fn audio_withdrawal(&self, session: u64) -> Option<&'static str> {
        if session != self.generation {
            return Some("withdrawn");
        }
        if self.audio_approval(session).is_some() || self.live_stopping {
            return None;
        }
        if self
            .evaluation
            .as_ref()
            .is_some_and(|state| state.lab_terminal)
        {
            return Some("lab_ended");
        }
        Some("withdrawn")
    }

    pub(in crate::engine) fn reconcile_processing_permission(&mut self) {
        let invalid = self.evaluation.as_ref().is_some_and(|state| {
            state.permission.grant.is_some()
                && !state.permission.valid(self.generation, &self.notes)
        });
        if !invalid {
            return;
        }
        // A pure removal may narrow an existing own-key grant. Revisions,
        // altered metadata/content and withheld/revoked copies still stop it.
        // Increment ownership generation so old review tokens cannot return.
        let can_narrow = self.is_own_key()
            && self
                .evaluation
                .as_ref()
                .and_then(|s| s.permission.grant.as_ref())
                .is_some_and(|grant| {
                    grant.session == self.generation
                        && grant.processor
                            == self
                                .evaluation
                                .as_ref()
                                .expect("own-key evaluator")
                                .permission
                                .processor
                        && !grant.notes.is_empty()
                        && grant.notes.iter().all(|source| {
                            self.notes.iter().any(|n| matches_note(&n.item, source))
                                || (!self
                                    .notes
                                    .iter()
                                    .any(|n| note_source(&n.item).id == source.id)
                                    && !self
                                        .withheld_notes
                                        .iter()
                                        .any(|key| source.id == format!("prior:{key}")))
                        })
                });
        if can_narrow {
            self.invalidate_evaluation();
            // Evaluated repeat keys include cue wording; keep independent
            // phrase-rule/Asked-you bookkeeping, not derived note text.
            self.last_shown
                .retain(|(key, _)| !key.starts_with("Evaluated:"));
            self.evaluated_cue = None;
            self.state.cue = None;
            self.unshown = None;
            let state = self.evaluation.as_mut().expect("own-key evaluator");
            // Cue text can contain withdrawn snapshot content. Do not carry
            // it into later requests as a visible or earlier cue.
            state.shown = None;
            state.earlier.clear();
            state.permission.generation = state
                .permission
                .generation
                .checked_add(1)
                .expect("permission generation");
            let grant = state.permission.grant.as_mut().expect("reviewed grant");
            grant
                .notes
                .retain(|source| self.notes.iter().any(|n| matches_note(&n.item, source)));
            if grant.notes.is_empty() {
                grant.after_ms = Some(self.state.elapsed_ms);
                grant.approved_at_ms = self.state.elapsed_ms;
            }
            self.changed();
        } else {
            self.revoke_processing();
            self.set_evaluation_status(EvaluationStatus::Unavailable(
                EvaluationIssue::ScopeChanged,
            ));
        }
    }
}
