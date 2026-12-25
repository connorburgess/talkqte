//! Current Engine memory only. No history/export, request text, or HTTP telemetry.
use super::*;
use crate::cue_evaluator::ReplyObservation;

/// Only engine gates may supply a key to diagnostics and the timing log.
pub(super) enum DropReason {
    StaleRequest,
    Stale,
    Slot,
    Asked,
    ExpiredSource,
    Cooldown,
    Focus,
    Repeat,
    SpokenQuestion,
    EchoOverlap,
    ConflictWording,
    RepeatSources,
}

const SAFE: u64 = (1 << 53) - 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Identity {
    processor: &'static str,
    model: &'static str,
    effort: &'static str,
}
impl Identity {
    pub(super) fn of(config: &ProcessorConfiguration) -> Self {
        use crate::llm_provider::{priced_model, CueProvider};
        let provider = match config.id.as_str() {
            "anthropic-api" => Some(CueProvider::Anthropic),
            "openai-api" => Some(CueProvider::OpenAi),
            "gemini-api" => Some(CueProvider::Gemini),
            _ => None,
        };
        Self {
            processor: match provider {
                Some(CueProvider::Anthropic) => "anthropicApi",
                Some(CueProvider::OpenAi) => "openaiApi",
                Some(CueProvider::Gemini) => "geminiApi",
                None => "otherRegistered",
            },
            // Only catalog-owned static strings can cross this boundary.
            model: provider
                .and_then(|p| priced_model(p, &config.model))
                .map_or("customRedacted", |m| m.id),
            effort: config.diagnostic_effort(),
        }
    }
}
impl Default for Identity {
    fn default() -> Self {
        Self {
            processor: "unregistered",
            model: "unknown",
            effort: "unknown",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct InputProfile {
    sources: usize,
    speech: usize,
    age: usize,
    prior: usize,
    screen: usize,
}
fn count_bin(count: usize) -> usize {
    match count {
        0 => 0,
        1 => 1,
        2..=3 => 2,
        4..=6 => 3,
        _ => 4,
    }
}
fn age_bin(now: u64, newest: Option<u64>) -> usize {
    match newest {
        None => 0,
        Some(at) if at > now => 5,
        Some(at) => match now - at {
            0..=1999 => 1,
            2000..=5999 => 2,
            6000..=17999 => 3,
            _ => 4,
        },
    }
}
impl InputProfile {
    pub(super) fn of(request: &Request, sent_at_ms: u64) -> Self {
        let mut speech = 0;
        let mut newest = None;
        for at in request.sources().iter().filter_map(source_time) {
            speech += 1;
            newest = Some(newest.map_or(at, |old: u64| old.max(at)));
        }
        Self {
            sources: count_bin(request.sources().len()),
            speech: count_bin(speech),
            age: age_bin(sent_at_ms, newest),
            prior: usize::from(request.sources().iter().any(|s| source_time(s).is_none())),
            screen: match request.existing_cue() {
                None => 0,
                Some(c) if c.asked => 2,
                Some(_) => 1,
            },
        }
    }
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InputCounts {
    sources: [u64; 5],
    speech: [u64; 5],
    age: [u64; 6],
    prior: [u64; 2],
    screen: [u64; 3],
}
fn increment(value: &mut u64, overflow: &mut bool) {
    if *value < SAFE {
        *value += 1;
    } else {
        *overflow = true;
    }
}
impl InputCounts {
    fn add(&mut self, input: InputProfile, overflow: &mut bool) {
        for value in [
            &mut self.sources[input.sources],
            &mut self.speech[input.speech],
            &mut self.age[input.age],
            &mut self.prior[input.prior],
            &mut self.screen[input.screen],
        ] {
            increment(value, overflow);
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DecisionDiagnostics {
    version: u8,
    identity: Identity,
    /// Custom identities are deliberately indistinguishable: never claim single.
    consistency: &'static str,
    overflow: bool,
    dispatched: u64,
    terminal: u64,
    unsupported: u64,
    raw: [u64; 5],
    normalized: [u64; 5],
    quiet_transitions: [[u64; 3]; 5],
    dispatch_input: InputCounts,
    quiet_input: InputCounts,
    drop_reasons: std::collections::BTreeMap<&'static str, u64>,
}
impl Default for DecisionDiagnostics {
    fn default() -> Self {
        Self {
            version: 1,
            identity: Identity::default(),
            consistency: "unknown",
            overflow: false,
            dispatched: 0,
            terminal: 0,
            unsupported: 0,
            raw: [0; 5],
            normalized: [0; 5],
            quiet_transitions: [[0; 3]; 5],
            dispatch_input: InputCounts::default(),
            quiet_input: InputCounts::default(),
            drop_reasons: Default::default(),
        }
    }
}
impl DecisionDiagnostics {
    pub(super) fn observe_identity(&mut self, identity: Identity) {
        if self.consistency == "mixed" {
            return;
        }
        if self.identity.processor != "unregistered" && self.identity != identity {
            self.identity = Identity {
                processor: "unknown",
                ..Identity::default()
            };
            self.consistency = "mixed";
        } else {
            self.identity = identity;
            self.consistency = if identity.model == "customRedacted" {
                "redacted"
            } else {
                "single"
            };
        }
    }
    pub(super) fn dispatch(&mut self, input: InputProfile) {
        increment(&mut self.dispatched, &mut self.overflow);
        self.dispatch_input.add(input, &mut self.overflow);
    }
    pub(super) fn finish(&mut self, observation: ReplyObservation) {
        increment(&mut self.terminal, &mut self.overflow);
        increment(&mut self.raw[observation.raw.index()], &mut self.overflow);
        increment(
            &mut self.normalized[observation.normalized.index()],
            &mut self.overflow,
        );
        if observation.support == crate::cue_evaluator::ObservationSupport::Unsupported {
            increment(&mut self.unsupported, &mut self.overflow);
        }
    }
    pub(super) fn dropped(&mut self, drop: DropReason) -> &'static str {
        let reason = match drop {
            DropReason::StaleRequest => "stale_request",
            DropReason::Stale => "stale",
            DropReason::Slot => "slot",
            DropReason::Asked => "asked",
            DropReason::ExpiredSource => "expired_source",
            DropReason::Cooldown => "cooldown",
            DropReason::Focus => "focus",
            DropReason::Repeat => "repeat",
            DropReason::SpokenQuestion => "spoken_question",
            DropReason::EchoOverlap => "echo_overlap",
            DropReason::ConflictWording => "conflict_wording",
            DropReason::RepeatSources => "repeat_sources",
        };
        increment(
            self.drop_reasons.entry(reason).or_default(),
            &mut self.overflow,
        );
        reason
    }
    pub(super) fn quiet(&mut self, input: InputProfile, observation: ReplyObservation) {
        increment(
            &mut self.quiet_transitions[observation.raw.index()][input.screen],
            &mut self.overflow,
        );
        self.quiet_input.add(input, &mut self.overflow);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn age_boundaries_never_clamp_missing_or_future() {
        for (age, bin) in [
            (0, 1),
            (1999, 1),
            (2000, 2),
            (5999, 2),
            (6000, 3),
            (17999, 3),
            (18000, 4),
        ] {
            assert_eq!(age_bin(20000, Some(20000 - age)), bin);
        }
        assert_eq!(age_bin(10, None), 0);
        assert_eq!(age_bin(10, Some(11)), 5);
    }
    #[test]
    fn buckets_terminal_unknown_and_quiet_are_distinct() {
        let mut d = DecisionDiagnostics::default();
        let input = InputProfile {
            sources: 2,
            speech: 1,
            age: 3,
            prior: 1,
            screen: 2,
        };
        d.dispatch(input);
        d.finish(ReplyObservation {
            support: crate::cue_evaluator::ObservationSupport::Unsupported,
            ..ReplyObservation::default()
        });
        assert_eq!(d.terminal, 1);
        assert_eq!(d.unsupported, 1);
        assert_eq!(d.raw[4], 1);
        assert_eq!(d.quiet_transitions.iter().flatten().sum::<u64>(), 0);
        d.quiet(input, ReplyObservation::default());
        assert_eq!(d.quiet_transitions[4][2], 1);
        assert_eq!(d.quiet_input.age[3], 1);
    }
    #[test]
    fn identity_mixes_safe_values_and_redacts_custom_models() {
        let mut d = DecisionDiagnostics::default();
        let a = Identity {
            processor: "anthropicApi",
            model: "claude-haiku-5-5",
            effort: "unknown",
        };
        d.observe_identity(a);
        assert_eq!(d.consistency, "single");
        d.observe_identity(a);
        assert_eq!(d.consistency, "single");
        d.observe_identity(Identity {
            model: "claude-opus-5-5",
            ..a
        });
        assert_eq!(d.consistency, "mixed");
        assert_eq!(d.identity.processor, "unknown");
        assert_eq!(d.identity.model, "unknown");
        d.observe_identity(a);
        assert_eq!(d.consistency, "mixed");
        let mut d = DecisionDiagnostics::default();
        d.observe_identity(Identity {
            model: "customRedacted",
            ..a
        });
        assert_eq!(d.consistency, "redacted");
    }
    #[test]
    fn overflow_is_explicit_and_cannot_wrap_or_change_policy() {
        let mut d = DecisionDiagnostics {
            terminal: SAFE,
            ..Default::default()
        };
        d.finish(ReplyObservation::default());
        assert!(d.overflow);
        assert_eq!(d.terminal, SAFE);
    }
    #[test]
    fn actual_configuration_redaction_does_not_copy_arbitrary_ids_or_effort() {
        let config = ProcessorConfiguration::new(
            "anthropic-api".into(),
            1,
            "fictional-private-model-path".into(),
            ProcessingLocation::OnDevice,
            "fictional-policy".into(),
            ProcessorDisclosure::new("Fictional".into(), "Fictional approved data.".into())
                .unwrap(),
        )
        .unwrap()
        .with_effort("fictional-private-effort".into());
        let identity = Identity::of(&config);
        assert_eq!(identity.model, "customRedacted");
        assert_eq!(identity.effort, "unknown");
        let text = serde_json::to_string(&identity).unwrap();
        assert!(!text.contains("fictional-private"));
    }
    #[test]
    fn a_model_kept_for_earlier_choices_is_named_and_a_retired_one_is_not() {
        for (model, named) in [
            ("gemini-2.5-flash-lite", "gemini-2.5-flash-lite"),
            ("gemini-2.5-flash", "customRedacted"),
        ] {
            let config = ProcessorConfiguration::new(
                "gemini-api".into(),
                1,
                model.into(),
                ProcessingLocation::OnDevice,
                "fictional-policy".into(),
                ProcessorDisclosure::new("Fictional".into(), "Fictional approved data.".into())
                    .unwrap(),
            )
            .unwrap();
            assert_eq!(Identity::of(&config).model, named);
        }
    }
    #[test]
    fn frozen_request_input_does_not_follow_current_context_changes() {
        use crate::cue_evaluator::{ExistingCue, Provenance, Source};
        let mut request = Request::new(
            1,
            1,
            vec![Source {
                id: "fictional".into(),
                revision: 1,
                provenance: Provenance::Transcript {
                    at_ms: 1000,
                    speaker: "Fictional".into(),
                },
                text: "The fictional delivery needs an owner.".into(),
            }],
            Some(ExistingCue {
                id: "fictional-cue".into(),
                text: "Who owns it?".into(),
                source_ids: vec!["fictional".into()],
                asked: true,
            }),
        )
        .unwrap();
        let frozen = InputProfile::of(&request, 3000);
        request = Request::new(2, 2, request.sources().to_vec(), None).unwrap();
        assert_eq!(
            (
                frozen.sources,
                frozen.speech,
                frozen.age,
                frozen.prior,
                frozen.screen
            ),
            (1, 1, 2, 0, 2)
        );
        assert_eq!(InputProfile::of(&request, 19000).screen, 0);
        assert_eq!(frozen.screen, 2);
    }
}
