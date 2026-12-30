//! Kept meetings: the meetings a person chose to keep in TalkQTE after they
//! ended, so they can find, read, export or delete them later.
//!
//! Nothing is kept unless the person keeps that meeting. A kept meeting
//! holds its title, date, duration, the sources used, the transcript (with
//! You/Them or diarized remote speaker labels, any per-meeting speaker renames,
//! and echo marks where the session had both sources), the person's notes, the
//! cues shown and, if the person kept them, the meeting notes. With screen
//! reading on it holds the text read from the meeting's window (`screens`),
//! never a picture. It never holds audio, a provider
//! key, the person's name setting, focus lines, imported notes, note reminders,
//! or the Still open list; the application's name is held only when the person
//! chose to include it.
//!
//! On disk, under the app's Application Support directory:
//!
//! ```text
//! meetings/                 owner-only (0700)
//!   index.json              the list: id, title, date, duration, sources
//!   <id>/meeting.json       one kept meeting
//!   <id>/audio-missing.json where recorded audio could not be saved, if any
//! ```
//!
//! Every file is owner-only (0600) and replaced atomically (a temporary file
//! in the same directory, flushed, then renamed). Each file carries a format
//! version. A file from a newer version is never overwritten: the history is
//! then read-only and says so; only Delete all meetings removes it. Every
//! file is size-bounded and checked field by field on read; a meeting that
//! fails is not shown and is counted as unreadable. The files are not
//! encrypted beyond what the Mac's own disk encryption provides.
//!
//! A lab or development run with lab settings neither reads nor writes kept
//! meetings: a person's meetings must never enter a lab's evidence, and a lab
//! must never add to a person's history.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashMap},
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex,
    },
};

/// The folder under Application Support.
pub const DIR: &str = "meetings";
const INDEX: &str = "index.json";
const MEETING: &str = "meeting.json";
/// The files' format. A file without it is not read; one with a higher
/// version is left exactly as it is.
pub const VERSION: u64 = 1;

/// The most meetings kept at once. Keeping another past this asks the
/// person to delete one first; nothing is dropped on its own.
pub const MAX_MEETINGS: usize = 1_000;
/// Maximum number of kept meetings auto-selected as prior context per session.
pub const MAX_AUTO_PRIOR_CONTEXT: usize = 3;
const MAX_AUTO_CANDIDATE_SCANS: usize = 200;
const AUTO_TERM_MIN_CHARS: usize = 3;
const AUTO_CONTEXT_STOP_WORDS: &[&str] = &[
    "about",
    "after",
    "again",
    "agenda",
    "ahead",
    "all",
    "and",
    "any",
    "are",
    "but",
    "call",
    "can",
    "catch",
    "check",
    "could",
    "daily",
    "discussion",
    "every",
    "first",
    "for",
    "from",
    "going",
    "has",
    "have",
    "into",
    "live",
    "meeting",
    "minutes",
    "month",
    "monthly",
    "not",
    "notes",
    "other",
    "our",
    "people",
    "planning",
    "quick",
    "really",
    "review",
    "session",
    "should",
    "standup",
    "still",
    "sync",
    "talkqte",
    "team",
    "that",
    "the",
    "their",
    "there",
    "these",
    "thing",
    "things",
    "think",
    "this",
    "those",
    "today",
    "tomorrow",
    "update",
    "was",
    "weekly",
    "were",
    "where",
    "which",
    "while",
    "will",
    "with",
    "would",
    "yesterday",
    "your",
];
/// The list, on read and on write (`render_index`). Every limit on what it
/// holds at once comes to about 45 MiB, nearly all of it recording IDs.
const MAX_INDEX_BYTES: u64 = 64 * 1024 * 1024;
const MAX_MEETING_BYTES: u64 = 16 * 1024 * 1024;
pub const MAX_TITLE_CHARS: usize = 200;
pub const MAX_FOLDER_CHARS: usize = 80;
pub const MAX_FOLDERS: usize = 200;
const MAX_LINES: usize = 50_000;
const MAX_GAPS: usize = 100;
const MAX_GAP_REASON_CHARS: usize = 300;
/// The unsaved transcript of the session in progress, for recovery after a
/// crash. One file, replaced as the session goes on.
const RECOVERY: &str = "recovery.json";
/// Live sessions' local audio recordings, until kept or discarded.
const RECORDINGS: &str = ".recording";
/// A kept meeting's local audio recording, one folder per part.
const AUDIO: &str = "audio";
const MAX_AUDIO_PARTS: usize = 100;
/// A recovery file this large is not read.
const MAX_RECOVERY_BYTES: u64 = MAX_MEETING_BYTES;
const MAX_LINE_CHARS: usize = 8_000;
/// The notebook's own limit on the person's notes.
pub const MAX_NOTES_CHARS: usize = 20_000;
const MAX_CUES: usize = 1_000;
const MAX_CUE_FIELD_CHARS: usize = 2_000;
const MAX_APPLICATION_CHARS: usize = 60;
const MAX_PROVIDER_CHARS: usize = 40;
const MAX_SPEAKER_CHARS: usize = 80;
const MAX_SPEAKER_NAMES: usize = 200;
const MAX_QUERY_CHARS: usize = 200;

/// Which capture a meeting used.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Sources {
    #[default]
    Microphone,
    Application,
    Both,
}

/// Where a transcript line was heard, in a meeting with both sources: not
/// who said it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Label {
    You,
    Them,
}

mod speaker_names_serde {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    use std::collections::BTreeMap;

    pub fn serialize<S, V: Serialize>(
        map: &BTreeMap<u32, V>,
        serializer: S,
    ) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        map.serialize(serializer)
    }

    pub fn deserialize<'de, D, V: Deserialize<'de>>(
        deserializer: D,
    ) -> Result<BTreeMap<u32, V>, D::Error>
    where
        D: Deserializer<'de>,
    {
        // Flattened `Meeting.content` buffers JSON object keys as strings.
        let raw = BTreeMap::<String, V>::deserialize(deserializer)?;
        let mut parsed = BTreeMap::new();
        for (key, value) in raw {
            let id = key
                .parse::<u32>()
                .ok()
                .filter(|id| id.to_string() == key)
                .ok_or_else(|| serde::de::Error::custom("invalid speaker id key"))?;
            if parsed.insert(id, value).is_some() {
                return Err(serde::de::Error::custom("duplicate speaker id key"));
            }
        }
        Ok(parsed)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Line {
    pub at_ms: u64,
    /// Optional local playback timing; absent/invalid legacy timing is unknown.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "optional_line_end"
    )]
    pub end_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<Label>,
    /// Suppressed during the meeting as a likely echo of the application's
    /// sound, and neither removed nor kept as the person's own.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub echo: bool,
    /// The person marked this line, to find it again. Shown in Meetings only:
    /// excluded from exports, search and prior context, and sent to nobody by
    /// itself. One request can hold it: a follow-up drafted from marks
    /// (`meeting_qa/marks.rs`) sends the lines around the marks the person
    /// leaves in, after they review them, and says which of them were marked.
    /// One reader can also see it: an AI app on this computer that reads a
    /// meeting the person shared with it (`meetings_for_ai_apps`).
    #[serde(
        default,
        skip_serializing_if = "std::ops::Not::not",
        deserialize_with = "lenient_mark"
    )]
    pub marked: bool,
    /// 0-based diarized remote speaker ID when the transcription provider
    /// identified distinct speakers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speaker_id: Option<u32>,
    pub text: String,
}

// Optional timing must never make an otherwise readable transcript fail.
fn lenient_microphone<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<crate::microphone::MicrophoneBackend>, D::Error> {
    Ok(Option::<Value>::deserialize(d)?.and_then(|value| serde_json::from_value(value).ok()))
}

/// Anything but `true` is "not marked".
fn lenient_mark<'de, D: serde::Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    Ok(Value::deserialize(d)? == Value::Bool(true))
}

fn optional_line_end<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<u64>, D::Error> {
    let value = Value::deserialize(d)?;
    Ok(value.as_u64())
}

/// Exact millisecond values supported by the local webview bridge. Invalid
/// optional timing is discarded; primary transcript/time validation is unchanged.
pub(crate) fn local_line_end(start: u64, end: Option<u64>, duration: u64) -> Option<u64> {
    end.filter(|&end| end >= start && end <= duration && end <= 9_007_199_254_740_991)
}

/// A cue the meeting showed from its conversation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Cue {
    pub at_ms: u64,
    pub kind: String,
    pub question: String,
    #[serde(default)]
    pub evidence: String,
}

/// A stretch of a resumed meeting that was not transcribed: the session
/// ended at `at_ms` and the meeting was resumed at `until_ms`, both from the
/// meeting's start. `reason` is a fixed sentence, never meeting content.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Gap {
    pub at_ms: u64,
    pub until_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

impl Gap {
    /// The marker's words, as the history view and an export show them.
    pub fn text(&self) -> String {
        let clock = crate::meeting_notes::clock;
        let missed = clock(self.until_ms.saturating_sub(self.at_ms));
        match &self.reason {
            Some(reason) => {
                format!("Not transcribed for {missed}: {reason} The meeting was resumed.")
            }
            None => format!("Not transcribed for {missed}. The meeting was resumed."),
        }
    }
}

/// What an ended session offers to keep, built by the engine with the same
/// exclusions as the export.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Content {
    /// One random identity per capture, including earlier resumed parts.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub recording_ids: Vec<String>,
    /// Known capture truncation; absence in older files means unknown, never complete.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transcript_cut: Option<bool>,
    /// Session-bound counts only; absent for meetings saved by older builds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cue_outcomes: Option<crate::engine::CueOutcomes>,
    /// Optional, independently versioned per-counter-lifetime diagnostics.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cue_outcome_history: Option<crate::cue_outcome_history::History>,
    /// When the session started, milliseconds since 1970 (UTC).
    pub started_at_ms: u64,
    pub duration_ms: u64,
    pub sources: Sources,
    /// The application's name, only when the person chose to keep it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub application: Option<String>,
    /// The cloud service that transcribed it, if one did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transcribed_by: Option<String>,
    pub transcript: Vec<Line>,
    /// Custom names assigned by the person to diarized remote speakers
    /// (keyed by 0-based `speaker_id`).
    #[serde(
        default,
        skip_serializing_if = "BTreeMap::is_empty",
        with = "speaker_names_serde"
    )]
    pub speaker_names: BTreeMap<u32, String>,
    /// Diarized speakers the person marked as the same person as another
    /// (`speaker_id` -> the speaker it joins). Lines keep their original
    /// `speaker_id`, so removing an entry restores the split exactly.
    /// Applied to labels only: what Meetings shows, the transcript export
    /// and the meeting-notes request (see `shown_speaker`).
    #[serde(
        default,
        skip_serializing_if = "BTreeMap::is_empty",
        with = "speaker_names_serde"
    )]
    pub speaker_merges: BTreeMap<u32, u32>,
    pub notes: String,
    /// The focus lines set for the meeting, shown read-only with it and
    /// exported beside its notes. Absent in meetings saved before this
    /// field and in meetings without focus; never sent as prior context.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub focus: Vec<String>,
    pub cues: Vec<Cue>,
    /// Model-written meeting notes, as the person kept and edited them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meeting_notes: Option<String>,
    /// Local override; the original kept notes remain in meeting_notes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meeting_notes_edit: Option<String>,
    /// Once locally edited, retain its original even after Revert and later notebook updates.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub meeting_notes_original_retained: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meeting_notes_generation: Option<SummaryGeneration>,
    /// For an automatic stop, the explanation of which prompt timed out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_automatically: Option<String>,
    /// Which microphone backend the session's capture opened with, so an
    /// echo analysis can tell whether voice processing ran: VoiceProcessingIO,
    /// or CPAL with the fixed stage where opening voice processing failed.
    /// No audio, device name or content. Absent in meetings saved before this
    /// field or without a microphone; an unknown value reads as absent.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "lenient_microphone"
    )]
    pub microphone: Option<crate::microphone::MicrophoneBackend>,
    /// Where a resumed meeting was not transcribed, oldest first. Older
    /// builds ignore it and show the lines on either side as one stretch.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub gaps: Vec<Gap>,
    /// The quiet live list as it ended. Absent in meetings saved before
    /// this field, with the list off, or when it stayed empty.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub live_list: Option<Vec<ListItem>>,
    /// How many questions the person sent from Ask during the session. A
    /// number only, never the questions. Absent in meetings saved before
    /// this field, which show nothing rather than zero.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub questions_asked: Option<u32>,
    /// Monotonic revision of the effective kept meeting notes. Starts at 1 for
    /// older meetings that omit it and advances whenever effective kept notes
    /// change, so confirmed commitments detect stale underlying notes without
    /// breaking on unrelated metadata changes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes_revision: Option<u64>,
    /// Confirmed commitments anchored to this meeting's kept notes, co-located
    /// inside `meeting.json` so deleting the meeting removes them atomically.
    /// Excluded from Markdown exports, Prior context, and provider requests.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub commitments: Vec<ConfirmedCommitment>,
    /// Text read from a screen shared in the meeting, oldest first. Only Ask
    /// uses it. Left out of the export, search, notes, prior context, series
    /// pages, cues and the live list. `screen_reader` reads them, if the
    /// person turned that on. Older builds ignore it, and drop it when
    /// they next change the meeting.
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        deserialize_with = "crate::screen_text::lenient"
    )]
    pub screens: Vec<crate::screen_text::Screen>,
}

/// One item of a kept meeting's live list, with the times of the transcript
/// lines it cites (the kept transcript's line times) and its owner as shown.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListItem {
    pub section: crate::live_list::Section,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due: Option<String>,
    pub state: crate::live_list::ItemState,
    pub at_ms: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sources_at_ms: Vec<u64>,
}

impl ListItem {
    fn valid(&self) -> bool {
        let field = |text: &str, limit: usize| {
            !text.trim().is_empty() && chars(text) <= limit && !has_controls(text)
        };
        field(&self.text, crate::live_list::MAX_TEXT_CHARS)
            && self
                .owner
                .as_deref()
                .is_none_or(|owner| field(owner, MAX_SPEAKER_CHARS))
            && self.due.as_deref().is_none_or(|due| field(due, 60))
            && self.sources_at_ms.len() <= crate::live_list::MAX_SOURCES
    }
}

impl Content {
    /// Who a transcript line is shown as said by, as the export writes it:
    /// the name the person gave a speaker, "Speaker N", "You" or "Them", or
    /// nothing where the meeting has no such label. On one line.
    pub(crate) fn line_label(&self, line: &Line) -> Option<String> {
        let speaker = line.speaker_id.map(|id| {
            let id = shown_speaker(&self.speaker_merges, id);
            self.speaker_names
                .get(&id)
                .map(|name| name.split_whitespace().collect::<Vec<_>>().join(" "))
                .unwrap_or_else(|| crate::engine::default_speaker_label(id))
        });
        match (self.sources, line.echo, line.label, speaker) {
            (Sources::Both, true, _, _) => Some("You (likely an echo of Them)".to_string()),
            (Sources::Both, false, Some(Label::You), _) => Some("You".to_string()),
            (_, false, _, Some(name)) => Some(name),
            (Sources::Both, false, Some(Label::Them), None) => Some("Them".to_string()),
            _ => None,
        }
    }

    /// Once this meeting continues `saved`, the speakers `saved` holds can
    /// only be renamed, joined or split in Meetings, so its labels win. The
    /// speakers heard since are not in it and keep this copy's.
    pub(crate) fn take_saved_speakers(&mut self, saved: &Content) {
        if saved.recording_ids.is_empty()
            || saved.recording_ids.len() >= self.recording_ids.len()
            || !self.recording_ids.starts_with(&saved.recording_ids)
        {
            return;
        }
        let known: std::collections::HashSet<u32> = saved
            .transcript
            .iter()
            .filter_map(|line| line.speaker_id)
            .chain(saved.speaker_names.keys().copied())
            .chain(saved.speaker_merges.keys().copied())
            .collect();
        self.speaker_names.retain(|id, _| !known.contains(id));
        self.speaker_names.extend(saved.speaker_names.clone());
        self.speaker_merges.retain(|id, _| !known.contains(id));
        self.speaker_merges.extend(saved.speaker_merges.clone());
    }

    /// The saved meeting's marks win for the lines it already holds: since
    /// that save they can only be changed in Meetings, so one removed there
    /// stays removed. Lines it does not hold keep this copy's.
    ///
    /// Saved lines have no ID. The same line has the same time and words in
    /// both copies. Lines that share both are paired where all else is equal
    /// first, then in order: an echo answer changes or removes a line.
    pub(crate) fn take_saved_marks(&mut self, saved: &Content) {
        let mut held: HashMap<(u64, &str), Vec<&Line>> = HashMap::new();
        for line in &saved.transcript {
            held.entry((line.at_ms, &line.text)).or_default().push(line);
        }
        let mut marks: Vec<Option<bool>> = vec![None; self.transcript.len()];
        for alike in [true, false] {
            for (line, mark) in self.transcript.iter().zip(&mut marks) {
                let Some(twins) = held.get_mut(&(line.at_ms, line.text.as_str())) else {
                    continue;
                };
                let pairs = |twin: &&Line| {
                    !alike
                        || (twin.end_ms, twin.label, twin.echo, twin.speaker_id)
                            == (line.end_ms, line.label, line.echo, line.speaker_id)
                };
                if mark.is_none() {
                    *mark = twins
                        .iter()
                        .position(pairs)
                        .map(|at| twins.remove(at).marked);
                }
            }
        }
        for (line, mark) in self.transcript.iter_mut().zip(marks) {
            line.marked = mark.unwrap_or(line.marked) && !line.echo;
        }
    }

    pub(crate) fn normalize_cue_history(&mut self) {
        if let Some(history) = &mut self.cue_outcome_history {
            history.normalize(self.duration_ms);
        }
    }
    /// Same primary meeting scope only. Auxiliary conflicts retain known rows.
    pub(crate) fn reconcile_cue_history(&mut self, incoming: &Content) {
        if self.started_at_ms != incoming.started_at_ms {
            return;
        }
        let Some(new) = &incoming.cue_outcome_history else {
            return;
        };
        self.cue_outcome_history = Some(match &self.cue_outcome_history {
            Some(old) => old.overlay(new, self.duration_ms),
            None => {
                let mut h = new.clone();
                h.normalize(self.duration_ms);
                h
            }
        });
    }
}

/// Provenance of an explicit reviewed replacement, never a claim that later
/// person edits have validated citations. The original kept text is separate.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SummaryGeneration {
    pub provider: String,
    pub model: String,
    pub source_revision: u64,
    pub checked_markdown: String,
    pub person_edited: bool,
}

/// One kept meeting as stored.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Meeting {
    /// Pending operation IDs committed atomically with the parent content.
    #[serde(default, skip_serializing)]
    pub(crate) recovery_receipts: Vec<String>,
    /// Commitments the person made from marked lines. Here and not in
    /// `content`, so no session, resumed part or recovery copy can hold them
    /// and an update of the content leaves them in place. Written only to
    /// the meeting's file, never to the page: commands return records.
    #[serde(
        default,
        skip_serializing,
        deserialize_with = "line_commitments::lenient"
    )]
    pub(crate) line_commitments: Vec<LineCommitment>,
    pub id: String,
    pub title: String,
    /// Increases on every change: rename, folder move, update, or archive.
    pub revision: u64,
    /// Optional folder name; `None` means unfiled at the top.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// Excluded from automatic prior-context selection when true.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub archived: bool,
    /// The person chose to let AI apps on this computer read this meeting
    /// (`meetings_for_ai_apps`). Off unless set, absent while off, and
    /// anything but `true` is off, so a damaged value shares nothing. An
    /// older build ignores it and drops it when it next changes the meeting,
    /// which stops the sharing.
    #[serde(
        default,
        skip_serializing_if = "std::ops::Not::not",
        deserialize_with = "lenient_mark"
    )]
    pub shared_with_ai_apps: bool,
    #[serde(flatten)]
    pub content: Content,
}

/// One entry in the list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub recording_ids: Vec<String>,
    pub id: String,
    pub title: String,
    pub revision: u64,
    pub started_at_ms: u64,
    pub duration_ms: u64,
    pub sources: Sources,
    /// Whether the meeting holds kept meeting notes.
    #[serde(default)]
    pub has_meeting_notes: bool,
    /// Nonblank user notes or kept model notes, never transcript/cues.
    #[serde(default)]
    pub has_notes: bool,
    /// Optional folder name; `None` means unfiled at the top.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// Whether the meeting is archived (excluded from auto prior context).
    #[serde(default)]
    pub archived: bool,
    /// Whether AI apps on this computer may read it, for the list to show.
    /// The meeting's own file decides; this copy is never read for access.
    #[serde(
        default,
        skip_serializing_if = "std::ops::Not::not",
        deserialize_with = "lenient_mark"
    )]
    pub shared_with_ai_apps: bool,
}

impl Meeting {
    pub fn summary(&self) -> Summary {
        Summary {
            recording_ids: self.content.recording_ids.clone(),
            id: self.id.clone(),
            title: self.title.clone(),
            revision: self.revision,
            started_at_ms: self.content.started_at_ms,
            duration_ms: self.content.duration_ms,
            sources: self.content.sources,
            has_meeting_notes: self.content.effective_meeting_notes().is_some(),
            has_notes: !self.content.notes.trim().is_empty()
                || self
                    .content
                    .effective_meeting_notes()
                    .is_some_and(|notes| !notes.trim().is_empty()),
            folder: self.folder.clone(),
            archived: self.archived,
            shared_with_ai_apps: self.shared_with_ai_apps,
        }
    }

    /// Whether every word of `query` appears in the title, folder, or text.
    fn matches(&self, words: &[String]) -> bool {
        let haystack = std::iter::once(self.title.as_str())
            .chain(self.folder.as_deref())
            .chain(std::iter::once(self.content.notes.as_str()))
            .chain(self.content.effective_meeting_notes())
            .chain(self.content.speaker_names.values().map(String::as_str))
            .chain(
                self.content
                    .transcript
                    .iter()
                    .map(|line| line.text.as_str()),
            )
            .chain(
                self.content
                    .cues
                    .iter()
                    .flat_map(|cue| [cue.question.as_str(), cue.evidence.as_str()]),
            )
            .map(str::to_lowercase)
            .collect::<Vec<_>>();
        words
            .iter()
            .all(|word| haystack.iter().any(|text| text.contains(word.as_str())))
    }

    /// The Markdown a person reviews before saving: title, when, sources,
    /// the person's notes, kept meeting notes if any, cues shown and the
    /// transcript. Never anything not kept in the meeting itself.
    pub fn markdown(&self) -> String {
        self.markdown_with_selection(None)
    }

    /// Like [`Self::markdown`], optionally limited to the sections and
    /// individual cue/transcript indices chosen in the export preview.
    pub fn markdown_with_selection(
        &self,
        selection: Option<&crate::engine::ExportSelection>,
    ) -> String {
        let flat = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
        let clock = crate::meeting_notes::clock;
        let mut out = format!("# {}\n\n", flat(&self.title));
        let started = i64::try_from(self.content.started_at_ms)
            .ok()
            .and_then(chrono::DateTime::from_timestamp_millis)
            .map(|when| when.format("%Y-%m-%d %H:%M UTC").to_string());
        let source = match (self.content.sources, self.content.application.as_deref()) {
            (Sources::Microphone, _) => "Microphone".to_string(),
            (Sources::Application, Some(app)) => format!("Application ({})", flat(app)),
            (Sources::Application, None) => "Application".to_string(),
            (Sources::Both, Some(app)) => format!("Microphone and {}", flat(app)),
            (Sources::Both, None) => "Microphone and system audio".to_string(),
        };
        if let Some(started) = started {
            out.push_str(&format!(
                "Started {started} · Length {} · {source}\n",
                clock(self.content.duration_ms)
            ));
        } else {
            out.push_str(&format!(
                "Length {} · {source}\n",
                clock(self.content.duration_ms)
            ));
        }
        out.push_str("\n## Notes\n\n");
        if self.content.notes.trim().is_empty() {
            out.push_str("None.\n");
        } else {
            out.push_str(&self.content.notes);
            if !self.content.notes.ends_with('\n') {
                out.push('\n');
            }
        }
        if !self.content.focus.is_empty() {
            out.push_str("\n## Focus\n\n");
            for line in &self.content.focus {
                out.push_str(&format!("- {}\n", flat(line)));
            }
        }
        if let Some(kept) = self.content.effective_meeting_notes() {
            if let Some(generation) = &self.content.meeting_notes_generation {
                out.push_str(&format!(
                    "\n_Reviewed regeneration with {} / {}, from saved revision {}. {}_\n",
                    flat(&generation.provider),
                    flat(&generation.model),
                    generation.source_revision,
                    if generation.person_edited {
                        "Edited afterward; edits are not citation-validated."
                    } else {
                        "Checked generated text."
                    }
                ));
            } else if self.content.meeting_notes_edit.is_some() {
                out.push_str("\n_Local edit of kept meeting notes._\n");
            }
            out.push('\n');
            out.push_str(kept);
            if !kept.ends_with('\n') {
                out.push('\n');
            }
        }
        let include_cues = selection.is_none_or(crate::engine::ExportSelection::includes_cues);
        let include_transcript =
            selection.is_none_or(crate::engine::ExportSelection::includes_transcript);
        if include_cues {
            let cue_filter: Option<std::collections::HashSet<usize>> = selection
                .and_then(|s| s.cue_indices.as_ref())
                .map(|indices| indices.iter().copied().collect());
            let selected_cues: Vec<&Cue> = self
                .content
                .cues
                .iter()
                .enumerate()
                .filter(|(index, _)| cue_filter.as_ref().is_none_or(|set| set.contains(index)))
                .map(|(_, cue)| cue)
                .collect();
            out.push_str("\n## Cues shown\n\n");
            if selected_cues.is_empty() {
                out.push_str("None.\n");
            }
            for cue in selected_cues {
                out.push_str(&format!(
                    "- {} · {}: {}",
                    clock(cue.at_ms),
                    flat(&cue.kind),
                    flat(&cue.question)
                ));
                if !cue.evidence.trim().is_empty() {
                    out.push_str(&format!(" (from: \"{}\")", flat(&cue.evidence)));
                }
                out.push('\n');
            }
        }
        if include_transcript {
            let has_diarized = self
                .content
                .transcript
                .iter()
                .any(|line| line.speaker_id.is_some());
            let line_filter: Option<std::collections::HashSet<usize>> = selection
                .and_then(|s| s.transcript_indices.as_ref())
                .map(|indices| indices.iter().copied().collect());
            let selected_lines: Vec<&Line> = self
                .content
                .transcript
                .iter()
                .enumerate()
                .filter(|(index, _)| line_filter.as_ref().is_none_or(|set| set.contains(index)))
                .map(|(_, line)| line)
                .collect();
            out.push_str("\n## Transcript\n\n");
            if let Some(provider) = self.content.transcribed_by.as_deref() {
                if has_diarized {
                    out.push_str(&format!("Transcribed by {}.\n\n", flat(provider)));
                } else {
                    out.push_str(&format!(
                        "Transcribed by {}. Speakers are not identified.\n\n",
                        flat(provider)
                    ));
                }
            }
            if self.content.sources == Sources::Both {
                let from = self
                    .content
                    .application
                    .as_deref()
                    .map(flat)
                    .unwrap_or_else(|| "the application".to_string());
                if has_diarized {
                    out.push_str(&format!(
                        "You marks a line heard by this Mac's microphone; remote speakers come from {from}'s audio.\n\n"
                    ));
                } else {
                    out.push_str(&format!(
                        "You marks a line heard by this Mac's microphone and Them a line from {from}'s audio. They say where a line was heard, not who said it.\n\n"
                    ));
                }
            }
            if let Some(why) = &self.content.ended_automatically {
                out.push_str(&format!("{}\n\n", flat(why)));
            }
            if selected_lines.is_empty() {
                out.push_str("None.\n");
                if self.content.transcript.is_empty() {
                    for gap in &self.content.gaps {
                        out.push_str(&format!("- {} — {}\n", clock(gap.at_ms), gap.text()));
                    }
                }
            } else {
                let mut gaps = self.content.gaps.iter().peekable();
                for line in selected_lines {
                    while let Some(gap) = gaps.next_if(|gap| gap.at_ms <= line.at_ms) {
                        out.push_str(&format!("- {} — {}\n", clock(gap.at_ms), gap.text()));
                    }
                    let label = self
                        .content
                        .line_label(line)
                        .map(|label| format!(" {label}:"))
                        .unwrap_or_default();
                    out.push_str(&format!(
                        "- {}{} {}\n",
                        clock(line.at_ms),
                        label,
                        flat(&line.text)
                    ));
                }
                for gap in gaps {
                    out.push_str(&format!("- {} — {}\n", clock(gap.at_ms), gap.text()));
                }
            }
        }
        out
    }

    /// What this kept meeting supplies as prior context: only its kept meeting
    /// notes and the person's own notes (never the transcript, cues, or
    /// application name), bounded to `context::MAX_EXCERPT_CHARS`.
    pub fn context_item(&self) -> Option<crate::context::ContextItem> {
        let source_date = i64::try_from(self.content.started_at_ms)
            .ok()
            .and_then(chrono::DateTime::from_timestamp_millis)
            .map(|when| when.format("%Y-%m-%d").to_string())
            .filter(|date| crate::context::valid_date(date))?;
        let meeting_notes = self
            .content
            .effective_meeting_notes()
            .map(str::trim)
            .filter(|text| !text.is_empty());
        let notes = Some(self.content.notes.trim()).filter(|text| !text.is_empty());
        let excerpt = match (meeting_notes, notes) {
            (Some(mn), Some(n)) => format!("Meeting notes:\n{mn}\n\nYour notes:\n{n}"),
            (Some(mn), None) => mn.to_string(),
            (None, Some(n)) => n.to_string(),
            (None, None) => return None,
        };
        let trimmed = excerpt.trim();
        let trimmed_chars = trimmed.chars().count();
        let original_chars =
            (trimmed_chars > crate::context::MAX_EXCERPT_CHARS).then_some(trimmed_chars);
        let excerpt: String = trimmed
            .chars()
            .take(crate::context::MAX_EXCERPT_CHARS)
            .collect();
        Some(crate::context::ContextItem {
            provider: crate::context::Provider::History,
            source_id: self.id.clone(),
            title: self.title.clone(),
            source_date,
            excerpt,
            original_chars,
            revision: self.revision,
        })
    }
}

fn context_tokens(text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    for raw in text.split(|c: char| !c.is_alphanumeric() && c != '\'') {
        let word = raw.trim_matches('\'').to_lowercase();
        if word.chars().count() >= AUTO_TERM_MIN_CHARS
            && word.chars().any(char::is_alphabetic)
            && !AUTO_CONTEXT_STOP_WORDS.contains(&word.as_str())
            && !tokens.contains(&word)
        {
            tokens.push(word);
        }
    }
    tokens
}

fn preview_of(text: &str) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut chars = flat.chars();
    let head: String = chars.by_ref().take(120).collect();
    if chars.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
}

/// Kept meetings listed for prior-context selection, carrying only their kept
/// meeting notes and the person's own notes.
pub struct HistorySource {
    items: Vec<crate::context::ContextItem>,
    pub skipped: usize,
}

impl HistorySource {
    pub fn read(store: &Store) -> Result<Self, Error> {
        let listing = store.list(None);
        match listing.availability {
            Availability::On => {}
            Availability::Newer => return Err(Error::Newer),
            Availability::LabRun | Availability::Unavailable => return Err(Error::Off),
        }
        let mut items = Vec::new();
        let mut skipped = 0;
        for summary in listing.meetings {
            if items.len() >= crate::notes_file::MAX_NOTES {
                skipped += 1;
                continue;
            }
            match store
                .open_meeting(&summary.id)
                .ok()
                .and_then(|meeting| meeting.context_item())
            {
                Some(item) => items.push(item),
                None => skipped += 1,
            }
        }
        Ok(Self { items, skipped })
    }

    pub fn summaries(&self) -> Vec<crate::notes_file::NoteSummary> {
        self.items
            .iter()
            .map(|item| crate::notes_file::NoteSummary {
                file_name: None,
                source_id: item.source_id.clone(),
                title: item.title.clone(),
                source_date: item.source_date.clone(),
                preview: preview_of(&item.excerpt),
                original_chars: item.original_chars,
            })
            .collect()
    }
}

impl crate::context::NoteSource for HistorySource {
    fn provider(&self) -> crate::context::Provider {
        crate::context::Provider::History
    }

    fn capabilities(&self) -> crate::context::Capabilities {
        crate::context::Capabilities {
            import_notes: true,
            live_input: false,
            writeback: false,
        }
    }

    fn fetch(
        &mut self,
        selection: &[String],
    ) -> Result<Vec<crate::context::ContextItem>, crate::context::SourceError> {
        Ok(self
            .items
            .iter()
            .filter(|item| selection.iter().any(|id| id.trim() == item.source_id))
            .cloned()
            .collect())
    }
}

fn chars(text: &str) -> usize {
    text.chars().count()
}

fn has_controls(text: &str) -> bool {
    text.chars()
        .any(|c| c.is_control() && c != '\n' && c != '\t')
}

/// The default title for an automatically kept or dock-kept meeting: the
/// start date and time in UTC (since `chrono` omits `clock` by design).
pub fn default_title(started_at_ms: u64) -> String {
    let dt = i64::try_from(started_at_ms)
        .ok()
        .and_then(chrono::DateTime::from_timestamp_millis);
    match dt {
        Some(when) => when.format("Meeting, %-d %b %Y, %H:%M UTC").to_string(),
        None => "Kept meeting".to_string(),
    }
}

fn has_bidi_override(text: &str) -> bool {
    text.chars().any(|c| {
        matches!(
            c,
            '\u{202A}'..='\u{202E}'
                | '\u{2066}'..='\u{2069}'
                | '\u{200E}'
                | '\u{200F}'
                | '\u{061C}'
        )
    })
}

/// A folder name as the person typed it, trimmed and bounded, or why it
/// cannot be one.
pub fn valid_folder_name(name: &str) -> Result<String, Error> {
    if has_controls(name) || has_bidi_override(name) {
        return Err(Error::Folder);
    }
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty() || chars(&name) > MAX_FOLDER_CHARS {
        return Err(Error::Folder);
    }
    Ok(name)
}

/// A title as the person typed it, or why it cannot be one.
pub fn valid_title(title: &str) -> Result<String, Error> {
    let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    if title.is_empty() {
        return Err(Error::Title);
    }
    if chars(&title) > MAX_TITLE_CHARS || has_controls(&title) {
        return Err(Error::Title);
    }
    Ok(title)
}

/// An identifier this store made: 32 lowercase hex digits. Anything else is
/// refused before it is used in a path.
pub fn valid_id(id: &str) -> bool {
    id.len() == 32
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

pub(crate) fn new_id() -> Result<String, Error> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|_| Error::Write)?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

impl Content {
    fn normalize_timing(&mut self) {
        for line in &mut self.transcript {
            line.end_ms = local_line_end(line.at_ms, line.end_ms, self.duration_ms);
        }
    }

    pub fn effective_meeting_notes(&self) -> Option<&str> {
        self.meeting_notes_edit
            .as_deref()
            .or(self.meeting_notes.as_deref())
    }

    /// Current revision of the effective kept meeting notes (1 for older
    /// records that predate `notes_revision`).
    pub fn effective_notes_revision(&self) -> u64 {
        self.notes_revision.unwrap_or(1)
    }

    /// Whether everything is within bounds and well formed.
    fn valid(&self) -> bool {
        if self.recording_ids.len() > MAX_MEETINGS
            || !self.recording_ids.iter().all(|id| valid_id(id))
        {
            return false;
        }
        let line_ok =
            |line: &Line| chars(&line.text) <= MAX_LINE_CHARS && !has_controls(&line.text);
        let cue_ok = |cue: &Cue| {
            [&cue.kind, &cue.question, &cue.evidence]
                .iter()
                .all(|field| chars(field) <= MAX_CUE_FIELD_CHARS && !has_controls(field))
        };
        let application_ok = self.application.as_deref().is_none_or(|name| {
            !name.trim().is_empty()
                && chars(name) <= MAX_APPLICATION_CHARS
                && !has_controls(name)
                && self.sources != Sources::Microphone
        });
        let provider_ok = self
            .transcribed_by
            .as_deref()
            .is_none_or(|name| chars(name) <= MAX_PROVIDER_CHARS && !has_controls(name));
        let labels_ok = match self.sources {
            Sources::Both => self.transcript.iter().all(|line| {
                line.speaker_id.is_none() || (line.label == Some(Label::Them) && !line.echo)
            }),
            Sources::Application => self
                .transcript
                .iter()
                .all(|line| line.label.is_none() && !line.echo),
            Sources::Microphone => self
                .transcript
                .iter()
                .all(|line| line.label.is_none() && !line.echo && line.speaker_id.is_none()),
        };
        let speakers_ok = self.speaker_names.len() <= MAX_SPEAKER_NAMES
            && self.speaker_names.values().all(|name| {
                !name.trim().is_empty() && chars(name) <= MAX_SPEAKER_CHARS && !has_controls(name)
            });
        let merges_ok = valid_speaker_merges(&self.speaker_merges);
        let gaps_ok = self.gaps.len() <= MAX_GAPS
            && self.gaps.iter().all(|gap| {
                gap.until_ms >= gap.at_ms
                    && gap.reason.as_deref().is_none_or(|reason| {
                        !reason.trim().is_empty()
                            && chars(reason) <= MAX_GAP_REASON_CHARS
                            && !has_controls(reason)
                    })
            });
        let ended_ok = self
            .ended_automatically
            .as_deref()
            .is_none_or(|why| chars(why) <= MAX_GAP_REASON_CHARS && !has_controls(why));
        let list_ok = self.live_list.as_ref().is_none_or(|items| {
            items.len() <= crate::live_list::MAX_ITEMS && items.iter().all(ListItem::valid)
        });
        let notes_revision_ok = self.notes_revision.is_none_or(|rev| rev >= 1);
        let commitments_ok = self.commitments.len() <= MAX_COMMITMENTS_PER_MEETING && {
            let mut seen_action_ids = std::collections::HashSet::new();
            self.commitments
                .iter()
                .all(|c| c.valid() && seen_action_ids.insert(c.action_id.as_str()))
        };
        gaps_ok
            && crate::screen_text::valid(&self.screens)
            && ended_ok
            && list_ok
            && notes_revision_ok
            && commitments_ok
            && self.transcript.len() <= MAX_LINES
            && self.transcript.iter().all(line_ok)
            && self.cues.len() <= MAX_CUES
            && self.cues.iter().all(cue_ok)
            && chars(&self.notes) <= MAX_NOTES_CHARS
            && self.focus.len() <= crate::engine::MAX_FOCUS_LINES
            && self.focus.iter().all(|line| {
                !line.trim().is_empty()
                    && chars(line) <= crate::engine::MAX_FOCUS_CHARS
                    && !has_controls(line)
            })
            && self
                .meeting_notes
                .as_deref()
                .is_none_or(|notes| chars(notes) <= crate::meeting_notes::MAX_KEPT_CHARS)
            && application_ok
            && provider_ok
            && self.meeting_notes_edit.as_ref().is_none_or(|notes| {
                (self.meeting_notes.is_some() || self.meeting_notes_generation.is_some())
                    && valid_summary_edit(notes)
            })
            && self
                .meeting_notes_generation
                .as_ref()
                .is_none_or(|generation| {
                    self.meeting_notes_edit.is_some()
                        && matches!(
                            generation.provider.as_str(),
                            "Anthropic" | "OpenAI" | "Gemini"
                        )
                        && !generation.model.is_empty()
                        && chars(&generation.model) <= 200
                        && !has_controls(&generation.model)
                        && generation.source_revision > 0
                        && valid_summary_edit(&generation.checked_markdown)
                        && generation.person_edited
                            == (self.meeting_notes_edit.as_deref()
                                != Some(generation.checked_markdown.as_str()))
                })
            && (!self.meeting_notes_original_retained
                || self.meeting_notes.is_some()
                || self.meeting_notes_generation.is_some())
            && labels_ok
            && speakers_ok
            && merges_ok
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Placement {
    Before,
    After,
}

/// Why a change to the history was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    PendingRecovery,
    /// The answered recovery copy belongs to the session open now.
    CurrentMeeting,
    /// It belongs to a saved meeting, and only its audio still has to follow.
    AlreadySaved,
    /// Its save was interrupted, and the next launch finishes it.
    SaveWaits,
    /// A lab run, or no Application Support directory.
    Off,
    /// The history was written by a newer TalkQTE and is read-only here.
    Newer,
    Full,
    Title,
    SpeakerName,
    SpeakerMerge,
    Folder,
    FolderExists,
    FolderMissing,
    FoldersFull,
    Missing,
    Unreadable,
    Write,
    Invalid,
    Revision,
    SummaryEdit,
    SummaryIndex,
    SeriesName,
    SeriesMembers,
    SeriesMissing,
    SeriesFull,
    SeriesRepairFailed,
    ChangeSides,
    ChangeStale,
    ChangesFull,
    ChangeCopyStale,
    ChangeWrite,
    /// What was ticked for the next call is not there as the page read it.
    NextCallStale,
    NextCallFull,
    NextCallWrite,
    /// The meetings or series behind a calendar series offer changed.
    CalendarSeriesStale,
    /// The series the offer would add to has no room for them.
    CalendarSeriesRoom,
    SourceUnverifiedAfterDeletion,
    CommitmentField,
    CommitmentSource,
    CommitmentStale,
    CommitmentMissing,
    CommitmentExists,
    CommitmentsFull,
    /// Undo of a removed commitment: it is not the one held.
    UndoGone,
    /// The same commitment is in its meeting.
    UndoThere,
    /// Its note line or marked line has another commitment now.
    UndoTaken,
    UndoFull,
    /// The line to keep is not there as the page showed it.
    LineCommitmentLine,
    /// A commitment from a marked line names no person.
    LineCommitmentOwner,
    /// Its line is no longer found, so it can only be removed.
    LineCommitmentGone,
    /// Another one was made from a line with the same time and words.
    LineCommitmentTwin,
    MarkRevision,
    /// The picture of a shared screen has no file.
    PictureMissing,
    /// A removal deleted the picture, and then could not remove its entry.
    PictureGone,
    /// As `PictureGone`, of all of them: some are deleted, or every one.
    PicturesGone,
}

impl Error {
    /// Pictures were deleted and the rest of the removal was refused.
    fn pictures_gone(all: bool) -> Self {
        if all {
            Self::PicturesGone
        } else {
            Self::PictureGone
        }
    }

    pub fn message(self) -> &'static str {
        match self {
            Error::CurrentMeeting => "The recovery you answered is part of the meeting open now, so nothing was changed. It is saved or discarded with that meeting.",
            Error::AlreadySaved => "The recovery you answered is already saved in Meetings, so nothing was changed. Any audio still waiting is added when TalkQTE next opens.",
            Error::SaveWaits => "Saving the meeting you answered was interrupted, so nothing was changed. TalkQTE finishes it when it next opens.",
            Error::Off => "Kept meetings are not available in this launch.",
            Error::Newer => "Your kept meetings were saved by a newer TalkQTE. This version leaves them as they are; update TalkQTE to change them.",
            Error::Full => "You have kept 1,000 meetings. Delete one to keep another.",
            Error::Title => "Give the meeting a title of up to 200 characters.",
            Error::SpeakerName => "Give the speaker a name of up to 80 characters.",
            Error::SpeakerMerge => "Those speakers can no longer be joined or split. Reopen the meeting and try again.",
            Error::Folder => "Give the folder a name of up to 80 characters.",
            Error::FolderExists => "A folder with that name already exists.",
            Error::FolderMissing => "That folder no longer exists.",
            Error::FoldersFull => "You can create up to 200 folders. Delete one to create another.",
            Error::Missing => "That meeting is no longer kept.",
            Error::Unreadable => "That meeting could not be read.",
            Error::Write => "The meeting could not be saved. Nothing was changed.",
            Error::PendingRecovery => "Keep or discard the undecided recovery first, then restart TalkQTE before deleting meetings.",
            Error::Revision => "This meeting changed. Reopen it before saving your edit.",
            Error::MarkRevision => "This meeting changed, so its marks were left as they are. Try again.",
            Error::PictureMissing => concat!("This picture is no longer on ", crate::platform::this_device!(), "."),
            Error::PictureGone => "The picture was deleted, but the rest could not be. Remove it again.",
            Error::PicturesGone => "Pictures were deleted, but not everything could be. Remove all again.",
            Error::SummaryEdit => "Use 1 to 40,000 characters of meeting notes, without control characters other than tabs and line breaks.",
            Error::SummaryIndex => "The notes file was saved, but its listing could not be updated. Reopen this meeting to check before trying again.",
            Error::Invalid => "This meeting is too large to keep.",
            Error::SeriesName => "Give the series a name of up to 120 characters.",
            Error::SeriesMembers => "Choose two or more distinct kept meetings to link.",
            Error::SeriesMissing => "That meeting series no longer exists.",
            Error::SeriesFull => "You can create up to 200 meeting series. Unlink one to create another.",
            Error::SeriesRepairFailed => "Linked meeting records could not be repaired. Reopen Meetings to try again.",
            Error::ChangeSides => "Choose one entry from each of two meetings in this series.",
            Error::ChangeStale => "That entry changed since this page was read. Choose it again.",
            Error::ChangesFull => "You can keep up to 200 pairs. Remove one to add another.",
            Error::ChangeCopyStale => "This copy of TalkQTE no longer matches your saved meetings. Quit it and open TalkQTE again. Nothing was changed.",
            Error::ChangeWrite => "Your pairs could not be saved. Nothing was changed.",
            Error::NextCallStale => "That changed since this page was read.",
            Error::NextCallFull => "The list for your next call is full. Untick something first.",
            Error::NextCallWrite => "That could not be saved. Try again.",
            Error::CalendarSeriesStale => "These meetings changed since this was shown. Open the meeting again.",
            Error::CalendarSeriesRoom => "That series has no room for these meetings, so nothing was linked.",
            Error::SourceUnverifiedAfterDeletion => series::SOURCE_UNVERIFIED_AFTER_DELETION_MESSAGE,
            Error::CommitmentField => "Check the commitment owner, date, and wording: up to 80 characters for owner or date and 1,000 characters for wording, without control characters.",
            Error::CommitmentSource => "That action does not match a cited action item in the kept meeting notes.",
            Error::CommitmentStale => "The kept meeting notes changed. Reopen the notes and confirm the action again.",
            Error::CommitmentMissing => "That confirmed commitment no longer exists.",
            Error::CommitmentExists => "That action item is already confirmed for this revision of the meeting notes.",
            Error::CommitmentsFull => "You can confirm up to 200 commitments per meeting. Remove one to confirm another.",
            Error::UndoGone => "That removal can no longer be undone.",
            Error::UndoThere => "That commitment is already there. Nothing was changed.",
            Error::UndoTaken => "That line has another commitment now, so nothing was changed.",
            Error::UndoFull => "This meeting already has 200 commitments, so nothing was changed.",
            Error::LineCommitmentLine => "That line changed since this page was read. Open the meeting again.",
            Error::LineCommitmentOwner => "Type who this is for.",
            Error::LineCommitmentTwin => "This meeting already has a commitment made from a line with the same time and words. Remove that one to keep this line.",
            Error::LineCommitmentGone => "This commitment was made from a line that is no longer in this transcript as you marked it. It can only be removed.",
        }
    }
}

/// Flat: no speaker joins itself or a speaker that is itself joined.
fn valid_speaker_merges(merges: &BTreeMap<u32, u32>) -> bool {
    merges.len() <= MAX_SPEAKER_NAMES
        && merges
            .iter()
            .all(|(from, into)| from != into && !merges.contains_key(into))
}

/// The speaker whose label a line of `speaker_id` shows, following a
/// "same person" merge; the line itself keeps its own `speaker_id`.
pub(crate) fn shown_speaker(merges: &BTreeMap<u32, u32>, speaker_id: u32) -> u32 {
    merges.get(&speaker_id).copied().unwrap_or(speaker_id)
}

/// Marks `from` as the same person as `into` (or as whoever `into` already
/// joins). Speakers that joined `from` follow it, so the map stays flat.
/// `None` when the two are already one person or the map is full.
pub(crate) fn merge_speakers(
    merges: &BTreeMap<u32, u32>,
    from: u32,
    into: u32,
) -> Option<BTreeMap<u32, u32>> {
    let root = merges.get(&into).copied().unwrap_or(into);
    if root == from || merges.get(&from) == Some(&root) {
        return None;
    }
    if !merges.contains_key(&from) && merges.len() >= MAX_SPEAKER_NAMES {
        return None;
    }
    let mut next = merges.clone();
    for target in next.values_mut() {
        if *target == from {
            *target = root;
        }
    }
    next.insert(from, root);
    valid_speaker_merges(&next).then_some(next)
}

fn valid_summary_edit(text: &str) -> bool {
    !text.trim().is_empty()
        && chars(text) <= crate::meeting_notes::MAX_KEPT_CHARS
        && !text
            .chars()
            .any(|ch| ch.is_control() && !matches!(ch, '\n' | '\r' | '\t'))
}

/// Whether the history can be used in this launch, for the notebook to say.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Availability {
    On,
    /// A lab run: nothing is read or written.
    LabRun,
    /// The app has no Application Support directory to use.
    Unavailable,
    /// Written by a newer TalkQTE: not read or changed, only Delete all.
    Newer,
}

/// The list, newest first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Listing {
    pub availability: Availability,
    pub meetings: Vec<Summary>,
    pub folders: Vec<String>,
    /// Kept meetings that could not be read or were saved by a newer
    /// version; not shown, never changed, removed by Delete all.
    pub unreadable: usize,
    /// Open commitments that need no reconfirmation, in every readable
    /// meeting whatever the search: this read already has each one, and a
    /// second read of them all would keep the next search waiting.
    pub open_commitments: usize,
    /// The searched words, lowercase and each once.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub search_words: Vec<String>,
    /// Where the first matching meetings hold those words. Beside the
    /// summaries, never in them: the index stores summaries.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub found: Vec<search::FoundIn>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct IndexFile {
    version: u64,
    meetings: Vec<Summary>,
    /// Absent in older files: migrate their date ordering on read.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    order: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    folders: Vec<String>,
    /// Version of the `series` extension. Absent when no series are stored.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    series_version: Option<u64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    series: Vec<StoredSeries>,
    /// Which saved meetings came from the same repeating calendar event.
    /// Absent when there are none, so a history without them is written as
    /// before. Read leniently and unversioned: a damaged or unknown entry
    /// drops itself and can never make the list unreadable or "newer".
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        deserialize_with = "calendar_series::lenient"
    )]
    calendar_series: Vec<StoredCalendarSeries>,
    /// What the person chose for their next call: IDs and numbers only.
    /// Absent when nothing is chosen, so a history without choices is written
    /// as before. Read leniently and unversioned, as the records above.
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        deserialize_with = "next_call::lenient"
    )]
    next_call: Vec<StoredChoice>,
}

#[derive(Default)]
pub(super) struct IndexData {
    pub(super) meetings: Vec<Summary>,
    pub(super) folders: Vec<String>,
    pub(super) series: Vec<StoredSeries>,
    pub(super) calendar_series: Vec<StoredCalendarSeries>,
    pub(super) next_call: Vec<StoredChoice>,
    pub(super) needs_series_repair: bool,
}

struct MeetingFileOut<'a> {
    version: u64,
    meeting: &'a Meeting,
}

// Existing files omit receipts. Keep them for the lifetime of the meeting,
// including edits, since a pending file can outlive a cleanup attempt.
// Serialize operation IDs only to the local file, never to notebook commands.
impl Serialize for MeetingFileOut<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct Disk<'a> {
            version: u64,
            #[serde(flatten)]
            meeting: &'a Meeting,
            #[serde(skip_serializing_if = "<[String]>::is_empty")]
            recovery_receipts: &'a [String],
            // Absent while there are none, so a meeting without any is
            // written exactly as before.
            #[serde(skip_serializing_if = "<[LineCommitment]>::is_empty")]
            line_commitments: &'a [LineCommitment],
        }
        Disk {
            version: self.version,
            meeting: self.meeting,
            recovery_receipts: &self.meeting.recovery_receipts,
            line_commitments: &self.meeting.line_commitments,
        }
        .serialize(serializer)
    }
}

/// Reads at most `limit` bytes of a regular file.
fn read_bounded(path: &Path, limit: u64) -> Option<Vec<u8>> {
    try_read_bounded(path, limit).ok().flatten()
}

/// All of a regular file, or `None` if it is no such file or over `limit`.
fn try_read_bounded(path: &Path, limit: u64) -> std::io::Result<Option<Vec<u8>>> {
    let file = fs::File::open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() || meta.len() > limit {
        return Ok(None);
    }
    let mut bytes = Vec::new();
    file.take(limit + 1).read_to_end(&mut bytes)?;
    Ok((bytes.len() as u64 <= limit).then_some(bytes))
}

/// A file's format version, if it states one.
fn version_of(value: &Value) -> Option<u64> {
    value.get("version").and_then(Value::as_u64)
}

/// What one meeting file gave.
#[derive(Debug, PartialEq)]
enum Found {
    Meeting(Box<Meeting>),
    Newer,
    Unreadable,
}

fn read_meeting(path: &Path, id: &str) -> Found {
    let mut found = read_bounded(path, MAX_MEETING_BYTES)
        .map_or(Found::Unreadable, |bytes| parse_meeting(&bytes, id));
    if let (Found::Meeting(meeting), Some(dir)) = (&mut found, path.parent()) {
        meeting.content.find_pictures(dir);
    }
    found
}

fn parse_meeting(bytes: &[u8], id: &str) -> Found {
    let Ok(value) = serde_json::from_slice::<Value>(bytes) else {
        return Found::Unreadable;
    };
    match version_of(&value) {
        Some(VERSION) => {}
        Some(version) if version > VERSION => return Found::Newer,
        _ => return Found::Unreadable,
    }
    match serde_json::from_value::<Meeting>(value).map(|mut meeting| {
        meeting.content.normalize_timing();
        meeting
    }) {
        Ok(mut meeting)
            if meeting.id == id
                && meeting.recovery_receipts.len() <= MAX_MEETINGS
                && meeting.recovery_receipts.iter().all(|id| valid_id(id))
                && meeting
                    .recovery_receipts
                    .iter()
                    .collect::<std::collections::HashSet<_>>()
                    .len()
                    == meeting.recovery_receipts.len()
                && valid_title(&meeting.title).as_deref() == Ok(meeting.title.as_str())
                && meeting
                    .folder
                    .as_deref()
                    .is_none_or(|folder| valid_folder_name(folder).as_deref() == Ok(folder))
                && meeting.content.valid() =>
        {
            meeting.content.normalize_cue_history();
            meeting.bound_line_commitments();
            Found::Meeting(Box::new(meeting))
        }
        _ => Found::Unreadable,
    }
}

#[cfg(unix)]
fn owner_only_dir(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(path)?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o700))
}

#[cfg(not(unix))]
fn owner_only_dir(path: &Path) -> std::io::Result<()> {
    fs::create_dir_all(path)
}

#[cfg(test)]
thread_local! { static FAIL_COMMIT: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) }; }

/// An owner-only replacement, fully written and synced but not published.
/// Dropping it after any failure leaves the destination untouched.
struct PreparedWrite {
    destination: PathBuf,
    temporary: PathBuf,
}

impl PreparedWrite {
    fn new(path: &Path, bytes: &[u8]) -> std::io::Result<Self> {
        Self::with_writer(path, |file| {
            #[cfg(test)]
            let bytes = if path.ends_with(RECOVERY) {
                // Late enough that the first part holds the words.
                let (first, rest) = bytes.split_at(bytes.len().saturating_sub(20));
                file.write_all(first)?;
                recovery_guard::interrupt("partway through the recovery copy");
                rest
            } else {
                bytes
            };
            file.write_all(bytes)?;
            file.sync_all()
        })
    }

    fn with_writer(
        path: &Path,
        write: impl FnOnce(&mut fs::File) -> std::io::Result<()>,
    ) -> std::io::Result<Self> {
        let directory = path
            .parent()
            .ok_or_else(|| std::io::Error::other("no folder"))?;
        owner_only_dir(directory)?;
        let name = path
            .file_name()
            .ok_or_else(|| std::io::Error::other("no file name"))?
            .to_string_lossy();
        let prepared = Self {
            destination: path.to_path_buf(),
            temporary: directory.join(format!(".{name}.{}.tmp", std::process::id())),
        };
        let mut options = fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        #[cfg(feature = "native-acceptance-host")]
        let mut file = crate::native_acceptance::primary_open(path, &prepared.temporary, || {
            options.open(&prepared.temporary)
        })?;
        #[cfg(not(feature = "native-acceptance-host"))]
        let mut file = options.open(&prepared.temporary)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            file.set_permissions(fs::Permissions::from_mode(0o600))?;
        }
        write(&mut file)?;
        Ok(prepared)
    }

    fn commit(self) -> std::io::Result<()> {
        #[cfg(test)]
        if FAIL_COMMIT.with(|slot| {
            let mut slot = slot.borrow_mut();
            if slot.as_ref() == Some(&self.destination) {
                slot.take();
                true
            } else {
                false
            }
        }) {
            return Err(std::io::Error::other("fictional canonical rename failure"));
        }
        #[cfg(test)]
        if self.destination.ends_with(RECOVERY) {
            recovery_guard::interrupt("before the recovery copy is in place");
        }
        fs::rename(&self.temporary, &self.destination)
    }
}

impl Drop for PreparedWrite {
    fn drop(&mut self) {
        // A crash runs no cleanup.
        #[cfg(test)]
        if std::thread::panicking() {
            return;
        }
        let _ = fs::remove_file(&self.temporary);
    }
}

/// Replaces `path` with `bytes` atomically, owner-only.
fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    PreparedWrite::new(path, bytes)?.commit()
}

fn render<T: Serialize>(value: &T) -> Vec<u8> {
    let mut bytes = serde_json::to_vec_pretty(value).expect("history serializes");
    bytes.push(b'\n');
    bytes
}

#[cfg(test)]
thread_local! { static INDEX_LIMIT: std::cell::Cell<u64> = const { std::cell::Cell::new(MAX_INDEX_BYTES) }; }

/// The list as it is stored, or `None` if no reader would take it: it must
/// then not be written.
fn render_index(index: &IndexFile) -> Option<Vec<u8>> {
    let limit = MAX_INDEX_BYTES;
    #[cfg(test)]
    let limit = limit.min(INDEX_LIMIT.get());
    let bytes = render(index);
    (bytes.len() as u64 <= limit).then_some(bytes)
}

/// Whether this launch is a lab run. Uses the settings file's guard so both
/// follow the exact same launch settings. Debug builds only; a release build
/// has no lab runs.
fn lab_run() -> bool {
    crate::settings::lab_run()
}

/// The live session in progress, written as it goes, so a crash or a quit
/// mid-meeting does not lose its transcript. Removed once the meeting is
/// kept or the person decides; offered back at the next launch otherwise.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Recovery {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The kept meeting a resumed session continues, if there is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kept_id: Option<String>,
    pub content: Content,
    /// The session's local audio recording folder (under `.recording`) and
    /// where it starts in the meeting, when it was being recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recording: Option<RecoveredAudio>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecoveredAudio {
    pub folder: String,
    pub offset_ms: u64,
}

impl Recovery {
    /// A copy that only says where the audio of kept meeting `id`, saved as
    /// `content`, waits. It holds none of the meeting's text, and is never
    /// offered. `later` is where the recording's later parts start: each
    /// begins where the meeting was resumed, which is what a gap says.
    fn audio_only(id: &str, content: &Content, recording: RecoveredAudio, later: &[u64]) -> Self {
        let resumed = |at: &u64| Gap {
            at_ms: *at,
            until_ms: *at,
            reason: None,
        };
        Self {
            title: None,
            kept_id: Some(id.to_owned()),
            content: Content {
                recording_ids: content.recording_ids.clone(),
                started_at_ms: content.started_at_ms,
                duration_ms: content.duration_ms,
                sources: content.sources,
                gaps: later.iter().take(MAX_GAPS).map(resumed).collect(),
                ..Content::default()
            },
            recording: Some(recording),
        }
    }

    /// Whether `audio_only` made this copy. A session's own copy, however
    /// little was said, always states whether its transcript was cut. Every
    /// build that records audio writes that, and this needs no look at the
    /// meeting, which may be unreadable.
    fn is_audio_only(&self) -> bool {
        self.recording.is_some()
            && self.kept_id.is_some()
            && self.content.transcript_cut.is_none()
            && self.content.transcript.is_empty()
            && self.content.notes.is_empty()
            && self.content.focus.is_empty()
    }

    /// Where the parts start that this copy knows were recorded.
    fn audio_starts(&self) -> Vec<u64> {
        let first = self.recording.iter().map(|audio| audio.offset_ms);
        // Any other copy's gaps also stand for parts without audio.
        let later = self.content.gaps.iter().filter(|_| self.is_audio_only());
        first.chain(later.map(|gap| gap.until_ms)).collect()
    }

    /// The meeting's start, then the recording's place in it.
    fn starts_at(&self) -> (u64, u64) {
        let offset = self.recording.as_ref().map_or(0, |audio| audio.offset_ms);
        (self.content.started_at_ms, offset)
    }

    fn into_offer(mut self) -> Self {
        if let Some(history) = &mut self.content.cue_outcome_history {
            history.recover();
        }
        self
    }

    /// Whether this copy on disk is the one that `offer` shows. A screen can
    /// be removed from the copy while the offer is on screen or being
    /// answered, so their screens are not compared.
    fn is_offered_as(&self, offer: &Self) -> bool {
        let mut copy = self.clone().into_offer();
        copy.content.screens.clone_from(&offer.content.screens);
        copy == *offer
    }

    fn valid(&self) -> bool {
        self.content.valid()
            && self
                .title
                .as_deref()
                .is_none_or(|title| valid_title(title).as_deref() == Ok(title))
            && self.kept_id.as_deref().is_none_or(valid_id)
            && self
                .recording
                .as_ref()
                .is_none_or(|audio| valid_id(&audio.folder))
    }
}

#[derive(Serialize)]
struct RecoveryFileOut<'a> {
    version: u64,
    #[serde(flatten)]
    recovery: &'a Recovery,
}

mod commitments;
mod deletions;
mod first_save;
mod line_commitments;
mod missing_audio;
mod ownership;
pub(crate) use ownership::LetGo;
mod recording_lock;
mod recovery_guard;
#[cfg(test)]
pub(crate) use recovery_guard::interrupt;
mod removed_commitment;
mod resumed_audio;
pub(crate) use resumed_audio::{real_dir, Attached};
mod calendar_series;
mod next_call;
mod screen_pictures;
mod screens;
pub(crate) use screens::Opened;
mod search;
mod series;
mod shared;
pub(crate) use shared::SharedReader;
mod series_changes;
use calendar_series::StoredCalendarSeries;
pub use calendar_series::{CalendarSeriesOffer, MAX_CALENDAR_SERIES, MAX_CALENDAR_SERIES_MEETINGS};
pub use commitments::{
    CommitmentCorrection, CommitmentFilter, CommitmentId, CommitmentRecord, CommitmentSourceRef,
    CommitmentStatus, CommitmentsListing, ConfirmCommitmentInput, ConfirmedCommitment,
    UpdateCommitmentInput, MAX_COMMITMENTS_PER_MEETING, MAX_COMMITMENT_DUE_CHARS,
    MAX_COMMITMENT_OWNER_CHARS, MAX_COMMITMENT_SOURCES, MAX_COMMITMENT_SOURCE_TEXT_CHARS,
    MAX_COMMITMENT_TEXT_CHARS,
};
use deletions::{Deleted, DeletionEpoch, DeletionState};
pub use line_commitments::KeepLineCommitmentInput;
use line_commitments::LineCommitment;
pub use removed_commitment::CommitmentUndo;
mod playback;
use next_call::StoredChoice;
pub use next_call::{
    ChosenQuestion, NextCallChoice, NextCallCleared, NextCallGone, NextCallListing, NextCallRow,
    SeriesChosen, MAX_NEXT_CALL,
};
pub use series::{
    valid_series_name, LooseEndCitation, LooseEndItem, LooseEndSection, LooseEndSourceKind,
    MeetingRef, Series, SeriesListing, SeriesLooseEnds, SeriesMeetingEntry, SeriesReadProvenance,
    MAX_SERIES, MAX_SERIES_MEMBERS, MAX_SERIES_NAME_CHARS, SERIES_VERSION,
    SOURCE_UNVERIFIED_AFTER_DELETION_MESSAGE,
};
use series_changes::StoredSeries;
pub use series_changes::{SeriesChange, SeriesChangeSide, MAX_SERIES_CHANGES};

/// Auxiliary outcome; primary failures are still returned as `Error`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WriteOutcome {
    pub diagnostic_unavailable: Option<crate::cue_outcome_history::Issue>,
    complete_evidence: bool,
}

impl WriteOutcome {
    fn diagnostic_bearing(self) -> bool {
        self.complete_evidence || self.diagnostic_unavailable.is_some()
    }
}

/// What becomes of a change that reached the meeting's own file when the list
/// could not be written after it.
#[derive(Clone, Copy, PartialEq)]
enum Unlisted {
    /// The file is put back as it was, and the error is reported. If the disk
    /// refuses that too, it is `Saved`.
    Undo,
    /// It is saved. Every reader takes the text from the meeting's file, and
    /// the list catches up when this meeting next changes.
    Saved,
}

/// The kept meetings and most recent completed diagnostic write for this launch.
pub struct Store {
    root: Option<PathBuf>,
    deletion_epoch: DeletionEpoch,
    deletion_counter: AtomicU64,
    series_repair_failed: AtomicBool,
    availability: Mutex<Availability>,
    captures: Mutex<ownership::Captures>,
    recording_locks: recording_lock::Held,
    pictures: screen_pictures::Waiting,
    refused_saves: Mutex<Vec<first_save::Refused>>,
    /// The last commitment removed, for Undo. In memory only.
    removed_commitment: Mutex<Option<removed_commitment::Removed>>,
    /// Serializes every change, so two writes never interleave.
    lock: Mutex<()>,
    question_withdrawal: Mutex<Option<(String, Arc<AtomicBool>)>>,
    /// A follow-up drafted from marks that Send accepted. Apart from the
    /// question's, because a changed mark withdraws this and nothing else.
    draft_withdrawal: Mutex<Option<(String, Arc<AtomicBool>)>>,
    notes_withdrawal: Mutex<Option<(String, Arc<AtomicBool>)>>,
    cue_history_issue: Mutex<Option<crate::cue_outcome_history::Issue>>,
    audio_metadata: Arc<playback::MetadataState>,
}

/// Publication fence for a saved ID's process-local model allowance.
/// Callbacks must be infallible and do no network/key/async work.
pub(crate) trait KeepPublication {
    fn committed(&mut self) {}
    fn proven_unpublished(&mut self) {}
}
impl KeepPublication for () {}

impl Store {
    /// The history in `root` (the `meetings` folder), or none when there is
    /// nowhere to keep it. In a lab run nothing is read or written.
    pub fn open(root: Option<PathBuf>, lab_run: bool) -> Self {
        let (root, availability) = match (lab_run, root) {
            (true, _) => (None, Availability::LabRun),
            (false, None) => (None, Availability::Unavailable),
            (false, Some(root)) => (Some(root), Availability::On),
        };
        let deletion_epoch = if let Some(path) = &root {
            let _ = Deleted::launch(path);
            match Deleted::read(path) {
                Ok(record) => record.deletion_epoch(),
                Err(_) => DeletionEpoch::Damaged,
            }
        } else {
            DeletionEpoch::Known(None)
        };
        let store = Self {
            root,
            deletion_epoch,
            deletion_counter: AtomicU64::new(0),
            series_repair_failed: AtomicBool::new(false),
            availability: Mutex::new(availability),
            captures: Mutex::default(),
            recording_locks: recording_lock::Held::default(),
            pictures: screen_pictures::Waiting::default(),
            refused_saves: Mutex::default(),
            removed_commitment: Mutex::default(),
            lock: Mutex::new(()),
            question_withdrawal: Mutex::new(None),
            draft_withdrawal: Mutex::new(None),
            notes_withdrawal: Mutex::new(None),
            cue_history_issue: Mutex::new(None),
            audio_metadata: Arc::new(playback::MetadataState::new()),
        };
        if let Some(path) = store.root.as_deref() {
            let _ = store.reconcile_series_locked(path);
        }
        store
    }

    /// The store for the running app, in its Application Support directory.
    pub fn for_app(app: &tauri::AppHandle) -> Self {
        use tauri::Manager;
        let root = app.path().app_data_dir().ok().map(|dir| dir.join(DIR));
        Self::open(root, lab_run())
    }

    /// Called only inside with_question_snapshot: registration and mutation
    /// share the store lock, while withdrawing a request never waits on it.
    pub(crate) fn track_question(&self, id: &str, flag: Arc<AtomicBool>) -> Result<(), Error> {
        let Ok(mut active) = self.question_withdrawal.lock() else {
            flag.store(true, Ordering::Release);
            return Err(Error::Unreadable);
        };
        if let Some((_, old)) = active.replace((id.into(), flag)) {
            old.store(true, Ordering::Release);
        }
        Ok(())
    }

    /// As `track_question`, for a follow-up drafted from marks: an edit or a
    /// deletion withdraws it, and so does a changed mark of that meeting.
    pub(crate) fn track_draft(&self, id: &str, flag: Arc<AtomicBool>) -> Result<(), Error> {
        let Ok(mut active) = self.draft_withdrawal.lock() else {
            flag.store(true, Ordering::Release);
            return Err(Error::Unreadable);
        };
        if let Some((_, old)) = active.replace((id.into(), flag)) {
            old.store(true, Ordering::Release);
        }
        Ok(())
    }

    /// A mark of `id` is about to change. A draft on its way was reviewed
    /// with the marks as they were, so it does not go out. A question holds
    /// nothing about marks and is left alone.
    fn withdraw_draft(&self, id: &str) {
        if let Ok(mut active) = self.draft_withdrawal.lock() {
            if let Some((_, flag)) = active.take_if(|(selected, _)| selected == id) {
                flag.store(true, Ordering::Release);
            }
        }
    }

    /// Under the store snapshot guard, independently of Ask's cancellation.
    pub(crate) fn track_notes(&self, id: &str, flag: Arc<AtomicBool>) -> Result<(), Error> {
        let Ok(mut active) = self.notes_withdrawal.lock() else {
            flag.store(true, Ordering::Release);
            return Err(Error::Unreadable);
        };
        if let Some((_, old)) = active.replace((id.into(), flag)) {
            old.store(true, Ordering::Release);
        }
        Ok(())
    }

    /// Transport has settled. Detach only its exact flag, so subsequent
    /// source writes cannot invalidate an already accepted review draft merely
    /// because a canonical write was attempted and failed unchanged.
    pub(crate) fn untrack_notes(&self, flag: &Arc<AtomicBool>) {
        if let Ok(mut active) = self.notes_withdrawal.lock() {
            if active
                .as_ref()
                .is_some_and(|(_, tracked)| Arc::ptr_eq(tracked, flag))
            {
                active.take();
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn fail_next_summary_commit_for_test(&self, id: &str) {
        FAIL_COMMIT.with(|slot| {
            *slot.borrow_mut() = Some(Self::meeting_path(self.root.as_ref().unwrap(), id))
        });
    }

    #[cfg(test)]
    pub(crate) fn fail_next_index_commit_for_test(&self) {
        FAIL_COMMIT.with(|slot| *slot.borrow_mut() = Some(self.root.as_ref().unwrap().join(INDEX)));
    }

    #[cfg(all(test, unix))]
    pub(crate) fn fail_next_checkpoint_for_test(&self) {
        FAIL_COMMIT
            .with(|slot| *slot.borrow_mut() = Some(self.root.as_ref().unwrap().join(RECOVERY)));
    }

    fn withdraw_question(&self, id: Option<&str>) {
        for withdrawal in [
            &self.question_withdrawal,
            &self.draft_withdrawal,
            &self.notes_withdrawal,
        ] {
            let Ok(mut active) = withdrawal.lock() else {
                continue;
            };
            if active
                .as_ref()
                .is_some_and(|(selected, _)| id.is_none_or(|id| id == selected))
            {
                if let Some((_, flag)) = active.take() {
                    flag.store(true, Ordering::Release);
                }
            }
        }
    }

    /// The `meetings` folder, if there is one for this launch.
    pub fn folder(&self) -> Option<&Path> {
        self.root.as_deref()
    }

    pub fn availability(&self) -> Availability {
        self.availability
            .lock()
            .map(|value| *value)
            .unwrap_or(Availability::Unavailable)
    }

    fn set_availability(&self, value: Availability) {
        if let Ok(mut current) = self.availability.lock() {
            *current = value;
        }
    }

    fn index_path(root: &Path) -> PathBuf {
        root.join(INDEX)
    }

    fn meeting_path(root: &Path, id: &str) -> PathBuf {
        root.join(id).join(MEETING)
    }

    /// The index's entries, folders, and series, or `Newer`/`Unavailable`. A
    /// missing index is an empty history.
    pub(super) fn read_index_data(&self, root: &Path) -> Result<IndexData, Availability> {
        let path = Self::index_path(root);
        if !path.try_exists().map_err(|_| Availability::Unavailable)? {
            return Ok(IndexData::default());
        }
        let bytes = read_bounded(&path, MAX_INDEX_BYTES).ok_or(Availability::Unavailable)?;
        let value: Value = serde_json::from_slice(&bytes).map_err(|_| Availability::Unavailable)?;
        match version_of(&value) {
            Some(VERSION) => {}
            Some(version) if version > VERSION => return Err(Availability::Newer),
            _ => return Err(Availability::Unavailable),
        }
        let index: IndexFile =
            serde_json::from_value(value).map_err(|_| Availability::Unavailable)?;
        if index
            .series_version
            .is_some_and(|version| version > SERIES_VERSION)
        {
            return Err(Availability::Newer);
        }
        let mut seen = std::collections::HashSet::new();
        let deleted = Deleted::read(root).unwrap_or_default();
        let mut meetings: Vec<Summary> = index
            .meetings
            .into_iter()
            .filter(|entry| {
                valid_id(&entry.id) && !deleted.contains(&entry.id) && seen.insert(entry.id.clone())
            })
            .filter(|entry| valid_title(&entry.title).as_deref() == Ok(entry.title.as_str()))
            .map(|mut entry| {
                entry.folder = entry
                    .folder
                    .as_deref()
                    .and_then(|folder| valid_folder_name(folder).ok());
                entry
            })
            .take(MAX_MEETINGS)
            .collect();
        meetings.sort_by(|a, b| b.started_at_ms.cmp(&a.started_at_ms).then(a.id.cmp(&b.id)));
        let ranks: std::collections::HashMap<&str, usize> = index
            .order
            .iter()
            .enumerate()
            .rev()
            .map(|(rank, id)| (id.as_str(), rank))
            .collect();
        meetings.sort_by_key(|meeting| {
            ranks
                .get(meeting.id.as_str())
                .copied()
                .unwrap_or(usize::MAX)
        });
        let mut seen_folders = std::collections::HashSet::new();
        let folders = index
            .folders
            .into_iter()
            .filter_map(|folder| valid_folder_name(&folder).ok())
            .filter(|folder| seen_folders.insert(folder.to_lowercase()))
            .take(MAX_FOLDERS)
            .collect();
        let live_ids: std::collections::HashSet<&str> =
            meetings.iter().map(|entry| entry.id.as_str()).collect();
        let stated_series: std::collections::HashSet<String> = index
            .series
            .iter()
            .map(|series| series.links.id.clone())
            .collect();
        let (series, needs_series_repair) =
            series::sanitize_series_list(index.series, &live_ids, &deleted);
        let calendar_series = calendar_series::sanitize(
            index.calendar_series,
            &live_ids,
            &deleted,
            &stated_series,
            &series,
        );
        // A choice never outlives its meeting or the link it was ticked
        // under. This only leaves it out: it asks for no repair write.
        let mut next_call = index.next_call;
        next_call::prune(&mut next_call, &series, |id| {
            meetings.iter().any(|entry| entry.id == id)
        });
        Ok(IndexData {
            meetings,
            folders,
            series,
            calendar_series,
            next_call,
            needs_series_repair,
        })
    }

    /// The root and current index data for a change, refusing a newer history.
    fn writable(&self) -> Result<(PathBuf, IndexData), Error> {
        let root = self.root.clone().ok_or(Error::Off)?;
        self.ensure_current_deletion_epoch(&root)?;
        match self.read_index_data(&root) {
            Ok(data) => {
                self.set_availability(Availability::On);
                Ok((root, data))
            }
            Err(Availability::Newer) => {
                self.set_availability(Availability::Newer);
                Err(Error::Newer)
            }
            // A damaged index is never silently replaced: its meetings are
            // still on disk. Delete all clears it.
            Err(_) => Err(Error::Unreadable),
        }
    }

    /// A list too large to be read back is refused like any other failed write.
    fn prepare_index_data(root: &Path, data: &IndexData) -> Result<PreparedWrite, Error> {
        Self::prepare_index_if_it_fits(root, data)?.ok_or(Error::Write)
    }

    /// `None` when the list is too large to be read back.
    fn prepare_index_if_it_fits(
        root: &Path,
        data: &IndexData,
    ) -> Result<Option<PreparedWrite>, Error> {
        render_index(&IndexFile {
            version: VERSION,
            meetings: data.meetings.clone(),
            order: data.meetings.iter().map(|entry| entry.id.clone()).collect(),
            folders: data.folders.clone(),
            series_version: (!data.series.is_empty()).then_some(SERIES_VERSION),
            series: data.series.clone(),
            calendar_series: data.calendar_series.clone(),
            next_call: data.next_call.clone(),
        })
        .map(|bytes| PreparedWrite::new(&Self::index_path(root), &bytes))
        .transpose()
        .map_err(|_| Error::Write)
    }

    pub(super) fn write_index_data(root: &Path, data: &IndexData) -> Result<(), Error> {
        Self::prepare_index_data(root, data)?
            .commit()
            .map_err(|_| Error::Write)
    }

    /// Outcome of the latest diagnostic-bearing completed write, not an
    /// assessment of a selected meeting or all stored meetings.
    pub fn cue_outcome_history_issue(&self) -> Option<crate::cue_outcome_history::Issue> {
        self.cue_history_issue.lock().ok().and_then(|issue| *issue)
    }

    fn record_cue_history_outcome(&self, outcome: WriteOutcome) {
        if outcome.diagnostic_bearing() {
            if let Ok(mut issue) = self.cue_history_issue.lock() {
                *issue = outcome.diagnostic_unavailable;
            }
        }
    }

    fn render_meeting(meeting: &mut Meeting) -> Result<(Vec<u8>, WriteOutcome), Error> {
        meeting.content.normalize_cue_history();
        let mut outcome = WriteOutcome {
            complete_evidence: meeting
                .content
                .cue_outcome_history
                .as_ref()
                .is_some_and(|h| h.unavailable.is_none()),
            diagnostic_unavailable: meeting
                .content
                .cue_outcome_history
                .as_ref()
                .and_then(|h| h.unavailable),
        };
        let mut bytes = render(&MeetingFileOut {
            version: VERSION,
            meeting,
        });
        if meeting.content.shed_screens(bytes.len(), MAX_MEETING_BYTES) {
            bytes = render(&MeetingFileOut {
                version: VERSION,
                meeting,
            });
        }
        if bytes.len() as u64 > MAX_MEETING_BYTES && meeting.content.cue_outcome_history.is_some() {
            meeting.content.cue_outcome_history = None;
            outcome.complete_evidence = false;
            outcome.diagnostic_unavailable = Some(crate::cue_outcome_history::Issue::Size);
            bytes = render(&MeetingFileOut {
                version: VERSION,
                meeting,
            });
        }
        if bytes.len() as u64 > MAX_MEETING_BYTES {
            return Err(Error::Invalid);
        }
        Ok((bytes, outcome))
    }

    fn write_meeting(root: &Path, meeting: &mut Meeting) -> Result<WriteOutcome, Error> {
        let (bytes, outcome) = Self::render_meeting(meeting)?;
        write_atomic(&Self::meeting_path(root, &meeting.id), &bytes).map_err(|_| Error::Write)?;
        Ok(outcome)
    }

    /// The kept meetings, newest first, matching `query` (every word, in the
    /// title, folder or text, ignoring case) when one is given.
    pub fn list(&self, query: Option<&str>) -> Listing {
        let _guard = self.lock.lock();
        let availability = self.availability();
        let Some(root) = self.root.clone() else {
            return Listing {
                availability,
                meetings: vec![],
                folders: vec![],
                unreadable: 0,
                open_commitments: 0,
                search_words: vec![],
                found: vec![],
            };
        };
        let index_data = match self.read_index_data(&root) {
            Ok(data) => {
                self.set_availability(Availability::On);
                data
            }
            Err(availability) => {
                if availability == Availability::Newer {
                    self.set_availability(Availability::Newer);
                }
                return Listing {
                    availability: self.availability(),
                    meetings: vec![],
                    folders: vec![],
                    unreadable: usize::from(availability != Availability::Newer),
                    open_commitments: 0,
                    search_words: vec![],
                    found: vec![],
                };
            }
        };
        let (entries, folders) = (index_data.meetings, index_data.folders);
        let words = search::words_of(
            &query
                .unwrap_or_default()
                .chars()
                .take(MAX_QUERY_CHARS)
                .collect::<String>(),
        );
        let mut meetings = Vec::new();
        let mut found = Vec::new();
        let mut open_commitments = 0;
        let mut unreadable =
            Self::unresolved_count(&root, &entries) + first_save::waiting_count(&root, &entries);
        for entry in entries {
            match read_meeting(&Self::meeting_path(&root, &entry.id), &entry.id) {
                Found::Meeting(mut meeting) => {
                    // The atomic index is the folder commit point. A refused
                    // or interrupted write may leave another file copy.
                    meeting.folder = entry.folder;
                    open_commitments += meeting.open_commitments();
                    if words.is_empty() || meeting.matches(&words) {
                        if !words.is_empty() && found.len() < search::MAX_PLACED_MEETINGS {
                            found.push(meeting.found_in(&words));
                        }
                        meetings.push(meeting.summary());
                    }
                }
                Found::Newer | Found::Unreadable => unreadable += 1,
            }
        }
        Listing {
            availability: Availability::On,
            meetings,
            folders,
            unreadable,
            open_commitments,
            search_words: words,
            found,
        }
    }

    /// One kept meeting, read in full.
    pub fn open_meeting(&self, id: &str) -> Result<Meeting, Error> {
        if !valid_id(id) {
            return Err(Error::Missing);
        }
        let _guard = self.lock.lock();
        self.open_meeting_locked(id)
    }

    /// Whether no change or snapshot holds the store's lock now.
    #[cfg(test)]
    pub(crate) fn lock_free(&self) -> bool {
        self.lock.try_lock().is_ok()
    }

    /// Short snapshot/acceptance work under the mutation lock, never network I/O.
    pub(crate) fn with_question_snapshot<T>(
        &self,
        id: &str,
        revision: u64,
        work: impl FnOnce(&Meeting) -> T,
    ) -> Result<T, Error> {
        if !valid_id(id) {
            return Err(Error::Missing);
        }
        let _guard = self.lock.lock().map_err(|_| Error::Unreadable)?;
        let meeting = self.open_meeting_locked(id)?;
        if meeting.revision != revision {
            return Err(Error::Invalid);
        }
        Ok(work(&meeting))
    }

    fn open_meeting_locked(&self, id: &str) -> Result<Meeting, Error> {
        let root = self.root.clone().ok_or(Error::Off)?;
        let folder = match self.read_index_data(&root) {
            Ok(index_data) => {
                index_data
                    .meetings
                    .into_iter()
                    .find(|entry| entry.id == id)
                    .ok_or(Error::Missing)?
                    .folder
            }
            Err(Availability::Newer) => return Err(Error::Newer),
            Err(_) => return Err(Error::Unreadable),
        };
        match read_meeting(&Self::meeting_path(&root, id), id) {
            Found::Meeting(mut meeting) => {
                meeting.folder = folder;
                Ok(*meeting)
            }
            Found::Newer => Err(Error::Newer),
            Found::Unreadable => Err(Error::Unreadable),
        }
    }

    /// Keeps a new meeting. The meeting's file is written before the index,
    /// so a failure part-way leaves the list as it was. After a crash
    /// part-way, the next launch finishes it (`first_save`).
    pub fn keep(&self, title: &str, content: Content) -> Result<Summary, Error> {
        self.keep_with_publication(title, content, |_| Ok(()))
    }

    pub(crate) fn keep_with_publication<P: KeepPublication>(
        &self,
        title: &str,
        content: Content,
        bind: impl FnOnce(&str) -> Result<P, Error>,
    ) -> Result<Summary, Error> {
        self.publish_copy(title, content, None, bind)
    }

    /// As `publish`. The pictures that wait for the meeting then join it.
    fn publish_copy<P: KeepPublication>(
        &self,
        title: &str,
        content: Content,
        reviewed: Option<(&str, Option<&RecoveredAudio>)>,
        bind: impl FnOnce(&str) -> Result<P, Error>,
    ) -> Result<Summary, Error> {
        let pictures = content.screens.iter().any(|s| s.picture.is_some());
        let ids = screens::ids(&content.screens);
        let summary = self.publish(title, content, reviewed, bind)?;
        if pictures {
            self.settle_new_pictures(&summary.id, &ids);
        }
        Ok(summary)
    }

    fn publish<P: KeepPublication>(
        &self,
        title: &str,
        mut content: Content,
        reviewed: Option<(&str, Option<&RecoveredAudio>)>,
        bind: impl FnOnce(&str) -> Result<P, Error>,
    ) -> Result<Summary, Error> {
        content.normalize_timing();
        let title = valid_title(title)?;
        if !content.valid() {
            return Err(Error::Invalid);
        }
        let _guard = self.lock.lock().map_err(|_| Error::Unreadable)?;
        let (root, mut index_data) = self.writable()?;
        let reviewed_id = reviewed.map(|(id, _)| id);
        if let Some(id) = reviewed_id {
            if let Some(entry) = index_data.meetings.iter().find(|entry| entry.id == id) {
                return Ok(entry.clone());
            }
        } else {
            self.check_capture(&root, &content)?;
            self.clear_refused_saves(&root, &content.recording_ids)?;
        }
        if index_data.meetings.len() >= MAX_MEETINGS {
            return Err(Error::Full);
        }
        // The first Keep ever has no list yet. Finishing an interrupted one
        // needs the list as it was before, so an empty one comes first.
        if reviewed_id.is_some() && !Self::index_path(&root).exists() {
            Self::write_index_data(&root, &index_data)?;
        }
        let mut meeting = Meeting {
            recovery_receipts: Vec::new(),
            line_commitments: Vec::new(),
            id: match reviewed_id {
                Some(id) => id.to_owned(),
                None => new_id()?,
            },
            title,
            revision: 1,
            folder: None,
            archived: false,
            shared_with_ai_apps: false,
            content,
        };
        let (bytes, outcome) = Self::render_meeting(&mut meeting)?;
        let summary = meeting.summary();
        index_data.meetings.insert(0, summary.clone());
        // Capacity/divergence refusal precedes every disk write. Saved readers
        // acquire these same guards in this order and cannot allocate a second
        // allowance in the publication gap.
        let mut publication = bind(&meeting.id)?;
        // True if another copy of the app has finished this save by now.
        let saved_after_all =
            || reviewed_id.is_none() && self.take_back_first_save(&root, &meeting);
        let prepared = (|| {
            // A queued copy names its own destination, which marks it.
            if reviewed_id.is_none() {
                Self::mark_first_save(&root, &meeting, &bytes)?;
            }
            let content = PreparedWrite::new(&Self::meeting_path(&root, &meeting.id), &bytes)
                .map_err(|_| Error::Write)?;
            #[cfg(test)]
            recovery_guard::interrupt("before the first save's list is prepared");
            let index = Self::prepare_index_data(&root, &index_data)?;
            Ok::<_, Error>((content, index))
        })();
        let (content, index) = match prepared {
            Ok(prepared) => prepared,
            Err(error) => {
                if saved_after_all() {
                    publication.committed();
                    self.record_cue_history_outcome(outcome);
                    return Ok(summary);
                }
                // Neither canonical rename has been attempted.
                publication.proven_unpublished();
                return Err(error);
            }
        };
        self.withdraw_question(Some(&meeting.id));
        // Once a canonical commit is attempted, retain the allowance on error
        // or panic rather than risk reallocation after ambiguous publication.
        if let Some(id) = reviewed_id {
            Self::record_intent(&root, id, &bytes)?;
            #[cfg(test)]
            recovery_guard::interrupt("after a queued copy's intent");
        }
        if content.commit().is_err() {
            if let Some(id) = reviewed_id {
                let _ = fs::remove_file(root.join(id).join(".keep-intent"));
            }
            if saved_after_all() {
                publication.committed();
                self.record_cue_history_outcome(outcome);
                return Ok(summary);
            }
            return Err(Error::Write);
        }
        #[cfg(test)]
        if reviewed.is_some() {
            recovery_guard::interrupt("before standalone attachment");
        }
        #[cfg(test)]
        recovery_guard::interrupt("after the first save's file");
        // Attach before publication. Until the index commits, the audio
        // belongs to the undecided copy and must survive a failed Keep.
        let staged = reviewed
            .and_then(|(_, audio)| audio)
            .map(|audio| {
                let dir = self.recording_dir(&audio.folder).ok_or(Error::Invalid)?;
                if !self.recording_present(&dir)? {
                    return Ok(None);
                }
                let part = self.attach_audio_locked(&meeting.id, &dir, audio.offset_ms)?;
                Ok(Some((part, dir)))
            })
            .transpose();
        let expected_audio = reviewed.and_then(|(_, audio)| audio);
        let path = Self::meeting_path(&root, &meeting.id);
        let moved = staged
            .inspect_err(|_| {
                // No rename succeeded. Retain the source and permit retry.
                if fs::remove_file(&path).is_ok() {
                    let _ = fs::remove_file(root.join(&meeting.id).join(".keep-intent"));
                }
            })?
            .flatten();
        #[cfg(test)]
        if reviewed.is_some() {
            recovery_guard::interrupt("before standalone index commit");
        }
        if index.commit().is_err() {
            if saved_after_all() {
                publication.committed();
                self.record_cue_history_outcome(outcome);
                return Ok(summary);
            }
            if reviewed_id.is_none() {
                return Err(Error::Write);
            }
            // Keep the proof and body until the recording is back with
            // its pending copy. Never recursively erase an unknown part.
            if let Some((part, dir)) = &moved {
                fs::rename(part, dir).map_err(|_| Error::Write)?;
            }
            #[cfg(test)]
            if reviewed.is_some() {
                recovery_guard::interrupt("after standalone audio rollback");
            }
            fs::remove_file(path).map_err(|_| Error::Write)?;
            let destination = root.join(&meeting.id);
            let _ = fs::remove_file(destination.join(".keep-intent"));
            let _ = fs::remove_dir(destination.join(AUDIO));
            let _ = fs::remove_dir(destination);
            return Err(Error::Write);
        }
        // Index rename is the exact publication point. No fallible work or
        // allocation intervenes before this infallible notification.
        publication.committed();
        #[cfg(test)]
        recovery_guard::interrupt("after the first save's list");
        if let Some(id) = reviewed_id {
            let _ = fs::remove_file(root.join(id).join(".keep-intent"));
        } else {
            Self::first_save_listed(&root, &meeting.id);
        }
        // The recovered session was being recorded, but its folder is gone.
        if let Some(audio) = expected_audio.filter(|_| moved.is_none()) {
            let _ = self.note_missing_audio_locked(&meeting.id, audio.offset_ms);
        }
        self.record_cue_history_outcome(outcome);
        Ok(summary)
    }

    fn change_meeting(
        &self,
        id: &str,
        apply: impl FnOnce(&mut Meeting, &[String]) -> Result<(), Error>,
    ) -> Result<Meeting, Error> {
        self.change_meeting_or(Unlisted::Undo, id, apply)
    }

    fn change_meeting_or(
        &self,
        unlisted: Unlisted,
        id: &str,
        apply: impl FnOnce(&mut Meeting, &[String]) -> Result<(), Error>,
    ) -> Result<Meeting, Error> {
        if !valid_id(id) {
            return Err(Error::Missing);
        }
        let _guard = self.lock.lock();
        let (root, mut index_data) = self.writable()?;
        let Some(position) = index_data.meetings.iter().position(|entry| entry.id == id) else {
            return Err(Error::Missing);
        };
        let mut meeting = match read_meeting(&Self::meeting_path(&root, id), id) {
            Found::Meeting(meeting) => *meeting,
            Found::Newer => return Err(Error::Newer),
            Found::Unreadable => return Err(Error::Unreadable),
        };
        meeting.folder = index_data.meetings[position].folder.clone();
        apply(&mut meeting, &index_data.folders)?;
        if !meeting.content.valid() {
            return Err(Error::Invalid);
        }
        self.withdraw_question(Some(&meeting.id));
        self.write_meeting_change(&root, &mut index_data, position, &mut meeting, unlisted)?;
        Ok(meeting)
    }

    /// Writes `meeting` as changed, and then the list, whose entry at
    /// `position` is this meeting's. An error means that neither file changed.
    /// With `Unlisted::Undo`, a refused list puts the meeting's file back. If
    /// the disk refuses that too, or with `Unlisted::Saved`, the change is
    /// saved, so this succeeds: what is shown is read from that file, and the
    /// entry keeps the old revision until the next change of this meeting. Not
    /// for a folder or a place in the order, which are read from the list
    /// (`write_folder_change`). Call under the store's lock.
    fn write_meeting_change(
        &self,
        root: &Path,
        index_data: &mut IndexData,
        position: usize,
        meeting: &mut Meeting,
        unlisted: Unlisted,
    ) -> Result<(), Error> {
        let path = Self::meeting_path(root, &meeting.id);
        let before = read_bounded(&path, MAX_MEETING_BYTES).ok_or(Error::Unreadable)?;
        meeting.folder = index_data.meetings[position].folder.clone();
        meeting.revision = meeting.revision.checked_add(1).ok_or(Error::Invalid)?;
        if !meeting.content.valid() {
            return Err(Error::Invalid);
        }
        let (bytes, outcome) = Self::render_meeting(meeting)?;
        let file = PreparedWrite::new(&path, &bytes).map_err(|_| Error::Write)?;
        index_data.meetings[position] = meeting.summary();
        let index = match Self::prepare_index_data(root, index_data) {
            Err(error) if unlisted == Unlisted::Undo => return Err(error),
            index => index,
        };
        #[cfg(test)]
        recovery_guard::interrupt("before a changed meeting is in place");
        file.commit().map_err(|_| Error::Write)?;
        #[cfg(test)]
        recovery_guard::interrupt("after a changed meeting is in place");
        let listed = index.is_ok_and(|index| index.commit().is_ok());
        if !listed && unlisted == Unlisted::Undo {
            #[cfg(test)]
            recovery_guard::interrupt("before undoing an update");
            let undone = Self::put_back(&path, &before);
            #[cfg(test)]
            recovery_guard::interrupt("after undoing an update");
            if undone {
                return Err(Error::Write);
            }
        }
        self.settle_pictures(root, &meeting.id, &meeting.content.screens);
        self.record_cue_history_outcome(outcome);
        Ok(())
    }

    /// Writes a change of folders or of the order, already made in
    /// `index_data`, and the copy of it in the file of each meeting in
    /// `changed`. The list alone says which folder a meeting is in, so it goes
    /// first, once every file is prepared: an error means that no file
    /// changed. A meeting's file that the disk refuses after that keeps its
    /// old copy, which nothing reads, and its old revision. Call under the
    /// store's lock.
    fn write_folder_change(
        &self,
        root: &Path,
        index_data: &IndexData,
        changed: &mut [Meeting],
    ) -> Result<(), Error> {
        let mut files = Vec::with_capacity(changed.len());
        for meeting in changed {
            self.withdraw_question(Some(&meeting.id));
            let (bytes, outcome) = Self::render_meeting(meeting)?;
            let file = PreparedWrite::new(&Self::meeting_path(root, &meeting.id), &bytes)
                .map_err(|_| Error::Write)?;
            files.push((file, outcome));
        }
        Self::write_index_data(root, index_data)?;
        for (file, outcome) in files {
            if file.commit().is_ok() {
                self.record_cue_history_outcome(outcome);
            }
        }
        Ok(())
    }

    fn put_back(path: &Path, before: &[u8]) -> bool {
        #[cfg(test)]
        if recovery_guard::refuse_undo() {
            return false;
        }
        write_atomic(path, before).is_ok()
    }

    fn change(
        &self,
        id: &str,
        apply: impl FnOnce(&mut Meeting, &[String]) -> Result<(), Error>,
    ) -> Result<Summary, Error> {
        self.change_meeting(id, apply)
            .map(|meeting| meeting.summary())
    }

    pub fn rename(&self, id: &str, title: &str) -> Result<Summary, Error> {
        let title = valid_title(title)?;
        self.change(id, |meeting, _| {
            meeting.title = title;
            Ok(())
        })
    }

    /// Renames a diarized remote speaker in a kept meeting. Blank input or the
    /// default `"Speaker N"` label clears the custom name back to `"Speaker N"`.
    pub fn rename_speaker(&self, id: &str, speaker_id: u32, name: &str) -> Result<Meeting, Error> {
        if name.chars().any(char::is_control) {
            return Err(Error::SpeakerName);
        }
        let normalized = name.split_whitespace().collect::<Vec<_>>().join(" ");
        if chars(&normalized) > MAX_SPEAKER_CHARS {
            return Err(Error::SpeakerName);
        }
        let default = crate::engine::default_speaker_label(speaker_id);
        self.change_meeting(id, |meeting, _| {
            if !meeting
                .content
                .transcript
                .iter()
                .any(|line| line.speaker_id == Some(speaker_id))
            {
                return Err(Error::SpeakerName);
            }
            if normalized.is_empty() || normalized == default {
                meeting.content.speaker_names.remove(&speaker_id);
            } else {
                meeting.content.speaker_names.insert(speaker_id, normalized);
            }
            Ok(())
        })
    }

    /// Marks diarized speaker `from` as the same person as `into` in a kept
    /// meeting. Lines keep their own speaker; only the label they show joins.
    pub fn merge_speaker(&self, id: &str, from: u32, into: u32) -> Result<Meeting, Error> {
        self.change_meeting(id, |meeting, _| {
            let heard = |speaker: u32| {
                meeting
                    .content
                    .transcript
                    .iter()
                    .any(|line| line.speaker_id == Some(speaker))
            };
            if !heard(from) || !heard(into) {
                return Err(Error::SpeakerMerge);
            }
            meeting.content.speaker_merges =
                merge_speakers(&meeting.content.speaker_merges, from, into)
                    .ok_or(Error::SpeakerMerge)?;
            Ok(())
        })
    }

    /// Undoes `merge_speaker` for `from`: its lines show their own label again.
    pub fn unmerge_speaker(&self, id: &str, from: u32) -> Result<Meeting, Error> {
        self.change_meeting(id, |meeting, _| {
            meeting
                .content
                .speaker_merges
                .remove(&from)
                .map(|_| ())
                .ok_or(Error::SpeakerMerge)
        })
    }

    /// Save a local override, or explicitly revert to the original kept notes.
    /// Compare identity/revision and mutate under the same store lock. No provider work.
    pub fn edit_meeting_notes(
        &self,
        id: &str,
        revision: u64,
        edit: Option<String>,
    ) -> Result<Meeting, Error> {
        self.edit_meeting_notes_reviewed(id, revision, edit, |_| Ok((None, ())), |_| {})
    }

    /// Store -> caller approval guard stays held through the bounded commit.
    /// Used only by explicit saved regeneration replacement; never transport.
    pub(crate) fn edit_meeting_notes_reviewed<G>(
        &self,
        id: &str,
        revision: u64,
        edit: Option<String>,
        approve: impl FnOnce(&Meeting) -> Result<(Option<SummaryGeneration>, G), Error>,
        committed: impl FnOnce(&mut G),
    ) -> Result<Meeting, Error> {
        if !valid_id(id) {
            return Err(Error::Missing);
        }
        if edit.as_ref().is_some_and(|text| !valid_summary_edit(text)) {
            return Err(Error::SummaryEdit);
        }
        let _guard = self.lock.lock().map_err(|_| Error::Unreadable)?;
        let (root, mut index_data) = self.writable()?;
        let position = index_data
            .meetings
            .iter()
            .position(|entry| entry.id == id)
            .ok_or(Error::Missing)?;
        let mut meeting = match read_meeting(&Self::meeting_path(&root, id), id) {
            Found::Meeting(meeting) => *meeting,
            Found::Newer => return Err(Error::Newer),
            Found::Unreadable => return Err(Error::Unreadable),
        };
        if meeting.revision != revision {
            return Err(Error::Revision);
        }
        let (generation, mut approval) = approve(&meeting)?;
        if meeting.content.meeting_notes.is_none()
            && generation.is_none()
            && meeting.content.meeting_notes_generation.is_none()
        {
            return Err(Error::SummaryEdit);
        }
        meeting.folder = index_data.meetings[position].folder.clone();
        if meeting.content.meeting_notes_edit == edit && generation.is_none() {
            return Ok(meeting);
        }
        let old_effective_notes = meeting.content.effective_meeting_notes().map(str::to_owned);
        let old_notes_revision = meeting.content.effective_notes_revision();
        if let Some(generation) = generation {
            meeting.content.meeting_notes_generation = Some(generation);
        } else if edit.is_none() {
            meeting.content.meeting_notes_generation = None;
        } else if let Some(generation) = meeting.content.meeting_notes_generation.as_mut() {
            generation.person_edited =
                edit.as_deref() != Some(generation.checked_markdown.as_str());
        }
        meeting.content.meeting_notes_edit = edit;
        meeting.content.meeting_notes_original_retained = meeting.content.meeting_notes.is_some()
            || meeting.content.meeting_notes_generation.is_some();
        if meeting.content.effective_meeting_notes() != old_effective_notes.as_deref() {
            meeting.content.notes_revision =
                Some(old_notes_revision.checked_add(1).ok_or(Error::Invalid)?);
        }
        meeting.revision = meeting.revision.checked_add(1).ok_or(Error::Invalid)?;
        if !meeting.content.valid() {
            return Err(Error::Invalid);
        }
        let (bytes, outcome) = Self::render_meeting(&mut meeting)?;
        // Prepare both writes before changing either file. A failed final index
        // rename is reported distinctly: the canonical meeting already committed.
        let file =
            PreparedWrite::new(&Self::meeting_path(&root, id), &bytes).map_err(|_| Error::Write)?;
        index_data.meetings[position] = meeting.summary();
        let index = Self::prepare_index_data(&root, &index_data)?;
        self.withdraw_question(Some(id));
        file.commit().map_err(|_| Error::Write)?;
        index.commit().map_err(|_| Error::SummaryIndex)?;
        committed(&mut approval);
        self.record_cue_history_outcome(outcome);
        Ok(meeting)
    }

    /// Removes the mark of a saved line, or puts it back (Undo), if the
    /// meeting is still at `revision`.
    ///
    /// The revision stays: it stands for the lines, notes and names that a
    /// search result, an Ask answer or a reviewed draft was made from, and a
    /// mark is part of none of them. For the same reason the list is not
    /// written, and a question on its way is not withdrawn. A follow-up
    /// drafted from marks is the exception: its request says which lines
    /// were marked, so one on its way is withdrawn, and one waiting for Send
    /// is checked against the marks again at Send (`meeting_qa/marks.rs`).
    pub fn set_line_mark(
        &self,
        id: &str,
        revision: u64,
        index: usize,
        marked: bool,
    ) -> Result<(), Error> {
        let _guard = self.lock.lock().map_err(|_| Error::Unreadable)?;
        let (root, _) = self.writable()?;
        let mut meeting = self.open_meeting_locked(id)?;
        if meeting.revision != revision {
            return Err(Error::MarkRevision);
        }
        let line = meeting.content.transcript.get_mut(index);
        let line = line
            .filter(|line| !marked || !line.echo)
            .ok_or(Error::MarkRevision)?;
        if line.marked == marked {
            return Ok(());
        }
        self.withdraw_draft(id);
        line.marked = marked;
        Self::write_meeting(&root, &mut meeting).map(|_| ())
    }

    /// Replaces a kept meeting's content with a newer copy of the same
    /// session, keeping its title and folder. An error means that the meeting
    /// is as it was before, so what is discarded after it was never added.
    pub fn update(&self, id: &str, content: Content) -> Result<Summary, Error> {
        self.update_or(Unlisted::Undo, id, content)
    }

    /// As `update`, for a resumed part. `copied`: a recovery copy holds it. If
    /// none does, a part that reached the meeting's file stays there.
    pub(crate) fn update_resumed(
        &self,
        id: &str,
        content: Content,
        copied: bool,
    ) -> Result<Summary, Error> {
        let unlisted = if copied {
            Unlisted::Undo
        } else {
            Unlisted::Saved
        };
        self.update_or(unlisted, id, content)
    }

    fn update_or(&self, unlisted: Unlisted, id: &str, content: Content) -> Result<Summary, Error> {
        self.change_meeting_or(unlisted, id, |meeting, _| {
            self.apply_update(meeting, content)
        })
        .map(|meeting| meeting.summary())
    }

    /// As `update`, if the meeting's notes and focus are still `stored`:
    /// anything else was written since `content` was read.
    pub(crate) fn update_unless_changed(
        &self,
        id: &str,
        stored: &(String, Vec<String>),
        content: Content,
    ) -> Result<Summary, Error> {
        self.change_meeting_or(Unlisted::Undo, id, |meeting, _| {
            let now = &meeting.content;
            if (&now.notes, &now.focus) != (&stored.0, &stored.1) {
                return Err(Error::Revision);
            }
            self.apply_update(meeting, content)
        })
        .map(|meeting| meeting.summary())
    }

    /// Whether the meeting's file holds this text, also when a write of it
    /// failed only at the index.
    pub(crate) fn holds_own_text(&self, id: &str, text: &(String, Vec<String>)) -> bool {
        self.open_meeting(id).is_ok_and(|meeting| {
            (&meeting.content.notes, &meeting.content.focus) == (&text.0, &text.1)
        })
    }

    /// Replaces a kept meeting's own notes and focus, and nothing else, if
    /// they are still `stored`. No recovery copy holds them, so what reached
    /// the meeting's file stays there.
    pub(crate) fn replace_own_text(
        &self,
        id: &str,
        stored: &(String, Vec<String>),
        text: &(String, Vec<String>),
    ) -> Result<Summary, Error> {
        self.change_meeting_or(Unlisted::Saved, id, |meeting, _| {
            let content = &mut meeting.content;
            if (&content.notes, &content.focus) != (&stored.0, &stored.1) {
                return Err(Error::Revision);
            }
            content.notes.clone_from(&text.0);
            content.focus.clone_from(&text.1);
            Ok(())
        })
        .map(|meeting| meeting.summary())
    }

    fn apply_update(&self, meeting: &mut Meeting, content: Content) -> Result<(), Error> {
        let mut content = content;
        self.check_capture(self.root.as_deref().ok_or(Error::Off)?, &content)?;
        content.normalize_timing();
        content.take_saved_speakers(&meeting.content);
        content.take_saved_marks(&meeting.content);
        content.take_saved_screens(&meeting.content);
        let incoming = content.clone();
        if meeting
            .content
            .cue_outcome_history
            .as_ref()
            .is_some_and(|h| {
                (!h.parts.is_empty() || h.legacy_prefix.is_some())
                    && (content.started_at_ms != meeting.content.started_at_ms
                        || !h.valid(content.duration_ms))
            })
        {
            // Primary content keeps its pre-existing acceptance rules. A
            // changed scope cannot truthfully inherit the earlier evidence.
            content.cue_outcome_history = Some(crate::cue_outcome_history::History::unavailable(
                crate::cue_outcome_history::Issue::Scope,
            ));
        } else {
            content.cue_outcome_history = meeting.content.cue_outcome_history.clone();
            content.reconcile_cue_history(&incoming);
        }
        content.normalize_cue_history();
        let old_effective_notes = meeting.content.effective_meeting_notes().map(str::to_owned);
        let old_notes_revision = meeting.content.effective_notes_revision();
        let old_notes_revision_set = meeting.content.notes_revision.is_some();
        let old_commitments = meeting.content.commitments.clone();
        // A later linked notebook update cannot erase a saved local edit
        // or replace the original on which that edit was based.
        if meeting.content.meeting_notes_original_retained
            || meeting.content.meeting_notes_edit.is_some()
        {
            content.meeting_notes = meeting.content.meeting_notes.clone();
            content.meeting_notes_edit = meeting.content.meeting_notes_edit.clone();
            content.meeting_notes_original_retained = true;
            content.meeting_notes_generation = meeting.content.meeting_notes_generation.clone();
        }
        content.commitments = old_commitments;
        if content.effective_meeting_notes() != old_effective_notes.as_deref() {
            content.notes_revision = Some(old_notes_revision.checked_add(1).ok_or(Error::Invalid)?);
        } else if old_notes_revision_set || old_notes_revision > 1 {
            content.notes_revision = Some(old_notes_revision);
        } else {
            content.notes_revision = None;
        }
        meeting.content = content;
        Ok(())
    }

    /// Assigns a kept meeting to an existing folder, or `None` to unfile it
    /// back to the top.
    pub fn set_folder(&self, id: &str, folder: Option<&str>) -> Result<Summary, Error> {
        self.position(id, folder, None, Placement::Before)
    }

    /// Move only this meeting. Hidden/archived entries and every other pair
    /// retain relative order. `None` anchor appends to the destination group.
    pub fn position(
        &self,
        id: &str,
        folder: Option<&str>,
        anchor_id: Option<&str>,
        placement: Placement,
    ) -> Result<Summary, Error> {
        if !valid_id(id) || anchor_id.is_some_and(|anchor| !valid_id(anchor) || anchor == id) {
            return Err(Error::Missing);
        }
        let _guard = self.lock.lock();
        let (root, mut index_data) = self.writable()?;
        let target = folder
            .map(|name| {
                let clean = valid_folder_name(name)?;
                index_data
                    .folders
                    .iter()
                    .find(|existing| existing.to_lowercase() == clean.to_lowercase())
                    .cloned()
                    .ok_or(Error::FolderMissing)
            })
            .transpose()?;
        let position = index_data
            .meetings
            .iter()
            .position(|entry| entry.id == id)
            .ok_or(Error::Missing)?;
        if let Some(anchor) = anchor_id {
            if !index_data
                .meetings
                .iter()
                .any(|entry| entry.id == anchor && entry.folder == target)
            {
                return Err(Error::Missing);
            }
        }
        let mut meeting = match read_meeting(&Self::meeting_path(&root, id), id) {
            Found::Meeting(meeting) => *meeting,
            Found::Newer => return Err(Error::Newer),
            Found::Unreadable => return Err(Error::Unreadable),
        };
        meeting.folder = target.clone();
        meeting.revision += 1;
        index_data.meetings.remove(position);
        let insert = if let Some(anchor) = anchor_id {
            let index = index_data
                .meetings
                .iter()
                .position(|entry| entry.id == anchor)
                .ok_or(Error::Missing)?;
            index + usize::from(placement == Placement::After)
        } else {
            index_data
                .meetings
                .iter()
                .rposition(|entry| entry.folder == target)
                .map_or(index_data.meetings.len(), |index| index + 1)
        };
        let summary = meeting.summary();
        index_data.meetings.insert(insert, summary.clone());
        self.write_folder_change(&root, &index_data, std::slice::from_mut(&mut meeting))?;
        // As it is now: its file may have kept the old revision.
        Ok(self
            .open_meeting_locked(id)
            .map_or(summary, |meeting| meeting.summary()))
    }

    /// Marks a kept meeting as archived (permanently excluded from automatic
    /// prior-context selection) or restores it.
    pub fn set_archived(&self, id: &str, archived: bool) -> Result<Summary, Error> {
        self.change(id, |meeting, _| {
            meeting.archived = archived;
            Ok(())
        })
    }

    /// Creates a new empty folder in the history index.
    pub fn create_folder(&self, name: &str) -> Result<Vec<String>, Error> {
        let name = valid_folder_name(name)?;
        let _guard = self.lock.lock();
        let (root, mut index_data) = self.writable()?;
        if index_data
            .folders
            .iter()
            .any(|existing| existing.to_lowercase() == name.to_lowercase())
        {
            return Err(Error::FolderExists);
        }
        if index_data.folders.len() >= MAX_FOLDERS {
            return Err(Error::FoldersFull);
        }
        index_data.folders.push(name);
        Self::write_index_data(&root, &index_data)?;
        Ok(index_data.folders)
    }

    /// Renames a folder and updates every readable meeting assigned to it.
    pub fn rename_folder(&self, old_name: &str, new_name: &str) -> Result<Vec<String>, Error> {
        let old_name = valid_folder_name(old_name).map_err(|_| Error::FolderMissing)?;
        let new_name = valid_folder_name(new_name)?;
        let _guard = self.lock.lock();
        let (root, mut index_data) = self.writable()?;
        let Some(old_idx) = index_data
            .folders
            .iter()
            .position(|existing| existing.to_lowercase() == old_name.to_lowercase())
        else {
            return Err(Error::FolderMissing);
        };
        if index_data
            .folders
            .iter()
            .enumerate()
            .any(|(i, existing)| i != old_idx && existing.to_lowercase() == new_name.to_lowercase())
        {
            return Err(Error::FolderExists);
        }
        let canonical_old = index_data.folders[old_idx].clone();
        if canonical_old == new_name {
            return Ok(index_data.folders);
        }
        let mut loaded = Vec::new();
        for (index, entry) in index_data.meetings.iter().enumerate() {
            let in_folder = entry
                .folder
                .as_deref()
                .is_some_and(|f| f.to_lowercase() == canonical_old.to_lowercase());
            if !in_folder {
                continue;
            }
            match read_meeting(&Self::meeting_path(&root, &entry.id), &entry.id) {
                Found::Meeting(meeting) => loaded.push((index, Some(*meeting))),
                Found::Newer => return Err(Error::Newer),
                Found::Unreadable => loaded.push((index, None)),
            }
        }
        let mut changed = Vec::new();
        for (index, meeting) in loaded {
            if let Some(mut meeting) = meeting {
                meeting.folder = Some(new_name.clone());
                meeting.revision += 1;
                index_data.meetings[index] = meeting.summary();
                changed.push(meeting);
            } else {
                index_data.meetings[index].folder = Some(new_name.clone());
            }
        }
        index_data.folders[old_idx] = new_name;
        self.write_folder_change(&root, &index_data, &mut changed)?;
        Ok(index_data.folders)
    }

    /// Deletes a folder without deleting any meetings; meetings inside it move
    /// back to `None` (unfiled at the top).
    pub fn delete_folder(&self, name: &str) -> Result<Vec<String>, Error> {
        let name = valid_folder_name(name).map_err(|_| Error::FolderMissing)?;
        let _guard = self.lock.lock();
        let (root, mut index_data) = self.writable()?;
        let Some(idx) = index_data
            .folders
            .iter()
            .position(|existing| existing.to_lowercase() == name.to_lowercase())
        else {
            return Err(Error::FolderMissing);
        };
        let canonical = index_data.folders[idx].clone();
        let mut loaded = Vec::new();
        for (index, entry) in index_data.meetings.iter().enumerate() {
            let in_folder = entry
                .folder
                .as_deref()
                .is_some_and(|f| f.to_lowercase() == canonical.to_lowercase());
            if !in_folder {
                continue;
            }
            match read_meeting(&Self::meeting_path(&root, &entry.id), &entry.id) {
                Found::Meeting(meeting) => loaded.push((index, Some(*meeting))),
                Found::Newer => return Err(Error::Newer),
                Found::Unreadable => loaded.push((index, None)),
            }
        }
        let mut changed = Vec::new();
        for (index, meeting) in loaded {
            if let Some(mut meeting) = meeting {
                meeting.folder = None;
                meeting.revision += 1;
                index_data.meetings[index] = meeting.summary();
                changed.push(meeting);
            } else {
                index_data.meetings[index].folder = None;
            }
        }
        index_data.folders.remove(idx);
        self.write_folder_change(&root, &index_data, &mut changed)?;
        Ok(index_data.folders)
    }

    /// Selects up to `max_items` non-archived kept meetings that actually hold
    /// kept meeting notes or user notes, ranked by keyword overlap with `focus`
    /// and `session_title` first and falling back to most recent meetings.
    /// Never includes transcripts, cues, archived meetings, or empty meetings.
    pub fn suggest_prior_context(
        &self,
        focus: &[String],
        session_title: Option<&str>,
        max_items: usize,
    ) -> Result<Vec<crate::context::ContextItem>, Error> {
        let _guard = self.lock.lock();
        let Some(root) = self.root.clone() else {
            return Err(Error::Off);
        };
        let mut entries = match self.read_index_data(&root) {
            Ok(index_data) => {
                self.set_availability(Availability::On);
                index_data.meetings
            }
            Err(Availability::Newer) => {
                self.set_availability(Availability::Newer);
                return Err(Error::Newer);
            }
            Err(_) => return Err(Error::Unreadable),
        };
        if max_items == 0 {
            return Ok(Vec::new());
        }
        entries.sort_by(|a, b| b.started_at_ms.cmp(&a.started_at_ms).then(a.id.cmp(&b.id)));
        let mut keywords = Vec::new();
        for line in focus {
            for token in context_tokens(line) {
                if !keywords.contains(&token) {
                    keywords.push(token);
                }
            }
        }
        if let Some(title) = session_title {
            for token in context_tokens(title) {
                if !keywords.contains(&token) {
                    keywords.push(token);
                }
            }
        }

        struct Candidate {
            item: crate::context::ContextItem,
            started_at_ms: u64,
            matched: usize,
            title_matched: usize,
        }

        let mut candidates = Vec::new();
        let mut scanned = 0usize;
        for entry in entries {
            if entry.archived {
                continue;
            }
            if scanned >= MAX_AUTO_CANDIDATE_SCANS {
                break;
            }
            scanned += 1;
            let Found::Meeting(meeting) =
                read_meeting(&Self::meeting_path(&root, &entry.id), &entry.id)
            else {
                continue;
            };
            if meeting.archived {
                continue;
            }
            let Some(item) = meeting.context_item() else {
                continue;
            };
            let (matched, title_matched) = if keywords.is_empty() {
                (0, 0)
            } else {
                let title_tokens = context_tokens(&item.title);
                let note_tokens = context_tokens(&item.excerpt);
                let mut matched = 0usize;
                let mut title_matched = 0usize;
                for kw in &keywords {
                    let in_title = title_tokens.iter().any(|t| t == kw);
                    let in_notes = note_tokens.iter().any(|t| t == kw);
                    if in_title {
                        title_matched += 1;
                    }
                    if in_title || in_notes {
                        matched += 1;
                    }
                }
                (matched, title_matched)
            };
            candidates.push(Candidate {
                item,
                started_at_ms: meeting.content.started_at_ms,
                matched,
                title_matched,
            });
        }
        candidates.sort_by(|a, b| {
            b.matched
                .cmp(&a.matched)
                .then(b.title_matched.cmp(&a.title_matched))
                .then(b.started_at_ms.cmp(&a.started_at_ms))
                .then(a.item.source_id.cmp(&b.item.source_id))
        });
        Ok(candidates
            .into_iter()
            .take(max_items)
            .map(|candidate| candidate.item)
            .collect())
    }

    /// Prepares and syncs the replacement index before deleting any content.
    /// An index write failure leaves the saved meeting intact and retryable.
    /// The directory removal and final index rename are not one transaction.
    pub fn delete(&self, id: &str) -> Result<(), Error> {
        if !valid_id(id) {
            return Err(Error::Missing);
        }
        let _guard = self.lock.lock();
        let (root, mut index_data) = self.writable()?;
        let Some(position) = index_data.meetings.iter().position(|entry| entry.id == id) else {
            return Err(Error::Missing);
        };
        self.read_deleted(&root)?;
        let removed = index_data.meetings.remove(position);
        calendar_series::prune_meetings(
            &mut index_data.series,
            &mut index_data.calendar_series,
            |candidate| candidate == id,
        );
        next_call::prune(&mut index_data.next_call, &index_data.series, |listed| {
            listed != id
        });
        let sibling_ids: std::collections::HashSet<&str> = index_data
            .meetings
            .iter()
            .map(|entry| entry.id.as_str())
            .collect();
        // Size never blocks a deletion: the list then stays as it is, as after
        // a failed rename below.
        let prepared = Self::prepare_index_if_it_fits(&root, &index_data)?;
        let mut pictures = Vec::new();
        let mut ids: Vec<String> =
            if let Found::Meeting(meeting) = read_meeting(&Self::meeting_path(&root, id), id) {
                pictures = screens::ids(&meeting.content.screens);
                meeting
                    .content
                    .recording_ids
                    .into_iter()
                    .filter(|candidate| {
                        valid_id(candidate) && !sibling_ids.contains(candidate.as_str())
                    })
                    .collect()
            } else {
                // Even if removal fails, a missing or damaged source invalidates its audio grant.
                self.audio_metadata.revoke(Some(id));
                // Fall back to cached index recording IDs only when the canonical body is
                // unreadable, and never tombstone a remaining sibling's meeting ID or
                // canonical recording IDs.
                let mut protected: std::collections::HashSet<String> = index_data
                    .meetings
                    .iter()
                    .map(|entry| entry.id.clone())
                    .collect();
                for sibling in &index_data.meetings {
                    if let Found::Meeting(meeting) =
                        read_meeting(&Self::meeting_path(&root, &sibling.id), &sibling.id)
                    {
                        protected.extend(meeting.content.recording_ids);
                    }
                }
                removed
                    .recording_ids
                    .into_iter()
                    .filter(|candidate| valid_id(candidate) && !protected.contains(candidate))
                    .collect()
            };
        ids.push(id.to_owned());
        let deleted = Deleted::remove(&root, &self.deletion_epoch, Some(id), ids)?;
        self.drop_removed(Some(id));
        self.deletion_counter.fetch_add(1, Ordering::AcqRel);
        self.retire_capture(&deleted);
        self.withdraw_question(Some(id));
        self.audio_metadata.revoke(Some(id));
        if let Some(copy) = Self::read_recovery_at(&root).filter(|r| !deleted.permits(r)) {
            // A pending answer can own the offer instead of the notebook.
            // Retire the revoked checkpoint's audio even in that interval.
            if let Some(dir) = copy
                .recording
                .as_ref()
                .and_then(|a| self.recording_dir(&a.folder))
            {
                self.discard_recording(&dir);
            }
            // A failed unlink is safe: readers and writers consult the same record.
            let _ = fs::remove_file(root.join(RECOVERY));
            pictures.extend(screens::ids(&copy.content.screens));
        }
        self.remove_deleted_copies(&root, &deleted);
        // Those a refused move left outside the meeting's folder.
        self.drop_waiting(&root, &pictures, None);
        first_save::drop_deleted(&root, &deleted, &index_data.meetings);
        // The move already committed the deletion. If the cache rename
        // fails, read_index_data filters the retired ID until the next write.
        let _ = prepared.map(PreparedWrite::commit);
        Ok(())
    }

    /// Replaces the recovery file with the session so far. Never in a lab
    /// run or without a history folder.
    pub fn write_recovery(&self, recovery: &Recovery) -> Result<WriteOutcome, Error> {
        // Normal saves already contain validated timing. Clone only when a
        // caller supplies invalid optional timing; never reject its transcript.
        let mut normalized;
        let recovery = if recovery.content.transcript.iter().any(|line| {
            local_line_end(line.at_ms, line.end_ms, recovery.content.duration_ms) != line.end_ms
        }) {
            normalized = recovery.clone();
            normalized.content.normalize_timing();
            &normalized
        } else {
            recovery
        };
        if !recovery.valid() {
            return Err(Error::Invalid);
        }
        let _guard = self.lock.lock().map_err(|_| Error::Unreadable)?;
        let root = self.root.clone().ok_or(Error::Off)?;
        if self.availability() != Availability::On {
            return Err(Error::Off);
        }
        self.check_capture(&root, &recovery.content)?;
        if !self.recovery_allowed(recovery) {
            return Err(Error::Missing);
        }
        let mut recovery = recovery.clone();
        if let Some(id) = &recovery.kept_id {
            let saved = self.open_meeting_locked(id)?;
            recovery.content.take_saved_screens(&saved.content);
        }
        if let Some(previous) = Self::read_recovery_at(&root) {
            if previous.kept_id == recovery.kept_id
                && previous.content.started_at_ms == recovery.content.started_at_ms
            {
                let incoming = recovery.content.clone();
                if previous
                    .content
                    .cue_outcome_history
                    .as_ref()
                    .is_some_and(|h| {
                        (!h.parts.is_empty() || h.legacy_prefix.is_some())
                            && !h.valid(incoming.duration_ms)
                    })
                {
                    recovery.content.cue_outcome_history =
                        Some(crate::cue_outcome_history::History::unavailable(
                            crate::cue_outcome_history::Issue::Scope,
                        ));
                } else {
                    recovery.content.cue_outcome_history = previous.content.cue_outcome_history;
                    recovery.content.reconcile_cue_history(&incoming);
                }
            }
        }
        recovery.content.normalize_cue_history();
        let mut outcome = WriteOutcome {
            complete_evidence: recovery
                .content
                .cue_outcome_history
                .as_ref()
                .is_some_and(|h| h.unavailable.is_none()),
            diagnostic_unavailable: recovery
                .content
                .cue_outcome_history
                .as_ref()
                .and_then(|h| h.unavailable),
        };
        let mut bytes = render(&RecoveryFileOut {
            version: VERSION,
            recovery: &recovery,
        });
        if recovery
            .content
            .shed_screens(bytes.len(), MAX_RECOVERY_BYTES)
        {
            bytes = render(&RecoveryFileOut {
                version: VERSION,
                recovery: &recovery,
            });
        }
        if bytes.len() as u64 > MAX_RECOVERY_BYTES && recovery.content.cue_outcome_history.is_some()
        {
            recovery.content.cue_outcome_history = None;
            outcome.complete_evidence = false;
            outcome.diagnostic_unavailable = Some(crate::cue_outcome_history::Issue::Size);
            bytes = render(&RecoveryFileOut {
                version: VERSION,
                recovery: &recovery,
            });
        }
        if bytes.len() as u64 > MAX_RECOVERY_BYTES {
            return Err(Error::Invalid);
        }
        self.shelve_uncertain(&root)?;
        write_atomic(&root.join(RECOVERY), &bytes).map_err(|_| Error::Write)?;
        // Another running copy of the app can have queued an earlier one.
        self.drop_superseded(&root, &root.join(RECOVERY));
        self.record_cue_history_outcome(outcome);
        Ok(outcome)
    }

    fn read_recovery_at(root: &Path) -> Option<Recovery> {
        Self::read_copy(&root.join(RECOVERY))
    }

    fn read_copy(path: &Path) -> Option<Recovery> {
        let bytes = read_bounded(path, MAX_RECOVERY_BYTES)?;
        let value: Value = serde_json::from_slice(&bytes).ok()?;
        if version_of(&value) != Some(VERSION) {
            return None;
        }
        let mut recovery: Recovery = serde_json::from_value(value).ok()?;
        recovery.content.normalize_timing();
        if !recovery.valid() {
            return None;
        }
        recovery.content.normalize_cue_history();
        // A build that copied the saved meeting's commitments into a resumed
        // call's copy may have written this file. They are not read back: the
        // saved meeting holds them, and a separate meeting would repeat them.
        recovery.content.commitments.clear();
        Some(recovery)
    }

    /// The next copy the person can decide on, oldest queued one first.
    pub(crate) fn next_offer(&self) -> Option<Recovery> {
        self.offers().into_iter().next()
    }

    /// How many more copies wait for an answer beside `offer`.
    pub(crate) fn others_waiting(&self, offer: &Recovery) -> usize {
        self.offers()
            .iter()
            .filter(|copy| !copy.is_offered_as(offer))
            .count()
    }

    fn offers(&self) -> Vec<Recovery> {
        let Some(root) = self.root.as_deref() else {
            return Vec::new();
        };
        let Ok(_guard) = self.lock.lock() else {
            return Vec::new();
        };
        self.pending_copies()
            .into_iter()
            .map(|(_, copy)| copy)
            .chain(Self::read_recovery_at(root))
            .filter(|copy| self.can_offer(copy))
            .map(Recovery::into_offer)
            .collect()
    }

    /// Recovering progress cannot invent terminal worker outcomes.
    #[cfg(test)]
    pub fn read_recovery(&self) -> Option<Recovery> {
        let root = self.root.clone()?;
        let _guard = self.lock.lock().ok()?;
        let recovery = self
            .pending_copies()
            .into_iter()
            .find(|(_, r)| self.recovery_allowed(r))
            .map(|(_, r)| r)
            .or_else(|| Self::read_recovery_at(&root))?;
        if !self.recovery_allowed(&recovery) {
            return None;
        }

        Some(recovery.into_offer())
    }

    /// A new, empty owner-only folder for a live session's local audio
    /// recording, under `.recording` in the history folder. Never in a lab
    /// run or without a history folder.
    pub fn new_recording_dir(&self) -> Result<PathBuf, Error> {
        let root = self.root.clone().ok_or(Error::Off)?;
        if self.availability() != Availability::On {
            return Err(Error::Off);
        }
        self.finish_deleted_recordings();
        let recordings = root.join(RECORDINGS);
        resumed_audio::own_dir(&recordings)?;
        let dir = recordings.join(self.claim_recording(&recordings)?);
        if owner_only_dir(&dir).is_err() {
            self.release_recording(&dir);
            return Err(Error::Write);
        }
        Ok(dir)
    }

    /// A live recording folder by name, if the name is one this store made.
    pub fn recording_dir(&self, name: &str) -> Option<PathBuf> {
        let root = self.root.clone()?;
        valid_id(name).then(|| root.join(RECORDINGS).join(name))
    }

    /// Moves a finished recording folder into kept meeting `id`, as its next
    /// part (`audio/0`, `audio/1`, …), noting where the part starts in the
    /// meeting. The meeting must exist.
    #[cfg(any(test, feature = "native-acceptance-host"))]
    pub fn attach_audio(&self, id: &str, recording: &Path, offset_ms: u64) -> Result<(), Error> {
        if !valid_id(id) || !self.is_recording_dir(recording) {
            return Err(Error::Missing);
        }
        crate::audio_recording::Manifest::read(recording).ok_or(Error::Unreadable)?;
        let _guard = self.lock.lock().map_err(|_| Error::Unreadable)?;
        self.attach_audio_locked(id, recording, offset_ms)
            .map(|_| ())
    }

    fn attach_audio_locked(
        &self,
        id: &str,
        recording: &Path,
        offset_ms: u64,
    ) -> Result<PathBuf, Error> {
        let root = self.root.clone().ok_or(Error::Off)?;
        self.ensure_current_deletion_epoch(&root)?;
        if !Self::meeting_path(&root, id).exists() {
            return Err(Error::Missing);
        }
        // Parts of an earlier recording come before this one.
        self.settle_audio_locked(id);
        let part = self.take_recording(recording, offset_ms, id, None)?;
        self.release_recording(recording);
        Ok(part)
    }

    /// The parts of kept meeting `id`'s local audio recording, with each
    /// part's folder, in the order they joined it: not always the order they
    /// start in. Empty when it has none.
    pub fn audio_parts(&self, id: &str) -> Vec<(PathBuf, crate::audio_recording::Manifest)> {
        self.settle_audio(id);
        self.read_audio_parts(id)
    }

    fn read_audio_parts(&self, id: &str) -> Vec<(PathBuf, crate::audio_recording::Manifest)> {
        let Some(root) = self.root.clone().filter(|_| valid_id(id)) else {
            return Vec::new();
        };
        let audio = root.join(id).join(AUDIO);
        resumed_audio::numbered(&audio)
            .filter_map(|path| crate::audio_recording::Manifest::read(&path).map(|m| (path, m)))
            .collect()
    }

    /// Deletes every live recording folder except `keep`, those a recovery
    /// copy names and those another running copy of the app is making: what a
    /// session that ended without being kept, or a crash, left behind.
    pub fn clean_recordings(&self, keep: Option<&str>) {
        let Some(root) = self.root.clone() else {
            return;
        };
        self.finish_deleted_recordings();
        if matches!(self.deletion_state(&root), DeletionState::Stale) {
            return;
        }
        // A copy that a crash kept from its place may name any of them.
        if first_save::unplaced_checkpoint(&root) {
            return;
        }
        // So may one that cannot be read.
        let Some(named) = self.named_recordings(&root) else {
            return;
        };
        if !real_dir(&root.join(RECORDINGS)) {
            return;
        }
        let Ok(entries) = fs::read_dir(root.join(RECORDINGS)) else {
            return;
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            if self.session_holds(&entry.path())
                || self.clean_recording_lock(&entry.path())
                || name.to_str().is_some_and(|name| {
                    keep == Some(name) || named.contains(name) || self.recorded_elsewhere(name)
                })
            {
                continue;
            }
            let _ = fs::remove_dir_all(entry.path());
            self.release_recording(&entry.path());
        }
    }

    fn is_recording_dir(&self, path: &Path) -> bool {
        self.root.as_ref().is_some_and(|root| {
            let recordings = root.join(RECORDINGS);
            path.parent() == Some(&recordings)
                && real_dir(&recordings)
                && real_dir(path)
                && path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(valid_id)
        })
    }

    /// A successful Keep retires only the checkpoint for the session it saved.
    /// Check the file we will remove under the writer lock. read_recovery()
    /// can instead return an unrelated offer from the undecided queue.
    pub(crate) fn clear_published_checkpoint(&self, saved: &Content) {
        let Some(root) = self.root.as_deref() else {
            return;
        };
        let Ok(_guard) = self.lock.lock() else {
            return;
        };
        let Some(copy) = Self::read_recovery_at(root) else {
            return;
        };
        if copy.kept_id.is_none()
            && self.in_session(&copy)
            && copy.content.started_at_ms == saved.started_at_ms
            && copy.content.duration_ms <= saved.duration_ms
            && self.current_capture(saved)
            && self.recovery_allowed(&copy)
            && !self.uncertain_recovery(&copy)
            && !self.checkpoint_keeps_audio(&copy)
        {
            let _ = fs::remove_file(root.join(RECOVERY));
        }
    }

    /// Removes the recovery file, if there is one.
    pub fn clear_recovery(&self) {
        let Some(root) = self.root.clone() else {
            return;
        };
        let _guard = self.lock.lock();
        if !self.protected_current(&root) {
            let _ = fs::remove_file(root.join(RECOVERY));
        }
    }

    /// Deletes every kept meeting, including any that could not be read or
    /// were saved by a newer version, by removing the whole folder. Returns
    /// how many listed meetings there were.
    pub fn delete_all(&self) -> Result<usize, Error> {
        let _guard = self.lock.lock();
        let root = self.root.clone().ok_or(Error::Off)?;
        self.read_deleted(&root)?;
        let entries = self
            .read_index_data(&root)
            .map(|data| data.meetings)
            .unwrap_or_default();
        let count = entries.len();
        let mut ids = Vec::new();
        for entry in entries {
            ids.push(entry.id);
            ids.extend(entry.recording_ids.into_iter().filter(|id| valid_id(id)));
        }
        if root.try_exists().map_err(|_| Error::Write)? {
            // Include orphans when the index is missing or damaged.
            for entry in fs::read_dir(&root).map_err(|_| Error::Write)? {
                let name = entry.map_err(|_| Error::Write)?.file_name();
                let Some(id) = name.to_str().filter(|id| valid_id(id)) else {
                    continue;
                };
                ids.push(id.to_owned());
                if let Found::Meeting(meeting) = read_meeting(&Self::meeting_path(&root, id), id) {
                    ids.extend(meeting.content.recording_ids);
                }
            }
        }
        if let Some(copy) = Self::read_recovery_at(&root) {
            // A linked checkpoint is already revoked by its parent ID.
            // Its last, unsaved capture can still be kept separately.
            if let Some(id) = copy.kept_id {
                ids.push(id);
            } else {
                ids.extend(copy.content.recording_ids);
            }
        }
        self.release_every_recording();
        self.release_pictures();
        let deleted = Deleted::remove(&root, &self.deletion_epoch, None, ids)?;
        self.drop_removed(None);
        if let Ok(mut refused) = self.refused_saves.lock() {
            refused.clear();
        }
        self.deletion_counter.fetch_add(1, Ordering::AcqRel);
        self.series_repair_failed.store(false, Ordering::Release);
        self.retire_capture(&deleted);
        self.withdraw_question(None);
        self.audio_metadata.revoke(None);
        self.set_availability(Availability::On);
        Ok(count)
    }
}

#[cfg(test)]
#[path = "meeting_history_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "meeting_history_upgrade_tests.rs"]
mod upgrade_tests;

#[cfg(test)]
#[path = "meeting_history/search_tests.rs"]
mod search_tests;

#[cfg(test)]
#[path = "meeting_history/index_size_tests.rs"]
mod index_size_tests;

#[cfg(test)]
#[path = "meeting_history/marks_tests.rs"]
mod marks_tests;

#[cfg(test)]
#[path = "meeting_history/screens_tests.rs"]
mod screens_tests;

#[cfg(test)]
#[path = "meeting_history/refused_change_tests.rs"]
mod refused_change_tests;
