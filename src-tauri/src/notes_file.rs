//! Prior notes from a file the user chooses: a TalkQTE JSON document of
//! notes with an ID, a date, and text, or one Markdown or plain-text note,
//! such as a summary exported from another note-taker. This is the first
//! note source behind the context contract; it needs no account or network.
//! The file is read once into memory, and only the notes the user then
//! selects are kept.
//!
//! A Markdown or plain-text file is one note. Its title is a `title:` in
//! front matter or a level-one heading on its first line (Markdown only), or
//! else the file name. Its date comes only from a `date:` in Markdown front
//! matter or a `Date:` line near the top, before any other heading, written
//! YYYY-MM-DD; otherwise the source date stays unknown unless the person optionally enters it. Nothing
//! guesses a date, and the text is kept as written.
//!
//! A transcript is a past conversation, not notes. Besides subtitle files,
//! a Markdown or plain-text file with three or more speaker-and-time turns
//! (`Name  00:00` and then the words, as in Otter's TXT transcript sample)
//! is refused as a transcript.

use crate::context::{valid_date, Capabilities, ContextItem, NoteSource, Provider, SourceError};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::Read;
use std::path::Path;

/// The largest notes file read, so a wrong pick cannot fill memory.
pub const MAX_FILE_BYTES: u64 = 1 << 20;
/// The most notes listed from one file.
pub const MAX_NOTES: usize = 200;
/// Bounds one explicit native file selection.
pub const MAX_FILES: usize = 20;
pub const MAX_BATCH_BYTES: u64 = 4 << 20;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileReadResult {
    pub file_name: String,
    pub note_count: usize,
    pub error: Option<String>,
}
/// Characters of each note shown while choosing.
const PREVIEW_CHARS: usize = 120;
/// Non-blank lines at the top of a Markdown or plain-text note searched for
/// a `Date:` line.
const DATE_LINE_SEARCH: usize = 10;
/// The extensions the file chooser offers and `FileSource::read` accepts.
pub const EXTENSIONS: [&str; 4] = ["json", "md", "markdown", "txt"];

const UNREADABLE: &str = "The file could not be read.";
const TOO_LARGE: &str = "That file is larger than 1 MB. Choose a smaller notes file.";
const NOT_TEXT: &str = "That file is not plain text. Export the notes as Markdown or plain text.";
const NO_TEXT: &str = "The file has no note text.";
const UNSUPPORTED: &str = "TalkQTE reads notes from a Markdown (.md) or plain-text (.txt) file, or a TalkQTE JSON notes file. Export or save the notes in one of those formats.";
const TRANSCRIPT: &str = "That is a transcript or captions file. TalkQTE brings in notes and summaries, not transcripts. Export the summary as Markdown or plain text instead.";
const SPEAKER_TRANSCRIPT: &str = "That file looks like a meeting transcript, with speaker names and timestamps, such as an Otter conversation export. TalkQTE brings in notes and summaries, not transcripts. Export only the summary as Markdown or plain text instead.";
/// Speaker-and-time lines, each followed by text, that mark a file as a
/// transcript rather than notes.
const TRANSCRIPT_TURNS: usize = 3;

/// Accept only an explicit absolute local path, without shell/URL expansion.
/// The existing file reader still owns format, size and content validation.
pub fn explicit_path(value: &str) -> Result<std::path::PathBuf, String> {
    let path = std::path::Path::new(value);
    if value.is_empty()
        || value.len() > 4096
        || value.chars().any(char::is_control)
        || !path.is_absolute()
        || value.starts_with("//")
        || value.starts_with(r"\\")
        || path
            .components()
            .any(|component| matches!(component, std::path::Component::ParentDir))
    {
        return Err("Enter the full local file path, without quotes or a file URL.".into());
    }
    Ok(path.to_path_buf())
}

/// How a picked file is read, decided by its extension alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileKind {
    Json,
    Markdown,
    Text,
}

impl FileKind {
    fn of(path: &Path) -> Result<Self, &'static str> {
        let extension = path
            .extension()
            .and_then(|extension| extension.to_str())
            .map(str::to_ascii_lowercase);
        match extension.as_deref() {
            Some("json") => Ok(FileKind::Json),
            Some("md" | "markdown") => Ok(FileKind::Markdown),
            Some("txt") => Ok(FileKind::Text),
            Some("srt" | "vtt") => Err(TRANSCRIPT),
            _ => Err(UNSUPPORTED),
        }
    }
}

/// What a Markdown or plain-text note takes from its file besides the text.
pub struct Document<'a> {
    pub kind: FileKind,
    /// The file name without its extension: the title when no heading gives one.
    pub name: &'a str,
    /// Stays the same when the same file is chosen again.
    pub source_id: String,
    /// Increases when the file is saved again.
    pub revision: u64,
}

#[derive(Deserialize)]
struct NotesFile {
    notes: Vec<NoteEntry>,
}

#[derive(Deserialize)]
struct NoteEntry {
    id: String,
    #[serde(default)]
    title: String,
    date: String,
    text: String,
    #[serde(default = "first_revision")]
    revision: u64,
}

fn first_revision() -> u64 {
    1
}

/// One note as listed for selection: enough to choose by, not the text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NoteSummary {
    pub source_id: String,
    pub title: String,
    pub source_date: String,
    pub preview: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_name: Option<String>,
    /// Original trimmed character count when the note exceeds
    /// `context::MAX_EXCERPT_CHARS` and will be shortened on import.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub original_chars: Option<usize>,
}

/// The notes read from one file, served through the context contract.
#[derive(Debug)]
pub struct FileSource {
    notes: Vec<ContextItem>,
    /// Notes in the file beyond `MAX_NOTES`, or with an ID already listed.
    pub skipped: usize,
    kind: FileKind,
}

impl FileSource {
    /// Reads and parses a notes file. Errors are short messages for the
    /// person who picked the file; they never include the file's text.
    pub fn read(path: &Path) -> Result<Self, String> {
        {
            let mut remaining = MAX_FILE_BYTES;
            Self::read_with_budget(path, &mut remaining)
        }
    }

    fn read_with_budget(path: &Path, remaining: &mut u64) -> Result<Self, String> {
        let kind = FileKind::of(path)?;
        // Do not let a typed path block while opening a FIFO. Validate the
        // opened handle, so a path replacement cannot turn a pre-open check
        // into an unbounded special-file read. Ordinary symlinks still follow.
        let mut options = std::fs::OpenOptions::new();
        options.read(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.custom_flags(libc::O_NONBLOCK);
        }
        let file = options.open(path).map_err(|_| UNREADABLE)?;
        let metadata = file.metadata().map_err(|_| UNREADABLE)?;
        if !metadata.is_file() {
            return Err(UNREADABLE.into());
        }
        if metadata.len() > MAX_FILE_BYTES {
            return Err(TOO_LARGE.into());
        }
        if metadata.len() > *remaining {
            return Err("This selection exceeds 4 MB. Choose fewer or smaller files.".into());
        }
        let limit = MAX_FILE_BYTES.min(*remaining);
        // Read at most one byte past the limit, in case the file grew.
        let mut bytes = Vec::new();
        let read = file.take(limit + 1).read_to_end(&mut bytes);
        // Even a failed read may have consumed bytes before the I/O error.
        *remaining = remaining.saturating_sub(bytes.len() as u64);
        read.map_err(|_| UNREADABLE)?;
        if bytes.len() as u64 > limit {
            return Err(if limit < MAX_FILE_BYTES {
                "This selection exceeds 4 MB. Choose fewer or smaller files.".into()
            } else {
                TOO_LARGE.into()
            });
        }
        // A renamed PDF or Word file is binary, and rarely valid UTF-8.
        if kind != FileKind::Json && bytes.contains(&0) {
            return Err(NOT_TEXT.into());
        }
        let text = String::from_utf8(bytes).map_err(|_| UNREADABLE)?;
        if kind == FileKind::Json {
            return Self::parse(&text);
        }
        let name = path
            .file_stem()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let revision = metadata
            .modified()
            .ok()
            .and_then(|modified| modified.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(1, |since| {
                u64::try_from(since.as_millis()).unwrap_or(u64::MAX).max(1)
            });
        Self::parse_document(
            &text,
            Document {
                kind,
                name: &name,
                source_id: document_id(path),
                revision,
            },
        )
    }

    /// Reads one Markdown or plain-text note. See the module notes for how
    /// its title and date are found.
    pub fn parse_document(text: &str, document: Document) -> Result<Self, String> {
        if text.contains('\0') {
            return Err(NOT_TEXT.into());
        }
        let text = text
            .strip_prefix('\u{FEFF}')
            .unwrap_or(text)
            .replace("\r\n", "\n")
            .replace('\r', "\n");
        let mut lines: Vec<&str> = text.split('\n').collect();
        if transcript_turns(&lines) >= TRANSCRIPT_TURNS {
            return Err(SPEAKER_TRANSCRIPT.into());
        }
        let mut title = None;
        let mut date = None;
        if document.kind == FileKind::Markdown {
            if let Some((fields, rest)) = front_matter(&lines) {
                title = fields
                    .get("title")
                    .cloned()
                    .filter(|title| !title.is_empty());
                date = fields.get("date").and_then(|value| iso_date(value));
                lines.drain(..rest);
            }
            if let Some(first) = lines.iter().position(|line| !line.trim().is_empty()) {
                if let Some(heading) = level_one_heading(lines[first]).filter(|_| title.is_none()) {
                    title = Some(heading);
                    lines.remove(first);
                }
            }
        }
        if date.is_none() {
            // Only the top of the note: a dated item under a later heading
            // is about something else. A heading on the first line is the
            // title, even when front matter named the note.
            date = lines
                .iter()
                .filter(|line| !line.trim().is_empty())
                .take(DATE_LINE_SEARCH)
                .enumerate()
                .take_while(|(index, line)| {
                    !is_heading(line) || (*index == 0 && level_one_heading(line).is_some())
                })
                .find_map(|(_, line)| date_line(line));
        }
        let body = lines.join("\n").trim().to_string();
        if body.is_empty() {
            return Err(NO_TEXT.into());
        }
        Ok(Self {
            notes: vec![ContextItem {
                provider: Provider::File,
                source_id: document.source_id,
                title: title.unwrap_or_else(|| document.name.trim().to_string()),
                source_date: date.unwrap_or_default(),
                excerpt: body,
                original_chars: None,
                revision: document.revision,
            }],
            skipped: 0,
            kind: document.kind,
        })
    }

    pub fn parse(text: &str) -> Result<Self, String> {
        let file: NotesFile = serde_json::from_str(text).map_err(|_| {
            "That is not a TalkQTE notes file. It needs a \"notes\" list with an id, date, and text for each note."
        })?;
        if file.notes.is_empty() {
            return Err("The file has no notes.".into());
        }
        let total = file.notes.len();
        let mut seen: Vec<String> = Vec::new();
        let notes: Vec<ContextItem> = file
            .notes
            .into_iter()
            .filter(|note| {
                // One entry per ID: the first wins, so a file cannot list a
                // note twice and have both tick together.
                let id = note.id.trim().to_string();
                if seen.contains(&id) {
                    false
                } else {
                    seen.push(id);
                    true
                }
            })
            .take(MAX_NOTES)
            .map(|note| ContextItem {
                provider: Provider::File,
                source_id: note.id,
                title: note.title,
                source_date: note.date.trim().to_string(),
                excerpt: note.text,
                original_chars: None,
                revision: note.revision,
            })
            .collect();
        let skipped = total - notes.len();
        Ok(Self {
            notes,
            skipped,
            kind: FileKind::Json,
        })
    }

    /// Read a bounded user-selected batch in selection order. Failures never
    /// discard readable files; duplicate IDs are not allowed to alias checkboxes.
    pub fn read_batch(
        paths: &[std::path::PathBuf],
    ) -> Result<(Self, Vec<NoteSummary>, Vec<FileReadResult>), String> {
        if paths.is_empty() || paths.len() > MAX_FILES {
            return Err("Choose between 1 and 20 notes files at a time.".into());
        }
        let mut remaining = MAX_BATCH_BYTES;
        let mut notes = Vec::new();
        let mut summaries = Vec::new();
        let mut files = Vec::new();
        let mut skipped = 0;
        for path in paths {
            let name = path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let mut report = FileReadResult {
                file_name: name.clone(),
                note_count: 0,
                error: None,
            };
            match Self::read_with_budget(path, &mut remaining) {
                Err(error) => report.error = Some(error),
                Ok(source) => {
                    skipped += source.skipped;
                    let listed = source.summaries();
                    let mut duplicates = 0;
                    for (note, mut summary) in source.notes.into_iter().zip(listed) {
                        if notes.iter().any(|kept: &ContextItem| {
                            kept.source_id.trim() == note.source_id.trim()
                        }) {
                            skipped += 1;
                            duplicates += 1;
                            continue;
                        }
                        if notes.len() >= MAX_NOTES {
                            skipped += 1;
                            continue;
                        }
                        summary.file_name = Some(name.clone());
                        notes.push(note);
                        summaries.push(summary);
                        report.note_count += 1;
                    }
                    if duplicates > 0 {
                        report.error = Some(format!("{duplicates} repeated note IDs skipped; use distinct IDs or choose files separately."));
                    }
                }
            }
            files.push(report);
        }
        Ok((
            Self {
                notes,
                skipped,
                // The batch chooser offers optional dates for every undated
                // file note, including an explicitly empty JSON date. Format
                // detection already happened independently for each file.
                kind: FileKind::Markdown,
            },
            summaries,
            files,
        ))
    }

    /// The notes to choose from, in file order.
    pub fn summaries(&self) -> Vec<NoteSummary> {
        self.notes
            .iter()
            .map(|note| {
                let trimmed = note.excerpt.trim();
                let trimmed_chars = trimmed.chars().count();
                let short: String = trimmed.chars().take(PREVIEW_CHARS).collect();
                NoteSummary {
                    source_id: note.source_id.trim().to_string(),
                    title: if note.title.trim().is_empty() {
                        "Untitled note".into()
                    } else {
                        note.title.trim().to_string()
                    },
                    source_date: note.source_date.clone(),
                    file_name: None,
                    preview: if trimmed_chars > PREVIEW_CHARS {
                        format!("{short}…")
                    } else {
                        short
                    },
                    original_chars: (trimmed_chars > crate::context::MAX_EXCERPT_CHARS)
                        .then_some(trimmed_chars),
                }
            })
            .collect()
    }
}

/// The same for every pick of the same file in this session, and different
/// for another file even with the same name. The path itself is not kept:
/// the identifier is a hash of it under a key made once per session.
fn document_id(path: &Path) -> String {
    use std::hash::BuildHasher;
    static KEY: std::sync::OnceLock<std::collections::hash_map::RandomState> =
        std::sync::OnceLock::new();
    let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    format!(
        "file-{:016x}",
        KEY.get_or_init(Default::default).hash_one(&path)
    )
}

/// A `key: value` line whose key is a single word, as front matter writes it.
fn front_matter_field(line: &str) -> bool {
    line.split_once(':').is_some_and(|(key, value)| {
        !key.is_empty()
            && key
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
            && (value.is_empty() || value.starts_with([' ', '\t']))
    })
}

/// Simple `key: value` lines between a `---` first line and the next `---`
/// or `...` line, with the number of lines they take. Nested values are
/// ignored. Without a closing line, without a single-word `key:` line, or
/// with a line that is neither a field, an indented value, a list item nor a
/// comment, there is no front matter, and the lines stay note text.
fn front_matter(lines: &[&str]) -> Option<(HashMap<String, String>, usize)> {
    if lines.first()?.trim_end() != "---" {
        return None;
    }
    let end = lines
        .iter()
        .skip(1)
        .position(|line| matches!(line.trim_end(), "---" | "..."))?
        + 1;
    // Two horizontal rules around a paragraph are not front matter.
    let inside = &lines[1..end];
    let metadata = inside.iter().any(|line| front_matter_field(line))
        && inside.iter().all(|line| {
            line.trim().is_empty()
                || line.starts_with([' ', '\t', '#'])
                || line.starts_with("- ")
                || front_matter_field(line)
        });
    if !metadata {
        return None;
    }
    let fields = inside
        .iter()
        .filter(|line| front_matter_field(line))
        .filter_map(|line| line.split_once(':'))
        .map(|(key, value)| {
            let value = value.trim();
            let unquoted = [('"', '"'), ('\'', '\'')]
                .iter()
                .find_map(|(open, close)| value.strip_prefix(*open)?.strip_suffix(*close))
                .unwrap_or(value);
            (key.trim().to_ascii_lowercase(), unquoted.trim().to_string())
        })
        .collect();
    Some((fields, end + 1))
}

/// The text of an ATX level-one heading (`# Title`), without closing hashes.
fn level_one_heading(line: &str) -> Option<String> {
    let indent = line.len() - line.trim_start_matches(' ').len();
    let rest = line.trim_start_matches(' ').strip_prefix('#')?;
    if indent > 3 || !(rest.is_empty() || rest.starts_with([' ', '\t'])) {
        return None;
    }
    let text = rest.trim();
    let text = match text.trim_end_matches('#') {
        stripped if stripped.is_empty() || stripped.ends_with([' ', '\t']) => stripped,
        _ => text,
    };
    Some(text.trim().to_string()).filter(|text| !text.is_empty())
}

/// Turns in a plain-text transcript: a speaker line ending in a time after
/// two or more spaces or a tab, followed by a line of text. Otter's own
/// sample of a TXT transcript (its Workspace Webhooks help article, read
/// 30 November 2026) writes them as `Jane Doe  00:00`. A transcript exported
/// without timestamps has no such line and is not recognised.
fn transcript_turns(lines: &[&str]) -> usize {
    lines
        .windows(2)
        .filter(|pair| speaker_time_line(pair[0]) && !pair[1].trim().is_empty())
        .count()
}

/// `Name  0:05`, `Name  00:00` or `Name\t1:02:03`: a short speaker label,
/// a gap of two or more spaces or a tab, then a time and nothing else.
fn speaker_time_line(line: &str) -> bool {
    let line = line.trim();
    let Some(split) = line.rfind([' ', '\t']) else {
        return false;
    };
    let (speaker, time) = (&line[..split], &line[split + 1..]);
    let gap = speaker.len() - speaker.trim_end().len() + 1;
    let speaker = speaker.trim();
    let tabbed = line[speaker.len()..split + 1].contains('\t');
    let parts: Vec<&str> = time.split(':').collect();
    (gap >= 2 || tabbed)
        && !speaker.is_empty()
        && speaker.chars().count() <= 60
        && speaker.chars().any(char::is_alphabetic)
        && !speaker.starts_with(['#', '-', '*', '>', '|'])
        && (2..=3).contains(&parts.len())
        && parts[0].len() <= 2
        && parts[1..].iter().all(|part| part.len() == 2)
        && parts
            .iter()
            .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
}

/// An ATX heading of any level (`#` to `######`).
fn is_heading(line: &str) -> bool {
    let trimmed = line.trim_start_matches(' ');
    let hashes = trimmed.len() - trimmed.trim_start_matches('#').len();
    line.len() - trimmed.len() <= 3
        && (1..=6).contains(&hashes)
        && trimmed[hashes..]
            .chars()
            .next()
            .is_none_or(|c| c == ' ' || c == '\t')
}

/// A real YYYY-MM-DD date at the start of `value`, alone or followed by a
/// time or other words; never a range or a longer number.
fn iso_date(value: &str) -> Option<String> {
    let value = value.trim();
    let date = value.get(..10)?;
    let next = value[10..].chars().next();
    (valid_date(date) && !next.is_some_and(|c| c.is_ascii_digit() || c == '-'))
        .then(|| date.to_string())
}

/// The date of a `Date: YYYY-MM-DD` or `Meeting date: YYYY-MM-DD` line,
/// also as a list item or in bold, as some exports write it.
fn date_line(line: &str) -> Option<String> {
    let plain: String = line.chars().filter(|c| !matches!(c, '*' | '_')).collect();
    let mut rest = plain.trim_start();
    while let Some(after) = ["- ", "+ ", "> "]
        .iter()
        .find_map(|marker| rest.strip_prefix(marker))
    {
        rest = after.trim_start();
    }
    let lower = rest.to_ascii_lowercase();
    let label = ["meeting date", "date"]
        .iter()
        .find(|label| lower.starts_with(*label))?;
    let value = rest[label.len()..].trim_start().strip_prefix(':')?;
    iso_date(value)
}

impl NoteSource for FileSource {
    fn provider(&self) -> Provider {
        Provider::File
    }

    fn asks_for_dates(&self) -> bool {
        self.kind != FileKind::Json
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities {
            import_notes: true,
            ..Capabilities::default()
        }
    }

    /// Returns only the selected notes. A file cannot expire, be revoked, or
    /// rate-limit, so this never fails once the file is read.
    fn fetch(&mut self, selection: &[String]) -> Result<Vec<ContextItem>, SourceError> {
        Ok(self
            .notes
            .iter()
            .filter(|note| {
                selection
                    .iter()
                    .any(|id| id.trim() == note.source_id.trim())
            })
            .cloned()
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::{fetch_selection, ContextStore};
    use crate::context_import::PendingImport;

    const EXAMPLE: &str = r#"{"notes":[
        {"id":"n1","title":"Garden welcome guide","date":"2026-10-28","text":"Draft a one-page guide. Robin suggested a map of the tool shed."},
        {"id":"n2","date":"2026-11-02","text":"Visitors asked where to find watering cans."},
        {"id":"n3","title":"No date","date":"","text":"Fictional undated reference material."}
    ]}"#;

    #[test]
    fn a_notes_file_lists_its_notes_and_serves_the_selection() {
        let mut source = FileSource::parse(EXAMPLE).unwrap();
        let listed = source.summaries();
        assert_eq!(listed.len(), 3);
        assert_eq!(listed[0].title, "Garden welcome guide");
        assert_eq!(listed[1].title, "Untitled note");
        assert!(listed[0].preview.starts_with("Draft a one-page guide."));
        let ids = vec!["n2".to_string(), "n3".to_string()];
        let fetched = fetch_selection(&mut source, &ids, &|| false, &mut |_| true).unwrap();
        assert_eq!(fetched.len(), 2);
        let mut store = ContextStore::default();
        let outcome = store.merge(Provider::File, &ids, fetched);
        assert_eq!(
            (outcome.added, outcome.rejected),
            (2, 0),
            "an explicitly empty file date stays unknown"
        );
        assert_eq!(store.items()[0].source_id, "n2");
        assert_eq!(store.items()[0].provider, Provider::File);
        assert_eq!(store.items()[0].source_date, "2026-11-02");
        assert_eq!(store.items()[1].source_id, "n3");
        assert!(store.items()[1].source_date.is_empty());
        assert!(store.items().iter().all(|note| note.source_id != "n1"));
    }

    #[test]
    fn unselected_notes_are_not_imported() {
        let mut source = FileSource::parse(EXAMPLE).unwrap();
        let fetched =
            fetch_selection(&mut source, &["n1".to_string()], &|| false, &mut |_| true).unwrap();
        assert_eq!(fetched.len(), 1);
        assert_eq!(fetched[0].source_id, "n1");
    }

    #[test]
    fn wrong_or_empty_files_are_refused_with_a_plain_message() {
        assert!(FileSource::parse("not json")
            .unwrap_err()
            .contains("notes file"));
        assert!(FileSource::parse(r#"{"notes":[]}"#)
            .unwrap_err()
            .contains("no notes"));
        assert!(FileSource::parse(r#"{"notes":[{"id":"x"}]}"#).is_err());
    }

    #[test]
    fn a_long_note_is_previewed_short_and_the_list_is_capped() {
        let many: Vec<String> = (0..MAX_NOTES + 5)
            .map(|i| {
                format!(
                    r#"{{"id":"n{i}","date":"2026-01-01","text":"{}"}}"#,
                    "x".repeat(300)
                )
            })
            .collect();
        let text = format!(r#"{{"notes":[{}]}}"#, many.join(","));
        let source = FileSource::parse(&text).unwrap();
        let listed = source.summaries();
        assert_eq!(listed.len(), MAX_NOTES);
        assert_eq!(source.skipped, 5);
        assert_eq!(listed[0].preview.chars().count(), PREVIEW_CHARS + 1);
        assert!(listed[0].preview.ends_with('…'));
    }

    #[test]
    fn importing_the_same_file_again_keeps_each_note_once_and_a_newer_revision_replaces() {
        let ids = vec!["n1".to_string(), "n2".to_string()];
        let mut store = ContextStore::default();
        let mut source = FileSource::parse(EXAMPLE).unwrap();
        let first = fetch_selection(&mut source, &ids, &|| false, &mut |_| true).unwrap();
        let outcome = store.merge(Provider::File, &ids, first);
        assert_eq!(outcome.added, 2);
        // The same file again: nothing is duplicated or changed.
        let mut again = FileSource::parse(EXAMPLE).unwrap();
        let second = fetch_selection(&mut again, &ids, &|| false, &mut |_| true).unwrap();
        let outcome = store.merge(Provider::File, &ids, second);
        assert_eq!((outcome.added, outcome.unchanged), (0, 2));
        assert_eq!(store.items().len(), 2);
        // A newer revision of one note replaces it; an older one is ignored.
        let newer = EXAMPLE.replace(
            r#"{"id":"n1","title":"Garden welcome guide","date":"2026-10-28","text":"Draft a one-page guide. Robin suggested a map of the tool shed.""#,
            r#"{"id":"n1","title":"Garden welcome guide","date":"2026-10-28","revision":2,"text":"Draft a one-page guide with a map of the tool shed.""#,
        );
        let mut newer = FileSource::parse(&newer).unwrap();
        let third = fetch_selection(&mut newer, &ids, &|| false, &mut |_| true).unwrap();
        let outcome = store.merge(Provider::File, &ids, third);
        assert_eq!((outcome.updated, outcome.unchanged), (1, 1));
        let n1 = store.items().iter().find(|i| i.source_id == "n1").unwrap();
        assert_eq!(n1.revision, 2);
        assert!(n1.excerpt.contains("with a map"));
        assert_eq!(n1.source_date, "2026-10-28", "the source reference stays");
        let mut older = FileSource::parse(EXAMPLE).unwrap();
        let fourth = fetch_selection(&mut older, &ids, &|| false, &mut |_| true).unwrap();
        let outcome = store.merge(Provider::File, &ids, fourth);
        assert_eq!(
            outcome.unchanged, 2,
            "an older revision never rolls a note back"
        );
    }

    #[test]
    fn a_repeated_id_in_one_file_is_listed_once() {
        let text = r#"{"notes":[
            {"id":"n1","date":"2026-01-01","text":"first"},
            {"id":" n1 ","date":"2026-01-02","text":"second"}
        ]}"#;
        let source = FileSource::parse(text).unwrap();
        assert_eq!(source.summaries().len(), 1);
        assert_eq!(source.skipped, 1);
        assert!(source.summaries()[0].preview.starts_with("first"));
    }

    #[test]
    fn an_oversized_file_is_refused_before_it_is_read() {
        let path = std::env::temp_dir().join(format!("talkqte-notes-{}.json", std::process::id()));
        std::fs::write(&path, vec![b' '; (MAX_FILE_BYTES + 1) as usize]).unwrap();
        let result = FileSource::read(&path);
        let _ = std::fs::remove_file(&path);
        assert!(result.unwrap_err().contains("larger than 1 MB"));
    }

    /// A fictional summary as another note-taker might export it.
    const SUMMARY: &str = "---\ntitle: Garden committee check-in\ndate: \"2026-10-21\"\ntags: [garden]\n---\n# Committee notes\n\n## Overview\nThe fictional committee chose a one-page welcome guide.\n\n## Action items\n- Robin drafts the guide by Friday.\n";

    fn document(kind: FileKind, text: &str) -> Result<FileSource, String> {
        FileSource::parse_document(
            text,
            Document {
                kind,
                name: "Tool shed rota",
                source_id: "file-fictional".into(),
                revision: 1,
            },
        )
    }

    fn only_note(source: FileSource) -> ContextItem {
        assert_eq!((source.notes.len(), source.skipped), (1, 0));
        source.notes.into_iter().next().unwrap()
    }

    /// A folder of its own for one test's fictional files.
    fn folder(test: &str) -> std::path::PathBuf {
        let folder =
            std::env::temp_dir().join(format!("talkqte-note-files-{}-{test}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    #[test]
    fn a_markdown_file_is_one_note_with_its_front_matter_title_and_date() {
        let mut source = document(FileKind::Markdown, SUMMARY).unwrap();
        let listed = source.summaries();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].title, "Garden committee check-in");
        assert_eq!(listed[0].source_date, "2026-10-21");
        assert!(listed[0].preview.starts_with("# Committee notes"));
        let ids = vec![listed[0].source_id.clone()];
        let fetched = fetch_selection(&mut source, &ids, &|| false, &mut |_| true).unwrap();
        let mut store = ContextStore::default();
        assert_eq!(store.merge(Provider::File, &ids, fetched).added, 1);
        let note = &store.items()[0];
        assert_eq!(note.provider, Provider::File);
        // Front matter is metadata, not note text; the rest is kept as written.
        assert!(!note.excerpt.contains("tags:"));
        assert!(note
            .excerpt
            .contains("## Action items\n- Robin drafts the guide by Friday."));
    }

    #[test]
    fn a_first_line_heading_is_the_title_and_the_file_name_is_the_fallback() {
        let note = only_note(
            document(FileKind::Markdown, "\n# Garden plan ##\nSeedlings first.").unwrap(),
        );
        assert_eq!(note.title, "Garden plan");
        assert_eq!(
            note.excerpt, "Seedlings first.",
            "the heading becomes the title, not text"
        );
        // Only a level-one heading on the first line names the note.
        for text in [
            "## Overview\nSeedlings first.",
            "Seedlings first.\n# Later heading",
            "#hashtag on the first line",
            "    # indented code",
        ] {
            let note = only_note(document(FileKind::Markdown, text).unwrap());
            assert_eq!(note.title, "Tool shed rota", "{text}");
            assert_eq!(note.excerpt, text.trim());
        }
        assert_eq!(
            only_note(document(FileKind::Markdown, "# C#\nNotes.").unwrap()).title,
            "C#"
        );
        // Front matter needs a closing line; otherwise it is ordinary text.
        let open = "---\ntitle: Not front matter\n# Not a first-line heading";
        let note = only_note(document(FileKind::Markdown, open).unwrap());
        assert_eq!(note.title, "Tool shed rota");
        assert_eq!(note.excerpt, open);
        // Horizontal rules around a paragraph keep the paragraph as text.
        let rules = "---\nA fictional introduction.\n---\nNotes.";
        assert_eq!(
            only_note(document(FileKind::Markdown, rules).unwrap()).excerpt,
            rules
        );
        // Only single-word `key:` lines make front matter; anything else
        // between two rules stays note text.
        for text in [
            "---\n## Action items\n- Robin: draft the guide by Friday\n---\nThe committee met.",
            "---\nRobin said: ready\n---\nNotes.",
        ] {
            assert_eq!(
                only_note(document(FileKind::Markdown, text).unwrap()).excerpt,
                text
            );
        }
        // A front matter title wins, and the heading then stays in the text.
        let both = "---\ntitle: From front matter\n---\n# From the heading\nNotes.";
        let note = only_note(document(FileKind::Markdown, both).unwrap());
        assert_eq!(note.title, "From front matter");
        assert!(note.excerpt.starts_with("# From the heading"));
    }

    #[test]
    fn plain_text_is_titled_by_its_file_name_and_dated_by_a_date_line() {
        let text = "\u{FEFF}# Not a heading in plain text\r\nDate: 2026-11-04\r\nRobin has the shed key on Tuesdays.\r\n";
        let note = only_note(document(FileKind::Text, text).unwrap());
        assert_eq!(note.title, "Tool shed rota");
        assert_eq!(note.source_date, "2026-11-04");
        assert_eq!(
            note.excerpt,
            "# Not a heading in plain text\nDate: 2026-11-04\nRobin has the shed key on Tuesdays."
        );
        // Front matter is a Markdown convention; plain text keeps it as text.
        let text = "---\ntitle: Not a title\n---\nKey.";
        let note = only_note(document(FileKind::Text, text).unwrap());
        assert_eq!(
            (note.title.as_str(), note.excerpt.as_str()),
            ("Tool shed rota", text)
        );
    }

    #[test]
    fn only_a_labeled_unambiguous_date_near_the_top_is_read() {
        let date_of =
            |text: &str| only_note(document(FileKind::Markdown, text).unwrap()).source_date;
        for text in [
            "Date: 2026-10-21\nNotes.",
            "**Date:** 2026-10-21 (Tuesday)\nNotes.",
            "- Meeting date: 2026-10-21\nNotes.",
            "> _date_: 2026-10-21.\nNotes.",
            "---\ndate: 2026-10-21T09:30:00Z\n---\nNotes.",
            "\u{FEFF}---\ndate: 2026-10-21\n---\nNotes.",
            "# Garden plan\nDate: 2026-10-21\nNotes.",
            "---\ntitle: Named in front matter\n---\n# Heading\nDate: 2026-10-21\nNotes.",
        ] {
            assert_eq!(date_of(text), "2026-10-21", "{text}");
        }
        for text in [
            "Date: 21/10/2026\nNotes.",
            "Date: 10/21/2026\nNotes.",
            "Date: October 21, 2026\nNotes.",
            "Date: 2026-02-30\nNotes.",
            "Date: 2026-10-21-2026-10-23\nNotes.",
            "Date: 2026-10-210\nNotes.",
            "Dates for the open day: 2026-12-01\nNotes.",
            "Date of the next meeting: 2026-12-01\nNotes.",
            "Due: 2026-11-05\nNotes.",
            "The fictional plan is due 2026-11-05.",
            "---\ndate: next Tuesday\n---\nNotes.",
            // A dated item under a later heading is about something else.
            "# Open day planning\n## Decisions\n- Venue: the community garden\n- Date: 2026-12-05",
            "Notes.\n## Later\nDate: 2026-12-05",
        ] {
            assert_eq!(date_of(text), "", "{text}");
        }
        // A labeled date deep in the notes is about something else.
        let late = format!("{}Date: 2026-12-01", "A line.\n".repeat(DATE_LINE_SEARCH));
        assert_eq!(date_of(&late), "");
    }

    /// Fetches every note of `source` through the chooser's import
    /// attempt, as the import command does, with the dates entered for it.
    fn fetch_entered(source: FileSource, dates: &[(&str, &str)]) -> Vec<ContextItem> {
        let ids: Vec<String> = source
            .summaries()
            .into_iter()
            .map(|note| note.source_id)
            .collect();
        let dates = dates
            .iter()
            .map(|(id, date)| (id.to_string(), date.to_string()))
            .collect();
        PendingImport::new(Box::new(source))
            .start()
            .unwrap()
            .fetch_with_dates(&ids, &dates)
            .unwrap()
    }

    #[test]
    fn a_date_the_person_enters_fills_only_a_markdown_or_text_note_without_one() {
        let undated =
            || document(FileKind::Markdown, "# Gate sign\nA sign might cost less.").unwrap();
        assert!(undated().asks_for_dates());
        // Nothing entered, an entry for another note, or one that is not a
        // real date fills nothing.
        let unfilled: [&[(&str, &str)]; 4] = [
            &[],
            &[("another-note", "2026-10-21")],
            &[("file-fictional", "2026-02-30")],
            &[("file-fictional", "21/10/2026")],
        ];
        for entered in unfilled {
            assert_eq!(
                fetch_entered(undated(), entered)[0].source_date,
                "",
                "{entered:?}"
            );
        }
        let filled = fetch_entered(undated(), &[("file-fictional", " 2026-10-21 ")]);
        assert_eq!(filled[0].source_date, "2026-10-21");
        let ids = vec!["file-fictional".to_string()];
        let mut store = ContextStore::default();
        let imported = store.merge(Provider::File, &ids, fetch_entered(undated(), &[]));
        assert_eq!(
            (imported.added, imported.rejected),
            (1, 0),
            "unknown file date is preserved, not fabricated"
        );
        assert_eq!(store.items()[0].source_date, "");
        store.remove(Provider::File, &ids[0]);
        assert_eq!(store.merge(Provider::File, &ids, filled).added, 1);
        assert_eq!(store.items()[0].source_date, "2026-10-21");
        // A date from the file is never replaced.
        let dated = document(FileKind::Markdown, SUMMARY).unwrap();
        let kept = fetch_entered(dated, &[("file-fictional", "2026-01-01")]);
        assert_eq!(kept[0].source_date, "2026-10-21");
        // A single JSON file does not take an entered date; an explicitly
        // blank source date remains unknown.
        let json = || {
            FileSource::parse(r#"{"notes":[{"id":"n3","date":"","text":"Gate sign."}]}"#).unwrap()
        };
        assert!(!json().asks_for_dates());
        assert_eq!(
            fetch_entered(json(), &[("n3", "2026-10-21")])[0].source_date,
            ""
        );
    }

    #[test]
    fn a_long_note_keeps_the_existing_excerpt_title_and_preview_limits() {
        let body = "Seedlings. ".repeat(600);
        let expected_original = body.trim().chars().count();
        let text = format!("# {}\n{body}", "Long title ".repeat(40));
        let source = document(FileKind::Markdown, &text).unwrap();
        let summary = &source.summaries()[0];
        assert!(summary.preview.ends_with('…'));
        assert_eq!(summary.preview.chars().count(), PREVIEW_CHARS + 1);
        assert_eq!(summary.original_chars, Some(expected_original));
        let ids = vec!["file-fictional".to_string()];
        let fetched = fetch_entered(source, &[("file-fictional", "2026-10-21")]);
        let mut store = ContextStore::default();
        let outcome = store.merge(Provider::File, &ids, fetched);
        assert_eq!((outcome.added, outcome.shortened), (1, 1));
        let note = &store.items()[0];
        assert_eq!(
            note.excerpt.chars().count(),
            crate::context::MAX_EXCERPT_CHARS
        );
        assert_eq!(note.original_chars, Some(expected_original));
        assert_eq!(note.title.chars().count(), crate::context::MAX_TITLE_CHARS);
        // A note that fits within the excerpt limit omits original_chars.
        let short_source = document(
            FileKind::Markdown,
            &format!("# Fits\n{}", "a".repeat(crate::context::MAX_EXCERPT_CHARS)),
        )
        .unwrap();
        assert_eq!(short_source.summaries()[0].original_chars, None);
    }

    #[cfg(unix)]
    #[test]
    fn writerless_fifo_directory_and_device_are_refused_without_blocking_and_regular_symlinks_work()
    {
        use std::os::unix::ffi::OsStrExt;
        use std::os::unix::fs::symlink;
        let folder = folder("special-file-refusal");
        let fifo = folder.join("writerless.md");
        let c_path = std::ffi::CString::new(fifo.as_os_str().as_bytes()).unwrap();
        // SAFETY: a live NUL-terminated path; mkfifo creates only this test FIFO.
        assert_eq!(unsafe { libc::mkfifo(c_path.as_ptr(), 0o600) }, 0);
        let (send, receive) = std::sync::mpsc::channel();
        let worker = std::thread::spawn(move || {
            send.send(FileSource::read(&fifo).map(|_| ())).unwrap();
        });
        assert_eq!(
            receive
                .recv_timeout(std::time::Duration::from_secs(2))
                .expect("FIFO open must not wait for a writer"),
            Err(UNREADABLE.into())
        );
        worker.join().unwrap();
        let directory = folder.join("directory.txt");
        std::fs::create_dir(&directory).unwrap();
        assert_eq!(FileSource::read(&directory).unwrap_err(), UNREADABLE);
        let device = folder.join("device.txt");
        symlink("/dev/null", &device).unwrap();
        assert_eq!(FileSource::read(&device).unwrap_err(), UNREADABLE);
        let regular = folder.join("regular.md");
        std::fs::write(&regular, "Fictional note body.").unwrap();
        let alias = folder.join("alias.md");
        symlink(&regular, &alias).unwrap();
        assert_eq!(FileSource::read(&regular).unwrap().summaries().len(), 1);
        assert_eq!(FileSource::read(&alias).unwrap().summaries().len(), 1);
        let dangling = folder.join("dangling.md");
        symlink(folder.join("missing-target.md"), &dangling).unwrap();
        assert_eq!(FileSource::read(&dangling).unwrap_err(), UNREADABLE);
        let dir_alias = folder.join("dir-alias.md");
        symlink(&directory, &dir_alias).unwrap();
        assert_eq!(FileSource::read(&dir_alias).unwrap_err(), UNREADABLE);
        let oversized = folder.join("oversized-target.md");
        std::fs::write(&oversized, vec![b'a'; (MAX_FILE_BYTES + 1) as usize]).unwrap();
        let oversized_alias = folder.join("oversized-alias.md");
        symlink(&oversized, &oversized_alias).unwrap();
        assert_eq!(FileSource::read(&oversized_alias).unwrap_err(), TOO_LARGE);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn realistic_fictional_exports_cover_frontmatter_quotes_malformed_blocks_and_empty_bodies() {
        let md = |name: &str, text: &str| {
            FileSource::parse_document(
                text,
                Document {
                    kind: FileKind::Markdown,
                    name,
                    source_id: "file-fictional-n4".into(),
                    revision: 1,
                },
            )
        };
        // Quoted dates (single, double, ISO timestamp), uppercase keys, `...` close, and leap day.
        for (text, expected_title, expected_date) in [
            (
                "---\ntitle: 'Orchard water rota'\ndate: '2026-10-21'\n---\nCheck the west tap.\n",
                "Orchard water rota",
                "2026-10-21",
            ),
            (
                "---\nTitle: \"Tool shed audit\"\nDate: '2026-10-21T14:30:00-05:00'\n...\nCount the rakes.\n",
                "Tool shed audit",
                "2026-10-21",
            ),
            (
                "---\ntitle: \"\"\ndate: 2028-02-29\n---\n# Leap day planning\nConfirm greenhouse glass.\n",
                "Leap day planning",
                "2028-02-29",
            ),
            (
                "---\ntitle: Fallback date line\ndate: \"\"\n---\nDate: 2026-11-09\nOrder compost bags.\n",
                "Fallback date line",
                "2026-11-09",
            ),
        ] {
            let note = only_note(md("2026-09-01-ignored-name", text).unwrap());
            assert_eq!(note.title, expected_title, "{text}");
            assert_eq!(note.source_date, expected_date, "{text}");
        }

        // Filename ISO dates are never guessed; undated notes ask the user.
        let from_dated_name = md(
            "2026-10-21-garden-sync",
            "# Garden sync\nReview the fictional seed list.\n",
        )
        .unwrap();
        assert!(from_dated_name.asks_for_dates());
        let note = only_note(from_dated_name);
        assert_eq!(note.title, "Garden sync");
        assert_eq!(note.source_date, "");

        // Non-leap Feb 29, mismatched quotes, and malformed frontmatter stay safe and undated.
        for text in [
            "---\ndate: 2026-02-29\n---\nNotes after invalid leap day.\n",
            "---\ndate: \"2026-10-21\n---\nNotes after mismatched quote.\n",
            "---\n---\nNotes after empty rule pair.\n",
        ] {
            let note = only_note(md("Fallback name", text).unwrap());
            assert_eq!(note.source_date, "", "{text}");
            assert!(!note.excerpt.is_empty(), "{text}");
        }
        // A leading blank line before `---` keeps the block as body text rather than front matter.
        let leading_blank = "\n---\ntitle: Not front matter\n---\nBody text.\n";
        let note = only_note(md("Fallback name", leading_blank).unwrap());
        assert_eq!(note.title, "Fallback name");
        assert!(note.excerpt.starts_with("---\ntitle: Not front matter"));

        // Frontmatter with no remaining body text (or only a heading) is refused.
        for empty in [
            "---\ntitle: Empty export\ndate: 2026-10-21\n---\n",
            "---\ntitle: Whitespace export\ndate: 2026-10-21\n---\n   \n\t\n",
            "---\ndate: 2026-10-21\n---\n# Only a heading\n\n",
        ] {
            assert_eq!(md("Empty export", empty).unwrap_err(), NO_TEXT, "{empty:?}");
        }
    }

    #[test]
    fn unsupported_oversized_empty_or_binary_files_are_refused_with_a_plain_message() {
        let folder = folder("refused");
        let read = |name: &str, bytes: &[u8]| {
            let path = folder.join(name);
            std::fs::write(&path, bytes).unwrap();
            FileSource::read(&path).map(|source| source.notes.len())
        };
        let refused = |message: &str| -> Result<usize, String> { Err(message.to_string()) };
        for name in [
            "summary.docx",
            "summary.pdf",
            "summary.html",
            "summary.rtf",
            "summary",
        ] {
            assert_eq!(read(name, b"Notes."), refused(UNSUPPORTED), "{name}");
        }
        for name in ["call.srt", "call.VTT"] {
            let captions = b"1\n00:00:01,000 --> 00:00:02,000\nHello.";
            assert_eq!(read(name, captions), refused(TRANSCRIPT), "{name}");
        }
        let oversized = vec![b'a'; (MAX_FILE_BYTES + 1) as usize];
        assert_eq!(read("big.md", &oversized), refused(TOO_LARGE));
        assert_eq!(
            read("title-only.md", b"# Just a title\n\n"),
            refused(NO_TEXT)
        );
        assert_eq!(read("blank.txt", b"  \n\n"), refused(NO_TEXT));
        // Renamed PDF and Word files: binary, and not valid UTF-8 either.
        let pdf = b"%PDF-1.7\n%\xE2\xE3\xCF\xD3\n1 0 obj\nstream\n\x78\x9c\x00\x01";
        assert_eq!(read("renamed.txt", pdf), refused(NOT_TEXT));
        assert_eq!(
            read("renamed.md", b"PK\x03\x04\x14\x00\x06\x00"),
            refused(NOT_TEXT)
        );
        assert_eq!(read("latin1.txt", b"caf\xe9 notes"), refused(UNREADABLE));
        assert_eq!(read("UPPER.MD", b"Notes.").unwrap(), 1);
        assert_eq!(read("long.markdown", b"Notes.").unwrap(), 1);
        // Only a Markdown or plain-text file asks for a missing date.
        std::fs::write(
            folder.join("notes.json"),
            r#"{"notes":[{"id":"n1","date":"","text":"x"}]}"#,
        )
        .unwrap();
        assert!(!FileSource::read(&folder.join("notes.json"))
            .unwrap()
            .asks_for_dates());
        assert!(FileSource::read(&folder.join("UPPER.MD"))
            .unwrap()
            .asks_for_dates());
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// A fictional plain-text transcript in the layout of Otter's own TXT
    /// sample: a speaker and time line, then the words, and a branding line.
    const SPEAKER_TRANSCRIPT_TEXT: &str = "Robin Vale  00:00\nShall we start with the tool shed rota?\n\nSam Okafor  00:07\nYes. Saturdays are still uncovered.\n\nRobin Vale  00:15\nThen I will ask the new volunteers.\n\nTranscribed by https://otter.ai\n";

    #[test]
    fn a_speaker_and_time_transcript_is_refused_as_a_transcript_not_a_note() {
        for kind in [FileKind::Text, FileKind::Markdown] {
            assert_eq!(
                document(kind, SPEAKER_TRANSCRIPT_TEXT).unwrap_err(),
                SPEAKER_TRANSCRIPT,
                "{kind:?}"
            );
        }
        // Without the branding line, with hours, a tab, a title above, or
        // Windows line endings, it is still a transcript.
        let variants = [
            "Robin Vale  0:00\nHello.\nSam Okafor  0:05\nHi.\nRobin Vale  0:09\nRota first.\n",
            "Robin Vale  1:00:00\nHello.\n\nSam Okafor  1:00:05\nHi.\n\nRobin Vale  1:00:09\nRota.\n",
            "Robin Vale\t00:00\nHello.\nSam Okafor\t00:05\nHi.\nRobin Vale\t00:09\nRota.\n",
            "Garden committee\r\n\r\nRobin Vale  00:00\r\nHello.\r\nSam Okafor  00:05\r\nHi.\r\nRobin Vale  00:09\r\nRota.\r\n",
        ];
        for text in variants {
            assert_eq!(
                document(FileKind::Text, text).unwrap_err(),
                SPEAKER_TRANSCRIPT,
                "{text:?}"
            );
        }
        // A cloud export that adds the transcript below the summary carries
        // the transcript too, so it is refused as a whole.
        let combined = format!(
            "Garden committee check-in\n\nOverview\nThe fictional committee chose a welcome guide.\n\nAction Items\nRobin drafts the guide.\n\nTranscript\n{SPEAKER_TRANSCRIPT_TEXT}"
        );
        assert_eq!(
            document(FileKind::Text, &combined).unwrap_err(),
            SPEAKER_TRANSCRIPT
        );
        // Through the reader, with a .txt name, the refusal has no path or text.
        let folder = folder("speaker-transcript");
        let path = folder.join("Garden committee.txt");
        std::fs::write(&path, SPEAKER_TRANSCRIPT_TEXT).unwrap();
        assert_eq!(FileSource::read(&path).unwrap_err(), SPEAKER_TRANSCRIPT);
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_summary_with_a_few_times_or_a_branding_line_is_still_a_note() {
        // A fictional summary in Otter's documented sections, with Otter's
        // branding line and a dated top line, stays one note with its date.
        let summary = "Date: 2026-10-21\n\nOverview\nThe fictional committee chose a one-page welcome guide.\n\nAction Items\n- Robin Vale: draft the guide by Friday.\n\nOutline\nTool shed rota  00:00\nThe committee reviewed Saturday cover.\n\nTranscribed by https://otter.ai\n";
        let note = only_note(document(FileKind::Text, summary).unwrap());
        assert_eq!(note.title, "Tool shed rota");
        assert_eq!(note.source_date, "2026-10-21");
        assert!(note.excerpt.contains("Action Items"));
        // Two turns are not enough, and times inside a sentence, list items,
        // headings, single spaces and clock times with words after them are
        // not speaker lines.
        let notes = [
            "Robin Vale  00:00\nHello.\nSam Okafor  00:05\nHi.\n",
            "- Robin Vale  00:00\nHello.\n- Sam Okafor  00:05\nHi.\n- Robin Vale  00:09\nRota.\n",
            "## Opening  00:00\nHello.\n## Rota  00:05\nHi.\n## Close  00:09\nBye.\n",
            "Robin Vale 00:00\nHello.\nSam Okafor 00:05\nHi.\nRobin Vale 00:09\nRota.\n",
            "Starts  10:30 sharp\nBring gloves.\nEnds  12:00 sharp\nTidy up.\nLunch  12:30 sharp\nSoup.\n",
            "Opening  00:00\n\nRota  00:05\n\nClose  00:09\n\n",
            "Robin Vale  0:0\nHello.\nSam Okafor  000:05\nHi.\nRobin Vale  00:5\nRota.\n",
        ];
        for text in notes {
            assert!(document(FileKind::Text, text).is_ok(), "{text:?}");
        }
    }

    #[test]
    fn choosing_the_same_file_again_keeps_one_copy_and_a_saved_change_replaces_it() {
        let folder = folder("repeat");
        let path = folder.join("Garden committee.md");
        std::fs::write(&path, SUMMARY).unwrap();
        let import = |store: &mut ContextStore, path: &Path| {
            let mut source = FileSource::read(path).unwrap();
            let ids: Vec<String> = source
                .summaries()
                .into_iter()
                .map(|note| note.source_id)
                .collect();
            let fetched = fetch_selection(&mut source, &ids, &|| false, &mut |_| true).unwrap();
            store.merge(Provider::File, &ids, fetched)
        };
        let mut store = ContextStore::default();
        assert_eq!(import(&mut store, &path).added, 1);
        assert_eq!(import(&mut store, &path).unchanged, 1);
        // The same file, saved later with a change, replaces its copy.
        std::fs::write(&path, SUMMARY.replace("by Friday", "by Thursday")).unwrap();
        let later = std::time::SystemTime::now() + std::time::Duration::from_secs(60);
        std::fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(later)
            .unwrap();
        assert_eq!(import(&mut store, &path).updated, 1);
        assert!(store.items()[0].excerpt.contains("by Thursday"));
        // Another file with the same name is a different note.
        std::fs::create_dir_all(folder.join("other")).unwrap();
        let namesake = folder.join("other").join("Garden committee.md");
        std::fs::write(&namesake, SUMMARY).unwrap();
        assert_eq!(import(&mut store, &namesake).added, 1);
        assert_eq!(store.items().len(), 2);
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// Run by the test below in a process whose home and temporary folders
    /// are one empty folder.
    #[test]
    #[ignore = "run through test_isolation"]
    fn isolated_note_file_import() {
        let path = std::path::PathBuf::from(std::env::var("TALKQTE_TEST_NOTE_FILE").unwrap());
        let before = std::fs::read(&path).unwrap();
        let mut source = FileSource::read(&path).unwrap();
        let ids: Vec<String> = source
            .summaries()
            .into_iter()
            .map(|note| note.source_id)
            .collect();
        let fetched = fetch_selection(&mut source, &ids, &|| false, &mut |_| true).unwrap();
        let mut store = ContextStore::default();
        assert_eq!(store.merge(Provider::File, &ids, fetched).added, 1);
        assert_eq!(
            std::fs::read(&path).unwrap(),
            before,
            "the chosen file is unchanged"
        );
    }

    #[test]
    fn reading_a_note_file_writes_no_file_and_prints_nothing() {
        let folder = folder("isolated");
        let path = folder.join("Garden committee.md");
        std::fs::write(&path, SUMMARY).unwrap();
        let crate::test_isolation::Isolated { left, printed } = crate::test_isolation::run(
            "notes_file::tests::isolated_note_file_import",
            &[("TALKQTE_TEST_NOTE_FILE", path.to_str().unwrap())],
            &[],
        );
        let _ = std::fs::remove_dir_all(&folder);
        assert!(left.is_empty(), "reading the file left files: {left:?}");
        for private in ["Garden committee", "welcome guide", "Robin"] {
            assert!(!printed.contains(private), "printed {private}: {printed}");
        }
    }
}

#[cfg(test)]
mod batch_tests {
    use super::*;
    use crate::context::ContextStore;
    #[test]
    fn batch_lists_readable_undated_and_dated_files_with_per_file_errors_before_import() {
        let root =
            std::env::temp_dir().join(format!("talkqte-fictional-batch-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let paths = [
            root.join("reference.md"),
            root.join("rota.txt"),
            root.join("bad.md"),
        ];
        std::fs::write(
            &paths[0],
            "# Fictional reference\nUse a fixed camera journey.",
        )
        .unwrap();
        std::fs::write(&paths[1], "Date: 2026-11-04\nReview the fictional rota.").unwrap();
        std::fs::write(&paths[2], [0xff]).unwrap();
        let (mut source, summaries, files) = FileSource::read_batch(&paths).unwrap();
        assert_eq!(summaries.len(), 2);
        assert_eq!(summaries[0].source_date, "");
        assert_eq!(summaries[1].source_date, "2026-11-04");
        assert_eq!(summaries[0].file_name.as_deref(), Some("reference.md"));
        assert_eq!(files[2].note_count, 0);
        assert!(files[2].error.is_some());
        let mut store = ContextStore::default();
        assert!(store.items().is_empty());
        let selection = vec![summaries[0].source_id.clone()];
        let fetched = source.fetch(&selection).unwrap();
        assert_eq!(store.merge(Provider::File, &selection, fetched).added, 1);
        assert_eq!(store.items()[0].source_date, "");
        assert_eq!(store.items()[0].title, "Fictional reference");
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn repeated_json_ids_are_reported_without_aliasing_selection() {
        let root = std::env::temp_dir().join(format!(
            "talkqte-fictional-batch-ids-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let paths = [root.join("first.json"), root.join("second.json")];
        for (path, text) in paths
            .iter()
            .zip(["First fictional note", "Second fictional note"])
        {
            std::fs::write(
                path,
                format!(r#"{{"notes":[{{"id":"same","date":"2026-11-04","text":"{text}"}}]}}"#),
            )
            .unwrap();
        }
        let (mut source, summaries, files) = FileSource::read_batch(&paths).unwrap();
        assert_eq!(summaries.len(), 1);
        assert_eq!(source.skipped, 1);
        assert!(files[1]
            .error
            .as_deref()
            .unwrap()
            .contains("repeated note IDs"));
        assert_eq!(
            source.fetch(&["same".into()]).unwrap()[0].excerpt,
            "First fictional note"
        );
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn chooser_limit_is_aggregate_and_keeps_selection_order() {
        let root = std::env::temp_dir().join(format!(
            "talkqte-fictional-batch-count-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let paths = [root.join("first.json"), root.join("second.json")];
        for (batch, path) in paths.iter().enumerate() {
            let notes: Vec<_> = (0..150)
                .map(|index| {
                    serde_json::json!({
                        "id": format!("{batch}-{index}"), "date": "", "text": "Fictional reference"
                    })
                })
                .collect();
            std::fs::write(path, serde_json::json!({"notes": notes}).to_string()).unwrap();
        }
        let (source, summaries, files) = FileSource::read_batch(&paths).unwrap();
        assert_eq!(summaries.len(), MAX_NOTES);
        assert_eq!(source.skipped, 100);
        assert_eq!((files[0].note_count, files[1].note_count), (150, 50));
        assert_eq!(summaries[0].source_id, "0-0");
        assert_eq!(summaries[199].source_id, "1-49");
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn aggregate_byte_and_file_limits_fail_without_unbounded_reads() {
        assert!(FileSource::read_batch(&[]).is_err());
        assert!(FileSource::read_batch(&vec![
            std::path::PathBuf::from("fictional.md");
            MAX_FILES + 1
        ])
        .is_err());
        let root = std::env::temp_dir().join(format!(
            "talkqte-fictional-batch-budget-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let paths: Vec<_> = (0..5)
            .map(|n| root.join(format!("reference-{n}.md")))
            .collect();
        for path in &paths {
            std::fs::write(path, vec![b'x'; 900_000]).unwrap();
        }
        let (_, summaries, files) = FileSource::read_batch(&paths).unwrap();
        assert_eq!(summaries.len(), 4);
        assert!(files[4].error.as_deref().unwrap().contains("4 MB"));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn mixed_batch_reports_per_file_refusals_without_leaking_paths_or_contents_while_preserving_valid_notes(
    ) {
        use crate::context_import::PendingImport;

        let root = std::env::temp_dir().join(format!(
            "talkqte-fictional-batch-mixed-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        let dir = root.join("private-harbour-notes");
        std::fs::create_dir_all(&dir).unwrap();

        let valid_md = dir.join("harbour.md");
        std::fs::write(
            &valid_md,
            "# Harbour jetty notes\nCheck the fictional timber latch.",
        )
        .unwrap();
        let valid_long = dir.join("long-brief.markdown");
        let long_body = format!("{}TAIL_SECRET", "b".repeat(2_015));
        std::fs::write(
            &valid_long,
            format!("---\ntitle: Long fictional brief\ndate: 2026-10-19\n---\n{long_body}"),
        )
        .unwrap();
        let valid_txt = dir.join("rota.txt");
        std::fs::write(
            &valid_txt,
            "Date: 2026-11-04\nConfirm the Saturday ferry rota.",
        )
        .unwrap();
        let valid_json = dir.join("bundle.json");
        std::fs::write(
            &valid_json,
            r#"{"notes":[
                {"id":"j-dated","title":"Boathouse log","date":" 2026-11-05 ","text":"Inspect fictional lifejackets."},
                {"id":"j-undated","title":"Slipway checklist","date":"   ","text":"Sweep the fictional slipway."}
            ]}"#,
        )
        .unwrap();

        let bad_ext = dir.join("agenda.pdf");
        std::fs::write(&bad_ext, b"PDF_SECRET_BODY").unwrap();
        let bad_binary = dir.join("binary.md");
        std::fs::write(&bad_binary, b"BINARY_SECRET\0PAYLOAD").unwrap();
        let bad_large = dir.join("oversized.txt");
        std::fs::write(&bad_large, vec![b'z'; (MAX_FILE_BYTES + 1) as usize]).unwrap();
        let bad_transcript = dir.join("otter-call.txt");
        std::fs::write(
            &bad_transcript,
            "Robin Vale  00:00\nTRANSCRIPT_SECRET_ONE\nSam Okafor  00:05\nSecond line.\nRobin Vale  00:10\nThird line.\n",
        )
        .unwrap();
        let bad_srt = dir.join("captions.srt");
        std::fs::write(&bad_srt, "1\n00:00:01,000 --> 00:00:03,000\nSRT_SECRET\n").unwrap();
        let bad_empty = dir.join("empty.md");
        std::fs::write(&bad_empty, "---\ntitle: Empty only\n---\n   \n").unwrap();

        let paths = vec![
            valid_md,
            bad_ext,
            valid_long,
            bad_binary,
            valid_txt,
            bad_large,
            bad_transcript,
            valid_json,
            bad_srt,
            bad_empty,
        ];
        let (source, summaries, files) = FileSource::read_batch(&paths).unwrap();
        assert_eq!(files.len(), 10);
        assert_eq!(summaries.len(), 5);

        // Valid notes keep selection order, basenames, dates (or empty), and original_chars.
        assert_eq!(summaries[0].title, "Harbour jetty notes");
        assert_eq!(summaries[0].source_date, "");
        assert_eq!(summaries[0].file_name.as_deref(), Some("harbour.md"));
        assert_eq!(summaries[0].original_chars, None);

        assert_eq!(summaries[1].title, "Long fictional brief");
        assert_eq!(summaries[1].source_date, "2026-10-19");
        assert_eq!(summaries[1].original_chars, Some(2_026));

        assert_eq!(summaries[2].title, "rota");
        assert_eq!(summaries[2].source_date, "2026-11-04");

        assert_eq!(summaries[3].source_id, "j-dated");
        assert_eq!(summaries[3].source_date, "2026-11-05");
        assert_eq!(summaries[4].source_id, "j-undated");
        assert_eq!(summaries[4].source_date, "");

        // Every invalid file reports a plain refusal with no path or content leak.
        for index in [1, 3, 5, 6, 8, 9] {
            assert_eq!(files[index].note_count, 0, "index {index}");
            let err = files[index].error.as_deref().expect("expected refusal");
            for secret in [
                "private-harbour-notes",
                "PDF_SECRET_BODY",
                "BINARY_SECRET",
                "TRANSCRIPT_SECRET_ONE",
                "SRT_SECRET",
                "Empty only",
            ] {
                assert!(!err.contains(secret), "refusal leaked {secret}: {err}");
            }
        }
        assert!(files[1].error.as_deref().unwrap().contains("Markdown"));
        assert!(files[3]
            .error
            .as_deref()
            .unwrap()
            .contains("not plain text"));
        assert!(files[5].error.as_deref().unwrap().contains("1 MB"));
        assert!(files[6].error.as_deref().unwrap().contains("transcript"));
        assert!(files[8].error.as_deref().unwrap().contains("transcript"));
        assert!(files[9].error.as_deref().unwrap().contains("no note text"));

        // Optional dates fill undated Markdown and empty-date JSON notes, never replace known dates.
        let ids: Vec<String> = summaries.iter().map(|s| s.source_id.clone()).collect();
        let dates = HashMap::from([
            (summaries[0].source_id.clone(), "2026-10-20".to_string()),
            (summaries[2].source_id.clone(), "2026-12-01".to_string()),
            ("j-undated".to_string(), "2026-10-22".to_string()),
        ]);
        let mut pending = PendingImport::new(Box::new(source));
        let fetched = pending
            .start()
            .unwrap()
            .fetch_with_dates(&ids, &dates)
            .unwrap();
        let mut store = ContextStore::default();
        let outcome = store.merge(Provider::File, &ids, fetched);
        assert_eq!(
            (outcome.added, outcome.shortened, outcome.rejected),
            (5, 1, 0)
        );
        assert_eq!(store.items()[0].source_date, "2026-10-20");
        assert_eq!(store.items()[1].excerpt.chars().count(), 2_000);
        assert_eq!(store.items()[1].original_chars, Some(2_026));
        assert!(!store.items()[1].excerpt.contains("TAIL_SECRET"));
        assert_eq!(
            store.items()[2].source_date,
            "2026-11-04",
            "known file date must not be replaced"
        );
        assert_eq!(store.items()[3].source_date, "2026-11-05");
        assert_eq!(store.items()[4].source_date, "2026-10-22");

        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn batch_enforces_session_cap_deduplication_and_revision_updates() {
        let root = std::env::temp_dir().join(format!(
            "talkqte-fictional-batch-cap-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();

        let mut store = ContextStore::default();
        // Seed 18 notes via JSON batch first.
        let seed_notes: Vec<_> = (0..18)
            .map(|i| {
                serde_json::json!({
                    "id": format!("seed-{i}"),
                    "title": format!("Seed {i}"),
                    "date": "2026-10-01",
                    "text": format!("Fictional seed note {i}")
                })
            })
            .collect();
        let seed_path = root.join("seed.json");
        std::fs::write(
            &seed_path,
            serde_json::json!({"notes": seed_notes}).to_string(),
        )
        .unwrap();
        let (mut seed_src, seed_summaries, _) = FileSource::read_batch(&[seed_path]).unwrap();
        let seed_ids: Vec<String> = seed_summaries.into_iter().map(|s| s.source_id).collect();
        let seed_fetched = seed_src.fetch(&seed_ids).unwrap();
        assert_eq!(
            store.merge(Provider::File, &seed_ids, seed_fetched).added,
            18
        );

        // Pick 4 more files: 2 added to reach 20, 2 over the session cap.
        let paths: Vec<_> = (0..4)
            .map(|i| {
                let p = root.join(format!("extra-{i}.md"));
                std::fs::write(&p, format!("# Extra {i}\nFictional extra body {i}.")).unwrap();
                p
            })
            .collect();
        let (mut src, summaries, _) = FileSource::read_batch(&paths).unwrap();
        let ids: Vec<String> = summaries.into_iter().map(|s| s.source_id).collect();
        let outcome = store.merge(Provider::File, &ids, src.fetch(&ids).unwrap());
        assert_eq!((outcome.added, outcome.over_limit), (2, 2));
        assert_eq!(store.items().len(), crate::context::MAX_ITEMS);

        // Re-picking the first two unchanged files deduplicates without error.
        let (mut again_src, again_summaries, _) = FileSource::read_batch(&paths[..2]).unwrap();
        let again_ids: Vec<String> = again_summaries.into_iter().map(|s| s.source_id).collect();
        let again = store.merge(
            Provider::File,
            &again_ids,
            again_src.fetch(&again_ids).unwrap(),
        );
        assert_eq!((again.added, again.updated, again.unchanged), (0, 0, 2));

        // Saving a newer revision of extra-0 replaces it even at the 20-note cap,
        // while a new 21st file in the same batch is still refused as over_limit.
        std::fs::write(&paths[0], "# Extra 0\nUpdated fictional extra body.").unwrap();
        let later = std::time::SystemTime::now() + std::time::Duration::from_secs(120);
        std::fs::File::options()
            .write(true)
            .open(&paths[0])
            .unwrap()
            .set_modified(later)
            .unwrap();
        let (mut rev_src, rev_summaries, _) =
            FileSource::read_batch(&[paths[0].clone(), paths[2].clone()]).unwrap();
        let rev_ids: Vec<String> = rev_summaries.into_iter().map(|s| s.source_id).collect();
        let rev = store.merge(Provider::File, &rev_ids, rev_src.fetch(&rev_ids).unwrap());
        assert_eq!((rev.updated, rev.over_limit), (1, 1));
        assert_eq!(store.items().len(), crate::context::MAX_ITEMS);
        assert!(store
            .items()
            .iter()
            .any(|item| item.excerpt.contains("Updated fictional extra body.")));

        // An older modification time never rolls back the newer revision.
        std::fs::write(&paths[0], "# Extra 0\nOlder fictional extra body.").unwrap();
        let earlier = std::time::SystemTime::now() - std::time::Duration::from_secs(120);
        std::fs::File::options()
            .write(true)
            .open(&paths[0])
            .unwrap()
            .set_modified(earlier)
            .unwrap();
        let (mut old_src, old_summaries, _) = FileSource::read_batch(&[paths[0].clone()]).unwrap();
        let old_ids: Vec<String> = old_summaries.into_iter().map(|s| s.source_id).collect();
        let old = store.merge(Provider::File, &old_ids, old_src.fetch(&old_ids).unwrap());
        assert_eq!((old.updated, old.unchanged), (0, 1));
        assert!(store
            .items()
            .iter()
            .any(|item| item.excerpt.contains("Updated fictional extra body.")));

        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn all_invalid_batch_returns_zero_notes_and_per_file_refusals() {
        let root = std::env::temp_dir().join(format!(
            "talkqte-fictional-batch-all-invalid-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let paths = vec![
            root.join("doc.pdf"),
            root.join("empty.md"),
            root.join("subs.vtt"),
        ];
        std::fs::write(&paths[0], b"SECRET_PDF").unwrap();
        std::fs::write(&paths[1], "   \n").unwrap();
        std::fs::write(
            &paths[2],
            "WEBVTT\n\n00:00:01.000 --> 00:00:02.000\nSECRET_VTT",
        )
        .unwrap();
        let (_source, summaries, files) = FileSource::read_batch(&paths).unwrap();
        assert!(summaries.is_empty());
        assert_eq!(files.len(), 3);
        for file in &files {
            assert_eq!(file.note_count, 0);
            let err = file.error.as_deref().unwrap();
            assert!(!err.contains("SECRET_PDF"));
            assert!(!err.contains("SECRET_VTT"));
        }
        let _ = std::fs::remove_dir_all(root);
    }
}
