//! Assembles a provider's final results into transcript lines, one per
//! speaker turn, instead of one per result.
//!
//! Deepgram marks a result final (`is_final`) whenever it has settled a
//! stretch of audio, which on continuous speech is every few words. Only
//! `speech_final` (its endpointing heard a pause), an `UtteranceEnd` message,
//! or the reply to a `Finalize` (`from_finalize`) mark the end of what the
//! speaker said. Taking every `is_final` as a line chopped one person's
//! sentence into a column of fragments. The pieces of one turn are now kept
//! here and given out together when the turn ends.
//!
//! Diarization labels each word. On a few words, and with several voices on
//! one microphone (a conference room), they flip: one word of a sentence lands
//! under another speaker. A turn is split between speakers only where the new
//! speaker has at least [`MIN_SWITCH_WORDS`] words and the previous sentence
//! has ended. A shorter run, or one starting inside an unfinished sentence,
//! keeps the speaker it interrupts. A turn that starts shortly after the
//! previous line keeps that line's speaker the same way.

use super::cloud::SttEvent;

/// The fewest words a run of another speaker needs before a line is split
/// or a new line is given another label.
pub const MIN_SWITCH_WORDS: usize = 4;
/// A turn starting within this long of the previous line's end can keep
/// that line's speaker.
pub const CARRY_SPEAKER_MS: u64 = 10_000;

/// One word of a final result, on the stream's clock.
#[derive(Clone, Debug, PartialEq)]
pub struct Word {
    pub text: String,
    pub start_ms: u64,
    pub end_ms: u64,
    pub speaker: Option<u32>,
}

/// One final result: its transcript, its time, and its words.
#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    pub transcript: String,
    pub start_ms: u64,
    pub end_ms: u64,
    pub words: Vec<Word>,
}

/// The pieces of the turn in progress and what the last line said.
#[derive(Default)]
pub struct TurnAssembler {
    pending: Vec<Piece>,
    /// The speaker, the end time, and whether the last line given out ended
    /// a sentence.
    last: Option<(Option<u32>, u64, bool)>,
}

impl TurnAssembler {
    pub fn add(&mut self, piece: Piece) {
        self.pending.push(piece);
    }

    /// The turn in progress so far, with `interim` (text, start, speaker)
    /// after its settled pieces: its text, when it began and the most common
    /// speaker label. `None` when nothing has been heard.
    pub fn so_far(
        &self,
        interim: Option<&(String, u64, Option<u32>)>,
    ) -> Option<(String, u64, Option<u32>)> {
        let mut parts: Vec<&str> = self
            .pending
            .iter()
            .map(|piece| piece.transcript.trim())
            .filter(|text| !text.is_empty())
            .collect();
        if let Some((text, _, _)) = interim {
            if !text.trim().is_empty() {
                parts.push(text.trim());
            }
        }
        if parts.is_empty() {
            return None;
        }
        let start = self
            .pending
            .first()
            .map(|piece| piece.start_ms)
            .or(interim.map(|(_, start, _)| *start))
            .unwrap_or(0);
        let words: Vec<&Word> = self.pending.iter().flat_map(|p| p.words.iter()).collect();
        let speaker = majority(&words).or(interim.and_then(|(_, _, speaker)| *speaker));
        Some((
            parts.join(" ").chars().take(1_000).collect(),
            start,
            speaker,
        ))
    }

    #[cfg(test)]
    pub fn has_pending(&self) -> bool {
        !self.pending.is_empty()
    }

    /// The turn has ended: its lines, numbered from `seq`.
    pub fn end_turn(&mut self, seq: &mut u64) -> Vec<SttEvent> {
        let pieces = std::mem::take(&mut self.pending);
        if pieces.is_empty() {
            return Vec::new();
        }
        let start_ms = pieces[0].start_ms;
        let end_ms = pieces.iter().map(|p| p.end_ms).max().unwrap_or(start_ms);
        let words: Vec<&Word> = pieces.iter().flat_map(|p| p.words.iter()).collect();
        let carry = self
            .last
            .filter(|(_, last_end, _)| start_ms.saturating_sub(*last_end) <= CARRY_SPEAKER_MS);
        let segments = split(&words, carry.map(|(speaker, _, ended)| (speaker, ended)));
        let mut events = Vec::new();
        let ended = words.last().is_none_or(|word| ends_sentence(&word.text));
        if segments.len() <= 1 {
            let speaker = segments.first().and_then(|s| s.speaker).or_else(|| {
                // No words to split by: the most common label, as before.
                majority(&words)
            });
            let text = pieces
                .iter()
                .map(|p| p.transcript.trim())
                .filter(|t| !t.is_empty())
                .collect::<Vec<_>>()
                .join(" ");
            let ended = words
                .last()
                .map_or_else(|| ends_sentence(&text), |w| ends_sentence(&w.text));
            *seq += 1;
            events.push(SttEvent::Final {
                seq: *seq,
                text: text.chars().take(1_000).collect(),
                start_ms,
                end_ms,
                untrusted_speaker: speaker,
            });
            self.last = Some((speaker, end_ms, ended));
            return events;
        }
        for segment in &segments {
            let first = segment.words[0];
            let last = segment.words[segment.words.len() - 1];
            let text = segment
                .words
                .iter()
                .map(|w| w.text.as_str())
                .collect::<Vec<_>>()
                .join(" ");
            *seq += 1;
            events.push(SttEvent::Final {
                seq: *seq,
                text: text.chars().take(1_000).collect(),
                start_ms: first.start_ms.max(start_ms),
                end_ms: last
                    .end_ms
                    .max(first.start_ms)
                    .min(end_ms.max(first.start_ms)),
                untrusted_speaker: segment.speaker,
            });
        }
        let speaker = segments.last().and_then(|s| s.speaker);
        self.last = Some((speaker, end_ms, ended));
        events
    }
}

struct Segment<'a> {
    speaker: Option<u32>,
    words: Vec<&'a Word>,
    /// Opened on a run too short to trust its label, with no earlier
    /// speaker to keep: labelled by most of its words instead.
    relabel: bool,
}

/// Splits a turn's words into lines by speaker, switching only at a
/// sentence end and only to a run of at least [`MIN_SWITCH_WORDS`] words.
/// `carry` is the previous line's speaker and whether it ended a sentence.
fn split<'a>(words: &[&'a Word], carry: Option<(Option<u32>, bool)>) -> Vec<Segment<'a>> {
    let mut segments: Vec<Segment<'a>> = Vec::new();
    let (mut speaker, mut sentence_ended) = match carry {
        Some((Some(speaker), ended)) => (Some(speaker), ended),
        _ => (None, true),
    };
    let mut index = 0;
    while index < words.len() {
        // The run of words from here with the same label; unlabelled words
        // belong to whatever run they are in.
        let label = words[index].speaker;
        let mut end = index + 1;
        while end < words.len() && (words[end].speaker == label || words[end].speaker.is_none()) {
            end += 1;
        }
        let run = &words[index..end];
        let switch = match (speaker, label) {
            (_, None) => false,
            (None, Some(_)) => true,
            (Some(current), Some(next)) => current != next,
        };
        let mut take = 0;
        if switch && speaker.is_some() {
            // The current speaker keeps this run up to the end of the
            // sentence it interrupts.
            if !sentence_ended {
                take = run
                    .iter()
                    .position(|w| ends_sentence(&w.text))
                    .map_or(run.len(), |at| at + 1);
            }
            if run.len() - take < MIN_SWITCH_WORDS {
                take = run.len();
            }
        }
        if take > 0 {
            match segments.last_mut() {
                Some(segment) => segment.words.extend_from_slice(&run[..take]),
                None => segments.push(Segment {
                    speaker,
                    words: run[..take].to_vec(),
                    relabel: false,
                }),
            }
        }
        if take < run.len() {
            let rest = &run[take..];
            if switch || segments.is_empty() {
                segments.push(Segment {
                    speaker: label.or(speaker),
                    words: rest.to_vec(),
                    relabel: speaker.is_none() && rest.len() < MIN_SWITCH_WORDS,
                });
                speaker = label.or(speaker);
            } else {
                segments
                    .last_mut()
                    .expect("a segment")
                    .words
                    .extend_from_slice(rest);
            }
        }
        sentence_ended = ends_sentence(&run[run.len() - 1].text);
        index = end;
    }
    // A line that began on a short run without a previous speaker to keep
    // is labelled by most of its words.
    for segment in &mut segments {
        if segment.relabel && segment.words.len() >= 2 {
            if let Some(most) = majority(&segment.words) {
                segment.speaker = Some(most);
            }
        }
    }
    // Neighbours that now share a label are one line.
    let mut merged: Vec<Segment<'a>> = Vec::new();
    for segment in segments {
        match merged.last_mut() {
            Some(last) if last.speaker == segment.speaker => last.words.extend(segment.words),
            _ => merged.push(segment),
        }
    }
    merged
}

/// The most common label among the words; a tie goes to the lower number.
fn majority(words: &[&Word]) -> Option<u32> {
    let mut counts = std::collections::BTreeMap::new();
    for word in words {
        if let Some(speaker) = word.speaker {
            *counts.entry(speaker).or_insert(0u32) += 1;
        }
    }
    counts
        .into_iter()
        .max_by_key(|&(speaker, count)| (count, std::cmp::Reverse(speaker)))
        .map(|(speaker, _)| speaker)
}

fn ends_sentence(text: &str) -> bool {
    text.trim_end_matches(['"', '\'', '”', '’', ')', ']'])
        .ends_with(['.', '?', '!'])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fictional piece: words with a label each, 300 ms apart from `at`.
    fn piece(at_ms: u64, words: &[(&str, u32)]) -> Piece {
        let words: Vec<Word> = words
            .iter()
            .enumerate()
            .map(|(n, (text, speaker))| Word {
                text: (*text).into(),
                start_ms: at_ms + n as u64 * 300,
                end_ms: at_ms + n as u64 * 300 + 250,
                speaker: Some(*speaker),
            })
            .collect();
        Piece {
            transcript: words
                .iter()
                .map(|w| w.text.as_str())
                .collect::<Vec<_>>()
                .join(" "),
            start_ms: words.first().map_or(at_ms, |w| w.start_ms),
            end_ms: words.last().map_or(at_ms, |w| w.end_ms),
            words,
        }
    }

    fn lines(events: &[SttEvent]) -> Vec<(String, Option<u32>, u64, u64)> {
        events
            .iter()
            .map(|e| match e {
                SttEvent::Final {
                    text,
                    untrusted_speaker,
                    start_ms,
                    end_ms,
                    ..
                } => (text.clone(), *untrusted_speaker, *start_ms, *end_ms),
                other => panic!("{other:?}"),
            })
            .collect()
    }

    #[test]
    fn a_burst_of_final_fragments_from_one_speaker_is_one_line() {
        let mut turns = TurnAssembler::default();
        let mut seq = 0;
        turns.add(piece(1_000, &[("The", 0), ("fictional", 0), ("budget", 0)]));
        turns.add(piece(2_000, &[("review", 0), ("moves", 0)]));
        turns.add(piece(
            2_700,
            &[("to", 0), ("Thursday", 0), ("afternoon.", 0)],
        ));
        assert!(turns.has_pending());
        let out = lines(&turns.end_turn(&mut seq));
        assert_eq!(
            out,
            vec![(
                "The fictional budget review moves to Thursday afternoon.".into(),
                Some(0),
                1_000,
                3_550
            )]
        );
        assert_eq!(seq, 1);
        assert!(!turns.has_pending());
        assert!(turns.end_turn(&mut seq).is_empty());
    }

    #[test]
    fn a_single_word_under_another_label_does_not_split_or_relabel_a_sentence() {
        let mut turns = TurnAssembler::default();
        let mut seq = 0;
        turns.add(piece(
            0,
            &[
                ("We", 0),
                ("agreed", 0),
                ("the", 2),
                ("fictional", 0),
                ("launch", 0),
                ("slips.", 0),
            ],
        ));
        let out = lines(&turns.end_turn(&mut seq));
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].1, Some(0));
    }

    #[test]
    fn a_long_run_after_a_sentence_end_is_a_new_speakers_line() {
        let mut turns = TurnAssembler::default();
        let mut seq = 0;
        turns.add(piece(
            0,
            &[
                ("Shall", 0),
                ("we", 0),
                ("start?", 0),
                ("Yes,", 1),
                ("the", 1),
                ("fictional", 1),
                ("numbers", 1),
                ("are", 1),
                ("ready.", 1),
            ],
        ));
        let out = lines(&turns.end_turn(&mut seq));
        assert_eq!(
            out.iter().map(|l| (l.0.as_str(), l.1)).collect::<Vec<_>>(),
            vec![
                ("Shall we start?", Some(0)),
                ("Yes, the fictional numbers are ready.", Some(1)),
            ]
        );
        assert_eq!(seq, 2);
        assert!(out[0].3 <= out[1].2, "in time order");
    }

    #[test]
    fn another_label_inside_an_unfinished_sentence_waits_for_its_end() {
        let mut turns = TurnAssembler::default();
        let mut seq = 0;
        turns.add(piece(
            0,
            &[
                ("The", 0),
                ("fictional", 0),
                ("review", 0),
                ("is", 0),
                ("late", 0),
                ("so", 0),
                ("we", 1),
                ("should", 1),
                ("wait.", 1),
                ("Then", 1),
                ("the", 1),
                ("fictional", 1),
                ("team", 1),
                ("decides.", 1),
            ],
        ));
        let out = lines(&turns.end_turn(&mut seq));
        assert_eq!(
            out.iter().map(|l| (l.0.as_str(), l.1)).collect::<Vec<_>>(),
            vec![
                ("The fictional review is late so we should wait.", Some(0)),
                ("Then the fictional team decides.", Some(1)),
            ]
        );
    }

    #[test]
    fn a_short_turn_soon_after_a_line_keeps_that_lines_speaker() {
        let mut turns = TurnAssembler::default();
        let mut seq = 0;
        turns.add(piece(
            0,
            &[("The", 0), ("fictional", 0), ("plan", 0), ("is", 0)],
        ));
        let _ = turns.end_turn(&mut seq);
        // A one-word flip a moment later, inside the unfinished sentence.
        turns.add(piece(1_500, &[("ready.", 2)]));
        assert_eq!(lines(&turns.end_turn(&mut seq))[0].1, Some(0));
        // A short reply under another label after a finished sentence is
        // not relabelled on so few words either.
        turns.add(piece(2_500, &[("Okay.", 1)]));
        assert_eq!(lines(&turns.end_turn(&mut seq))[0].1, Some(0));
        // A real turn by another label is.
        turns.add(piece(
            4_000,
            &[
                ("Then", 1),
                ("we", 1),
                ("ship", 1),
                ("on", 1),
                ("Friday.", 1),
            ],
        ));
        assert_eq!(lines(&turns.end_turn(&mut seq))[0].1, Some(1));
    }

    #[test]
    fn a_short_turn_long_after_the_last_line_takes_its_own_label() {
        let mut turns = TurnAssembler::default();
        let mut seq = 0;
        turns.add(piece(0, &[("Fictional", 0), ("opening.", 0)]));
        let _ = turns.end_turn(&mut seq);
        turns.add(piece(CARRY_SPEAKER_MS + 5_000, &[("Hello?", 1)]));
        assert_eq!(lines(&turns.end_turn(&mut seq))[0].1, Some(1));
    }

    #[test]
    fn a_short_opening_word_under_another_label_follows_the_sentence() {
        let mut turns = TurnAssembler::default();
        let mut seq = 0;
        turns.add(piece(
            0,
            &[
                ("So,", 1),
                ("the", 0),
                ("fictional", 0),
                ("budget", 0),
                ("holds.", 0),
            ],
        ));
        let out = lines(&turns.end_turn(&mut seq));
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].1, Some(0));
    }

    #[test]
    fn pieces_without_word_labels_keep_their_transcript_and_have_no_speaker() {
        let mut turns = TurnAssembler::default();
        let mut seq = 4;
        turns.add(Piece {
            transcript: "Fictional, unlabelled.".into(),
            start_ms: 100,
            end_ms: 900,
            words: Vec::new(),
        });
        let out = turns.end_turn(&mut seq);
        assert_eq!(
            out,
            vec![SttEvent::Final {
                seq: 5,
                text: "Fictional, unlabelled.".into(),
                start_ms: 100,
                end_ms: 900,
                untrusted_speaker: None,
            }]
        );
    }
}
