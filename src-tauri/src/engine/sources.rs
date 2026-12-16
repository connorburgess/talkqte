//! Which capture sources a live session was started with, how its lines are
//! labelled, and the bounded guard against the microphone hearing the
//! application's sound through the speakers.
//!
//! Labels name the source a line came from, never who spoke: in a session
//! with both sources, the microphone's lines are "You" and the application's
//! "Them". A session with one source keeps the plain label it always had.

#[cfg(test)]
use super::LineOrigin;
use serde::Serialize;
use std::collections::VecDeque;

/// The label for a microphone line in a session with both sources.
pub const YOU: &str = "You";
/// The label for an application or system-audio line in a session with both sources.
pub const THEM: &str = "Them";
/// The application label used when macOS captures global system audio alongside the microphone.
pub const SYSTEM_AUDIO: &str = "System audio";

/// Longest application name the session keeps and the review shows.
const MAX_APPLICATION_CHARS: usize = 60;

/// Application lines this close in session time to a microphone line are
/// compared with it. Each stream cuts lines at its own pauses, so a copy of
/// the same words can start a little earlier or later.
pub const ECHO_WINDOW_MS: u64 = 4_000;
/// Short 1-2 word exact duplicates and ASR-corrupted short phrases must fall
/// within +/-1.5 s of the application line to be flagged as echoes.
pub const SHORT_ECHO_WINDOW_MS: u64 = 1_500;
/// The longest common run of words, in order, must be at least this share
/// of the longer of the two lines: a copy, not a reply that repeats part of
/// what was said.
const ECHO_SHARE_PERCENT: usize = 85;
/// The shorter line must be at least this share of the longer one.
const ECHO_LENGTH_PERCENT: usize = 70;
/// Shorter microphone lines are only matched by exact 1-2 word or short-phrase
/// similarity within [`SHORT_ECHO_WINDOW_MS`], never by the looser 4 s window.
pub const ECHO_MIN_WORDS: usize = 6;
/// Minimum normalized character length for short-phrase bigram similarity so
/// unrelated two-letter words like "no" vs "so" are not conflated.
const SHORT_ECHO_MIN_CHARS: usize = 5;
/// Length ratio (%) required between normalized short phrases for bigram match.
const SHORT_ECHO_LENGTH_PERCENT: usize = 65;
/// Minimum character-bigram Dice similarity (%) for short-phrase ASR bleed.
const SHORT_ECHO_BIGRAM_PERCENT: usize = 58;
/// Minimum Levenshtein character similarity (%) for short-phrase ASR bleed so
/// contrasting replies sharing a common prefix ("I don't know" vs "I don't
/// think") are not misclassified.
const SHORT_ECHO_CHAR_SIMILARITY_PERCENT: usize = 65;
/// Recent application lines kept for comparison.
const ECHO_RECENT_LINES: usize = 16;
/// A microphone line of at least this many words is also compared with the
/// recent application words run together, because the two streams cut the
/// same speech into lines at different places. Three-word replies such as
/// "I don't know" are left to the one-line rules.
pub const POOL_MIN_WORDS: usize = 4;
/// Longer microphone lines are left to the one-line rules.
const POOL_MAX_WORDS: usize = 80;
/// One word in this many may differ between the microphone line and the
/// stretch of application words it copies: none in a line of up to seven
/// words, one in eight or nine. A reply that adds or drops even a word,
/// such as "Yes, the budget is 4,500." after "the budget is 4,500", stays
/// the person's.
const POOL_WORDS_PER_EDIT: usize = 8;
/// From this many words, one word in [`POOL_LONG_WORDS_PER_EDIT`] may differ:
/// the copy through the speakers is recognized less well than the original,
/// and nobody repeats ten words of what was just said by chance.
const POOL_LONG_WORDS: usize = 10;
const POOL_LONG_WORDS_PER_EDIT: usize = 5;
/// A line of this many words up to [`POOL_WORDS_PER_EDIT`] may still differ
/// by one word, substituted in place, never its first, and neither word a
/// number nor a negation: "the budget is 4,800" against "the budget is
/// 4,500", or "we can't ship" against "we can ship", stays the person's.
const POOL_SUBSTITUTION_MIN_WORDS: usize = 5;
/// An exact copy of at least this many words may be timed up to this long
/// before the words it copies: the microphone can cut its line to start well
/// ahead of the application line holding them, and nobody can repeat words
/// before hearing them. Timed after them, the usual tolerance holds, since
/// that is how a person repeating what was said would be timed.
const POOL_EXACT_MIN_WORDS: usize = 8;
const POOL_EXACT_TOLERANCE_MS: u64 = 8_000;
/// Application lines starting up to this long after a microphone line can
/// hold its words: the microphone's copy can be cut to start several
/// seconds before the application line holding the same words.
pub const POOL_AFTER_MS: u64 = 6_000;
/// Application lines starting this long before a microphone line can hold
/// its words: a turn runs up to about eight seconds.
pub const POOL_BEFORE_MS: u64 = 12_000;
/// Assumed time per spoken word, to place a word inside its line.
const WORD_MS: u64 = 350;
/// How far the copied words' estimated time may be from the microphone
/// line's for a line under [`ECHO_MIN_WORDS`] words, which a quick reply
/// could repeat; longer lines use [`ECHO_WINDOW_MS`].
const POOL_SHORT_TOLERANCE_MS: u64 = 1_500;
/// The estimate loses this much accuracy per word into the line.
const POOL_DRIFT_PER_WORD_MS: u64 = 60;
/// Suppressed lines a session keeps for the person to review.
const MAX_ECHO_LINES: usize = 2_000;
/// Once this many microphone lines were marked as echoes within
/// [`BLEED_ARM_WINDOW_MS`] of a new line, the call is evidently playing
/// through speakers into the microphone, and [`EchoGuard::bleed_echo`] also
/// looks for copies the speakers' path garbled. With headphones the strict
/// rules mark nothing, so this never arms.
const BLEED_ARM_MARKS: usize = 3;
const BLEED_ARM_WINDOW_MS: u64 = 300_000;
/// Marked lines remembered for arming.
const BLEED_MARKS_KEPT: usize = 32;
/// While armed: a microphone line of at least this many words ...
const BLEED_MIN_WORDS: usize = 3;
/// ... with at least this share of its words, in order, among the recent
/// application words run together ...
const BLEED_SHARE_PERCENT: usize = 85;
/// ... its first copied word timed within this of the application's ...
const BLEED_TOLERANCE_MS: u64 = 2_000;
/// ... and starting no later than this after the last copied application
/// word: a copy through the speakers overlaps what it copies, while a
/// person can only repeat words after hearing them.
const BLEED_OVERLAP_MS: u64 = 600;

/// The capture sources a live session was started with. Fixed at the start:
/// the session's review names exactly these, and an application can feed
/// only a session that declared it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionSources {
    pub microphone: bool,
    /// The selected application's name, as listed. For people to read only:
    /// the identity below decides what may attach.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub application: Option<String>,
    /// The reviewed selection's identity: unique to one listing of one
    /// running application, never reused. Only that selection may attach.
    #[serde(skip)]
    selection: Option<String>,
    /// The application's bundle identifier, when the listing gave one.
    #[serde(skip)]
    bundle_id: Option<String>,
}

/// The identity of the application a session is started with: the reviewed
/// selection and, when known, its bundle identifier, beside the name shown.
pub struct Declared<'a> {
    pub name: &'a str,
    pub selection: &'a str,
    pub bundle_id: Option<&'a str>,
}

impl<'a> From<&'a crate::application_audio::Application> for Declared<'a> {
    fn from(application: &'a crate::application_audio::Application) -> Self {
        Self {
            name: application.name(),
            selection: application.selection_id(),
            bundle_id: application.traits().map(|traits| traits.bundle_id.as_str()),
        }
    }
}

impl SessionSources {
    pub fn microphone() -> Self {
        Self {
            microphone: true,
            application: None,
            selection: None,
            bundle_id: None,
        }
    }

    fn with(microphone: bool, declared: Declared) -> Self {
        Self {
            microphone,
            application: Some(bounded_name(declared.name)),
            selection: Some(declared.selection.to_owned()),
            bundle_id: declared.bundle_id.map(str::to_owned),
        }
    }

    pub fn application<'a>(declared: impl Into<Declared<'a>>) -> Self {
        Self::with(false, declared.into())
    }

    pub fn both<'a>(declared: impl Into<Declared<'a>>) -> Self {
        Self::with(true, declared.into())
    }

    /// Microphone plus the global call audio (all apps except TalkQTE): the
    /// Core Audio tap on macOS, process loopback on Windows.
    pub fn system_audio() -> Self {
        Self {
            microphone: true,
            application: Some(SYSTEM_AUDIO.into()),
            selection: None,
            bundle_id: None,
        }
    }

    /// Whether this session uses the global system audio tap rather than a
    /// named application picker selection.
    pub fn is_system_audio(&self) -> bool {
        self.microphone && self.application.as_deref() == Some(SYSTEM_AUDIO)
    }

    /// Whether `application` is the one this session was started with: the
    /// same reviewed selection, and the same bundle identifier when both are
    /// known. A name alone never matches.
    pub fn declares(&self, application: &crate::application_audio::Application) -> bool {
        let Some(selection) = &self.selection else {
            return false;
        };
        let bundle = application.traits().map(|traits| traits.bundle_id.as_str());
        selection == application.selection_id()
            && match (self.bundle_id.as_deref(), bundle) {
                (Some(declared), Some(bundle)) => declared == bundle,
                (Some(_), None) => false,
                (None, _) => true,
            }
    }

    /// The microphone and an application, so lines carry source labels and
    /// the echo guard runs.
    pub fn both_sources(&self) -> bool {
        self.microphone && self.application.is_some()
    }

    /// The application source as the processing review names it: the
    /// platform's system audio, or the selected application.
    pub fn application_described(&self) -> Option<String> {
        self.application.as_deref().map(|app| {
            if app == SYSTEM_AUDIO {
                format!("{} system audio (all apps except TalkQTE)", platform_name())
            } else {
                format!("{app} (audio from all of its windows may be included)")
            }
        })
    }

    /// What this session hears, in the processing review's words, for the
    /// places that name it before or beside an approval: Start, Approved
    /// sources and the session's status line.
    pub fn heard(&self) -> String {
        match (self.microphone, self.application_described()) {
            (true, None) => "your microphone".into(),
            (true, Some(application)) => format!("your microphone and {application}"),
            (false, Some(application)) => application,
            (false, None) => "no audio".into(),
        }
    }
}

/// The platform whose system audio a session hears.
fn platform_name() -> &'static str {
    if cfg!(windows) {
        "Windows"
    } else {
        "macOS"
    }
}

impl Default for SessionSources {
    fn default() -> Self {
        Self::microphone()
    }
}

/// A fictional declaration for tests: the name and the selection id.
#[cfg(test)]
impl<'a> From<(&'a str, &'a str)> for Declared<'a> {
    fn from((name, selection): (&'a str, &'a str)) -> Self {
        Self {
            name,
            selection,
            bundle_id: None,
        }
    }
}

fn bounded_name(name: &str) -> String {
    let name: String = name
        .chars()
        .filter(|character| !character.is_control())
        .collect();
    let name = name.trim();
    if name.is_empty() {
        return "the selected application".into();
    }
    if name.chars().count() <= MAX_APPLICATION_CHARS {
        return name.into();
    }
    let mut short: String = name.chars().take(MAX_APPLICATION_CHARS - 1).collect();
    short.push('…');
    short
}

/// What the notebook shows about a live session's sources. Metadata only.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourcesStatus {
    #[serde(flatten)]
    pub sources: SessionSources,
    /// What the session hears, in the processing review's words: kept in
    /// step with `sources`.
    pub heard: String,
    /// The application source began feeding this session.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub application_attached: bool,
    /// Why the application source is not heard any more while the
    /// microphone continues: a fixed code. Only in a session with both.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub application_ended: Option<String>,
    /// Why this session's microphone is not heard while its call audio
    /// runs on: a fixed code. Set only when the microphone never captured
    /// and the call audio did start; the session's sources then name the
    /// call audio alone.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub microphone_unavailable: Option<String>,
    /// Microphone lines suppressed as a likely echo of the application's
    /// sound, counted.
    #[serde(skip_serializing_if = "is_zero")]
    pub echo_dropped: u32,
    /// Those lines, still shown in the transcript and kept in the meeting,
    /// marked, until the person removes one or keeps it as theirs. None of
    /// them is sent to a cue model.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub echoes: Vec<EchoLine>,
}

/// A microphone line suppressed as a likely echo.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EchoLine {
    #[serde(flatten)]
    pub line: super::Segment,
    /// The person said it is theirs: shown and kept as an ordinary line.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub kept: bool,
}

impl PartialEq for EchoLine {
    fn eq(&self, other: &Self) -> bool {
        self.kept == other.kept
            && self.line.id == other.line.id
            && self.line.at_ms == other.line.at_ms
            && self.line.text == other.line.text
    }
}
impl Eq for EchoLine {}
impl std::fmt::Debug for EchoLine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EchoLine")
            .field("id", &self.line.id)
            .field("kept", &self.kept)
            .finish_non_exhaustive()
    }
}

fn is_zero(value: &u32) -> bool {
    *value == 0
}

impl SourcesStatus {
    pub fn new(sources: SessionSources) -> Self {
        Self {
            heard: sources.heard(),
            sources,
            application_attached: false,
            application_ended: None,
            microphone_unavailable: None,
            echo_dropped: 0,
            echoes: Vec::new(),
        }
    }

    /// Only unconfirmed echoes may give way to a new review candidate.
    pub(super) fn suppressed(&mut self, line: super::Segment) {
        self.echo_dropped = self.echo_dropped.saturating_add(1);
        if self.echoes.len() >= MAX_ECHO_LINES {
            let Some(oldest) = self.echoes.iter().position(|echo| !echo.kept) else {
                // Every slot is an explicit choice. Keep the bound and
                // discard only the incoming unconfirmed candidate.
                return;
            };
            self.echoes.remove(oldest);
        }
        self.echoes.push(EchoLine { line, kept: false });
    }
}

/// Recent application lines, as words, for the echo guard.
#[derive(Default)]
pub(super) struct EchoGuard {
    recent: VecDeque<(u64, Vec<String>)>,
    /// Session times of microphone lines marked as echoes, newest last.
    marked: VecDeque<u64>,
    /// Measurement only: the guard as it was before the pooled comparison.
    #[cfg(test)]
    pub(super) one_line_only: bool,
}

impl EchoGuard {
    #[cfg(test)]
    pub(super) fn len(&self) -> usize {
        self.recent.len()
    }

    pub(super) fn clear(&mut self) {
        self.recent.clear();
        self.marked.clear();
    }

    /// Remember that the microphone line at `at_ms` was marked as an echo.
    pub(super) fn marked(&mut self, at_ms: u64) {
        self.marked.push_back(at_ms);
        while self.marked.len() > BLEED_MARKS_KEPT {
            self.marked.pop_front();
        }
    }

    /// The person kept the line at `at_ms` as theirs: it no longer counts
    /// towards arming.
    pub(super) fn unmarked(&mut self, at_ms: u64) {
        if let Some(index) = self.marked.iter().rposition(|at| *at == at_ms) {
            self.marked.remove(index);
        }
    }

    /// Whether enough echoes were marked near `at_ms` to show the call is
    /// reaching the microphone through speakers.
    fn bleeding(&self, at_ms: u64) -> bool {
        self.marked
            .iter()
            .filter(|at| at.abs_diff(at_ms) <= BLEED_ARM_WINDOW_MS)
            .count()
            >= BLEED_ARM_MARKS
    }

    /// Remember an accepted application line.
    pub(super) fn heard_application(&mut self, at_ms: u64, text: &str) {
        self.recent.push_back((at_ms, words(text)));
        while self.recent.len() > ECHO_RECENT_LINES {
            self.recent.pop_front();
        }
    }

    /// Whether a microphone line is a likely echo of one application line
    /// already heard:
    /// - >= 6 words: longest common word run >= 85% and length >= 70% within [`ECHO_WINDOW_MS`],
    /// - 1-2 words: exact normalized match within [`SHORT_ECHO_WINDOW_MS`],
    /// - short phrases (< 6 words): exact normalized match or character-bigram
    ///   similarity within [`SHORT_ECHO_WINDOW_MS`].
    /// - 4 to 80 words: also a contiguous copy of a stretch of the recent
    ///   application words run together ([`EchoGuard::pooled_echo`]).
    /// - 3 to 80 words, once echoes are evidently coming through speakers:
    ///   a looser copy overlapping what it copies ([`EchoGuard::bleed_echo`]).
    pub(super) fn is_echo(&self, at_ms: u64, text: &str) -> bool {
        let line = words(text);
        if line.is_empty() {
            return false;
        }
        self.recent
            .iter()
            .any(|(at, heard)| pair_matches(at_ms, &line, *at, heard))
            || self.pooled_echo(at_ms, &line)
            || self.bleed_echo(at_ms, &line)
    }

    /// Once armed ([`BLEED_ARM_MARKS`]), whether the microphone line is a
    /// copy that the speakers' path and a second recognition garbled more
    /// than [`EchoGuard::pooled_echo`] allows: at least
    /// [`BLEED_SHARE_PERCENT`] of its words appear in order among the
    /// application words pooled as there; those words lie close together;
    /// the first is timed within [`BLEED_TOLERANCE_MS`] of the line; the
    /// line starts no later than [`BLEED_OVERLAP_MS`] after the last; and no
    /// word left over is a number or a negation.
    fn bleed_echo(&self, at_ms: u64, mic: &[String]) -> bool {
        if mic.len() < BLEED_MIN_WORDS || mic.len() > POOL_MAX_WORDS || !self.bleeding(at_ms) {
            return false;
        }
        let pool: Vec<(&String, u64)> = self
            .recent
            .iter()
            .filter(|(at, _)| {
                *at + POOL_BEFORE_MS >= at_ms && *at <= at_ms.saturating_add(POOL_AFTER_MS)
            })
            .flat_map(|(at, heard)| {
                heard
                    .iter()
                    .enumerate()
                    .map(move |(index, word)| (word, at + index as u64 * WORD_MS))
            })
            .collect();
        let pairs = aligned(mic, &pool);
        let (Some(&(first_mic, first_pool)), Some(&(_, last_pool))) = (pairs.first(), pairs.last())
        else {
            return false;
        };
        if pairs.len() * 100 < mic.len() * BLEED_SHARE_PERCENT {
            return false;
        }
        // The copied words lie close together, not scattered over a turn.
        if (last_pool - first_pool + 1) * 2 > mic.len() * 3 + 4 {
            return false;
        }
        let said_at = at_ms + first_mic as u64 * WORD_MS;
        let drift = first_mic as u64 * POOL_DRIFT_PER_WORD_MS;
        if pool[first_pool].1.abs_diff(said_at) > BLEED_TOLERANCE_MS + drift
            || said_at > pool[last_pool].1 + BLEED_OVERLAP_MS
        {
            return false;
        }
        let mut copied = pairs.iter().map(|(index, _)| *index).peekable();
        !mic.iter().enumerate().any(|(index, word)| {
            if copied.peek() == Some(&index) {
                copied.next();
                return false;
            }
            meaning_word(word)
        })
    }

    /// Whether the microphone line is a contiguous copy of a stretch of
    /// what the application said around the same time, however the two
    /// streams cut that speech into lines.
    ///
    /// The application lines starting from [`POOL_BEFORE_MS`] before to
    /// [`POOL_AFTER_MS`] after the microphone line are run together. The
    /// stretch must start with the line's first word (or, in a line of eight
    /// words or more, its second, which counts as one difference); its
    /// estimated time must be close to the line's
    /// ([`POOL_SHORT_TOLERANCE_MS`] for a line under [`ECHO_MIN_WORDS`]
    /// words, [`ECHO_WINDOW_MS`] otherwise, widening by
    /// [`POOL_DRIFT_PER_WORD_MS`] per word into its line); and the word-level
    /// edit distance between the two must be at most one per
    /// [`POOL_WORDS_PER_EDIT`] words ([`POOL_LONG_WORDS_PER_EDIT`] from
    /// [`POOL_LONG_WORDS`] words). Words count as equal when equal or, at
    /// four letters or more, one letter apart (two at eight or more).
    fn pooled_echo(&self, at_ms: u64, mic: &[String]) -> bool {
        #[cfg(test)]
        if self.one_line_only {
            return false;
        }
        if mic.len() < POOL_MIN_WORDS || mic.len() > POOL_MAX_WORDS {
            return false;
        }
        // Each pooled word with its line's start and its place in that line.
        let pool: Vec<(&String, u64, usize)> = self
            .recent
            .iter()
            .filter(|(at, _)| {
                *at + POOL_BEFORE_MS >= at_ms && *at <= at_ms.saturating_add(POOL_AFTER_MS)
            })
            .flat_map(|(at, heard)| {
                heard
                    .iter()
                    .enumerate()
                    .map(move |(index, word)| (word, *at, index))
            })
            .collect();
        let allowed = if mic.len() >= POOL_LONG_WORDS {
            mic.len() / POOL_LONG_WORDS_PER_EDIT
        } else {
            mic.len() / POOL_WORDS_PER_EDIT
        };
        let tolerance = if mic.len() < ECHO_MIN_WORDS {
            POOL_SHORT_TOLERANCE_MS
        } else {
            ECHO_WINDOW_MS
        };
        let words: Vec<&String> = pool.iter().map(|(word, _, _)| *word).collect();
        for (start, (word, line_at, index)) in pool.iter().enumerate() {
            for anchor in 0..=allowed.min(1) {
                if !same_word(&mic[anchor], word) {
                    continue;
                }
                let heard_at = line_at + *index as u64 * WORD_MS;
                let said_at = at_ms + anchor as u64 * WORD_MS;
                let off = heard_at.abs_diff(said_at);
                let drift = *index as u64 * POOL_DRIFT_PER_WORD_MS;
                let exact_long = anchor == 0
                    && mic.len() >= POOL_EXACT_MIN_WORDS
                    && said_at < heard_at
                    && off <= POOL_EXACT_TOLERANCE_MS + drift
                    && words.len() - start >= mic.len()
                    && word_distance(mic, &words[start..start + mic.len()]) == 0;
                if exact_long {
                    return true;
                }
                if off > tolerance + drift {
                    continue;
                }
                if anchor == 0
                    && allowed == 0
                    && mic.len() >= POOL_SUBSTITUTION_MIN_WORDS
                    && words.len() - start >= mic.len()
                    && one_safe_substitution(mic, &words[start..start + mic.len()])
                {
                    return true;
                }
                let rest = &mic[anchor..];
                let shortest = rest.len().saturating_sub(allowed).max(1);
                let longest = (rest.len() + allowed).min(words.len() - start);
                for length in shortest..=longest {
                    if anchor + word_distance(rest, &words[start..start + length]) <= allowed {
                        return true;
                    }
                }
            }
        }
        false
    }

    /// Whether a microphone line and an application line pair are a likely
    /// echo regardless of which stream arrived first.
    pub(super) fn is_pair_echo(
        mic_at_ms: u64,
        mic_text: &str,
        app_at_ms: u64,
        app_text: &str,
    ) -> bool {
        let mic = words(mic_text);
        let app = words(app_text);
        if mic.is_empty() || app.is_empty() {
            return false;
        }
        pair_matches(mic_at_ms, &mic, app_at_ms, &app)
    }
}

fn pair_matches(mic_at_ms: u64, mic: &[String], app_at_ms: u64, app: &[String]) -> bool {
    let diff = mic_at_ms.abs_diff(app_at_ms);
    if diff > ECHO_WINDOW_MS {
        return false;
    }
    if mic.len() >= ECHO_MIN_WORDS && copies(mic, app) {
        return true;
    }
    if diff <= SHORT_ECHO_WINDOW_MS && mic.len() < ECHO_MIN_WORDS && app.len() < ECHO_MIN_WORDS {
        return short_phrase_echo(mic, app);
    }
    false
}

/// Short-phrase echo detection within +/-1.5 s:
/// (a) 1-2 word (and short-phrase) exact normalized matches ("No." vs "No.",
///     "So" vs "So."), and
/// (b) character-bigram Dice similarity for slight ASR-corrupted speaker bleed
///     ("goo goo noise." vs "Google noise.").
fn short_phrase_echo(a: &[String], b: &[String]) -> bool {
    if a == b {
        return true;
    }
    if a.len() <= 2 && b.len() <= 2 && a.join(" ") == b.join(" ") {
        return true;
    }
    let a_norm = a.join(" ");
    let b_norm = b.join(" ");
    let a_chars: Vec<char> = a_norm.chars().collect();
    let b_chars: Vec<char> = b_norm.chars().collect();
    let (short_len, long_len) = if a_chars.len() <= b_chars.len() {
        (a_chars.len(), b_chars.len())
    } else {
        (b_chars.len(), a_chars.len())
    };
    if short_len < SHORT_ECHO_MIN_CHARS || short_len * 100 < long_len * SHORT_ECHO_LENGTH_PERCENT {
        return false;
    }
    bigram_dice_percent(&a_chars, &b_chars) >= SHORT_ECHO_BIGRAM_PERCENT
        && char_similarity_percent(&a_chars, &b_chars) >= SHORT_ECHO_CHAR_SIMILARITY_PERCENT
}

fn char_similarity_percent(a: &[char], b: &[char]) -> usize {
    let max_len = a.len().max(b.len());
    if max_len == 0 {
        return 100;
    }
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut curr = vec![0usize; b.len() + 1];
    for (i, ca) in a.iter().enumerate() {
        curr[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let cost = usize::from(ca != cb);
            curr[j + 1] = (prev[j + 1] + 1).min(curr[j] + 1).min(prev[j] + cost);
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    let dist = prev[b.len()];
    ((max_len.saturating_sub(dist)) * 100) / max_len
}

fn bigram_dice_percent(a: &[char], b: &[char]) -> usize {
    if a.len() < 2 || b.len() < 2 {
        return 0;
    }
    let total = (a.len() - 1) + (b.len() - 1);
    let mut b_bigrams: Vec<[char; 2]> = b.windows(2).map(|w| [w[0], w[1]]).collect();
    let mut matches = 0usize;
    for pair in a.windows(2) {
        let key = [pair[0], pair[1]];
        if let Some(pos) = b_bigrams.iter().position(|candidate| *candidate == key) {
            matches += 1;
            b_bigrams.swap_remove(pos);
        }
    }
    (matches * 2 * 100) / total
}

/// The longest common subsequence of `mic` and the pooled words, with
/// [`same_word`] for equality, as (microphone index, pool index) pairs in
/// order. Lines are at most 80 words and the pool 16 lines, so this is a
/// small table.
fn aligned(mic: &[String], pool: &[(&String, u64)]) -> Vec<(usize, usize)> {
    let width = pool.len() + 1;
    let mut table = vec![0_u16; (mic.len() + 1) * width];
    for (i, word) in mic.iter().enumerate() {
        for (j, (other, _)) in pool.iter().enumerate() {
            table[(i + 1) * width + j + 1] = if same_word(word, other) {
                table[i * width + j] + 1
            } else {
                table[i * width + j + 1].max(table[(i + 1) * width + j])
            };
        }
    }
    let (mut i, mut j) = (mic.len(), pool.len());
    let mut pairs = Vec::new();
    while i > 0 && j > 0 {
        if same_word(&mic[i - 1], pool[j - 1].0)
            && table[i * width + j] == table[(i - 1) * width + j - 1] + 1
        {
            pairs.push((i - 1, j - 1));
            i -= 1;
            j -= 1;
        } else if table[(i - 1) * width + j] >= table[i * width + j - 1] {
            i -= 1;
        } else {
            j -= 1;
        }
    }
    pairs.reverse();
    pairs
}

/// `a` and `b` are the same words in the same order, give or take a few.
fn copies(a: &[String], b: &[String]) -> bool {
    let (short, long) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    if short.is_empty() || short.len() * 100 < long.len() * ECHO_LENGTH_PERCENT {
        return false;
    }
    common_run(a, b) * 100 >= long.len() * ECHO_SHARE_PERCENT
}

/// The length of the longest common subsequence of two word lists. Lines are
/// at most 1,000 characters, so this is a small table.
fn common_run(a: &[String], b: &[String]) -> usize {
    let mut previous = vec![0_usize; b.len() + 1];
    let mut current = vec![0_usize; b.len() + 1];
    for word in a {
        for (index, other) in b.iter().enumerate() {
            current[index + 1] = if word == other {
                previous[index] + 1
            } else {
                current[index].max(previous[index + 1])
            };
        }
        std::mem::swap(&mut previous, &mut current);
    }
    previous[b.len()]
}

/// Two words the two streams may have recognized slightly differently are
/// the same word: equal, or at least four letters long and one letter apart
/// (two for words of eight letters or more).
fn same_word(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let shorter = a.len().min(b.len());
    if shorter < 4 {
        return false;
    }
    let allowed = if shorter >= 8 { 2 } else { 1 };
    if a.len().abs_diff(b.len()) > allowed {
        return false;
    }
    let mut previous: Vec<usize> = (0..=b.len()).collect();
    let mut current = vec![0_usize; b.len() + 1];
    for (i, ca) in a.iter().enumerate() {
        current[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let cost = usize::from(ca != cb);
            current[j + 1] = (previous[j + 1] + 1)
                .min(current[j] + 1)
                .min(previous[j] + cost);
        }
        std::mem::swap(&mut previous, &mut current);
    }
    previous[b.len()] <= allowed
}

/// `a` and `b`, of equal length, differ in exactly one place, not the first,
/// and neither word there is a number or a negation, which a reply changes
/// on purpose.
fn one_safe_substitution(a: &[String], b: &[&String]) -> bool {
    let mut differing = a
        .iter()
        .zip(b)
        .enumerate()
        .filter(|(_, (x, y))| !same_word(x, y));
    match (differing.next(), differing.next()) {
        (Some((at, (x, y))), None) => at > 0 && !meaning_word(x) && !meaning_word(y),
        _ => false,
    }
}

/// A number or a negation: words a reply changes to say something else.
fn meaning_word(word: &str) -> bool {
    const WORDS: &[&str] = &[
        "no", "not", "never", "none", "nothing", "nobody", "neither", "nor", "without", "cannot",
        "yes", "zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine",
        "ten", "eleven", "twelve", "twenty", "thirty", "forty", "fifty", "sixty", "seventy",
        "eighty", "ninety", "hundred", "thousand", "million", "billion", "half", "first", "second",
        "third", "dozen",
    ];
    word.chars().any(|c| c.is_ascii_digit()) || word.ends_with("n't") || WORDS.contains(&word)
}

/// The word-level edit distance between `a` and `b`, with [`same_word`]
/// for equality.
fn word_distance(a: &[String], b: &[&String]) -> usize {
    let mut previous: Vec<usize> = (0..=b.len()).collect();
    let mut current = vec![0_usize; b.len() + 1];
    for (i, word) in a.iter().enumerate() {
        current[0] = i + 1;
        for (j, other) in b.iter().enumerate() {
            let cost = usize::from(!same_word(word, other));
            current[j + 1] = (previous[j + 1] + 1)
                .min(current[j] + 1)
                .min(previous[j] + cost);
        }
        std::mem::swap(&mut previous, &mut current);
    }
    previous[b.len()]
}

/// Lowercase words, letters and digits only, so punctuation and case that
/// the two streams recognise differently do not matter.
fn words(text: &str) -> Vec<String> {
    text.split(|character: char| !character.is_alphanumeric() && character != '\'')
        .map(|word| word.trim_matches('\'').to_lowercase())
        .filter(|word| !word.is_empty())
        .collect()
}

/// The label for a line from `origin`, or `None` to keep the given one.
#[cfg(test)]
pub(super) fn label(sources: Option<&SessionSources>, origin: LineOrigin) -> Option<&'static str> {
    sources.filter(|sources| sources.both_sources())?;
    Some(match origin {
        LineOrigin::Microphone => YOU,
        LineOrigin::Application => THEM,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn greenhouse_line(at_ms: u64) -> crate::engine::Segment {
        crate::engine::Segment {
            id: format!("row-{at_ms}"),
            at_ms,
            end_ms: None,
            speaker: crate::engine::YOU.into(),
            speaker_id: None,
            text: format!("Water row {at_ms}."),
        }
    }

    #[test]
    fn restored_echo_survives_overflow_once_in_live_and_saved_time_order() {
        let mut engine = crate::engine::Engine::live();
        engine.start().unwrap();
        engine.set_sources(SessionSources::both(("Fictional Call", "fictional-call")));
        engine.state.transcript = vec![greenhouse_line(1), greenhouse_line(3)];
        let sources = engine.state.sources.as_mut().unwrap();
        sources.suppressed(greenhouse_line(2));
        for i in 1..MAX_ECHO_LINES {
            sources.suppressed(greenhouse_line(3 + i as u64));
        }
        // Claim the oldest line just as the review buffer fills.
        engine.resolve_echo("row-2", true).unwrap();
        let sources = engine.state.sources.as_mut().unwrap();
        for i in MAX_ECHO_LINES..=2 * MAX_ECHO_LINES {
            sources.suppressed(greenhouse_line(3 + i as u64));
        }
        let restored: Vec<_> = sources
            .echoes
            .iter()
            .filter(|e| e.kept)
            .map(|e| e.line.at_ms)
            .collect();
        assert_eq!(restored, [2]);
        assert_eq!(sources.echoes.len(), MAX_ECHO_LINES);
        let limit = MAX_ECHO_LINES as u64;
        let order: Vec<_> = sources.echoes.iter().map(|e| e.line.at_ms).collect();
        let expected: Vec<_> = std::iter::once(2)
            .chain(limit + 5..=2 * limit + 3)
            .collect();
        assert_eq!(order, expected);
        engine.state.elapsed_ms = 10_000;
        engine.end();
        let saved = engine.keepable_meeting(false).unwrap();
        let ordinary: Vec<_> = saved
            .transcript
            .iter()
            .filter(|l| !l.echo)
            .map(|l| l.at_ms)
            .collect();
        assert_eq!(ordinary, [1, 2, 3]);
        assert_eq!(
            saved
                .transcript
                .iter()
                .filter(|l| l.text == "Water row 2.")
                .count(),
            1
        );
    }

    #[test]
    fn full_buffer_of_restored_echoes_never_displaces_an_explicit_choice() {
        let mut sources =
            SourcesStatus::new(SessionSources::both(("Fictional Call", "fictional-call")));
        for i in 0..MAX_ECHO_LINES {
            sources.suppressed(greenhouse_line(i as u64));
            sources.echoes.last_mut().unwrap().kept = true;
        }
        sources.suppressed(greenhouse_line(MAX_ECHO_LINES as u64));
        assert_eq!(sources.echoes.len(), MAX_ECHO_LINES);
        assert!(sources.echoes.iter().all(|e| e.kept));
    }

    #[test]
    fn a_close_copy_of_one_nearby_application_line_is_a_likely_echo() {
        let mut guard = EchoGuard::default();
        guard.heard_application(
            10_000,
            "Can you send the revised fictional budget by Friday?",
        );
        // The speakers' copy, recognised with different case and punctuation.
        assert!(guard.is_echo(
            10_400,
            "can you send the revised fictional budget by friday"
        ));
        // One word recognised differently is still a copy.
        assert!(guard.is_echo(
            10_400,
            "Can you send the revised fictional budget on Friday?"
        ));
        // The same words, too far apart in time.
        assert!(!guard.is_echo(
            14_500,
            "can you send the revised fictional budget by friday"
        ));
    }

    #[test]
    fn replies_that_repeat_part_of_what_was_said_are_never_echoes() {
        let mut guard = EchoGuard::default();
        guard.heard_application(1_000, "I don't know, yes I agree, the budget is 4,500.");
        guard.heard_application(
            1_200,
            "The budget is 4,500 for the fictional harbour project.",
        );
        for reply in [
            "I don't know",
            "yes I agree",
            "Yes, the budget is 4,500.",
            // Confirming the figure in full is still the person speaking.
            "So the budget is 4,500 for the harbour.",
            // The same words in another order.
            "For the fictional harbour project the budget is 4,500.",
            // Half of one line plus half of another is never pooled.
            "I don't know, the budget is 4,500 for the harbour project.",
        ] {
            assert!(!guard.is_echo(1_500, reply), "{reply}");
        }
    }

    #[test]
    fn copies_cut_at_other_places_than_the_application_lines_are_likely_echoes() {
        // The application stream cut one remote sentence in three; the
        // microphone heard it through the speakers and cut it in two other
        // places, a little later and with one letter misheard.
        let mut guard = EchoGuard::default();
        guard.heard_application(20_000, "The fictional depot inventory");
        guard.heard_application(21_400, "is due at the end");
        guard.heard_application(23_150, "of the month again.");
        assert!(guard.is_echo(20_120, "the fictional depot inventory is"));
        assert!(guard.is_echo(21_170, "inventory is due at"));
        assert!(guard.is_echo(22_570, "the end of the month"));
        assert!(guard.is_echo(21_170, "inventori is due at"), "one letter");
        // Copies of the same words long before or after are not.
        assert!(!guard.is_echo(29_000, "the end of the month"));
        assert!(!guard.is_echo(5_000, "the fictional depot inventory"));
        // Three words are left to the one-line rules, whatever they copy.
        assert!(!guard.is_echo(21_400, "is due at"));
    }

    #[test]
    fn a_copy_cut_to_start_well_before_the_application_line_holding_its_end_is_found() {
        // The microphone cut one line across two application lines; the
        // second starts 5.4 s after the microphone line.
        let mut guard = EchoGuard::default();
        guard.heard_application(
            25_000,
            "The fictional scanners came late from the supplier again this month",
        );
        guard.heard_application(32_500, "so the night shift starts on aisle four tomorrow");
        assert!(guard.is_echo(
            27_100,
            "supplier again this month so the night shift starts on"
        ));
        // Ten words or more may differ by one in five: a copy recognized
        // less well through the speakers is still found.
        assert!(guard.is_echo(
            27_100,
            "supplier again this month so a night shift starts in"
        ));
    }

    #[test]
    fn a_short_copy_with_one_word_misheard_is_found_but_a_changed_number_or_negation_is_not() {
        let mut guard = EchoGuard::default();
        guard.heard_application(70_000, "Then the cold room count takes three hours.");
        // One word heard differently through the speakers.
        assert!(guard.is_echo(70_200, "then the old room count takes"));
        assert!(guard.is_echo(70_350, "the old room count takes"));
        // The listener repeating what was said, changing what it means.
        guard.heard_application(50_000, "The fictional budget is 4,500 for spring.");
        assert!(!guard.is_echo(50_500, "The fictional budget is 4,800"));
        guard.heard_application(60_000, "We can ship the fictional release on Friday.");
        assert!(!guard.is_echo(60_400, "We can't ship the fictional release"));
        assert!(!guard.is_echo(60_400, "We never ship the fictional release"));
        // A different first word is not a copy at this length.
        assert!(!guard.is_echo(60_400, "They can ship the fictional release"));
    }

    #[test]
    fn an_exact_long_copy_is_found_further_from_its_estimated_time() {
        let mut guard = EchoGuard::default();
        guard.heard_application(
            80_000,
            "the fictional freezer log needs a second signature before it goes out",
        );
        // Timed 6 s before the words it copies: the microphone cut its line
        // to start early. Not a repeat, which can only come after.
        let copy = "the fictional freezer log needs a second signature";
        assert!(guard.is_echo(74_000, copy));
        assert!(!guard.is_echo(71_000, copy), "9 s before is too far");
        // The same words 6 s after are how a repeat would be timed: kept.
        assert!(!guard.is_echo(86_000, copy));
    }

    /// Three echoes marked within five minutes: the call is playing through
    /// speakers into the microphone.
    fn armed(guard: &mut EchoGuard) {
        for at in [10_000, 20_000, 30_000] {
            guard.marked(at);
        }
    }

    #[test]
    fn once_echoes_keep_coming_through_speakers_a_garbled_copy_is_found_too() {
        let mut guard = EchoGuard::default();
        guard.heard_application(
            40_000,
            "The fictional harbour crane needs a new safety inspection before the spring season",
        );
        // The speakers' copy lost "a" and "the": too loose for the strict
        // rules, which stay the only ones with headphones.
        // Split over two application lines, one word lost and one misheard.
        guard.heard_application(60_000, "so we can move the fictional");
        guard.heard_application(61_900, "depot rota to thursday afternoon instead");
        let copies = [
            (
                41_000,
                "harbour crane needs new safety inspection before spring",
            ),
            (
                61_100,
                "move fictional deep rota to thursday afternoon instead",
            ),
        ];
        for (at, copy) in copies {
            assert!(!guard.is_echo(at, copy), "{copy}");
        }
        armed(&mut guard);
        for (at, copy) in copies {
            assert!(guard.is_echo(at, copy), "{copy}");
        }
    }

    #[test]
    fn while_armed_replies_stay_theirs() {
        let mut guard = EchoGuard::default();
        armed(&mut guard);
        guard.heard_application(
            80_000,
            "The fictional crane order is 12 units for the north quay",
        );
        // A changed number is the person's correction.
        assert!(!guard.is_echo(80_300, "the crane order is 14 units for the quay"));
        // A changed negation too.
        guard.heard_application(
            90_000,
            "the fictional quay can open for the ferry this weekend",
        );
        assert!(!guard.is_echo(90_400, "the quay can't open for the ferry this weekend"));
        // Repeating words after hearing them is a reply, not a copy that
        // overlaps them.
        guard.heard_application(100_000, "fictional quay drawings");
        assert!(!guard.is_echo(101_600, "fictional quay drawings"));
        // Words scattered over a turn are not a copy.
        guard.heard_application(
            110_000,
            "the fictional rota is fine and the depot team said the cover plan works",
        );
        assert!(!guard.is_echo(110_500, "the rota team plan"));
    }

    #[test]
    fn arming_lapses_after_five_minutes_and_when_a_marked_line_is_kept() {
        let mut guard = EchoGuard::default();
        armed(&mut guard);
        let copy = "harbour crane needs new safety inspection before spring";
        let original =
            "The fictional harbour crane needs a new safety inspection before the spring season";
        guard.heard_application(400_000, original);
        assert!(!guard.is_echo(401_000, copy), "marks over five minutes old");
        guard.clear();
        armed(&mut guard);
        guard.heard_application(40_000, original);
        assert!(guard.is_echo(41_000, copy));
        guard.unmarked(20_000);
        assert!(
            !guard.is_echo(41_000, copy),
            "the person kept one as theirs"
        );
    }

    #[test]
    fn what_the_listener_says_over_the_call_stays_theirs() {
        let mut guard = EchoGuard::default();
        guard.heard_application(40_000, "So the night shift starts on aisle four");
        guard.heard_application(42_800, "and the day shift takes the rest.");
        for own in [
            // Different words at the same time.
            "Can the harbour team cover Friday?",
            // A short reply about what was said.
            "Right, aisle four then.",
            // The phrase with one word changed.
            "the night shift starts on aisle five",
            // Three words, left to the one-line rules.
            "the day shift",
        ] {
            assert!(!guard.is_echo(41_500, own), "{own}");
        }
    }

    #[test]
    fn only_recent_application_lines_are_kept_for_comparison() {
        let mut guard = EchoGuard::default();
        guard.heard_application(0, "the fictional harbour project starts in May next year");
        for at in 1..=ECHO_RECENT_LINES as u64 {
            guard.heard_application(at, "unrelated words here");
        }
        assert!(!guard.is_echo(0, "the fictional harbour project starts in May next year"));
    }

    #[test]
    fn short_exact_duplicates_within_1500ms_are_flagged_as_likely_echoes() {
        let mut guard = EchoGuard::default();
        guard.heard_application(462_000, "No.");
        guard.heard_application(464_000, "So");
        guard.heard_application(470_000, "Thank you.");
        // Exact normalized 1-2 word matches within +/-1.5s are flagged.
        assert!(guard.is_echo(462_000, "No."));
        assert!(guard.is_echo(462_400, "no"));
        assert!(guard.is_echo(464_000, "So."));
        assert!(guard.is_echo(471_200, "thank you"));
        // Outside +/-1.5s, short replies are not flagged.
        assert!(!guard.is_echo(463_600, "No."));
        assert!(!guard.is_echo(472_000, "Thank you."));
        // Different short words are never flagged.
        assert!(!guard.is_echo(462_000, "Yes."));
        assert!(!guard.is_echo(464_000, "Wait."));
    }

    #[test]
    fn short_asr_corrupted_bleed_within_1500ms_is_flagged_via_bigram_similarity() {
        let mut guard = EchoGuard::default();
        guard.heard_application(460_000, "Google noise.");
        assert!(guard.is_echo(460_000, "goo goo noise."));
        assert!(guard.is_echo(461_000, "Goo goo noise"));
        // Outside +/-1.5s it is not flagged.
        assert!(!guard.is_echo(462_000, "goo goo noise."));
        // Distinct short phrases at the same timestamp are not flagged.
        guard.heard_application(480_000, "I don't know.");
        assert!(!guard.is_echo(480_000, "I don't think."));
        guard.heard_application(490_000, "Yes, I agree.");
        assert!(!guard.is_echo(490_000, "No, I disagree."));
    }

    #[test]
    fn labels_name_the_source_only_when_a_session_has_both() {
        let both = SessionSources::both(("Fictional Call", "fictional-call"));
        assert_eq!(label(Some(&both), LineOrigin::Microphone), Some(YOU));
        assert_eq!(label(Some(&both), LineOrigin::Application), Some(THEM));
        let microphone = SessionSources::microphone();
        assert_eq!(label(Some(&microphone), LineOrigin::Microphone), None);
        let application = SessionSources::application(("Fictional Call", "fictional-call"));
        assert_eq!(label(Some(&application), LineOrigin::Application), None);
        assert_eq!(label(None, LineOrigin::Application), None);
    }

    #[test]
    fn an_application_stream_failing_beside_the_microphone_leaves_the_session_transcribing() {
        let mut engine = crate::engine::Engine::live();
        engine.start().unwrap();
        engine.set_sources(SessionSources::both(("Fictional Call", "fictional-call")));
        let session = engine.session();
        engine.source_transcription_stopped(session, LineOrigin::Application, "network");
        let status = engine.state.sources.clone().unwrap();
        assert_eq!(status.application_ended.as_deref(), Some("network"));
        assert!(engine
            .state
            .transcription
            .as_ref()
            .is_none_or(|transcription| transcription.stopped.is_none()));
        // A later failure keeps the first reason.
        engine.application_ended(session, "ended");
        assert_eq!(
            engine.state.sources.unwrap().application_ended.as_deref(),
            Some("network")
        );
        // Alone, the application's failure is the session's.
        let mut alone = crate::engine::Engine::live();
        alone.start().unwrap();
        alone.set_sources(SessionSources::application((
            "Fictional Call",
            "fictional-call",
        )));
        let session = alone.session();
        alone.application_ended(session, "ended");
        assert_eq!(alone.state.sources.unwrap().application_ended, None);
    }

    #[test]
    fn only_the_reviewed_selection_with_its_bundle_identifier_is_declared() {
        use crate::application_audio::{listing::Traits, Application};
        let traits = |bundle: &str| Traits {
            bundle_id: bundle.into(),
            regular: true,
            on_screen: true,
        };
        let reviewed = Application::new("s1".into(), "Fictional Call".into())
            .unwrap()
            .with_traits(traits("com.example.fictional-call"));
        let sources = SessionSources::both(&reviewed);
        assert!(sources.declares(&reviewed));
        // The same name or the same listing id is not enough.
        let renamed = Application::new("s2".into(), "Fictional Call".into())
            .unwrap()
            .with_traits(traits("com.example.fictional-call"));
        assert!(!sources.declares(&renamed));
        let other_bundle = Application::new("s1".into(), "Fictional Call".into())
            .unwrap()
            .with_traits(traits("com.example.other"));
        assert!(!sources.declares(&other_bundle));
        let no_bundle = Application::new("s1".into(), "Fictional Call".into()).unwrap();
        assert!(!sources.declares(&no_bundle));
        // A session for the microphone alone declares nothing.
        assert!(!SessionSources::microphone().declares(&reviewed));
    }

    #[test]
    fn an_application_name_is_bounded_and_never_empty() {
        let long = "A".repeat(200);
        let name = SessionSources::both((long.as_str(), "fictional-long"))
            .application
            .unwrap();
        assert_eq!(name.chars().count(), MAX_APPLICATION_CHARS);
        assert!(name.ends_with('…'));
        assert_eq!(
            SessionSources::application((" \u{7} ", "fictional-blank"))
                .application
                .as_deref(),
            Some("the selected application")
        );
    }

    #[test]
    fn short_backchannels_outside_window_or_against_long_lines_are_preserved() {
        let mut guard = EchoGuard::default();
        for (at, word) in [(10_000, "Yeah."), (20_000, "Right."), (30_000, "Okay.")] {
            guard.heard_application(at, word);
            let lower = word.trim_end_matches('.').to_lowercase();
            // Exact SHORT_ECHO_WINDOW_MS (+/- 1,500 ms) is flagged as echo.
            assert!(guard.is_echo(at - SHORT_ECHO_WINDOW_MS, &lower), "{word}");
            assert!(guard.is_echo(at + SHORT_ECHO_WINDOW_MS, &lower), "{word}");
            // 1 ms outside SHORT_ECHO_WINDOW_MS preserves genuine short user turns.
            assert!(
                !guard.is_echo(at - SHORT_ECHO_WINDOW_MS - 1, &lower),
                "{word} before window"
            );
            assert!(
                !guard.is_echo(at + SHORT_ECHO_WINDOW_MS + 1, &lower),
                "{word} after window"
            );
        }

        // Distinct short backchannels at the exact same timestamp are preserved.
        assert!(!guard.is_echo(10_000, "Right."));
        assert!(!guard.is_echo(10_000, "Okay."));
        assert!(!guard.is_echo(20_000, "Yeah."));

        // Short backchannels against a longer remote turn are never wiped, even
        // at diff == 0 and even while speaker-bleed mode is armed.
        armed(&mut guard);
        guard.heard_application(
            40_000,
            "Yeah, we should move the fictional harbour review to Thursday, right?",
        );
        for backchannel in ["yeah", "Yeah.", "right", "Right.", "okay", "Okay."] {
            assert!(!guard.is_echo(40_000, backchannel), "{backchannel}");
        }
    }

    #[test]
    fn timing_boundaries_empty_text_and_pair_echo_symmetry() {
        let mut guard = EchoGuard::default();
        // 6-word line (< POOL_EXACT_MIN_WORDS): uses ECHO_WINDOW_MS (+/- 4,000 ms) symmetrically.
        let line = "Please send the fictional harbour schedule.";
        guard.heard_application(50_000, line);

        // Exact ECHO_WINDOW_MS (+/- 4,000 ms) matches; +/- 4,001 ms does not.
        assert!(guard.is_echo(50_000 - ECHO_WINDOW_MS, line));
        assert!(guard.is_echo(50_000 + ECHO_WINDOW_MS, line));
        assert!(!guard.is_echo(50_000 - ECHO_WINDOW_MS - 1, line));
        assert!(!guard.is_echo(50_000 + ECHO_WINDOW_MS + 1, line));

        // Pair-echo helper is symmetric in stream order and rejects empty/punctuation input.
        assert!(EchoGuard::is_pair_echo(
            50_000,
            line,
            50_000 + ECHO_WINDOW_MS,
            line
        ));
        assert!(EchoGuard::is_pair_echo(
            50_000 + ECHO_WINDOW_MS,
            line,
            50_000,
            line
        ));
        assert!(!EchoGuard::is_pair_echo(
            50_000,
            line,
            50_000 + ECHO_WINDOW_MS + 1,
            line
        ));
        for blank in ["", "   ", "...", "?!?"] {
            assert!(!guard.is_echo(50_000, blank));
            assert!(!EchoGuard::is_pair_echo(50_000, blank, 50_000, line));
            assert!(!EchoGuard::is_pair_echo(50_000, line, 50_000, blank));
        }

        // BLEED_ARM_WINDOW_MS exact boundary: 300,000 ms still armed, 300,001 ms lapses.
        let mut bleed = EchoGuard::default();
        for at in [10_000, 10_000, 10_000] {
            bleed.marked(at);
        }
        assert!(bleed.bleeding(10_000 + BLEED_ARM_WINDOW_MS));
        assert!(!bleed.bleeding(10_000 + BLEED_ARM_WINDOW_MS + 1));
    }
}
