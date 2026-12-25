//! Where a search found its words: one line per place in a meeting, with a
//! short plain-text excerpt. Made for the reply to one search and never
//! stored or logged. `Meeting::matches` alone decides which meetings match.

use super::{shown_speaker, Label, Meeting, Sources};
use serde::Serialize;

/// Only this many matching meetings, first in the list, get excerpts.
pub const MAX_PLACED_MEETINGS: usize = 200;
/// The longest excerpt, without its ellipses.
pub const MAX_EXCERPT_CHARS: usize = 140;

/// Where a line is, in the order the places are offered.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Place {
    Transcript,
    Notes,
    MeetingNotes,
    Cue,
    Title,
    Folder,
    Speaker,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Hit {
    pub place: Place,
    /// 0-based: the transcript line, cue, or line of the notes. For a speaker
    /// name, that speaker's first transcript line, if there is one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub speaker: Option<String>,
    /// A transcript line hidden as a likely echo.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub echo: bool,
    pub excerpt: String,
    /// How many of the searched words this line holds.
    pub words: usize,
    /// Other lines here that hold every word.
    #[serde(skip_serializing_if = "is_zero")]
    pub more: usize,
}

fn is_zero(count: &usize) -> bool {
    *count == 0
}

/// Where one matching meeting holds the words, as of `revision`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FoundIn {
    pub id: String,
    pub revision: u64,
    /// Every hit holds every word. Otherwise no single line does, and each
    /// hit is the closest line in its place.
    pub whole: bool,
    pub hits: Vec<Hit>,
}

/// A search's words, lowercase, each once.
pub(super) fn words_of(query: &str) -> Vec<String> {
    let mut words: Vec<String> = Vec::new();
    for word in query.to_lowercase().split_whitespace() {
        if !words.iter().any(|known| known == word) {
            words.push(word.to_string());
        }
    }
    words
}

struct Line<'a> {
    index: usize,
    text: &'a str,
    echo: bool,
}

/// The first line with the most words, how many it holds, and how many other
/// lines hold them all. The transcript's own search leaves hidden echoes out,
/// so an echo is chosen only when no spoken line holds as many.
fn best<'a>(
    lines: impl Iterator<Item = Line<'a>>,
    words: &[String],
) -> Option<(Line<'a>, usize, usize)> {
    let mut best: Option<(Line, usize)> = None;
    let (mut spoken, mut echoes) = (0_usize, 0_usize);
    for line in lines {
        let text = line.text.to_lowercase();
        let held = words.iter().filter(|word| text.contains(*word)).count();
        if held == words.len() {
            *(if line.echo { &mut echoes } else { &mut spoken }) += 1;
        }
        if held > 0
            && best
                .as_ref()
                .is_none_or(|(known, most)| (held, !line.echo) > (*most, !known.echo))
        {
            best = Some((line, held));
        }
    }
    best.map(|(line, held)| {
        let same = if line.echo { echoes } else { spoken };
        (line, held, same.saturating_sub(1))
    })
}

/// At most [`MAX_EXCERPT_CHARS`] of `line` around its first searched word, cut
/// between words where it can be.
fn excerpt(line: &str, words: &[String]) -> String {
    let text: Vec<char> = line
        .trim()
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    if text.len() <= MAX_EXCERPT_CHARS {
        return text.into_iter().collect();
    }
    // Lowercase can be longer than the text, so each byte keeps its character.
    let (mut lower, mut origin) = (String::new(), Vec::new());
    for (index, c) in text.iter().enumerate() {
        lower.extend(c.to_lowercase());
        origin.resize(lower.len(), index);
    }
    let found = words
        .iter()
        .filter_map(|word| lower.find(word.as_str()))
        .min()
        .map_or(0, |byte| origin[byte]);
    let mut start = found
        .saturating_sub(MAX_EXCERPT_CHARS / 3)
        .min(text.len() - MAX_EXCERPT_CHARS);
    let mut end = start + MAX_EXCERPT_CHARS;
    if start > 0 {
        if let Some(space) = text[start..found.max(start)].iter().position(|c| *c == ' ') {
            start += space + 1;
        }
    }
    if end < text.len() {
        // Not back past the found word, however long it is.
        if let Some(space) = text[found.max(start)..end].iter().rposition(|c| *c == ' ') {
            end = found.max(start) + space;
        }
    }
    let shown: String = text[start..end].iter().collect();
    format!(
        "{}{}{}",
        if start > 0 { "…" } else { "" },
        shown.trim(),
        if end < text.len() { "…" } else { "" }
    )
}

/// A line of notes without its heading or list mark, unless a searched word is
/// only in the mark.
fn unmarked<'a>(line: &'a str, words: &[String]) -> &'a str {
    let line = line.trim();
    let text = line
        .split_once(' ')
        .filter(|(mark, _)| {
            matches!(*mark, "-" | "*" | "+") || (!mark.is_empty() && mark.chars().all(|c| c == '#'))
        })
        .map_or(line, |(_, text)| text);
    let holds = |text: &str| {
        let text = text.to_lowercase();
        words.iter().filter(|word| text.contains(*word)).count()
    };
    if holds(text) == holds(line) {
        text
    } else {
        line
    }
}

impl Meeting {
    /// The name a transcript line is shown with; none in a meeting with one
    /// source and no speakers.
    fn shown_name(&self, line: &super::Line) -> Option<String> {
        if let Some(id) = line.speaker_id {
            let id = shown_speaker(&self.content.speaker_merges, id);
            return Some(match self.content.speaker_names.get(&id) {
                Some(name) => name.clone(),
                None => crate::engine::default_speaker_label(id),
            });
        }
        (self.content.sources == Sources::Both)
            .then_some(line.label)
            .flatten()
            .map(|label| match label {
                Label::You => "You".into(),
                Label::Them => "Them".into(),
            })
    }

    /// Where this meeting, which matches, holds `words`.
    pub(super) fn found_in(&self, words: &[String]) -> FoundIn {
        let mut hits = Vec::new();
        let mut offer =
            |place: Place, text: &str, line: Option<usize>, held: usize, more: usize| {
                let transcript = line
                    .filter(|_| matches!(place, Place::Transcript))
                    .map(|index| &self.content.transcript[index]);
                let cue = line
                    .filter(|_| matches!(place, Place::Cue))
                    .map(|index| &self.content.cues[index]);
                hits.push(Hit {
                    place,
                    line,
                    at_ms: transcript
                        .map(|line| line.at_ms)
                        .or(cue.map(|cue| cue.at_ms)),
                    speaker: transcript.and_then(|line| self.shown_name(line)),
                    echo: transcript.is_some_and(|line| line.echo),
                    excerpt: excerpt(text, words),
                    words: held,
                    more,
                });
            };
        let plain = |index, text| Line {
            index,
            text,
            echo: false,
        };

        let transcript = self.content.transcript.iter().enumerate();
        if let Some((line, held, more)) = best(
            transcript.map(|(index, line)| Line {
                index,
                text: &line.text,
                echo: line.echo,
            }),
            words,
        ) {
            offer(Place::Transcript, line.text, Some(line.index), held, more);
        }
        for (place, notes) in [
            (Place::Notes, Some(self.content.notes.as_str())),
            (Place::MeetingNotes, self.content.effective_meeting_notes()),
        ] {
            let lines = notes.unwrap_or_default().split('\n').enumerate();
            if let Some((line, held, more)) = best(lines.map(|(i, text)| plain(i, text)), words) {
                offer(
                    place,
                    unmarked(line.text, words),
                    Some(line.index),
                    held,
                    more,
                );
            }
        }
        // A cue's question and its evidence are separate lines of one cue.
        let cues = self.content.cues.iter().enumerate();
        if let Some((line, held, more)) = best(
            cues.flat_map(|(index, cue)| {
                [plain(index, &cue.question), plain(index, &cue.evidence)]
            }),
            words,
        ) {
            offer(Place::Cue, line.text, Some(line.index), held, more);
        }
        for (place, text) in [
            (Place::Title, Some(self.title.as_str())),
            (Place::Folder, self.folder.as_deref()),
        ] {
            if let Some((line, held, _)) = best(text.map(|text| plain(0, text)).into_iter(), words)
            {
                offer(place, line.text, None, held, 0);
            }
        }
        let names: Vec<_> = self.content.speaker_names.iter().collect();
        let listed = names.iter().enumerate();
        if let Some((line, held, more)) = best(listed.map(|(i, (_, name))| plain(i, name)), words) {
            let id = *names[line.index].0;
            let shown = shown_speaker(&self.content.speaker_merges, id);
            let spoken = self
                .content
                .transcript
                .iter()
                .position(|line| line.speaker_id == Some(id) && !line.echo);
            // The lines of a speaker joined to another carry the other's name.
            let text = if shown == id {
                line.text.to_string()
            } else {
                let other = self.content.speaker_names.get(&shown).cloned();
                format!(
                    "{}, now shown as {}",
                    line.text,
                    other.unwrap_or_else(|| crate::engine::default_speaker_label(shown))
                )
            };
            offer(Place::Speaker, &text, spoken, held, more);
        }

        let whole = hits.iter().any(|hit| hit.words == words.len());
        if whole {
            hits.retain(|hit| hit.words == words.len());
        } else {
            // Closest first; the sort keeps the places' order between equals.
            hits.sort_by_key(|hit| std::cmp::Reverse(hit.words));
        }
        FoundIn {
            id: self.id.clone(),
            revision: self.revision,
            whole,
            hits,
        }
    }
}
