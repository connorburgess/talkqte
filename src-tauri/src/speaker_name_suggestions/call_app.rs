//! Which participant a call app showed speaking while each diarized remote
//! speaker talked. Pure and local: speaking intervals come from a reader of
//! the call app's interface (none exists yet), transcript lines from the
//! engine. The result is only a suggestion for the person to confirm through
//! the parent module; nothing here names anyone by itself.
//!
//! A diarized speaker is matched to a participant only on moments when the
//! call app highlighted exactly one remote participant, and only with enough
//! evidence ([`MIN_LINES`], [`MIN_OVERLAP_MS`]) and a clear lead
//! ([`LEAD_PERCENT`]). The listener's own tile and presentation tiles never
//! count. When one participant (a room device, or one person whom diarization
//! split in two) leads for several speakers, no name is offered to any of
//! them; the person names them by hand.

use std::collections::BTreeMap;

/// Final remote lines that must overlap the leading participant.
pub const MIN_LINES: usize = 3;
/// Milliseconds of single-highlight overlap the leading participant needs.
pub const MIN_OVERLAP_MS: u64 = 6_000;
/// The leading participant's share of the speaker's overlap, in percent.
pub const LEAD_PERCENT: u64 = 80;
/// A line with no end time counts until the next remote line starts, but
/// never longer than this.
pub const MAX_LINE_MS: u64 = 20_000;
/// Intervals kept per session; the oldest are dropped first.
pub const MAX_INTERVALS: usize = 4_000;
/// Longest single interval accepted; longer ones are cut to this.
pub const MAX_INTERVAL_MS: u64 = 60_000;
/// Longest participant name or key accepted, in characters.
pub const MAX_NAME_CHARS: usize = 80;
/// Lines cited with a suggestion.
pub const MAX_CITED: usize = 3;

/// One stretch of time in which the call app highlighted a participant as
/// speaking, on the session clock (audio time, like transcript lines).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpeakingInterval {
    /// An opaque key for the participant's tile, stable for the call. Two
    /// people with the same display name have different keys; a room device
    /// shared by several voices has one.
    pub participant: String,
    /// The name the call app displayed.
    pub name: String,
    pub start_ms: u64,
    pub end_ms: u64,
    /// The listener's own tile: never a candidate for a remote voice.
    pub own_tile: bool,
    /// A presentation or screen-share tile: not a person.
    pub presentation: bool,
}

/// A transcript line as the matcher needs it.
#[derive(Clone, Copy, Debug)]
pub struct TimedLine<'a> {
    pub id: &'a str,
    pub start_ms: u64,
    /// From the transcription provider when it reports one.
    pub end_ms: Option<u64>,
    /// Diarized remote speaker; `None` for the microphone (You) and for
    /// remote speech after a reconnect (Them).
    pub speaker_id: Option<u32>,
}

/// What the matcher found for one diarized speaker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    pub speaker_id: u32,
    pub name: String,
    /// The most-overlapping lines, in transcript order, at most [`MAX_CITED`].
    pub lines: Vec<String>,
    /// Other speakers whose evidence leads to the same participant. Not
    /// empty means: offer no name, ask the person to name them by hand.
    pub shared_with: Vec<u32>,
}

/// Keeps a bounded, sanitized set of intervals for one session.
#[derive(Default)]
pub struct Intervals {
    items: Vec<SpeakingInterval>,
}

fn clean(text: &str) -> Option<String> {
    let text: String = text
        .chars()
        .map(|c| if c.is_whitespace() { ' ' } else { c })
        .filter(|c| !c.is_control())
        .collect();
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    (!text.is_empty() && text.chars().count() <= MAX_NAME_CHARS).then_some(text)
}

impl Intervals {
    /// Adds intervals, dropping malformed ones and the oldest beyond the bound.
    pub fn extend(&mut self, intervals: impl IntoIterator<Item = SpeakingInterval>) {
        for interval in intervals {
            let (Some(participant), Some(name)) =
                (clean(&interval.participant), clean(&interval.name))
            else {
                continue;
            };
            if interval.end_ms <= interval.start_ms {
                continue;
            }
            self.items.push(SpeakingInterval {
                participant,
                name,
                start_ms: interval.start_ms,
                end_ms: interval
                    .end_ms
                    .min(interval.start_ms.saturating_add(MAX_INTERVAL_MS)),
                ..interval
            });
        }
        if self.items.len() > MAX_INTERVALS {
            let excess = self.items.len() - MAX_INTERVALS;
            self.items.drain(..excess);
        }
    }

    pub fn clear(&mut self) {
        self.items.clear();
    }

    pub fn items(&self) -> &[SpeakingInterval] {
        &self.items
    }
}

/// Stretches in which exactly one remote participant was highlighted:
/// `(start, end, participant)`, in time order.
fn solo_spans(intervals: &[SpeakingInterval]) -> Vec<(u64, u64, &str)> {
    let mut edges: Vec<(u64, bool, &str)> = Vec::new();
    for interval in intervals.iter().filter(|i| !i.own_tile && !i.presentation) {
        edges.push((interval.start_ms, true, interval.participant.as_str()));
        edges.push((interval.end_ms, false, interval.participant.as_str()));
    }
    // Ends before starts at the same instant, so touching intervals do not
    // look like crosstalk.
    edges.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));
    let mut open: BTreeMap<&str, usize> = BTreeMap::new();
    let mut spans: Vec<(u64, u64, &str)> = Vec::new();
    let mut previous = 0;
    for (at, starts, participant) in edges {
        if at > previous && open.len() == 1 {
            let only = *open.keys().next().unwrap();
            match spans.last_mut() {
                Some(last) if last.1 == previous && last.2 == only => last.1 = at,
                _ => spans.push((previous, at, only)),
            }
        }
        if starts {
            *open.entry(participant).or_default() += 1;
        } else if let Some(count) = open.get_mut(participant) {
            *count -= 1;
            if *count == 0 {
                open.remove(participant);
            }
        }
        previous = at;
    }
    spans
}

fn overlap(spans: &[(u64, u64, &str)], start: u64, end: u64) -> BTreeMap<String, u64> {
    let mut totals = BTreeMap::new();
    let first = spans.partition_point(|span| span.1 <= start);
    for span in &spans[first..] {
        if span.0 >= end {
            break;
        }
        let shared = end.min(span.1).saturating_sub(start.max(span.0));
        if shared > 0 {
            *totals.entry(span.2.to_string()).or_insert(0) += shared;
        }
    }
    totals
}

/// Matches diarized remote speakers to highlighted participants. `lines` must
/// be in transcript order.
pub fn findings(intervals: &[SpeakingInterval], lines: &[TimedLine]) -> Vec<Finding> {
    let spans = solo_spans(intervals);
    if spans.is_empty() {
        return Vec::new();
    }
    let remote: Vec<&TimedLine> = lines.iter().filter(|l| l.speaker_id.is_some()).collect();
    // speaker -> participant -> (total overlap, [(overlap, line index)])
    type Evidence = BTreeMap<String, (u64, Vec<(u64, usize)>)>;
    let mut by_speaker: BTreeMap<u32, Evidence> = BTreeMap::new();
    for (index, line) in remote.iter().enumerate() {
        let next_start = remote.get(index + 1).map(|next| next.start_ms);
        let end = match (line.end_ms, next_start) {
            (Some(end), _) => end,
            (None, Some(next)) => next,
            // The newest line has no end yet: it counts once another arrives.
            (None, None) => continue,
        }
        .min(line.start_ms.saturating_add(MAX_LINE_MS));
        if end <= line.start_ms {
            continue;
        }
        let speaker = line.speaker_id.unwrap();
        for (participant, ms) in overlap(&spans, line.start_ms, end) {
            let entry = by_speaker
                .entry(speaker)
                .or_default()
                .entry(participant)
                .or_default();
            entry.0 += ms;
            entry.1.push((ms, index));
        }
    }
    let mut leaders: Vec<(u32, String, Vec<String>)> = Vec::new();
    for (speaker, evidence) in by_speaker {
        let total: u64 = evidence.values().map(|(ms, _)| ms).sum();
        let Some((participant, (lead, lines))) = evidence
            .iter()
            .max_by(|a, b| a.1 .0.cmp(&b.1 .0).then(b.0.cmp(a.0)))
        else {
            continue;
        };
        if lines.len() < MIN_LINES
            || *lead < MIN_OVERLAP_MS
            || lead.saturating_mul(100) < total.saturating_mul(LEAD_PERCENT)
        {
            continue;
        }
        let mut cited = lines.clone();
        cited.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        cited.truncate(MAX_CITED);
        cited.sort_by_key(|(_, index)| *index);
        leaders.push((
            speaker,
            participant.clone(),
            cited
                .into_iter()
                .map(|(_, index)| remote[index].id.to_string())
                .collect(),
        ));
    }
    leaders
        .iter()
        .map(|(speaker, participant, lines)| {
            // The name the call app showed most recently for this tile.
            let name = intervals
                .iter()
                .filter(|i| &i.participant == participant && !i.own_tile && !i.presentation)
                .max_by_key(|i| i.end_ms)
                .map(|i| i.name.clone())
                .unwrap_or_default();
            Finding {
                speaker_id: *speaker,
                name,
                lines: lines.clone(),
                shared_with: leaders
                    .iter()
                    .filter(|(other, key, _)| other != speaker && key == participant)
                    .map(|(other, _, _)| *other)
                    .collect(),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn highlight(participant: &str, name: &str, start: u64, end: u64) -> SpeakingInterval {
        SpeakingInterval {
            participant: participant.into(),
            name: name.into(),
            start_ms: start,
            end_ms: end,
            own_tile: false,
            presentation: false,
        }
    }

    /// id, start, end, speaker
    type Row = (String, u64, Option<u64>, Option<u32>);
    struct Lines(Vec<Row>);
    impl Lines {
        fn timed(&self) -> Vec<TimedLine<'_>> {
            self.0
                .iter()
                .map(|(id, start, end, speaker)| TimedLine {
                    id,
                    start_ms: *start,
                    end_ms: *end,
                    speaker_id: *speaker,
                })
                .collect()
        }
    }
    /// `count` three-second lines for `speaker`, starting at `from`, one every
    /// four seconds, with end times.
    fn turns(prefix: &str, speaker: u32, from: u64, count: u64) -> Vec<Row> {
        (0..count)
            .map(|n| {
                let start = from + n * 4_000;
                (
                    format!("{prefix}{n}"),
                    start,
                    Some(start + 3_000),
                    Some(speaker),
                )
            })
            .collect()
    }

    #[test]
    fn two_clean_speakers_are_matched_to_the_highlighted_tiles() {
        let lines = Lines([turns("a", 0, 0, 3), turns("b", 1, 20_000, 3)].concat());
        let intervals = [
            highlight("tile-ada", "Ada Park", 0, 12_000),
            highlight("tile-ben", "Ben Ortiz", 20_000, 32_000),
        ];
        let found = findings(&intervals, &lines.timed());
        assert_eq!(found.len(), 2);
        assert_eq!(
            (found[0].speaker_id, found[0].name.as_str()),
            (0, "Ada Park")
        );
        assert_eq!(
            (found[1].speaker_id, found[1].name.as_str()),
            (1, "Ben Ortiz")
        );
        assert_eq!(found[0].lines, ["a0", "a1", "a2"]);
        assert!(found.iter().all(|f| f.shared_with.is_empty()));
    }

    #[test]
    fn too_little_or_split_evidence_offers_nothing() {
        // Two lines only.
        let two = Lines(turns("a", 0, 0, 2));
        assert!(findings(
            &[highlight("tile-ada", "Ada Park", 0, 12_000)],
            &two.timed()
        )
        .is_empty());
        // Three lines but under six seconds of overlap.
        let short = Lines(
            (0..3)
                .map(|n| (format!("s{n}"), n * 4_000, Some(n * 4_000 + 1_500), Some(0)))
                .collect(),
        );
        assert!(findings(
            &[highlight("tile-ada", "Ada Park", 0, 12_000)],
            &short.timed()
        )
        .is_empty());
        // Enough evidence but no clear lead: 70% Ada, 30% Ben.
        let lines = Lines(turns("a", 0, 0, 10));
        let mixed = [
            highlight("tile-ada", "Ada Park", 0, 28_000),
            highlight("tile-ben", "Ben Ortiz", 28_000, 40_000),
        ];
        assert!(findings(&mixed, &lines.timed()).is_empty());
    }

    #[test]
    fn crosstalk_counts_for_nobody() {
        let lines = Lines(turns("a", 0, 0, 3));
        // Ada and Ben are both highlighted for the whole stretch.
        let both = [
            highlight("tile-ada", "Ada Park", 0, 12_000),
            highlight("tile-ben", "Ben Ortiz", 0, 12_000),
        ];
        assert!(findings(&both, &lines.timed()).is_empty());
        // Crosstalk in the middle does not count, the rest still does.
        let lines = Lines(turns("a", 0, 0, 6));
        let partly = [
            highlight("tile-ada", "Ada Park", 0, 24_000),
            highlight("tile-ben", "Ben Ortiz", 4_000, 8_000),
        ];
        let found = findings(&partly, &lines.timed());
        assert_eq!(found.len(), 1);
        assert!(!found[0].lines.contains(&"a1".to_string()));
    }

    #[test]
    fn one_tile_leading_for_two_speakers_is_shared_and_offers_no_name() {
        // A room device: two voices, one tile.
        let lines = Lines([turns("r", 1, 0, 3), turns("q", 2, 12_000, 3)].concat());
        let room = [highlight("tile-room", "Room 4B", 0, 24_000)];
        let found = findings(&room, &lines.timed());
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].shared_with, [2]);
        assert_eq!(found[1].shared_with, [1]);
        assert!(found.iter().all(|f| f.name == "Room 4B"));
    }

    #[test]
    fn two_people_with_one_display_name_are_two_tiles_and_each_is_offered() {
        let lines = Lines([turns("a", 0, 0, 3), turns("b", 1, 20_000, 3)].concat());
        let twins = [
            highlight("tile-1", "Alex Kim", 0, 12_000),
            highlight("tile-2", "Alex Kim", 20_000, 32_000),
        ];
        let found = findings(&twins, &lines.timed());
        assert_eq!(found.len(), 2);
        assert!(found
            .iter()
            .all(|f| f.name == "Alex Kim" && f.shared_with.is_empty()));
    }

    #[test]
    fn own_tile_and_presentation_tiles_never_count() {
        let lines = Lines(turns("a", 0, 0, 3));
        let mut own = highlight("tile-me", "Sam Rivera", 0, 12_000);
        own.own_tile = true;
        let mut slides = highlight("tile-share", "Ada Park (presentation)", 0, 12_000);
        slides.presentation = true;
        assert!(findings(&[own.clone(), slides.clone()], &lines.timed()).is_empty());
        // And they do not turn a real highlight into crosstalk.
        let found = findings(
            &[own, slides, highlight("tile-ada", "Ada Park", 0, 12_000)],
            &lines.timed(),
        );
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].name, "Ada Park");
    }

    #[test]
    fn microphone_and_reconnected_lines_are_ignored() {
        let mut rows = turns("a", 0, 0, 3);
        for row in &mut rows {
            row.3 = None; // You, or Them after a reconnect
        }
        let lines = Lines(rows);
        assert!(findings(
            &[highlight("tile-ada", "Ada Park", 0, 12_000)],
            &lines.timed()
        )
        .is_empty());
    }

    #[test]
    fn a_late_joiner_is_named_from_their_own_lines() {
        let lines = Lines([turns("a", 0, 0, 3), turns("c", 2, 300_000, 3)].concat());
        let intervals = [
            highlight("tile-ada", "Ada Park", 0, 12_000),
            highlight("tile-cy", "Cy Moreau", 300_000, 312_000),
        ];
        let found = findings(&intervals, &lines.timed());
        assert_eq!(found[1].speaker_id, 2);
        assert_eq!(found[1].name, "Cy Moreau");
    }

    #[test]
    fn a_renamed_tile_offers_its_latest_name() {
        let lines = Lines(turns("a", 0, 0, 6));
        let intervals = [
            highlight("tile-ada", "Guest 7", 0, 12_000),
            highlight("tile-ada", "Ada Park", 12_000, 24_000),
        ];
        let found = findings(&intervals, &lines.timed());
        assert_eq!(found[0].name, "Ada Park");
    }

    #[test]
    fn lines_without_an_end_use_the_next_remote_line_and_the_newest_waits() {
        let rows: Vec<_> = (0..4u64)
            .map(|n| (format!("a{n}"), n * 3_000, None, Some(0)))
            .collect();
        let lines = Lines(rows);
        let ada = [highlight("tile-ada", "Ada Park", 0, 12_000)];
        let found = findings(&ada, &lines.timed());
        // a0..a2 each count three seconds; a3 has no successor yet.
        assert_eq!(found[0].lines, ["a0", "a1", "a2"]);
        // Never more than MAX_LINE_MS for one line.
        let sparse = Lines(vec![
            ("x0".into(), 0, None, Some(0)),
            ("x1".into(), 100_000, None, Some(0)),
        ]);
        let long = [highlight("tile-ada", "Ada Park", 0, 60_000)];
        assert!(findings(&long, &sparse.timed()).is_empty());
    }

    #[test]
    fn intervals_are_bounded_and_sanitized() {
        let mut kept = Intervals::default();
        kept.extend([
            highlight("tile", "", 0, 10),
            highlight("tile", "Ada\nPark\u{0007}", 0, 10),
            highlight("tile", "Backwards", 10, 5),
            highlight("tile", &"x".repeat(MAX_NAME_CHARS + 1), 0, 10),
            highlight("tile", "Long", 0, MAX_INTERVAL_MS * 3),
        ]);
        assert_eq!(kept.items().len(), 2);
        assert_eq!(kept.items()[0].name, "Ada Park");
        assert_eq!(kept.items()[1].end_ms, MAX_INTERVAL_MS);
        kept.extend((0..MAX_INTERVALS as u64 + 10).map(|n| highlight("t", "Ada", n, n + 1)));
        assert_eq!(kept.items().len(), MAX_INTERVALS);
        // The two earlier intervals and the ten oldest new ones were dropped.
        assert_eq!(kept.items()[0].start_ms, 10);
        kept.clear();
        assert!(kept.items().is_empty());
    }
}
