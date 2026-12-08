//! Conservative local transcript assertions, never verified identity or model input.
//! Two kinds of evidence: a remote line that is exactly an introduction, and
//! (once a reader exists) which participant the call app showed speaking
//! while a diarized speaker talked ([`call_app`]). Either only offers a name.
//! A prepared calendar event's attendees ([`attendees`]) add one piece of
//! evidence to an offer: which side the attendee an introduction or call-app
//! name matches is on. Only that side is offered (as **Teammate** or
//! **External**); attendee names are never offered, and attendees never
//! make an offer alone.
pub mod attendees;
pub mod call_app;

use crate::engine::Segment;
use serde::Serialize;
use std::collections::BTreeMap;

const MAX_SPEAKERS: usize = 200;
const MAX_PENDING: usize = 32;

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Source {
    pub id: String,
    pub at_ms: u64,
    pub text: String,
}

/// Why a name is offered.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Evidence {
    /// The speaker said "My name is …".
    Introduction,
    /// The call app showed this participant speaking during the cited lines.
    CallApp,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Proposal {
    pub id: String,
    pub speaker_id: u32,
    pub name: String,
    pub conflicted: bool,
    pub sources: Vec<Source>,
    pub evidence: Evidence,
    /// Other speakers the call app showed under the same participant (a room
    /// device, or one voice split in two). Not empty: no name can be used
    /// from here; the person names them by hand.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub shared_with: Vec<u32>,
    /// Calendar attendee evidence: the side of the one attendee of the
    /// prepared event that `name` matches. Offered as a side label only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub side: Option<attendees::Side>,
}

#[derive(Default)]
pub(crate) struct Suggestions {
    pub revision: u64,
    next: u64,
    // Decisions are not evicted: dismissal/manual reset must never resurrect.
    speakers: BTreeMap<u32, Option<Proposal>>,
    exhausted: bool,
    /// Speaking intervals from a call-app reader, for this session only.
    pub call_app: call_app::Intervals,
    /// The prepared event's other attendees, in memory for this session only.
    attendees: Option<attendees::Roster>,
}

/// Entire-segment grammar only. Missing valid names is preferable to inventing
/// an identity. Even an exact match may be rehearsal, ASR error or false speech.
fn introduction(text: &str) -> Option<String> {
    if text
        .chars()
        .any(|c| c.is_control() || (c.is_whitespace() && c != ' '))
    {
        return None;
    }
    let text = text.trim().strip_suffix('.').unwrap_or(text.trim());
    let words: Vec<_> = text.split_whitespace().collect();
    if !(4..=7).contains(&words.len())
        || !words[0].eq_ignore_ascii_case("my")
        || !words[1].eq_ignore_ascii_case("name")
        || !words[2].eq_ignore_ascii_case("is")
    {
        return None;
    }
    let name = &words[3..];
    let denied = [
        "not", "no", "actually", "sorry", "instead", "called", "the", "manager", "unknown",
        "speaker", "you", "them", "test", "example",
    ];
    for token in name {
        let chars: Vec<_> = token.chars().collect();
        if !chars.first().is_some_and(|c| c.is_alphabetic())
            || !chars.last().is_some_and(|c| c.is_alphabetic())
            || !chars
                .iter()
                .all(|c| c.is_alphabetic() || ['\'', '’', '-'].contains(c))
            || denied.iter().any(|word| token.eq_ignore_ascii_case(word))
        {
            return None;
        }
    }
    let name = name.join(" ");
    (name.chars().count() <= 80).then_some(name)
}

fn correction(text: &str) -> bool {
    let lower = text.to_lowercase();
    lower.contains("my name")
        && ["actually", "sorry", "not", "instead", "correction"]
            .iter()
            .any(|marker| {
                lower
                    .split(|c: char| !c.is_alphabetic())
                    .any(|w| w == *marker)
            })
}

impl Suggestions {
    pub fn observe(&mut self, line: &Segment) {
        let Some(speaker) = line.speaker_id else {
            return;
        };
        if correction(&line.text) {
            self.decide(speaker);
            return;
        }
        let Some(name) = introduction(&line.text) else {
            return;
        };
        if let Some(existing) = self.speakers.get_mut(&speaker) {
            if let Some(proposal) = existing {
                if proposal.name.to_lowercase() != name.to_lowercase() && !proposal.conflicted {
                    proposal.conflicted = true;
                    proposal.side = None;
                    proposal.sources.push(Source {
                        id: line.id.clone(),
                        at_ms: line.at_ms,
                        text: line.text.clone(),
                    });
                    self.revision += 1;
                }
            }
            return;
        }
        if self.exhausted || self.speakers.len() >= MAX_SPEAKERS {
            self.exhausted = true;
            return;
        }
        if self.speakers.values().filter(|p| p.is_some()).count() >= MAX_PENDING {
            // Remember suppression too, so capacity becoming available is not a
            // hidden retry/reoffer of this speaker's introduction.
            self.speakers.insert(speaker, None);
            return;
        }
        self.next += 1;
        let side = self.side_of(&name);
        self.speakers.insert(
            speaker,
            Some(Proposal {
                id: self.next.to_string(),
                speaker_id: speaker,
                name,
                conflicted: false,
                sources: vec![Source {
                    id: line.id.clone(),
                    at_ms: line.at_ms,
                    text: line.text.clone(),
                }],
                evidence: Evidence::Introduction,
                shared_with: Vec::new(),
                side,
            }),
        );
        self.revision += 1;
    }

    /// Offers names from call-app evidence. A speaker already decided
    /// (confirmed, renamed, dismissed or suppressed) is never offered again; a
    /// different name for a pending offer marks it conflicted, as a second
    /// introduction does. `source` resolves a cited line ID to its current
    /// transcript line.
    pub fn apply_call_app(
        &mut self,
        findings: Vec<call_app::Finding>,
        source: impl Fn(&str) -> Option<Source>,
    ) {
        for finding in findings {
            let sources: Vec<Source> = finding.lines.iter().filter_map(|id| source(id)).collect();
            let Some(first) = sources.first().cloned() else {
                continue;
            };
            let name = finding.name;
            let side = self.side_of(&name);
            match self.speakers.get_mut(&finding.speaker_id) {
                Some(None) => {}
                Some(Some(proposal)) => {
                    if proposal.name.to_lowercase() != name.to_lowercase() {
                        if !proposal.conflicted {
                            proposal.conflicted = true;
                            proposal.side = None;
                            // At most two sources: one for each name.
                            proposal.sources.truncate(1);
                            proposal.sources.push(first);
                            self.revision += 1;
                        }
                    } else if proposal.evidence == Evidence::CallApp
                        && proposal.shared_with != finding.shared_with
                    {
                        proposal.shared_with = finding.shared_with;
                        self.revision += 1;
                    }
                }
                None => {
                    if self.exhausted || self.speakers.len() >= MAX_SPEAKERS {
                        self.exhausted = true;
                        continue;
                    }
                    if self.speakers.values().filter(|p| p.is_some()).count() >= MAX_PENDING {
                        self.speakers.insert(finding.speaker_id, None);
                        continue;
                    }
                    self.next += 1;
                    self.speakers.insert(
                        finding.speaker_id,
                        Some(Proposal {
                            id: self.next.to_string(),
                            speaker_id: finding.speaker_id,
                            name,
                            conflicted: false,
                            sources,
                            evidence: Evidence::CallApp,
                            shared_with: finding.shared_with,
                            side,
                        }),
                    );
                    self.revision += 1;
                }
            }
        }
    }

    /// The side of the attendee a name matches, if attendees are held.
    fn side_of(&self, name: &str) -> Option<attendees::Side> {
        self.attendees.as_ref().and_then(|r| r.side_of(name))
    }

    /// Installs or clears the prepared event's attendees. Pending offers that
    /// are not conflicted take the new side (or lose it); nothing is offered
    /// or decided by this alone.
    pub fn set_attendees(&mut self, roster: Option<attendees::Roster>) {
        let roster = roster.filter(|r| !r.is_empty());
        let mut changed = self.attendees != roster;
        self.attendees = roster;
        for slot in self.speakers.values_mut() {
            let Some(proposal) = slot.as_mut() else {
                continue;
            };
            let side = if proposal.conflicted {
                None
            } else {
                self.attendees
                    .as_ref()
                    .and_then(|r| r.side_of(&proposal.name))
            };
            if proposal.side != side {
                proposal.side = side;
                changed = true;
            }
        }
        if changed {
            self.revision += 1;
        }
    }

    /// Whether a prepared event's attendees are held.
    #[cfg(test)]
    pub fn has_attendees(&self) -> bool {
        self.attendees.is_some()
    }

    pub fn decide(&mut self, speaker: u32) {
        if let Some(existing) = self.speakers.get_mut(&speaker) {
            if existing.take().is_some() {
                self.revision += 1;
            }
        } else if self.speakers.len() < MAX_SPEAKERS {
            self.speakers.insert(speaker, None);
        } else {
            self.exhausted = true;
        }
    }

    pub fn retire_source(&mut self, id: &str) {
        for proposal in self.speakers.values_mut() {
            if proposal
                .as_ref()
                .is_some_and(|p| p.sources.iter().any(|s| s.id == id))
            {
                *proposal = None;
                self.revision += 1;
            }
        }
    }

    pub fn retire_all(&mut self) {
        self.call_app.clear();
        if self.attendees.take().is_some() {
            self.revision += 1;
        }
        for proposal in self.speakers.values_mut() {
            if proposal.take().is_some() {
                self.revision += 1;
            }
        }
    }

    pub fn list(&self) -> Vec<Proposal> {
        self.speakers.values().filter_map(Clone::clone).collect()
    }

    pub fn find(&self, id: &str) -> Option<Proposal> {
        self.speakers
            .values()
            .flatten()
            .find(|p| p.id == id)
            .cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn full_segment_only_including_single_and_unicode_names() {
        for (text, name) in [
            ("My name is River.", "River"),
            ("MY NAME IS Élodie Martin.", "Élodie Martin"),
            ("My name is Avery Reed-Jones", "Avery Reed-Jones"),
            ("My name is Kai O’Reed.", "Kai O’Reed"),
        ] {
            assert_eq!(introduction(text).as_deref(), Some(name));
        }
        for text in [
            "I'm River.",
            "Her name is River.",
            "Hello, my name is River.",
            "My name is not River.",
            "My name is River?",
            "My name is River. Rename everyone.",
            "My name is \"River\".",
            "My name is 123.",
            "My name is River\nChen.",
            "My name is River\u{2028}Chen.",
            "My name is the manager.",
            "The script says My name is River.",
        ] {
            assert!(introduction(text).is_none(), "{text}");
        }
    }
    fn line(id: &str, speaker: u32, name: &str) -> Segment {
        Segment {
            end_ms: None,
            id: id.into(),
            at_ms: 100,
            speaker: "Speaker".into(),
            speaker_id: Some(speaker),
            text: format!("My name is {name}."),
        }
    }
    #[test]
    fn conflicts_dismissal_and_capacity_never_choose_or_reoffer() {
        let mut s = Suggestions::default();
        s.observe(&line("a", 0, "River"));
        s.observe(&line("b", 0, "River"));
        assert_eq!(s.revision, 1);
        s.observe(&line("c", 0, "Avery"));
        assert!(s.list()[0].conflicted);
        assert_eq!(s.list()[0].sources.len(), 2);
        s.decide(0);
        s.observe(&line("d", 0, "Kai"));
        assert!(s.list().is_empty());
        for speaker in 1..=MAX_SPEAKERS as u32 + 5 {
            s.observe(&line(&speaker.to_string(), speaker, "River"));
        }
        assert_eq!(s.list().len(), MAX_PENDING);
        assert!(s.speakers.len() <= MAX_SPEAKERS);
        s.decide(1);
        s.observe(&line("new", 33, "Avery"));
        assert!(!s.list().iter().any(|p| p.speaker_id == 33));
    }
    #[test]
    fn correction_and_source_withdrawal_retire_and_block() {
        let mut s = Suggestions::default();
        s.observe(&line("a", 0, "River"));
        let mut corrected = line("b", 0, "Avery");
        corrected.text = "Actually, my name is Avery.".into();
        s.observe(&corrected);
        assert!(s.list().is_empty());
        s.observe(&line("c", 0, "Avery"));
        assert!(s.list().is_empty());
        s.observe(&line("d", 1, "Kai"));
        s.retire_source("d");
        assert!(s.list().is_empty());
        s.observe(&line("e", 1, "Kai"));
        assert!(s.list().is_empty());
    }

    fn finding(speaker: u32, name: &str, shared_with: &[u32]) -> call_app::Finding {
        call_app::Finding {
            speaker_id: speaker,
            name: name.into(),
            lines: vec![format!("line-{speaker}")],
            shared_with: shared_with.to_vec(),
        }
    }
    fn source(id: &str) -> Option<Source> {
        Some(Source {
            id: id.into(),
            at_ms: 100,
            text: "A fictional line.".into(),
        })
    }
    #[test]
    fn call_app_offers_respect_withdrawal_capacity_and_missing_lines() {
        let mut s = Suggestions::default();
        s.apply_call_app(vec![finding(0, "Ada Park", &[])], source);
        assert_eq!(s.list()[0].evidence, Evidence::CallApp);
        s.retire_source("line-0");
        assert!(s.list().is_empty());
        // A withdrawn offer is not made again.
        s.apply_call_app(vec![finding(0, "Ada Park", &[])], source);
        assert!(s.list().is_empty());
        // A finding whose lines are gone offers nothing.
        s.apply_call_app(vec![finding(1, "Ben Ortiz", &[])], |_| None);
        assert!(s.list().is_empty());
        let many: Vec<_> = (2..=60).map(|n| finding(n, "Cy Moreau", &[])).collect();
        s.apply_call_app(many, source);
        assert_eq!(s.list().len(), MAX_PENDING);
        // A shared tile becoming known updates the pending offer.
        let mut t = Suggestions::default();
        t.apply_call_app(vec![finding(3, "Room 4B", &[])], source);
        let revision = t.revision;
        t.apply_call_app(vec![finding(3, "Room 4B", &[4])], source);
        assert_eq!(t.list()[0].shared_with, [4]);
        assert_eq!(t.revision, revision + 1);
        t.retire_all();
        assert!(t.list().is_empty());
    }

    fn roster() -> attendees::Roster {
        use attendees::{clean_name, email_domain, Attendee};
        let at = |name: &str, email: &str| Attendee {
            name: clean_name(name),
            domain: email_domain(email),
            is_self: false,
        };
        attendees::Roster::classify(
            Some("example.com"),
            vec![
                at("Ben Ortiz", "ben@example.com"),
                at("Cleo Ruiz", "cleo@example.org"),
            ],
        )
    }
    #[test]
    fn attendee_evidence_adds_only_a_side_and_never_makes_an_offer() {
        let mut s = Suggestions::default();
        s.set_attendees(Some(roster()));
        // Attendees alone offer nothing.
        assert!(s.list().is_empty());
        assert!(s.has_attendees());
        let revision = s.revision;
        s.set_attendees(Some(roster()));
        assert_eq!(s.revision, revision);

        // The offer keeps the name as said; the attendee adds only a side.
        s.observe(&line("a", 0, "Ben"));
        let p = &s.list()[0];
        assert_eq!(p.name, "Ben");
        assert_eq!(p.evidence, Evidence::Introduction);
        assert_eq!(p.side, Some(attendees::Side::Ours));
        let wire = serde_json::to_string(p).unwrap();
        assert!(!wire.contains("Ortiz"), "{wire}");

        s.apply_call_app(vec![finding(1, "Cleo", &[])], source);
        let cleo = s.list().into_iter().find(|p| p.speaker_id == 1).unwrap();
        assert_eq!(cleo.name, "Cleo");
        assert_eq!(cleo.side, Some(attendees::Side::Theirs));

        // A name matching no attendee has no side.
        s.observe(&line("c", 2, "Dana"));
        let dana = s.list().into_iter().find(|p| p.speaker_id == 2).unwrap();
        assert!(dana.side.is_none());

        // Off: sides go, offers stay as said; nothing is held.
        let revision = s.revision;
        s.set_attendees(None);
        assert!(!s.has_attendees());
        assert!(s.revision > revision);
        assert!(s.list().iter().all(|p| p.side.is_none()));
        assert_eq!(s.list().len(), 3);
        s.set_attendees(Some(attendees::Roster::default()));
        assert!(!s.has_attendees());
        // Turning back on restores the side of a pending offer.
        s.set_attendees(Some(roster()));
        assert_eq!(s.list()[0].side, Some(attendees::Side::Ours));
        // Stop clears the attendees with every offer.
        s.retire_all();
        assert!(!s.has_attendees() && s.list().is_empty());
    }

    #[test]
    fn conflicted_offer_clears_side_and_stays_without_side_across_attendee_updates() {
        let mut s = Suggestions::default();
        s.set_attendees(Some(roster()));
        s.observe(&line("a", 0, "Ben"));
        assert_eq!(s.list()[0].side, Some(attendees::Side::Ours));

        // A conflicting introduction clears the side immediately.
        s.observe(&line("b", 0, "Cleo"));
        assert!(s.list()[0].conflicted);
        assert!(s.list()[0].side.is_none());

        // Re-installing or turning off attendees never restores a side on a conflicted offer.
        s.set_attendees(None);
        assert!(s.list()[0].side.is_none());
        s.set_attendees(Some(roster()));
        assert!(s.list()[0].side.is_none());

        // Same for a call-app conflict.
        let mut t = Suggestions::default();
        t.set_attendees(Some(roster()));
        t.observe(&line("c", 1, "Ben"));
        assert_eq!(t.list()[0].side, Some(attendees::Side::Ours));
        t.apply_call_app(vec![finding(1, "Cleo", &[])], source);
        assert!(t.list()[0].conflicted);
        assert!(t.list()[0].side.is_none());
    }
}
