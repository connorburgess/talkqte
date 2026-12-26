//! Session-owned, fixed-size diagnostics. No requests, text, source identifiers,
//! credentials, provider responses, or wall-clock timestamps are retained here.
use super::*;
pub use crate::cue_evaluator::QuietReasonCategory;
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CueOutcomes {
    pub registered: bool,
    /// Accepted by the worker, not proof of an HTTP request or provider billing.
    pub dispatched: u64,
    pub pending: u64,
    pub quiet: u64,
    pub shown: u64,
    pub resolved: u64,
    pub withdrawn: u64,
    /// Valid current decision that the engine did not apply (e.g. repeat gate).
    pub suppressed: u64,
    pub stale: u64,
    pub cancelled: u64,
    pub errors: u64,
    /// Failed before worker submission; separate from terminal request outcomes.
    pub blocked: u64,
    /// Last fixed stopping issue, retained through revoke and session end.
    pub last_issue: Option<projection::Issue>,
    /// Aggregate counts of why the model chose quiet, by fixed category only.
    /// Omitted when empty; never stores free text or transcript words.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub quiet_reasons: BTreeMap<QuietReasonCategory, u64>,
}

impl CueOutcomes {
    /// The form a saved meeting keeps. A build from before the two model
    /// issues existed cannot read their codes: it would call the whole count
    /// history unreadable and lose it for good on its next save. The nearest
    /// code it knows is written instead; the screen keeps the exact reason
    /// while the session is open.
    pub(crate) fn for_saving(mut self) -> Self {
        self.last_issue = self.last_issue.map(|issue| match issue {
            projection::Issue::ModelUnavailable | projection::Issue::OtherModel => {
                projection::Issue::Unreachable
            }
            issue => issue,
        });
        self
    }

    #[cfg(test)]
    pub(super) fn accepted(&self) -> u64 {
        self.quiet
            .saturating_add(self.shown)
            .saturating_add(self.resolved)
            .saturating_add(self.withdrawn)
    }

    pub(super) fn accept(&mut self, outcome: EvaluationOutcome) {
        let count = match outcome {
            EvaluationOutcome::Quiet => &mut self.quiet,
            EvaluationOutcome::Shown => &mut self.shown,
            EvaluationOutcome::Resolved => &mut self.resolved,
            EvaluationOutcome::Withdrawn => &mut self.withdrawn,
        };
        *count = count.saturating_add(1);
    }

    pub(super) fn record_quiet_reason(&mut self, category: QuietReasonCategory) {
        let count = self.quiet_reasons.entry(category).or_insert(0);
        *count = count.saturating_add(1);
    }

    pub(super) fn finish_error(&mut self, failure: Failure) {
        let count = match failure {
            Failure::Cancelled | Failure::Busy => &mut self.cancelled,
            Failure::Stale => &mut self.stale,
            _ => &mut self.errors,
        };
        *count = count.saturating_add(1);
    }
}

impl Engine {
    pub fn cue_outcomes(&self) -> CueOutcomes {
        let mut outcomes = self.cue_outcomes.clone();
        outcomes.registered = self.evaluation.is_some();
        outcomes.last_issue = outcomes.last_issue.or_else(|| self.processing_issue());
        outcomes.pending = u64::from(
            self.evaluation
                .as_ref()
                .is_some_and(|s| s.pending.is_some()),
        );
        outcomes
    }
}

impl Engine {
    pub(crate) fn cue_evidence_snapshot(&self) -> crate::cue_outcome_history::History {
        use crate::cue_outcome_history::{Finality, Processor};
        let processor = self
            .evaluation
            .as_ref()
            .map_or(Processor::Unregistered, |s| {
                match s.permission.processor.id.as_str() {
                    "anthropic-api" => Processor::AnthropicApi,
                    "openai-api" => Processor::OpenaiApi,
                    "gemini-api" => Processor::GeminiApi,
                    _ => Processor::OtherRegistered,
                }
            });
        // Cancelling a ticket settles its engine accounting immediately, but
        // the worker may still be returning. Do not claim finality until both
        // fences agree; this does not claim HTTP/billing/capture completeness.
        let settled = self
            .evaluation
            .as_ref()
            .is_none_or(|s| s.pending.is_none() && !s.worker.is_busy());
        let state = if self.state.status == Status::Ended {
            if settled {
                Finality::Finalized
            } else {
                Finality::Incomplete
            }
        } else {
            Finality::InProgress
        };
        self.cue_evidence.capture(
            self.cue_outcomes().for_saving(),
            self.state.elapsed_ms,
            state,
            processor,
        )
    }
}
