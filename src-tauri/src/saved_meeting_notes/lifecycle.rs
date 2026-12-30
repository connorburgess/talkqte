//! One bounded saved-note review/draft and at most one unsettled transport.
//! This module does no filesystem, key access or provider I/O.
use crate::{
    engine::{Segment, THEM, YOU},
    llm_provider::ResolvedModel,
    meeting_history::{Label, Meeting},
    meeting_notes::{self, Draft, PlanView, Prepared, Written},
    notes_allowance::{Allowance, Reservation, Usage},
};
use serde::{Deserialize, Serialize};
use std::sync::atomic::Ordering;

const CHANGED: &str =
    "The saved meeting or provider changed. Review it again; no summary was replaced.";

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct Source {
    pub id: String,
    pub revision: u64,
}
impl Source {
    fn of(meeting: &Meeting) -> Self {
        Self {
            id: meeting.id.clone(),
            revision: meeting.revision,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ReviewPlan {
    pub source: Source,
    pub title: String,
    pub ticket: String,
    pub plan: PlanView,
    pub usage: Usage,
    pub transcript_cut: Option<bool>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ReviewedDraft {
    pub source: Source,
    pub ticket: String,
    pub provider_name: &'static str,
    pub model: String,
    pub draft: Draft,
}

#[derive(Clone)]
struct Review {
    source: Source,
    title: String,
    ticket: String,
    prepared: Prepared,
    include_notes: bool,
}

pub(crate) struct Flight {
    review: Review,
    pub prepared: Prepared,
}

#[derive(Default)]
pub(crate) struct Lifecycle {
    generation: u64,
    review: Option<Review>,
    pending: Option<Flight>,
    draft: Option<(Review, Draft)>,
}

fn input(
    meeting: &Meeting,
    include_notes: bool,
    target: ResolvedModel,
) -> Result<Prepared, String> {
    if meeting.content.transcript_cut == Some(true) {
        return Err("The saved transcript is known to omit earlier lines. It cannot be regenerated as a whole source. Nothing was sent.".into());
    }
    // A likely echo the person did not keep as theirs ("It was me" saves it
    // as an ordinary line) is left out, as cues and the live list leave it
    // out during the meeting: the model would otherwise see the call's words
    // twice. Saved positions stay the raw ones, so citations still point at
    // the right line.
    let (positions, transcript): (Vec<usize>, Vec<Segment>) = meeting
        .content
        .transcript
        .iter()
        .enumerate()
        .filter(|(_, line)| !line.echo)
        .map(|(index, line)| {
            (
                index,
                Segment {
                    end_ms: None,
                    id: format!("saved-line-{index}"),
                    at_ms: line.at_ms,
                    speaker: match line.label {
                        Some(Label::You) => YOU,
                        Some(Label::Them) => THEM,
                        None => "Unknown speaker",
                    }
                    .into(),
                    speaker_id: line.speaker_id,
                    text: line.text.clone(),
                },
            )
        })
        .unzip();
    let provider = target.provider;
    let mut prepared = meeting_notes::prepare_for_with_speakers(
        target,
        &transcript,
        include_notes.then_some(meeting.content.notes.as_str()),
        &meeting.content.speaker_names,
        &meeting.content.speaker_merges,
    )
    .map_err(|e| e.message_for(provider).to_string())?;
    prepared
        .check_cap()
        .map_err(|e| e.message_for(provider).to_string())?;
    if prepared.worst_micro_usd_opt().is_none() {
        return Err("Saved regeneration requires known model pricing to bound this launch's cumulative allowance. Nothing was sent.".into());
    }
    prepared.bind_saved_positions(
        positions
            .into_iter()
            .zip(&transcript)
            .filter(|(_, line)| !line.text.trim().is_empty())
            .map(|(index, _)| index),
    );
    Ok(prepared)
}

impl Review {
    fn matches(&self, meeting: &Meeting, target: &ResolvedModel) -> bool {
        self.source == Source::of(meeting)
            && self.title == meeting.title
            && self.prepared.target() == target
            && !self.prepared.cancel_flag().load(Ordering::Acquire)
            && input(meeting, self.include_notes, target.clone())
                .is_ok_and(|prepared| prepared.fingerprint() == self.prepared.fingerprint())
    }
}

impl Lifecycle {
    pub fn plan(
        &mut self,
        meeting: &Meeting,
        allowance: &Allowance,
        include_notes: bool,
        target: ResolvedModel,
    ) -> Result<ReviewPlan, String> {
        if self.pending.is_some() {
            return Err(
                "The previous notes operation is still settling. Nothing else was sent.".into(),
            );
        }
        let prepared = input(meeting, include_notes, target)?;
        allowance
            .check(prepared.worst_micro_usd_opt())
            .map_err(|e| e.message_for(prepared.target().provider).to_string())?;
        self.generation = self
            .generation
            .checked_add(1)
            .ok_or("The notes operation limit was reached.")?;
        use sha2::{Digest, Sha256};
        let ticket = format!(
            "{:x}",
            Sha256::digest(
                format!(
                    "{}:{}:{}:{}",
                    meeting.id,
                    meeting.revision,
                    self.generation,
                    prepared.fingerprint()
                )
                .as_bytes()
            )
        );
        let plan = ReviewPlan {
            source: Source::of(meeting),
            title: meeting.title.clone(),
            ticket: ticket.clone(),
            plan: prepared.plan_view(),
            usage: allowance.usage().map_err(|e| e.message().to_string())?,
            transcript_cut: meeting.content.transcript_cut,
        };
        self.review = Some(Review {
            source: plan.source.clone(),
            title: plan.title.clone(),
            ticket,
            prepared,
            include_notes,
        });
        self.draft = None;
        Ok(plan)
    }

    pub fn begin(
        &mut self,
        meeting: &Meeting,
        allowance: &Allowance,
        target: &ResolvedModel,
        ticket: &str,
    ) -> Result<(Prepared, Reservation), String> {
        if self.pending.is_some() {
            return Err("A notes request is already settling. Nothing else was sent.".into());
        }
        let review = self
            .review
            .as_ref()
            .filter(|review| review.ticket == ticket && review.matches(meeting, target))
            .ok_or(CHANGED)?
            .clone();
        meeting_notes::check_model_answered()
            .map_err(|e| e.message_for(target.provider).to_string())?;
        let reservation = allowance
            .reserve(review.prepared.worst_micro_usd_opt())
            .map_err(|e| e.message_for(target.provider).to_string())?;
        self.review = None;
        self.pending = Some(Flight {
            review: review.clone(),
            prepared: review.prepared.clone(),
        });
        Ok((review.prepared, reservation))
    }

    /// Ledger settlement occurs outside this method, regardless of acceptance.
    /// The boolean permits an auth observation only under the caller's still-
    /// held store/registry guards; false means zero auth/draft effects.
    pub fn finish(
        &mut self,
        meeting: &Meeting,
        target: &ResolvedModel,
        ticket: &str,
        written: Written,
    ) -> (bool, Result<ReviewedDraft, String>) {
        if !self
            .pending
            .as_ref()
            .is_some_and(|flight| flight.review.ticket == ticket)
        {
            return (false, Err(CHANGED.into()));
        }
        let flight = self.pending.take().expect("matched flight");
        if !flight.review.matches(meeting, target) {
            return (false, Err(CHANGED.into()));
        }
        if !written.sent {
            return (false, Err("The request was not sent. Review again to retry; the saved summary is unchanged.".into()));
        }
        match written.result {
            Ok(draft) => {
                let reply = ReviewedDraft {
                    source: flight.review.source.clone(),
                    ticket: ticket.into(),
                    provider_name: target.provider.name(),
                    model: target.id.clone(),
                    draft: draft.clone(),
                };
                self.draft = Some((flight.review, draft));
                (true, Ok(reply))
            }
            Err(failure) => (true, Err(failure.message_for(target.provider))),
        }
    }

    pub fn cancel(&mut self, ticket: &str) {
        if let Some(flight) = self
            .pending
            .as_ref()
            .filter(|flight| flight.review.ticket == ticket)
        {
            flight.prepared.cancel_flag().store(true, Ordering::Release);
        }
        if self
            .review
            .as_ref()
            .is_some_and(|review| review.ticket == ticket)
        {
            self.review = None;
        }
        if self
            .draft
            .as_ref()
            .is_some_and(|(review, _)| review.ticket == ticket)
        {
            self.draft = None;
        }
    }

    pub fn unavailable(&mut self, ticket: &str) {
        self.cancel(ticket);
        if self
            .pending
            .as_ref()
            .is_some_and(|flight| flight.review.ticket == ticket)
        {
            self.pending = None;
        }
    }

    pub fn replacement(
        &self,
        meeting: &Meeting,
        target: &ResolvedModel,
        ticket: &str,
    ) -> Result<&Draft, String> {
        self.draft
            .as_ref()
            .filter(|(review, _)| review.ticket == ticket && review.matches(meeting, target))
            .map(|(_, draft)| draft)
            .ok_or(CHANGED.into())
    }

    pub fn replaced(&mut self, ticket: &str) {
        self.cancel(ticket);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{llm_provider::CueProvider, meeting_notes::Failure};
    fn meeting() -> Meeting {
        serde_json::from_value(serde_json::json!({
            "id":"00000000000000000000000000000001", "revision":1,
            "title":"Fictional seed review", "startedAtMs":1, "durationMs":100,
            "sources":"microphone", "notes":"Use the amber fixture.",
            "meetingNotes":"Previous kept summary must survive.",
            "transcript":[{"atMs":0,"text":"  "},{"atMs":10,"text":"The amber fixture failed because the seed changed."}], "cues":[]
        })).unwrap()
    }
    #[test]
    fn a_screen_is_not_part_of_a_saved_notes_request() {
        let plain = meeting();
        let mut shown = plain.clone();
        shown.content.screens = vec![crate::screen_text::Screen {
            id: "a".repeat(32),
            at_ms: 1_000,
            text: "Quillhaven slide".into(),
            picture: Some(crate::screen_pictures::Picture {
                width: 1_600,
                height: 900,
                bytes: 2_000,
            }),
        }];
        let body = |meeting: &Meeting| {
            let prepared = input(meeting, true, target(CueProvider::Anthropic)).unwrap();
            prepared.body().to_string()
        };
        assert!(!body(&shown).contains("Quillhaven"));
        assert_eq!(body(&shown), body(&plain));
    }
    fn target(provider: CueProvider) -> ResolvedModel {
        ResolvedModel {
            provider,
            id: "fictional-priced-model".into(),
            price: Some([0.001; 4].into()),
            least_effort: None,
            thinking: None,
            custom: false,
        }
    }
    fn draft() -> Draft {
        // A stand-in for already validated transport output. Citation validation
        // itself is exercised by meeting_notes' scripted provider tests.
        Draft {
            markdown: "## Summary\n- Check the seed.".into(),
            items: vec![],
            spent_micro_usd: None,
            notice: None,
        }
    }
    fn written(result: Result<Draft, Failure>, sent: bool) -> Written {
        Written {
            result,
            sent,
            spent_micro_usd: None,
        }
    }
    #[test]
    fn a_retired_model_is_answered_before_a_reviewed_request_is_sent() {
        let choose = |notes: &str| {
            meeting_notes::TEST_PREFERENCES.with(|chosen| {
                *chosen.borrow_mut() = Some(crate::llm_provider::Preferences {
                    cue_provider: CueProvider::Gemini,
                    notes_model_override: Some(notes.into()),
                    ..Default::default()
                })
            });
        };
        let meeting = meeting();
        let allowance = Allowance::default();
        let mut state = Lifecycle::default();
        choose("gemini-2.5-pro");
        let model = meeting_notes::active_target();
        assert_eq!(model.id, "gemini-helium");
        let review = state
            .plan(&meeting, &allowance, false, model.clone())
            .unwrap();
        assert!(review.plan.model_notice.is_some());
        let refused = state
            .begin(&meeting, &allowance, &model, &review.ticket)
            .err()
            .unwrap();
        assert!(refused.contains("was retired"), "{refused}");
        assert_eq!(allowance.usage().unwrap().sent_attempts, 0);
        // The answer leaves the reviewed request as it was.
        choose("gemini-helium");
        assert!(state
            .begin(&meeting, &allowance, &model, &review.ticket)
            .is_ok());
    }
    #[test]
    fn explicit_review_is_frozen_to_id_revision_provider_scope_and_ticket() {
        let meeting = meeting();
        let allowance = Allowance::default();
        let mut state = Lifecycle::default();
        let model = target(CueProvider::Anthropic);
        let first = state
            .plan(&meeting, &allowance, false, model.clone())
            .unwrap();
        let second = state
            .plan(&meeting, &allowance, true, model.clone())
            .unwrap();
        assert_ne!(first.ticket, second.ticket);
        assert!(state
            .begin(&meeting, &allowance, &model, &first.ticket)
            .is_err());
        for mutation in ["id", "revision", "text", "title", "provider"] {
            let mut changed = meeting.clone();
            let mut changed_model = model.clone();
            match mutation {
                "id" => changed.id = "00000000000000000000000000000002".into(),
                "revision" => changed.revision += 1,
                "text" => changed.content.transcript[1].text.push_str(" Correction."),
                "title" => changed.title.push_str(" renamed"),
                _ => changed_model.provider = CueProvider::OpenAi,
            }
            assert!(state
                .begin(&changed, &allowance, &changed_model, &second.ticket)
                .is_err());
            assert_eq!(allowance.usage().unwrap().sent_attempts, 0);
        }
        // A mark changes neither what was reviewed nor what is sent.
        let mut marked = meeting.clone();
        marked.content.transcript[1].marked = true;
        let body = |meeting| input(meeting, true, model.clone()).unwrap().body();
        assert_eq!(body(&marked), body(&meeting));
        let (prepared, lease) = state
            .begin(&marked, &allowance, &model, &second.ticket)
            .unwrap();
        let body = prepared.body().to_string();
        assert!(!body.contains("Previous kept summary"));
        assert!(body.contains("amber fixture"));
        assert!(state
            .plan(&meeting, &allowance, false, model.clone())
            .is_err());
        state.cancel(&second.ticket);
        lease.settle(true);
        let (auth, result) =
            state.finish(&meeting, &model, &second.ticket, written(Ok(draft()), true));
        assert!(!auth && result.is_err());
        assert_eq!(
            meeting.content.meeting_notes.as_deref(),
            Some("Previous kept summary must survive.")
        );
        assert_eq!(allowance.usage().unwrap().sent_attempts, 1);
    }
    #[test]
    fn all_provider_bodies_are_bounded_and_saved_citations_keep_raw_revision_positions() {
        for provider in [
            CueProvider::Anthropic,
            CueProvider::OpenAi,
            CueProvider::Gemini,
        ] {
            let mut meeting = meeting();
            let model = target(provider);
            let prepared = input(&meeting, false, model.clone()).unwrap();
            assert_eq!(prepared.saved_positions_for_test(), vec![Some(1)]);
            assert!(!prepared.body().to_string().contains("sourceIndex"));
            assert!(!prepared
                .body()
                .to_string()
                .contains("Use the amber fixture"));
            assert!(input(&meeting, true, model.clone())
                .unwrap()
                .body()
                .to_string()
                .contains("Use the amber fixture"));
            meeting.content.transcript_cut = Some(true);
            assert!(input(&meeting, false, model.clone()).is_err());
            meeting.content.transcript_cut = None;
            // Legacy absence stays unknown in review; never fabricated complete.
            let mut state = Lifecycle::default();
            assert_eq!(
                state
                    .plan(&meeting, &Allowance::default(), false, model.clone())
                    .unwrap()
                    .transcript_cut,
                None
            );
            meeting.content.transcript[1].text = "𐐷".repeat(60_001);
            assert!(input(&meeting, false, model.clone()).is_err());
            meeting.content.transcript[1].text = "\u{0001}".repeat(100_000);
            assert!(input(&meeting, false, model).is_err());
        }
    }
    #[test]
    fn failure_cancel_source_withdrawal_and_replay_cannot_replace_or_reset_allowance() {
        for change in ["failure", "cancel", "revision", "provider", "unavailable"] {
            let mut meeting = meeting();
            let allowance = Allowance::default();
            let mut state = Lifecycle::default();
            let mut model = target(CueProvider::Anthropic);
            let review = state
                .plan(&meeting, &allowance, false, model.clone())
                .unwrap();
            let (_, lease) = state
                .begin(&meeting, &allowance, &model, &review.ticket)
                .unwrap();
            match change {
                "cancel" => state.cancel(&review.ticket),
                "revision" => meeting.revision += 1,
                "provider" => model.provider = CueProvider::Gemini,
                "unavailable" => state.unavailable(&review.ticket),
                _ => {}
            }
            lease.settle(true);
            let (auth, result) = state.finish(
                &meeting,
                &model,
                &review.ticket,
                written(Err(Failure::SignIn), true),
            );
            assert_eq!(auth, change == "failure");
            assert!(result.is_err());
            assert!(state.replacement(&meeting, &model, &review.ticket).is_err());
            assert_eq!(allowance.usage().unwrap().sent_attempts, 1);
            assert!(
                !state
                    .finish(&meeting, &model, &review.ticket, written(Ok(draft()), true))
                    .0
            );
            assert_eq!(
                meeting.content.meeting_notes.as_deref(),
                Some("Previous kept summary must survive.")
            );
        }
    }
    #[test]
    fn success_requires_separate_replace_and_discard_cannot_restore_old_ticket() {
        let meeting = meeting();
        let allowance = Allowance::default();
        let mut state = Lifecycle::default();
        let model = target(CueProvider::Anthropic);
        let review = state
            .plan(&meeting, &allowance, false, model.clone())
            .unwrap();
        let (_, lease) = state
            .begin(&meeting, &allowance, &model, &review.ticket)
            .unwrap();
        lease.settle(true);
        let (auth, result) =
            state.finish(&meeting, &model, &review.ticket, written(Ok(draft()), true));
        assert!(auth && result.is_ok());
        assert_eq!(
            meeting.content.meeting_notes.as_deref(),
            Some("Previous kept summary must survive.")
        );
        assert_eq!(
            state
                .replacement(&meeting, &model, &review.ticket)
                .unwrap()
                .markdown,
            draft().markdown
        );
        state.replaced(&review.ticket);
        assert!(state.replacement(&meeting, &model, &review.ticket).is_err());
        let next = state
            .plan(&meeting, &allowance, false, model.clone())
            .unwrap();
        let (_, lease) = state
            .begin(&meeting, &allowance, &model, &next.ticket)
            .unwrap();
        lease.settle(true);
        assert!(state
            .finish(
                &meeting,
                &model,
                &next.ticket,
                written(Err(Failure::Cancelled), true),
            )
            .1
            .is_err());
        assert!(state.plan(&meeting, &allowance, false, model).is_err());
    }
    #[test]
    fn reviewed_draft_cannot_replace_after_metadata_local_summary_or_provider_revision() {
        let original = meeting();
        let mut state = Lifecycle::default();
        let allowance = Allowance::default();
        let model = target(CueProvider::Anthropic);
        let plan = state
            .plan(&original, &allowance, false, model.clone())
            .unwrap();
        let (_, lease) = state
            .begin(&original, &allowance, &model, &plan.ticket)
            .unwrap();
        lease.settle(true);
        assert!(state
            .finish(&original, &model, &plan.ticket, written(Ok(draft()), true))
            .1
            .is_ok());
        for kind in ["rename", "archive", "summary", "provider"] {
            let mut changed = original.clone();
            let mut changed_model = model.clone();
            match kind {
                "rename" => {
                    changed.title.push_str(" renamed");
                    changed.revision += 1;
                }
                "archive" => {
                    changed.archived = true;
                    changed.revision += 1;
                }
                "summary" => {
                    changed.content.meeting_notes_edit = Some("Person saved a correction.".into());
                    changed.revision += 1;
                }
                _ => changed_model.provider = CueProvider::OpenAi,
            }
            assert!(state
                .replacement(&changed, &changed_model, &plan.ticket)
                .is_err());
        }
        assert_eq!(
            original.content.meeting_notes.as_deref(),
            Some("Previous kept summary must survive.")
        );
    }

    #[test]
    fn saved_export_and_notes_request_follow_a_merge_a_rename_and_a_split() {
        let mut meeting: Meeting = serde_json::from_value(serde_json::json!({
            "id":"00000000000000000000000000000001", "revision":1,
            "title":"Fictional orchard call", "startedAtMs":1, "durationMs":100,
            "sources":"both", "application":"Fictional Call", "notes":"",
            "transcript":[
                {"atMs":1000,"label":"them","speakerId":0,"text":"Fictional opening about the orchard."},
                {"atMs":2000,"label":"them","speakerId":2,"text":"Fictional follow-up from the same person."},
                {"atMs":3000,"label":"them","speakerId":1,"text":"A different fictional voice."},
                {"atMs":4000,"label":"you","text":"Fictional reply from this Mac."}
            ], "cues":[]
        }))
        .unwrap();
        let model = target(CueProvider::Anthropic);
        let request = |meeting: &Meeting| {
            input(meeting, false, model.clone()).unwrap().body()["messages"][0]["content"]
                .as_str()
                .unwrap()
                .to_string()
        };
        let plain_export = meeting.markdown();
        let plain_request = request(&meeting);
        assert!(plain_export.contains("Speaker 3: Fictional follow-up from the same person."));
        assert!(plain_request.contains("Speaker 3: Fictional follow-up from the same person."));

        // Merged: Speaker 3's line uses Speaker 1's label, as Meetings shows it.
        meeting.content.speaker_merges =
            crate::meeting_history::merge_speakers(&meeting.content.speaker_merges, 2, 0).unwrap();
        for text in [meeting.markdown(), request(&meeting)] {
            assert!(text.contains("Speaker 1: Fictional opening about the orchard."));
            assert!(text.contains("Speaker 1: Fictional follow-up from the same person."));
            assert!(text.contains("Speaker 2: A different fictional voice."));
            assert!(text.contains("You: Fictional reply from this Mac."));
            assert!(!text.contains("Speaker 3"));
        }

        // Renaming the merged speaker names both of its lines.
        meeting
            .content
            .speaker_names
            .insert(0, "Fictional Ines".into());
        for text in [meeting.markdown(), request(&meeting)] {
            assert!(text.contains("Fictional Ines: Fictional opening about the orchard."));
            assert!(text.contains("Fictional Ines: Fictional follow-up from the same person."));
            assert!(text.contains("Speaker 2: A different fictional voice."));
        }
        meeting.content.speaker_names.clear();

        // Split restores the original labels exactly; line numbers never moved.
        meeting.content.speaker_merges.remove(&2);
        assert_eq!(meeting.markdown(), plain_export);
        assert_eq!(request(&meeting), plain_request);
        let ids: Vec<_> = meeting
            .content
            .transcript
            .iter()
            .map(|line| line.speaker_id)
            .collect();
        assert_eq!(ids, vec![Some(0), Some(2), Some(1), None]);
    }

    #[test]
    fn unkept_likely_echoes_stay_out_of_notes_regeneration_and_kept_ones_go_in_as_the_persons() {
        let meeting: Meeting = serde_json::from_value(serde_json::json!({
            "id":"00000000000000000000000000000002", "revision":1,
            "title":"Fictional seed swap", "startedAtMs":1, "durationMs":100,
            "sources":"both", "application":"Fictional Call", "notes":"",
            "transcript":[
                {"atMs":1000,"label":"them","text":"The fictional seed swap moves to Thursday."},
                {"atMs":1400,"label":"you","echo":true,"text":"The fictional seed swap moves to Thursday."},
                {"atMs":3000,"label":"you","text":"Thursday suits the fictional allotment."}
            ], "cues":[]
        }))
        .unwrap();
        let model = target(CueProvider::Anthropic);
        let prepared = input(&meeting, false, model.clone()).unwrap();
        let body = prepared.body()["messages"][0]["content"]
            .as_str()
            .unwrap()
            .to_string();
        assert_eq!(body.matches("seed swap moves to Thursday").count(), 1);
        assert!(!body.contains("Unknown speaker"));
        assert!(body.contains("Thursday suits the fictional allotment."));
        // Citations still point at the raw saved lines, skipping the echo.
        assert_eq!(prepared.saved_positions_for_test(), vec![Some(0), Some(2)]);

        // "It was me" saves the line as the person's: it is sent as theirs.
        let mut kept = meeting.clone();
        kept.content.transcript[1].echo = false;
        let prepared = input(&kept, false, model).unwrap();
        assert_eq!(
            prepared.saved_positions_for_test(),
            vec![Some(0), Some(1), Some(2)]
        );
    }

    #[test]
    fn all_echo_saved_transcript_is_refused_and_merged_speaker_owner_keeps_raw_citation_index() {
        let model = target(CueProvider::Anthropic);
        let all_echo: Meeting = serde_json::from_value(serde_json::json!({
            "id":"00000000000000000000000000000003", "revision":1,
            "title":"Fictional echo-only call", "startedAtMs":1, "durationMs":100,
            "sources":"both", "application":"Fictional Call", "notes":"",
            "transcript":[
                {"atMs":1000,"label":"you","echo":true,"text":"Fictional echo copy one."},
                {"atMs":2000,"label":"you","echo":true,"text":"Fictional echo copy two."}
            ], "cues":[]
        }))
        .unwrap();
        let allowance = Allowance::default();
        let mut state = Lifecycle::default();
        let err = state
            .plan(&all_echo, &allowance, false, model.clone())
            .unwrap_err();
        assert!(err.contains("Nothing was sent"), "{err}");
        assert_eq!(allowance.usage().unwrap().sent_attempts, 0);

        // Transitive merges 2 -> 1 -> 0 + rename 0 -> "Ada Park", with an echo at index 1.
        let mut merged: Meeting = serde_json::from_value(serde_json::json!({
            "id":"00000000000000000000000000000004", "revision":1,
            "title":"Fictional harbor plan", "startedAtMs":1, "durationMs":100,
            "sources":"both", "application":"Fictional Call", "notes":"",
            "transcript":[
                {"atMs":1000,"label":"them","speakerId":0,"text":"We should paint the fictional boathouse."},
                {"atMs":1300,"label":"you","echo":true,"text":"We should paint the fictional boathouse."},
                {"atMs":2000,"label":"them","speakerId":1,"text":"I can pick up primer on Wednesday."},
                {"atMs":3000,"label":"them","speakerId":2,"text":"I will book the scaffolding for Friday."}
            ], "cues":[]
        }))
        .unwrap();
        merged.content.speaker_names.insert(1, "Ben Ortiz".into());
        merged.content.speaker_merges =
            crate::meeting_history::merge_speakers(&merged.content.speaker_merges, 2, 1).unwrap();
        merged.content.speaker_merges =
            crate::meeting_history::merge_speakers(&merged.content.speaker_merges, 1, 0).unwrap();
        merged.content.speaker_names.insert(0, "Ada Park".into());

        let prepared = input(&merged, false, model).unwrap();
        // Raw indices skip index 1 (echo): [0, 2, 3].
        assert_eq!(
            prepared.saved_positions_for_test(),
            vec![Some(0), Some(2), Some(3)]
        );
        let body = prepared.body()["messages"][0]["content"]
            .as_str()
            .unwrap()
            .to_string();
        assert_eq!(body.matches("paint the fictional boathouse").count(), 1);
        assert!(body.contains("L3 [00:03] Ada Park: I will book the scaffolding for Friday."));
        assert!(!body.contains("Ben Ortiz"));

        // Action item citing L3 (originally speaker 2 at raw index 3) validates owner "Ada Park"
        // and keeps source_index == Some(3).
        let reply = serde_json::json!({
            "summary": [],
            "decisions": [],
            "actions": [{
                "text": "Book the scaffolding.",
                "owner": "Ada Park",
                "due": "Friday",
                "lines": ["L3"]
            }],
            "openQuestions": []
        });
        let checked = meeting_notes::check(&reply.to_string(), &prepared).unwrap();
        assert_eq!(checked.items.len(), 1);
        assert_eq!(checked.items[0].owner.as_deref(), Some("Ada Park"));
        assert_eq!(checked.items[0].sources[0].source_index, Some(3));
    }
}
