//! Optional ticket-accounting evidence, never meeting content or HTTP telemetry.
use crate::engine::CueOutcomes;
use serde::{Deserialize, Deserializer, Serialize};
use std::sync::Mutex;

pub const MAX_PARTS: usize = 101;
pub const MAX_BYTES: usize = 128 * 1024;
pub const SAFE: u64 = (1 << 53) - 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Issue {
    Invalid,
    Unsupported,
    Limit,
    Conflict,
    Scope,
    IdentityUnavailable,
    Size,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Finality {
    InProgress,
    Incomplete,
    Finalized,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Processor {
    Unregistered,
    AnthropicApi,
    OpenaiApi,
    GeminiApi,
    OtherRegistered,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Part {
    pub part_id: String,
    pub snapshot_revision: u64,
    pub offset_ms: u64,
    pub observed_for_ms: u64,
    pub state: Finality,
    pub processor_kind: Processor,
    pub outcomes: CueOutcomes,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Legacy {
    pub through_offset_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot: Option<CueOutcomes>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct History {
    pub version: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub legacy_prefix: Option<Legacy>,
    pub parts: Vec<Part>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unavailable: Option<Issue>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Wire {
    version: u8,
    #[serde(default)]
    legacy_prefix: Option<Legacy>,
    parts: Vec<Part>,
    #[serde(default)]
    unavailable: Option<Issue>,
}
impl<'de> Deserialize<'de> for History {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(d)?;
        if serde_json::to_vec_pretty(&value).map_or(true, |v| v.len() > MAX_BYTES) {
            return Ok(Self::unavailable(Issue::Limit));
        }
        let Ok(wire) = serde_json::from_value::<Wire>(value) else {
            return Ok(Self::unavailable(Issue::Invalid));
        };
        if wire.version != 1 {
            return Ok(Self::unavailable(Issue::Unsupported));
        }
        let history = Self {
            version: 1,
            legacy_prefix: wire.legacy_prefix,
            parts: wire.parts,
            unavailable: wire.unavailable,
        };
        Ok(if history.valid(SAFE) {
            history
        } else {
            Self::unavailable(Issue::Invalid)
        })
    }
}
pub fn valid_counts(c: &CueOutcomes) -> bool {
    let terminal = [
        c.quiet,
        c.shown,
        c.resolved,
        c.withdrawn,
        c.suppressed,
        c.stale,
        c.cancelled,
        c.errors,
    ];
    let sum = terminal.into_iter().try_fold(c.pending, |a, n| {
        (n <= SAFE).then_some(n).and_then(|n| a.checked_add(n))
    });
    let quiet_reason_sum = c.quiet_reasons.values().try_fold(0u64, |a, &n| {
        (n > 0 && n <= SAFE)
            .then_some(n)
            .and_then(|n| a.checked_add(n))
    });
    c.dispatched <= SAFE
        && c.blocked <= SAFE
        && c.pending <= 1
        && sum == Some(c.dispatched)
        && quiet_reason_sum.is_some_and(|total| total <= c.quiet)
        && (c.registered
            || (c.dispatched == 0
                && c.blocked == 0
                && c.last_issue.is_none()
                && c.quiet_reasons.is_empty()))
}
fn counts_advance(old: &CueOutcomes, new: &CueOutcomes) -> bool {
    old.registered == new.registered
        && [
            old.dispatched,
            old.quiet,
            old.shown,
            old.resolved,
            old.withdrawn,
            old.suppressed,
            old.stale,
            old.cancelled,
            old.errors,
            old.blocked,
        ]
        .into_iter()
        .zip([
            new.dispatched,
            new.quiet,
            new.shown,
            new.resolved,
            new.withdrawn,
            new.suppressed,
            new.stale,
            new.cancelled,
            new.errors,
            new.blocked,
        ])
        .all(|(a, b)| b >= a)
        && old.quiet_reasons.iter().all(|(category, &count)| {
            new.quiet_reasons.get(category).copied().unwrap_or(0) >= count
        })
}
impl History {
    pub fn unavailable(issue: Issue) -> Self {
        Self {
            version: 1,
            legacy_prefix: None,
            parts: vec![],
            unavailable: Some(issue),
        }
    }
    pub fn single(part: Part) -> Self {
        Self {
            version: 1,
            legacy_prefix: None,
            parts: vec![part],
            unavailable: None,
        }
    }
    pub fn legacy(duration: u64, snapshot: Option<&CueOutcomes>) -> Self {
        Self {
            version: 1,
            legacy_prefix: Some(Legacy {
                through_offset_ms: duration,
                snapshot: snapshot.filter(|s| valid_counts(s)).cloned(),
            }),
            parts: vec![],
            unavailable: None,
        }
    }
    pub fn valid(&self, duration: u64) -> bool {
        if self.version != 1
            || duration > SAFE
            || self.parts.len() > MAX_PARTS
            || (self.parts.is_empty() && self.legacy_prefix.is_none() && self.unavailable.is_none())
        {
            return false;
        }
        let mut end = self
            .legacy_prefix
            .as_ref()
            .map_or(0, |p| p.through_offset_ms);
        if end > duration
            || self
                .legacy_prefix
                .as_ref()
                .is_some_and(|p| p.snapshot.as_ref().is_some_and(|s| !valid_counts(s)))
        {
            return false;
        }
        let mut ids = std::collections::HashSet::new();
        for p in &self.parts {
            if !crate::meeting_history::valid_id(&p.part_id)
                || !ids.insert(&p.part_id)
                || p.snapshot_revision > SAFE
                || p.offset_ms < end
                || p.observed_for_ms > SAFE
                || !valid_counts(&p.outcomes)
                || (p.processor_kind == Processor::Unregistered) == p.outcomes.registered
                || (p.state == Finality::Finalized && p.outcomes.pending != 0)
            {
                return false;
            }
            let Some(next) = p
                .offset_ms
                .checked_add(p.observed_for_ms)
                .filter(|n| *n <= duration)
            else {
                return false;
            };
            end = next;
        }
        serde_json::to_vec_pretty(self).is_ok_and(|v| v.len() <= MAX_BYTES)
    }
    pub fn normalize(&mut self, duration: u64) {
        if !self.valid(duration) {
            *self = Self::unavailable(if self.parts.len() > MAX_PARTS {
                Issue::Limit
            } else {
                Issue::Invalid
            });
        }
    }
    /// No counter addition: retain a newer whole snapshot or refuse a conflict.
    pub fn overlay(&self, incoming: &Self, duration: u64) -> Self {
        let mut result = self.clone();
        if !incoming.valid(duration) {
            result.unavailable = Some(Issue::Invalid);
            return result;
        }
        // A complete replacement may clear a repaired snapshot failure, but
        // unavailable earlier coverage survives later valid session evidence.
        result.unavailable = incoming.unavailable.or_else(|| {
            // A complete later part cannot repair unknown earlier coverage.
            self.legacy_prefix
                .as_ref()
                .filter(|p| p.snapshot.is_none())
                .and(self.unavailable)
        });
        if result.legacy_prefix.is_none() {
            result.legacy_prefix = incoming.legacy_prefix.clone();
        } else if incoming
            .legacy_prefix
            .as_ref()
            .is_some_and(|p| Some(p) != result.legacy_prefix.as_ref())
        {
            result.unavailable = Some(Issue::Conflict);
        }
        for new in &incoming.parts {
            if let Some(old) = result.parts.iter_mut().find(|p| p.part_id == new.part_id) {
                if new.snapshot_revision < old.snapshot_revision {
                    continue;
                }
                if (new.snapshot_revision == old.snapshot_revision && new != old)
                    || new.offset_ms != old.offset_ms
                    || new.processor_kind != old.processor_kind
                    || new.observed_for_ms < old.observed_for_ms
                    || !counts_advance(&old.outcomes, &new.outcomes)
                    || (old.state == Finality::Incomplete && new.state == Finality::InProgress)
                    || (old.state == Finality::Finalized && new != old)
                {
                    // A finalized row can be re-observed identically at a later revision.
                    let mut same = new.clone();
                    same.snapshot_revision = old.snapshot_revision;
                    if same != *old {
                        result.unavailable = Some(Issue::Conflict);
                        continue;
                    }
                }
                *old = new.clone();
            } else {
                result.parts.push(new.clone());
            }
        }
        result
            .parts
            .sort_by(|a, b| (a.offset_ms, &a.part_id).cmp(&(b.offset_ms, &b.part_id)));
        if result.parts.len() > MAX_PARTS {
            return Self::unavailable(Issue::Limit);
        }
        if !result.valid(duration) {
            let mut kept = self.clone();
            kept.unavailable = Some(Issue::Conflict);
            return kept;
        }
        result
    }
    pub fn shifted(&self, offset: u64) -> Self {
        let mut next = self.clone();
        for p in &mut next.parts {
            let Some(n) = p.offset_ms.checked_add(offset) else {
                return Self::unavailable(Issue::Invalid);
            };
            p.offset_ms = n;
        }
        if let Some(p) = &mut next.legacy_prefix {
            p.through_offset_ms = p.through_offset_ms.saturating_add(offset);
        }
        next
    }
    pub fn recover(&mut self) {
        for p in &mut self.parts {
            if p.state == Finality::InProgress {
                p.state = Finality::Incomplete;
                if let Some(revision) = p.snapshot_revision.checked_add(1).filter(|n| *n <= SAFE) {
                    p.snapshot_revision = revision;
                } else {
                    *self = Self::unavailable(Issue::Limit);
                    return;
                }
            }
        }
    }
}

#[derive(Default)]
pub struct SessionEvidence {
    id: Option<String>,
    observed: Mutex<Option<Part>>,
}
impl SessionEvidence {
    pub fn start() -> Self {
        let mut bytes = [0; 16];
        Self {
            id: getrandom::fill(&mut bytes)
                .ok()
                .map(|()| bytes.iter().map(|b| format!("{b:02x}")).collect()),
            observed: Mutex::new(None),
        }
    }
    pub fn capture(
        &self,
        outcomes: CueOutcomes,
        observed_for_ms: u64,
        state: Finality,
        processor_kind: Processor,
    ) -> History {
        let Some(id) = &self.id else {
            return History::unavailable(Issue::IdentityUnavailable);
        };
        let Ok(mut previous) = self.observed.lock() else {
            return History::unavailable(Issue::Invalid);
        };
        let mut next = Part {
            part_id: id.clone(),
            snapshot_revision: 0,
            offset_ms: 0,
            observed_for_ms,
            state,
            processor_kind,
            outcomes,
        };
        if let Some(old) = previous.as_ref() {
            next.snapshot_revision = old.snapshot_revision;
            if &next != old {
                let Some(revision) = old.snapshot_revision.checked_add(1).filter(|n| *n <= SAFE)
                else {
                    return History::unavailable(Issue::Limit);
                };
                next.snapshot_revision = revision;
            }
        }
        *previous = Some(next.clone());
        let mut history = History::single(next);
        history.normalize(observed_for_ms);
        history
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(id: u8, offset: u64) -> Part {
        Part {
            part_id: format!("{id:032x}"),
            snapshot_revision: 0,
            offset_ms: offset,
            observed_for_ms: 10,
            state: Finality::InProgress,
            processor_kind: Processor::OpenaiApi,
            outcomes: CueOutcomes {
                registered: true,
                dispatched: 1,
                pending: 1,
                ..Default::default()
            },
        }
    }
    #[test]
    fn whole_snapshots_survive_a_b_c_without_summing_or_duplicate_reads() {
        let a = History::single(part(1, 0));
        let b = History::single(part(2, 0)).shifted(20);
        let c = History::single(part(3, 0)).shifted(40);
        let abc = a.overlay(&b, 50).overlay(&c, 50);
        assert_eq!(abc.parts.len(), 3);
        assert!(abc.valid(50));
        assert_eq!(abc.overlay(&abc, 50), abc);
        assert!(abc.parts.iter().all(|p| p.outcomes.dispatched == 1));
        let mut settled = abc.clone();
        settled.parts[2].snapshot_revision += 1;
        settled.parts[2].state = Finality::Finalized;
        settled.parts[2].outcomes.pending = 0;
        settled.parts[2].outcomes.quiet = 1;
        let latest = abc.overlay(&settled, 50);
        assert_eq!(latest, settled);
        assert_eq!(
            latest.overlay(&abc, 50),
            settled,
            "stale progress cannot undo finality"
        );
    }
    #[test]
    fn conflicting_or_regressing_snapshots_keep_known_evidence() {
        let base = History::single(part(1, 0));
        let mut changed = base.clone();
        changed.parts[0].outcomes.pending = 0;
        changed.parts[0].outcomes.errors = 1;
        let conflict = base.overlay(&changed, 10);
        assert_eq!(conflict.parts, base.parts);
        assert_eq!(conflict.unavailable, Some(Issue::Conflict));
        changed.parts[0].snapshot_revision = 1;
        let accepted = base.overlay(&changed, 10);
        assert_eq!(accepted, changed);
        let mut regression = base.clone();
        regression.parts[0].snapshot_revision = 2;
        assert_eq!(accepted.overlay(&regression, 10).parts, accepted.parts);
        let mut moved = changed.clone();
        moved.parts[0].snapshot_revision = 2;
        moved.parts[0].offset_ms = 1;
        assert_eq!(accepted.overlay(&moved, 11).parts, accepted.parts);
        let invalid = History::unavailable(Issue::Invalid);
        assert_eq!(accepted.overlay(&invalid, 10).parts, accepted.parts);
        assert_eq!(
            conflict.overlay(&changed, 10),
            changed,
            "complete write clears prior issue"
        );
    }
    #[test]
    fn finalized_rows_cannot_gain_counters_even_at_newer_revisions() {
        let mut final_row = part(1, 0);
        final_row.state = Finality::Finalized;
        final_row.outcomes.pending = 0;
        final_row.outcomes.quiet = 1;
        let base = History::single(final_row);
        let mut later = base.clone();
        later.parts[0].snapshot_revision += 1;
        later.parts[0].outcomes.dispatched += 1;
        later.parts[0].outcomes.errors += 1;
        assert_eq!(base.overlay(&later, 10).parts, base.parts);
    }
    #[test]
    fn interrupted_progress_preserves_pending_and_each_counter() {
        let original = History::single(part(1, 0));
        let mut recovered = original.clone();
        recovered.recover();
        assert_eq!(recovered.parts[0].state, Finality::Incomplete);
        assert_eq!(recovered.parts[0].outcomes, original.parts[0].outcomes);
        assert_eq!(recovered.parts[0].snapshot_revision, 1);
        let once = recovered.clone();
        recovered.recover();
        assert_eq!(recovered, once);
        assert!(recovered.valid(10));
    }
    #[test]
    fn conservation_is_worker_ticket_accounting_and_blocked_is_separate() {
        let mut c = part(1, 0).outcomes;
        c.blocked = 8;
        assert!(valid_counts(&c));
        c.errors = 1;
        assert!(
            !valid_counts(&c),
            "pending and terminal cannot both claim one ticket"
        );
        c.pending = 0;
        assert!(valid_counts(&c));
        c.errors = SAFE + 1;
        assert!(!valid_counts(&c));
        c.errors = 1;
        c.registered = false;
        assert!(!valid_counts(&c));
    }
    #[test]
    fn tolerant_auxiliary_parse_never_reemits_unknown_fields_or_content() {
        for raw in [
            "null",
            "42",
            r#"{"version":2,"parts":[]}"#,
            r#"{"version":1,"parts":[],"privateText":"fictional secret sentinel"}"#,
        ] {
            let history: History = serde_json::from_str(raw).unwrap();
            assert!(history.unavailable.is_some());
            assert!(!serde_json::to_string(&history)
                .unwrap()
                .contains("sentinel"));
        }
        let raw = format!(
            r#"{{"version":1,"parts":[],"padding":"{}"}}"#,
            "x".repeat(MAX_BYTES)
        );
        let history: History = serde_json::from_str(&raw).unwrap();
        assert_eq!(history.unavailable, Some(Issue::Limit));
    }
    #[test]
    fn legacy_unknown_is_explicit_and_bounds_do_not_displace_it_silently() {
        let legacy = History::legacy(10, None);
        let mut conflicting = legacy.clone();
        conflicting
            .legacy_prefix
            .as_mut()
            .unwrap()
            .through_offset_ms = 9;
        assert_eq!(
            legacy.overlay(&conflicting, 10).unavailable,
            Some(Issue::Conflict)
        );
        let combined = legacy.overlay(&History::single(part(1, 20)), 30);
        assert_eq!(combined.legacy_prefix.unwrap().snapshot, None);
        let mut rows = History {
            version: 1,
            legacy_prefix: None,
            parts: (0..MAX_PARTS)
                .map(|i| part(i as u8, i as u64 * 10))
                .collect(),
            unavailable: None,
        };
        assert!(rows.valid(1010));
        rows.parts.push(part(102, 1010));
        rows.normalize(1020);
        assert_eq!(rows.unavailable, Some(Issue::Limit));
        assert!(rows.parts.is_empty());
    }
    #[test]
    fn later_parts_cannot_repair_an_unknown_earlier_span() {
        for issue in [Issue::Invalid, Issue::IdentityUnavailable, Issue::Limit] {
            let earlier = History {
                version: 1,
                legacy_prefix: Some(Legacy {
                    through_offset_ms: 10,
                    snapshot: None,
                }),
                parts: vec![],
                unavailable: Some(issue),
            };
            let b = History::single(part(2, 20));
            let merged = earlier.overlay(&b, 30);
            assert_eq!(merged.unavailable, Some(issue));
            assert_eq!(merged.legacy_prefix.as_ref().unwrap().through_offset_ms, 10);
            assert!(merged.legacy_prefix.as_ref().unwrap().snapshot.is_none());
            assert_eq!(merged.parts, b.parts);
            assert_eq!(merged.overlay(&merged, 30), merged);
            let serialized = serde_json::to_string(&merged).unwrap();
            assert_eq!(
                serde_json::from_str::<History>(&serialized).unwrap(),
                merged
            );
            let abc = merged.overlay(&History::single(part(3, 40)), 50);
            assert_eq!(abc.unavailable, Some(issue));
            assert_eq!(abc.parts.len(), 2);
        }
    }
    #[test]
    fn repeated_capture_keeps_identity_and_revision_without_appending() {
        let session = SessionEvidence::start();
        let counts = part(1, 0).outcomes;
        let a = session.capture(
            counts.clone(),
            10,
            Finality::InProgress,
            Processor::OpenaiApi,
        );
        assert_eq!(a.unavailable, None);
        assert_eq!(
            session.capture(
                counts.clone(),
                10,
                Finality::InProgress,
                Processor::OpenaiApi
            ),
            a
        );
        let b = session.capture(counts, 11, Finality::InProgress, Processor::OpenaiApi);
        assert_eq!(b.parts[0].part_id, a.parts[0].part_id);
        assert_eq!(b.parts[0].snapshot_revision, 1);
        assert_ne!(SessionEvidence::start().id, session.id);
        assert_eq!(
            SessionEvidence::default()
                .capture(
                    CueOutcomes::default(),
                    0,
                    Finality::Finalized,
                    Processor::Unregistered
                )
                .unavailable,
            Some(Issue::IdentityUnavailable)
        );
    }

    #[test]
    fn quiet_reasons_enforce_bounds_monotonicity_and_legacy_compatibility() {
        use crate::cue_evaluator::QuietReasonCategory as Q;
        use std::collections::BTreeMap;

        let mut p = part(1, 0);
        p.outcomes.pending = 0;
        p.outcomes.dispatched = 3;
        p.outcomes.quiet = 3;
        p.outcomes.quiet_reasons =
            BTreeMap::from([(Q::GarbledTranscript, 2), (Q::NothingActionable, 1)]);
        assert!(valid_counts(&p.outcomes));

        // Sum exceeding quiet is invalid.
        let mut over = p.outcomes.clone();
        over.quiet_reasons.insert(Q::TooEarly, 1);
        assert!(!valid_counts(&over));

        // Zero count entry is invalid.
        let mut zero = p.outcomes.clone();
        zero.quiet_reasons.insert(Q::Other, 0);
        assert!(!valid_counts(&zero));

        // Monotonic advancement succeeds; regression is rejected as conflict.
        let base = History::single(p.clone());
        let mut next = base.clone();
        next.parts[0].snapshot_revision = 1;
        next.parts[0].outcomes.dispatched = 4;
        next.parts[0].outcomes.quiet = 4;
        next.parts[0].outcomes.quiet_reasons.insert(Q::TooEarly, 1);
        let advanced = base.overlay(&next, 10);
        assert_eq!(advanced, next);

        let mut regressed = next.clone();
        regressed.parts[0].snapshot_revision = 2;
        regressed.parts[0]
            .outcomes
            .quiet_reasons
            .insert(Q::GarbledTranscript, 1);
        assert_eq!(
            advanced.overlay(&regressed, 10).unavailable,
            Some(Issue::Conflict)
        );

        // Legacy serialized History without quietReasons deserializes cleanly.
        let mut legacy_json = serde_json::to_value(&base).unwrap();
        legacy_json["parts"][0]["outcomes"]
            .as_object_mut()
            .unwrap()
            .remove("quietReasons");
        let parsed: History = serde_json::from_value(legacy_json).unwrap();
        assert_eq!(parsed.unavailable, None);
        assert!(parsed.parts[0].outcomes.quiet_reasons.is_empty());
    }
}
