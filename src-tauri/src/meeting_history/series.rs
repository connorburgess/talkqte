//! Explicitly linked meeting series and newest-first loose-ends extraction.
//!
//! Series memberships live in a bounded, versioned extension of `index.json`,
//! with the pairs the person made (`series_changes`). No question text, excerpts, search index, or comparison cache is stored with
//! the links: every read derives entries afresh from the surviving linked
//! meetings' effective kept notes, citing exact saved note lines (`sourceKind:
//! "note"`).

use super::series_changes::{
    drop_unlinked_changes, resolve_changes, sanitize_changes, SeriesChange, StoredSeries,
};
use super::{
    chars, has_bidi_override, has_controls, new_id, read_meeting, valid_id, Availability,
    CommitmentRecord, Deleted, Error, Found, Meeting, SeriesChosen, Store,
};
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;
use std::{
    collections::{HashMap, HashSet},
    path::Path,
    sync::atomic::Ordering,
};

/// Format version of the `series` extension in `index.json`.
/// A file stating a higher `seriesVersion` is treated as newer and never
/// overwritten.
pub const SERIES_VERSION: u64 = 1;

/// Maximum number of explicit series stored in `index.json`.
pub const MAX_SERIES: usize = 200;

/// Maximum characters in a series display name.
pub const MAX_SERIES_NAME_CHARS: usize = 120;

/// Maximum number of meetings linked in one series.
pub const MAX_SERIES_MEMBERS: usize = 100;

/// Exact fail-closed message when a deletion occurred during a series read or
/// pending operation and any source cannot be verified. Never includes titles
/// or excerpts.
pub const SOURCE_UNVERIFIED_AFTER_DELETION_MESSAGE: &str =
    "A source could not be verified after deletion. Open the series again.";

/// One explicit meeting series stored in `index.json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Series {
    pub id: String,
    pub name: String,
    /// Ordered unique meeting IDs in the person's explicit selection order.
    pub meeting_ids: Vec<String>,
}

/// Caller-supplied meeting identity and expected revision for explicit linking
/// or provenance verification.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MeetingRef {
    pub id: String,
    pub revision: u64,
}

/// All surviving series plus current history availability and deletion counter.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SeriesListing {
    pub availability: Availability,
    pub series: Vec<Series>,
    pub deletion_counter: u64,
}

/// Recognized kept-notes section for loose-ends extraction.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LooseEndSection {
    Decisions,
    OpenQuestions,
    ActionItems,
}

impl LooseEndSection {
    pub fn label(self) -> &'static str {
        match self {
            Self::Decisions => "Decisions",
            Self::OpenQuestions => "Open at this meeting",
            Self::ActionItems => "Action items",
        }
    }
}

/// Provenance kind of an extracted loose-end citation.
/// Kept-notes Markdown extraction always cites saved note lines, never turning
/// typed timestamps into transcript links.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LooseEndSourceKind {
    Note,
}

/// Exact saved note-line citation for one extracted entry.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LooseEndCitation {
    pub meeting_id: String,
    pub revision: u64,
    pub source_kind: LooseEndSourceKind,
    pub section: LooseEndSection,
    pub section_heading: String,
    /// 1-based line number in the meeting's effective kept notes at `revision`.
    pub line_number: usize,
    /// Exact verbatim line from the effective kept notes.
    pub line_text: String,
}

/// One verbatim entry extracted from a meeting's effective kept notes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LooseEndItem {
    pub section: LooseEndSection,
    pub section_label: String,
    pub text: String,
    pub citation: LooseEndCitation,
}

/// One meeting's extracted loose ends inside a series read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SeriesMeetingEntry {
    pub meeting_id: String,
    pub title: String,
    pub revision: u64,
    pub started_at_ms: u64,
    pub archived: bool,
    pub has_effective_notes: bool,
    pub notes_edited: bool,
    pub items: Vec<LooseEndItem>,
    pub open_notes_fallback: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub missing_reason: Option<String>,
}

/// Source provenance captured at the start of a series read and checked before
/// accepting results or dependent selections.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SeriesReadProvenance {
    pub series_id: String,
    pub deletion_counter: u64,
    pub sources: Vec<MeetingRef>,
}

/// Derived newest-first loose-ends view for one explicit series.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SeriesLooseEnds {
    pub series: Series,
    pub provenance: SeriesReadProvenance,
    pub meetings: Vec<SeriesMeetingEntry>,
    /// Entries the person paired. Nothing here says that anything changed.
    #[serde(default)]
    pub changes: Vec<SeriesChange>,
    /// The open commitments of the linked meetings, as the Commitments view
    /// lists them: newest meeting first. Only these meetings are read.
    #[serde(default)]
    pub commitments: Vec<CommitmentRecord>,
    /// Which of the rows above are chosen for the next call.
    #[serde(default)]
    pub chosen: SeriesChosen,
}

/// Normalizes and validates a series display name.
pub fn valid_series_name(name: &str) -> Result<String, Error> {
    if has_controls(name) || has_bidi_override(name) {
        return Err(Error::SeriesName);
    }
    let normalized = name.split_whitespace().collect::<Vec<_>>().join(" ");
    if normalized.is_empty() || chars(&normalized) > MAX_SERIES_NAME_CHARS {
        return Err(Error::SeriesName);
    }
    Ok(normalized)
}

/// Prunes matching meeting IDs from all series and dissolves any series
/// dropping below two members. Returns true if any series changed.
pub(super) fn prune_meetings_from_series(
    series: &mut Vec<StoredSeries>,
    is_removed: impl Fn(&str) -> bool,
) -> bool {
    let before_len = series.len();
    let mut changed = false;
    series.retain_mut(|item| {
        let prev = item.links.meeting_ids.len();
        item.links.meeting_ids.retain(|id| !is_removed(id));
        if item.links.meeting_ids.len() != prev {
            changed = true;
        }
        if drop_unlinked_changes(item) {
            changed = true;
        }
        item.links.meeting_ids.len() >= 2
    });
    if series.len() != before_len {
        changed = true;
    }
    changed
}

/// Sanitizes deserialized series entries against live index entries and
/// tombstones. Returns `(clean_series, needed_repair)`.
pub(super) fn sanitize_series_list(
    raw: Vec<StoredSeries>,
    live_ids: &HashSet<&str>,
    deleted: &Deleted,
) -> (Vec<StoredSeries>, bool) {
    let mut clean = Vec::new();
    let mut seen_series_ids = HashSet::new();
    let mut seen_change_ids = HashSet::new();
    let mut changed = false;

    for StoredSeries {
        links: item,
        changes,
    } in raw
    {
        if clean.len() >= MAX_SERIES {
            changed = true;
            break;
        }
        if !valid_id(&item.id) || !seen_series_ids.insert(item.id.clone()) {
            changed = true;
            continue;
        }
        let Ok(name) = valid_series_name(&item.name) else {
            changed = true;
            continue;
        };
        if name != item.name {
            changed = true;
        }
        let mut seen_members = HashSet::new();
        let mut members = Vec::new();
        for id in item.meeting_ids {
            if members.len() >= MAX_SERIES_MEMBERS {
                changed = true;
                break;
            }
            if valid_id(&id)
                && !deleted.contains(&id)
                && live_ids.contains(id.as_str())
                && seen_members.insert(id.clone())
            {
                members.push(id);
            } else {
                changed = true;
            }
        }
        if members.len() < 2 {
            changed = true;
            continue;
        }
        let mut series = StoredSeries {
            links: Series {
                id: item.id,
                name,
                meeting_ids: members,
            },
            changes,
        };
        sanitize_changes(&mut series, &mut seen_change_ids);
        clean.push(series);
    }

    (clean, changed)
}

fn recognize_heading(line: &str) -> Option<(Option<LooseEndSection>, String)> {
    let trimmed = line.trim_start_matches(' ');
    let leading_spaces = line.len() - trimmed.len();
    if leading_spaces > 3 {
        return None;
    }
    let hashes = trimmed.bytes().take_while(|&b| b == b'#').count();
    if !(1..=6).contains(&hashes) {
        return None;
    }
    let after_hashes = &trimmed[hashes..];
    if !after_hashes.starts_with(' ') && !after_hashes.starts_with('\t') {
        return None;
    }
    let heading_raw = after_hashes.trim().trim_end_matches('#').trim().to_string();
    if heading_raw.is_empty() {
        return None;
    }
    let normalized = heading_raw
        .trim_end_matches(':')
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase();
    let section = match normalized.as_str() {
        "decisions" | "decision" => Some(LooseEndSection::Decisions),
        "open questions" | "open question" | "questions" => Some(LooseEndSection::OpenQuestions),
        "action items" | "action item" | "actions" => Some(LooseEndSection::ActionItems),
        _ => None,
    };
    Some((section, heading_raw))
}

fn is_placeholder_line(trimmed: &str) -> bool {
    matches!(
        trimmed.trim_end_matches('.').to_ascii_lowercase().as_str(),
        "none stated" | "none"
    )
}

fn strip_list_marker(line: &str) -> Option<&str> {
    let trimmed = line.trim_start_matches(' ');
    let leading_spaces = line.len() - trimmed.len();
    if leading_spaces > 3 {
        return None;
    }
    if let Some(rest) = trimmed
        .strip_prefix("- ")
        .or_else(|| trimmed.strip_prefix("* "))
        .or_else(|| trimmed.strip_prefix("+ "))
    {
        return Some(rest.trim_end());
    }
    let digits = trimmed.bytes().take_while(u8::is_ascii_digit).count();
    if digits > 0 {
        let after_digits = &trimmed[digits..];
        if let Some(rest) = after_digits
            .strip_prefix(". ")
            .or_else(|| after_digits.strip_prefix(") "))
        {
            return Some(rest.trim_end());
        }
    }
    None
}

fn is_fence_delimiter(line: &str) -> Option<u8> {
    let trimmed = line.trim_start_matches(' ');
    let leading_spaces = line.len() - trimmed.len();
    if leading_spaces > 3 {
        return None;
    }
    let first = *trimmed.as_bytes().first()?;
    if first != b'`' && first != b'~' {
        return None;
    }
    let count = trimmed.bytes().take_while(|&b| b == first).count();
    (count >= 3).then_some(first)
}

/// Pure extraction from one kept meeting's effective kept notes.
/// Never reads personal free-form notes (`meeting.content.notes`), cues,
/// transcript, live list, or audio.
pub(crate) fn extract_meeting_loose_ends(meeting: &Meeting) -> SeriesMeetingEntry {
    let effective = meeting.content.effective_meeting_notes();
    let has_effective_notes = effective.is_some_and(|text| !text.trim().is_empty());
    let notes_edited = meeting.content.meeting_notes_edit.is_some();

    let Some(markdown) = effective.filter(|text| !text.trim().is_empty()) else {
        return SeriesMeetingEntry {
            meeting_id: meeting.id.clone(),
            title: meeting.title.clone(),
            revision: meeting.revision,
            started_at_ms: meeting.content.started_at_ms,
            archived: meeting.archived,
            has_effective_notes: false,
            notes_edited,
            items: Vec::new(),
            open_notes_fallback: true,
            missing_reason: Some(
                "No kept meeting notes were saved for this meeting. Open notes to review it."
                    .into(),
            ),
        };
    };

    let mut current_section: Option<(LooseEndSection, String)> = None;
    let mut saw_recognized_heading = false;
    let mut has_ambiguous_formatting = false;
    let mut in_fence: Option<u8> = None;
    let mut items = Vec::new();

    for (idx, raw_line) in markdown.split('\n').enumerate() {
        let line_number = idx + 1;
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        let trimmed = line.trim();

        if let Some(fence_char) = in_fence {
            if is_fence_delimiter(line) == Some(fence_char) {
                in_fence = None;
            }
            continue;
        }
        if let Some(fence_char) = is_fence_delimiter(line) {
            if current_section.is_some() {
                has_ambiguous_formatting = true;
            }
            in_fence = Some(fence_char);
            continue;
        }

        if let Some((section, heading)) = recognize_heading(line) {
            if let Some(sec) = section {
                saw_recognized_heading = true;
                current_section = Some((sec, heading));
            } else {
                current_section = None;
            }
            continue;
        }

        let Some((section, heading)) = &current_section else {
            continue;
        };

        if trimmed.is_empty() || is_placeholder_line(trimmed) {
            continue;
        }

        if let Some(entry_text) = strip_list_marker(line) {
            if entry_text.trim().is_empty() {
                has_ambiguous_formatting = true;
                continue;
            }
            items.push(LooseEndItem {
                section: *section,
                section_label: section.label().to_string(),
                text: entry_text.to_string(),
                citation: LooseEndCitation {
                    meeting_id: meeting.id.clone(),
                    revision: meeting.revision,
                    source_kind: LooseEndSourceKind::Note,
                    section: *section,
                    section_heading: heading.clone(),
                    line_number,
                    line_text: line.to_string(),
                },
            });
        } else {
            has_ambiguous_formatting = true;
        }
    }

    let missing_reason = if items.is_empty() {
        Some(if !saw_recognized_heading {
            "No recognized Decisions, Open questions, or Action items sections were found in the kept notes. Open notes to review it.".into()
        } else {
            "No extractable items were found under Decisions, Open questions, or Action items. Open notes to review it.".into()
        })
    } else {
        None
    };

    SeriesMeetingEntry {
        meeting_id: meeting.id.clone(),
        title: meeting.title.clone(),
        revision: meeting.revision,
        started_at_ms: meeting.content.started_at_ms,
        archived: meeting.archived,
        has_effective_notes,
        notes_edited,
        open_notes_fallback: items.is_empty() || has_ambiguous_formatting,
        items,
        missing_reason,
    }
}

impl Store {
    /// Monotonic counter incremented under the store lock on every successful
    /// single or bulk deletion.
    pub fn deletion_counter(&self) -> u64 {
        self.deletion_counter.load(Ordering::Acquire)
    }

    /// Reconciles dangling series memberships on reload/startup before serving
    /// series reads or mutations. Repairs `index.json` atomically when dangling
    /// memberships are found; if repair fails, keeps series unavailable.
    pub(super) fn reconcile_series_locked(&self, root: &Path) -> Result<super::IndexData, Error> {
        let mut index = match self.read_index_data(root) {
            Ok(data) => {
                self.set_availability(Availability::On);
                data
            }
            Err(Availability::Newer) => {
                self.set_availability(Availability::Newer);
                return Err(Error::Newer);
            }
            Err(_) => return Err(Error::Unreadable),
        };

        let mut needs_repair = index.needs_series_repair;
        // A record of a repeating calendar event is pruned with the series,
        // but never asks for the repair write on its own.
        let (series_changed, _) = super::calendar_series::prune_meetings(
            &mut index.series,
            &mut index.calendar_series,
            |id| !Self::meeting_path(root, id).exists(),
        );
        if series_changed {
            needs_repair = true;
        }
        // What was ticked under a link this took away goes in the same
        // write, and nothing else: a choice of a missing meeting that was
        // ticked outside any series stays, so that it is counted and told.
        // Alone this asks for no write: a choice must not be able to make
        // linked meetings unavailable.
        super::next_call::prune(&mut index.next_call, &index.series, |_| true);

        if needs_repair {
            if let Err(err) = self.ensure_current_deletion_epoch(root) {
                self.series_repair_failed.store(true, Ordering::Release);
                return Err(err);
            }
            if Self::write_index_data(root, &index).is_err() {
                self.series_repair_failed.store(true, Ordering::Release);
                return Err(Error::SeriesRepairFailed);
            }
            index.needs_series_repair = false;
        }
        self.series_repair_failed.store(false, Ordering::Release);
        Ok(index)
    }

    /// Lists all explicit series after reconciling any dangling memberships.
    pub fn list_series(&self) -> Result<SeriesListing, Error> {
        let _guard = self.lock.lock().map_err(|_| Error::Unreadable)?;
        let Some(root) = self.root.clone() else {
            return Ok(SeriesListing {
                availability: self.availability(),
                series: Vec::new(),
                deletion_counter: self.deletion_counter(),
            });
        };
        let index = self.reconcile_series_locked(&root)?;
        Ok(SeriesListing {
            availability: Availability::On,
            series: index.series.into_iter().map(|s| s.links).collect(),
            deletion_counter: self.deletion_counter(),
        })
    }

    /// Creates a named series linking two or more distinct readable meetings
    /// at their exact expected revisions. Never auto-links or modifies kept
    /// meeting files.
    pub fn create_series(&self, name: &str, members: &[MeetingRef]) -> Result<Series, Error> {
        let name = valid_series_name(name)?;
        if members.len() < 2 || members.len() > MAX_SERIES_MEMBERS {
            return Err(Error::SeriesMembers);
        }
        let mut seen = HashSet::new();
        for member in members {
            if !valid_id(&member.id) || !seen.insert(member.id.as_str()) {
                return Err(Error::SeriesMembers);
            }
        }
        let _guard = self.lock.lock().map_err(|_| Error::Unreadable)?;
        let root = self.root.clone().ok_or(Error::Off)?;
        self.ensure_current_deletion_epoch(&root)?;
        let mut index = self.reconcile_series_locked(&root)?;
        if index.series.len() >= MAX_SERIES {
            return Err(Error::SeriesFull);
        }

        let live: HashSet<&str> = index.meetings.iter().map(|m| m.id.as_str()).collect();
        let mut meeting_ids = Vec::with_capacity(members.len());
        for member in members {
            if !live.contains(member.id.as_str()) {
                return Err(Error::Missing);
            }
            match read_meeting(&Self::meeting_path(&root, &member.id), &member.id) {
                Found::Meeting(meeting) => {
                    if meeting.revision != member.revision {
                        return Err(Error::Revision);
                    }
                }
                Found::Newer => return Err(Error::Newer),
                Found::Unreadable => return Err(Error::Unreadable),
            }
            meeting_ids.push(member.id.clone());
        }

        let created = Series {
            id: new_id()?,
            name,
            meeting_ids,
        };
        index.series.push(StoredSeries {
            links: created.clone(),
            changes: Vec::new(),
        });
        Self::write_index_data(&root, &index)?;
        Ok(created)
    }

    /// Adds one or more distinct readable meetings at their expected revisions
    /// to an existing series.
    pub fn add_meetings_to_series(
        &self,
        series_id: &str,
        members: &[MeetingRef],
    ) -> Result<Series, Error> {
        if !valid_id(series_id) {
            return Err(Error::SeriesMissing);
        }
        if members.is_empty() || members.len() > MAX_SERIES_MEMBERS {
            return Err(Error::SeriesMembers);
        }
        let mut seen = HashSet::new();
        for member in members {
            if !valid_id(&member.id) || !seen.insert(member.id.as_str()) {
                return Err(Error::SeriesMembers);
            }
        }
        let _guard = self.lock.lock().map_err(|_| Error::Unreadable)?;
        let root = self.root.clone().ok_or(Error::Off)?;
        self.ensure_current_deletion_epoch(&root)?;
        let mut index = self.reconcile_series_locked(&root)?;
        let position = index
            .series
            .iter()
            .position(|s| s.links.id == series_id)
            .ok_or(Error::SeriesMissing)?;

        let existing = &index.series[position].links;
        if existing.meeting_ids.len() + members.len() > MAX_SERIES_MEMBERS {
            return Err(Error::SeriesMembers);
        }
        for member in members {
            if existing.meeting_ids.contains(&member.id) {
                return Err(Error::SeriesMembers);
            }
        }

        let live: HashSet<&str> = index.meetings.iter().map(|m| m.id.as_str()).collect();
        for member in members {
            if !live.contains(member.id.as_str()) {
                return Err(Error::Missing);
            }
            match read_meeting(&Self::meeting_path(&root, &member.id), &member.id) {
                Found::Meeting(meeting) => {
                    if meeting.revision != member.revision {
                        return Err(Error::Revision);
                    }
                }
                Found::Newer => return Err(Error::Newer),
                Found::Unreadable => return Err(Error::Unreadable),
            }
        }

        let target = &mut index.series[position].links;
        for member in members {
            target.meeting_ids.push(member.id.clone());
        }
        let updated = target.clone();
        Self::write_index_data(&root, &index)?;
        Ok(updated)
    }

    /// Removes a meeting from a series without modifying any kept meeting.
    /// Automatically dissolves the series if it drops below two members and
    /// returns `Ok(None)`.
    pub fn unlink_meeting_from_series(
        &self,
        series_id: &str,
        meeting_id: &str,
    ) -> Result<Option<Series>, Error> {
        if !valid_id(series_id) {
            return Err(Error::SeriesMissing);
        }
        if !valid_id(meeting_id) {
            return Err(Error::Missing);
        }
        let _guard = self.lock.lock().map_err(|_| Error::Unreadable)?;
        let root = self.root.clone().ok_or(Error::Off)?;
        self.ensure_current_deletion_epoch(&root)?;
        let mut index = self.reconcile_series_locked(&root)?;
        let position = index
            .series
            .iter()
            .position(|s| s.links.id == series_id)
            .ok_or(Error::SeriesMissing)?;
        let Some(member_pos) = index.series[position]
            .links
            .meeting_ids
            .iter()
            .position(|id| id == meeting_id)
        else {
            return Err(Error::Missing);
        };
        let series = &mut index.series[position];
        series.links.meeting_ids.remove(member_pos);
        drop_unlinked_changes(series);
        let result = if series.links.meeting_ids.len() < 2 {
            index.series.remove(position);
            // Taken apart by the person: a series the calendar suggested is
            // not rebuilt and is not asked about again.
            super::calendar_series::decline_for_series(&mut index.calendar_series, series_id);
            None
        } else {
            Some(series.links.clone())
        };
        // What was ticked under this link goes in the same write. A
        // commitment ticked outside any series stays chosen.
        super::next_call::prune(&mut index.next_call, &index.series, |_| true);
        Self::write_index_data(&root, &index)?;
        Ok(result)
    }

    /// Reads a series's linked meetings by ID and current revision, extracts
    /// newest-first loose ends with exact saved note-line citations, and
    /// revalidates against the deletion counter and source revisions before
    /// returning.
    pub fn read_series_loose_ends(&self, series_id: &str) -> Result<SeriesLooseEnds, Error> {
        self.read_series_loose_ends_with_hook(series_id, |_| {})
    }

    /// Internal two-phase implementation allowing tests to inject concurrent
    /// deletions or edits between read start and acceptance verification.
    pub(crate) fn read_series_loose_ends_with_hook(
        &self,
        series_id: &str,
        between_read_and_verify: impl FnOnce(&SeriesReadProvenance),
    ) -> Result<SeriesLooseEnds, Error> {
        if !valid_id(series_id) {
            return Err(Error::SeriesMissing);
        }

        // Phase 1: Capture deletion counter, membership, and readable meetings
        // under the shared history mutation lock.
        let (series, changes, choices, provenance, loaded_meetings) = {
            let _guard = self.lock.lock().map_err(|_| Error::Unreadable)?;
            let root = self.root.clone().ok_or(Error::Off)?;
            let index = self.reconcile_series_locked(&root)?;
            let deletion_counter = self.deletion_counter.load(Ordering::Acquire);
            let choices = index.next_call;
            let StoredSeries {
                links: series,
                changes,
            } = index
                .series
                .into_iter()
                .find(|s| s.links.id == series_id)
                .ok_or(Error::SeriesMissing)?;

            let folder_by_id: HashMap<&str, Option<String>> = index
                .meetings
                .iter()
                .map(|m| (m.id.as_str(), m.folder.clone()))
                .collect();

            let mut loaded = Vec::with_capacity(series.meeting_ids.len());
            let mut sources = Vec::with_capacity(series.meeting_ids.len());
            for (selection_index, meeting_id) in series.meeting_ids.iter().enumerate() {
                let folder = folder_by_id
                    .get(meeting_id.as_str())
                    .ok_or(Error::Missing)?
                    .clone();
                let mut meeting =
                    match read_meeting(&Self::meeting_path(&root, meeting_id), meeting_id) {
                        Found::Meeting(meeting) => *meeting,
                        Found::Newer => return Err(Error::Newer),
                        Found::Unreadable => return Err(Error::Unreadable),
                    };
                meeting.folder = folder;
                sources.push(MeetingRef {
                    id: meeting.id.clone(),
                    revision: meeting.revision,
                });
                loaded.push((selection_index, meeting));
            }

            let provenance = SeriesReadProvenance {
                series_id: series.id.clone(),
                deletion_counter,
                sources,
            };
            (series, changes, choices, provenance, loaded)
        };

        // Phase 2: Pure extraction outside the lock (zero provider calls).
        // The commitments come from these meetings and no others: there is
        // no filter over every commitment that could be got wrong.
        let notes_revisions: HashMap<String, u64> = loaded_meetings
            .iter()
            .map(|(_, meeting)| {
                (
                    meeting.id.clone(),
                    meeting.content.effective_notes_revision(),
                )
            })
            .collect();
        let mut commitments: Vec<CommitmentRecord> = loaded_meetings
            .iter()
            .flat_map(|(_, meeting)| meeting.open_commitment_records())
            .collect();
        commitments.sort_by(|a, b| {
            let key = |record: &CommitmentRecord| {
                (
                    Reverse(record.meeting_started_at_ms),
                    Reverse(record.confirmed_at_ms),
                    record.id.action_id.clone(),
                )
            };
            key(a).cmp(&key(b))
        });
        let mut entries_with_order: Vec<(usize, SeriesMeetingEntry)> = loaded_meetings
            .into_iter()
            .map(|(selection_index, meeting)| {
                (selection_index, extract_meeting_loose_ends(&meeting))
            })
            .collect();
        entries_with_order.sort_by(|(a_idx, a), (b_idx, b)| {
            b.started_at_ms
                .cmp(&a.started_at_ms)
                .then_with(|| a_idx.cmp(b_idx))
        });
        let meetings: Vec<SeriesMeetingEntry> = entries_with_order
            .into_iter()
            .map(|(_, entry)| entry)
            .collect();
        let changes = resolve_changes(changes, &meetings);
        // The rows are built; only now is it asked which of them are chosen.
        let chosen = super::next_call::chosen(
            &choices,
            &series.id,
            &meetings,
            &notes_revisions,
            &commitments,
        );

        between_read_and_verify(&provenance);

        // Phase 3: Revalidate under the shared lock before accepting the result.
        {
            let _guard = self.lock.lock().map_err(|_| Error::Unreadable)?;
            self.verify_series_provenance_locked(&provenance)?;
        }

        Ok(SeriesLooseEnds {
            series,
            provenance,
            meetings,
            changes,
            commitments,
            chosen,
        })
    }

    /// Verifies that every source in `provenance` still exists at its exact
    /// expected revision with the exact same series membership. If a deletion
    /// occurred since `provenance.deletion_counter`, fails closed with
    /// `Error::SourceUnverifiedAfterDeletion` whenever any source is missing,
    /// unknown, unreadable, or changed.
    pub fn verify_series_provenance(&self, provenance: &SeriesReadProvenance) -> Result<(), Error> {
        let _guard = self.lock.lock().map_err(|_| Error::Unreadable)?;
        self.verify_series_provenance_locked(provenance)
    }

    fn verify_series_provenance_locked(
        &self,
        provenance: &SeriesReadProvenance,
    ) -> Result<(), Error> {
        let current_counter = self.deletion_counter.load(Ordering::Acquire);
        let counter_changed = current_counter != provenance.deletion_counter;
        let fail = |fallback: Error| -> Error {
            if counter_changed {
                Error::SourceUnverifiedAfterDeletion
            } else {
                fallback
            }
        };

        if !valid_id(&provenance.series_id) || provenance.sources.len() < 2 {
            return Err(fail(Error::Invalid));
        }
        let mut seen = HashSet::new();
        for source in &provenance.sources {
            if !valid_id(&source.id) || !seen.insert(source.id.as_str()) {
                return Err(fail(Error::Invalid));
            }
        }

        let root = self.root.clone().ok_or_else(|| fail(Error::Off))?;
        let index = match self.read_index_data(&root) {
            Ok(data) => data,
            Err(Availability::Newer) => return Err(fail(Error::Newer)),
            Err(_) => return Err(fail(Error::Unreadable)),
        };
        let deleted = Deleted::read(&root).map_err(|_| fail(Error::Unreadable))?;

        let Some(series) = index
            .series
            .iter()
            .find(|s| s.links.id == provenance.series_id)
        else {
            return Err(fail(Error::SeriesMissing));
        };
        let expected_ids: Vec<&str> = provenance.sources.iter().map(|s| s.id.as_str()).collect();
        let actual_ids: Vec<&str> = series
            .links
            .meeting_ids
            .iter()
            .map(String::as_str)
            .collect();
        if actual_ids != expected_ids {
            return Err(fail(Error::Revision));
        }

        let live_ids: HashSet<&str> = index.meetings.iter().map(|m| m.id.as_str()).collect();
        for source in &provenance.sources {
            if deleted.contains(&source.id) || !live_ids.contains(source.id.as_str()) {
                return Err(fail(Error::Missing));
            }
            match read_meeting(&Self::meeting_path(&root, &source.id), &source.id) {
                Found::Meeting(meeting) if meeting.revision == source.revision => {}
                Found::Meeting(_) => return Err(fail(Error::Revision)),
                Found::Newer => return Err(fail(Error::Newer)),
                Found::Unreadable => return Err(fail(Error::Unreadable)),
            }
        }

        Ok(())
    }
}

#[cfg(test)]
#[path = "series_tests.rs"]
mod tests;
