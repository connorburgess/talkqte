//! Whole utterances: a request's lines are
//! written to the model as whole utterances, joining consecutive lines one
//! speaker said close together while the earlier one ends without closing
//! punctuation, as transcription often splits a sentence. Used only when the
//! reviewed processor opts in (`ProcessorConfiguration::with_utterances`),
//! which own-key sessions do unless the person turns it off in Settings.
//!
//! Only how the lines are written changes: every line stays its own source
//! with its own id, so a cue still cites lines, the freshness gate still
//! needs a fresh cited line, and source checks are unchanged. The rule is
//! `utteranceGroups` in `scripts/cue-utterances.mjs`;
//! `scripts/fixtures/cue-utterances.json` pins both sides to the same
//! answers.

use crate::cue_evaluator::MAX_UTTERANCE_LINES;

/// Two lines join only when the later one started at most this long after
/// the earlier one started (line end times are not kept for every source).
pub(crate) const UTTERANCE_GAP_MS: u64 = 10_000;
/// A joined utterance's text stays within this many bytes.
pub(crate) const UTTERANCE_BYTES: usize = 1_000;

/// One request source as the rule sees it. `index` is the line's position in
/// the session transcript, or `None` for anything that is not a transcript
/// line still held there; such a source never joins.
pub(crate) struct Line<'a> {
    pub index: Option<usize>,
    pub at_ms: u64,
    pub speaker: &'a str,
    pub speaker_id: Option<u32>,
    pub text: &'a str,
}

/// Whether `text` ends without closing punctuation, ignoring trailing
/// spaces, quotes and brackets.
pub(crate) fn unfinished(text: &str) -> bool {
    let end = text.trim_end_matches([' ', '\t', '\n', '\r', '"', '\'', ')', ']', '”', '’']);
    !end.ends_with(['.', '?', '!', '…'])
}

/// How many consecutive lines each utterance joins, in the given order.
/// A line joins the utterance before it when both are transcript lines next
/// to each other in the session transcript, from the same speaker (label and
/// diarized id), starting at most [`UTTERANCE_GAP_MS`] apart, the earlier
/// unfinished, the utterance holding fewer than [`MAX_UTTERANCE_LINES`]
/// lines and its joined text staying within [`UTTERANCE_BYTES`].
pub(crate) fn utterance_groups(lines: &[Line<'_>]) -> Vec<usize> {
    let mut groups: Vec<usize> = Vec::new();
    let mut bytes = 0;
    for (at, line) in lines.iter().enumerate() {
        let joins = at > 0 && {
            let prev = &lines[at - 1];
            let size = *groups.last().unwrap_or(&0);
            matches!((prev.index, line.index), (Some(a), Some(b)) if b == a + 1)
                && prev.speaker == line.speaker
                && prev.speaker_id == line.speaker_id
                && line.at_ms >= prev.at_ms
                && line.at_ms - prev.at_ms <= UTTERANCE_GAP_MS
                && unfinished(prev.text)
                && size < MAX_UTTERANCE_LINES
                && bytes + 1 + line.text.len() <= UTTERANCE_BYTES
        };
        if joins {
            *groups.last_mut().expect("a group to join") += 1;
            bytes += 1 + line.text.len();
        } else {
            groups.push(1);
            bytes = line.text.len();
        }
    }
    groups
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    /// Both sides give the same groups for every fixture case.
    #[test]
    fn groups_match_the_shared_fixture() {
        let fixture: Value = serde_json::from_str(include_str!(
            "../../../../scripts/fixtures/cue-utterances.json"
        ))
        .unwrap();
        let cases = fixture["cases"].as_array().unwrap();
        assert!(cases.len() >= 10);
        for case in cases {
            let lines: Vec<_> = case["lines"]
                .as_array()
                .unwrap()
                .iter()
                .map(|line| Line {
                    index: line["index"].as_u64().map(|i| i as usize),
                    at_ms: line["atMs"].as_u64().unwrap(),
                    speaker: line["speaker"].as_str().unwrap(),
                    speaker_id: line["speakerId"].as_u64().map(|i| i as u32),
                    text: line["text"].as_str().unwrap(),
                })
                .collect();
            let expected: Vec<usize> = case["groups"]
                .as_array()
                .unwrap()
                .iter()
                .map(|n| n.as_u64().unwrap() as usize)
                .collect();
            assert_eq!(utterance_groups(&lines), expected, "{}", case["name"]);
        }
    }

    #[test]
    fn closing_punctuation_ends_a_line_even_inside_quotes() {
        assert!(!unfinished("We ship on Friday."));
        assert!(!unfinished("Can you take it?\" "));
        assert!(!unfinished("Wait…"));
        assert!(unfinished("so the plan for the"));
        assert!(unfinished("the budget is 40k,"));
        assert!(unfinished(""));
    }
}
