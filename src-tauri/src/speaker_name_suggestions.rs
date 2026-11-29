//! Conservative local transcript assertions, never verified identity or model input.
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

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Proposal {
    pub id: String,
    pub speaker_id: u32,
    pub name: String,
    pub conflicted: bool,
    pub sources: Vec<Source>,
}

#[derive(Default)]
pub(crate) struct Suggestions {
    pub revision: u64,
    next: u64,
    // Decisions are not evicted: dismissal/manual reset must never resurrect.
    speakers: BTreeMap<u32, Option<Proposal>>,
    exhausted: bool,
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
            }),
        );
        self.revision += 1;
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
}
