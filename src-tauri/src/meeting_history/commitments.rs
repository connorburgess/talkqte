//! Confirmed commitments anchored to kept meeting records.
//!
//! Each confirmation is identified by `(meeting_id, notes_revision, action_id)`
//! where `action_id` is a stable random ID assigned by Rust (never an array
//! position and never derived from a person's name or action wording).
//!
//! Verified source line references and the original quoted action wording stay
//! immutable; any user correction (owner, due/date, wording) and open/closed
//! status are stored separately. Missing owners and dates remain `None` (never
//! inferred or invented), and person filtering uses exact matching without
//! merging similar names.
//!
//! Confirmations are co-located inside each meeting's `meeting.json` so single
//! `Store::delete` and bulk `Store::delete_all` remove all commitments,
//! corrections, closed history, and filter visibility atomically with the
//! source meeting while preserving independent confirmations from other calls.
//!
//! A commitment the person made from a marked transcript line has no note
//! line. It is stored apart (`line_commitments.rs`) and carries
//! `notes_revision` 0, which no commitment from notes can have: the update,
//! remove and list commands here take both kinds.

use super::removed_commitment::RemovedRecord;
use super::{
    chars, has_bidi_override, has_controls, new_id, read_meeting, series, valid_id, Availability,
    Error, Found, Meeting, PreparedWrite, Store,
};
use serde::{Deserialize, Serialize};
use std::{
    cmp::Reverse,
    collections::{BTreeSet, HashSet},
    time::{SystemTime, UNIX_EPOCH},
};

/// Maximum confirmed commitments stored on one kept meeting.
pub const MAX_COMMITMENTS_PER_MEETING: usize = 200;

/// Maximum verified source line references attached to one commitment.
pub const MAX_COMMITMENT_SOURCES: usize = 8;

/// Maximum characters in the immutable quoted action wording or a corrected wording.
pub const MAX_COMMITMENT_TEXT_CHARS: usize = 1_000;

/// Maximum characters in an owner label.
pub const MAX_COMMITMENT_OWNER_CHARS: usize = 80;

/// Maximum characters in a due/date label.
pub const MAX_COMMITMENT_DUE_CHARS: usize = 80;

/// Maximum characters in a source section heading or verbatim cited line.
pub const MAX_COMMITMENT_SOURCE_TEXT_CHARS: usize = 2_000;

/// Stable Rust-assigned identity of a confirmed commitment.
/// Never an array position and never derived from person name or wording.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommitmentId {
    pub meeting_id: String,
    /// 0 for a commitment made from a marked line, which has no notes.
    pub notes_revision: u64,
    pub action_id: String,
}

/// Lifecycle state of a confirmed commitment.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CommitmentStatus {
    Open,
    Closed,
}

/// Verified immutable source line reference for a confirmed commitment.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum CommitmentSourceRef {
    /// Exact 1-based line in the meeting's effective kept notes at `notes_revision`.
    #[serde(rename_all = "camelCase")]
    Note {
        line_number: usize,
        section_heading: String,
        line_text: String,
    },
    /// Exact 0-based line in the meeting's kept transcript.
    #[serde(rename_all = "camelCase")]
    Transcript {
        line_index: usize,
        at_ms: u64,
        text: String,
    },
}

impl CommitmentSourceRef {
    pub(super) fn valid(&self) -> bool {
        match self {
            Self::Note {
                line_number,
                section_heading,
                line_text,
            } => {
                *line_number >= 1
                    && !section_heading.trim().is_empty()
                    && chars(section_heading) <= MAX_COMMITMENT_SOURCE_TEXT_CHARS
                    && !has_controls(section_heading)
                    && !has_bidi_override(section_heading)
                    && !line_text.trim().is_empty()
                    && chars(line_text) <= MAX_COMMITMENT_SOURCE_TEXT_CHARS
                    && !has_controls(line_text)
                    && !has_bidi_override(line_text)
            }
            Self::Transcript {
                line_index: _,
                at_ms: _,
                text,
            } => {
                !text.trim().is_empty()
                    && chars(text) <= super::MAX_LINE_CHARS
                    && !has_controls(text)
            }
        }
    }

    fn note_line_number(&self) -> Option<usize> {
        match self {
            Self::Note { line_number, .. } => Some(*line_number),
            Self::Transcript { .. } => None,
        }
    }
}

/// Person-entered corrections stored separately from the immutable quote.
/// Missing owners and dates stay `None` (never inferred or invented).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommitmentCorrection {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

impl CommitmentCorrection {
    pub(super) fn valid(&self) -> bool {
        let field_ok = |value: &Option<String>, limit: usize| {
            value.as_deref().is_none_or(|text| {
                let trimmed = text.trim();
                !trimmed.is_empty()
                    && trimmed == text
                    && chars(text) <= limit
                    && !has_controls(text)
                    && !has_bidi_override(text)
            })
        };
        field_ok(&self.owner, MAX_COMMITMENT_OWNER_CHARS)
            && field_ok(&self.due, MAX_COMMITMENT_DUE_CHARS)
            && field_ok(&self.text, MAX_COMMITMENT_TEXT_CHARS)
    }
}

/// Persisted confirmed commitment co-located inside `meeting.json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfirmedCommitment {
    /// Stable Rust-assigned 32-hex-char identifier.
    pub action_id: String,
    /// `notes_revision` of the meeting's effective kept notes when confirmed.
    pub notes_revision: u64,
    /// Immutable verified source line references.
    pub sources: Vec<CommitmentSourceRef>,
    /// Immutable original quoted action wording from the cited note line.
    pub quoted_text: String,
    /// Optional separate user correction (owner, due/date, wording).
    #[serde(default, skip_serializing_if = "is_empty_correction")]
    pub correction: CommitmentCorrection,
    pub status: CommitmentStatus,
    pub confirmed_at_ms: u64,
    pub updated_at_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub closed_at_ms: Option<u64>,
}

fn is_empty_correction(correction: &CommitmentCorrection) -> bool {
    correction.owner.is_none() && correction.due.is_none() && correction.text.is_none()
}

impl ConfirmedCommitment {
    pub(super) fn valid(&self) -> bool {
        if !valid_id(&self.action_id) || self.notes_revision == 0 {
            return false;
        }
        if self.sources.is_empty() || self.sources.len() > MAX_COMMITMENT_SOURCES {
            return false;
        }
        let mut seen_sources = HashSet::new();
        let mut has_note = false;
        for source in &self.sources {
            if !source.valid() || !seen_sources.insert(source) {
                return false;
            }
            if matches!(source, CommitmentSourceRef::Note { .. }) {
                has_note = true;
            }
        }
        if !has_note {
            return false;
        }
        if self.quoted_text.trim().is_empty()
            || chars(&self.quoted_text) > MAX_COMMITMENT_TEXT_CHARS
            || has_controls(&self.quoted_text)
            || has_bidi_override(&self.quoted_text)
        {
            return false;
        }
        if !self.correction.valid() {
            return false;
        }
        let status_ok = match self.status {
            CommitmentStatus::Open => self.closed_at_ms.is_none(),
            CommitmentStatus::Closed => self.closed_at_ms.is_some(),
        };
        status_ok && self.updated_at_ms >= self.confirmed_at_ms
    }
}

/// Cross-meeting projected view of a confirmed commitment with source metadata.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommitmentRecord {
    pub id: CommitmentId,
    pub meeting_title: String,
    pub meeting_revision: u64,
    pub meeting_started_at_ms: u64,
    pub meeting_archived: bool,
    pub sources: Vec<CommitmentSourceRef>,
    pub quoted_text: String,
    pub correction: CommitmentCorrection,
    pub status: CommitmentStatus,
    pub confirmed_at_ms: u64,
    pub updated_at_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub closed_at_ms: Option<u64>,
    /// True when the meeting's effective notes revision or cited action line
    /// changed after confirmation, requiring fresh confirmation. For one made
    /// from a marked line: its line is no longer found, so `sources` is empty
    /// and `quoted_text` is blank, and it can only be removed.
    pub needs_reconfirmation: bool,
}

/// Request payload to confirm an action from a kept meeting's cited notes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfirmCommitmentInput {
    pub meeting_id: String,
    pub meeting_revision: u64,
    pub notes_revision: u64,
    pub sources: Vec<CommitmentSourceRef>,
    pub quoted_text: String,
    #[serde(default)]
    pub correction: CommitmentCorrection,
}

/// Request payload to update a confirmed commitment's separate correction or status.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCommitmentInput {
    pub id: CommitmentId,
    pub meeting_revision: u64,
    #[serde(default)]
    pub correction: Option<CommitmentCorrection>,
    #[serde(default)]
    pub status: Option<CommitmentStatus>,
}

/// Exact-match filter for listing confirmed commitments across kept meetings.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommitmentFilter {
    /// Exact-match person label filter (never case-folded or merged).
    #[serde(default)]
    pub owner: Option<String>,
    #[serde(default)]
    pub status: Option<CommitmentStatus>,
    /// Only this meeting is read, and `owners` then holds its people only.
    #[serde(default)]
    pub meeting_id: Option<String>,
    /// Defaults to `false` so stale commitments requiring fresh confirmation
    /// do not appear in active lists unless explicitly requested.
    #[serde(default)]
    pub include_stale: bool,
}

/// Listed commitments across kept meetings, newest first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommitmentsListing {
    pub availability: Availability,
    pub commitments: Vec<CommitmentRecord>,
    /// Distinct exact owner labels across surviving commitments (never merged).
    pub owners: Vec<String>,
    pub deletion_counter: u64,
}

pub(super) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
        .unwrap_or(0)
        .min(9_007_199_254_740_991)
}

fn sanitize_optional_field(raw: Option<String>, limit: usize) -> Result<Option<String>, Error> {
    let Some(value) = raw else {
        return Ok(None);
    };
    if has_controls(&value) || has_bidi_override(&value) {
        return Err(Error::CommitmentField);
    }
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if chars(trimmed) > limit {
        return Err(Error::CommitmentField);
    }
    Ok(Some(trimmed.to_string()))
}

pub(super) fn sanitize_correction(
    input: CommitmentCorrection,
) -> Result<CommitmentCorrection, Error> {
    Ok(CommitmentCorrection {
        owner: sanitize_optional_field(input.owner, MAX_COMMITMENT_OWNER_CHARS)?,
        due: sanitize_optional_field(input.due, MAX_COMMITMENT_DUE_CHARS)?,
        text: sanitize_optional_field(input.text, MAX_COMMITMENT_TEXT_CHARS)?,
    })
}

/// Verifies that every source reference matches the meeting's current effective
/// kept notes (under a recognized Action items section) and kept transcript,
/// and that `quoted_text` matches the verbatim extracted action wording.
pub(super) fn verify_sources_and_quote(
    meeting: &Meeting,
    sources: &[CommitmentSourceRef],
    quoted_text: &str,
) -> Result<(), Error> {
    if sources.is_empty() || sources.len() > MAX_COMMITMENT_SOURCES {
        return Err(Error::CommitmentSource);
    }
    if quoted_text.trim().is_empty()
        || chars(quoted_text) > MAX_COMMITMENT_TEXT_CHARS
        || has_controls(quoted_text)
        || has_bidi_override(quoted_text)
    {
        return Err(Error::CommitmentField);
    }

    let mut seen = HashSet::new();
    let mut note_refs = Vec::new();
    for source in sources {
        if !source.valid() || !seen.insert(source) {
            return Err(Error::CommitmentSource);
        }
        match source {
            CommitmentSourceRef::Note { .. } => note_refs.push(source),
            CommitmentSourceRef::Transcript {
                line_index,
                at_ms,
                text,
            } => {
                let Some(line) = meeting.content.transcript.get(*line_index) else {
                    return Err(Error::CommitmentSource);
                };
                if line.at_ms != *at_ms || line.text != *text {
                    return Err(Error::CommitmentSource);
                }
            }
        }
    }

    if note_refs.is_empty() {
        return Err(Error::CommitmentSource);
    }

    let extracted = series::extract_meeting_loose_ends(meeting);
    let action_items: Vec<&series::LooseEndItem> = extracted
        .items
        .iter()
        .filter(|item| item.section == series::LooseEndSection::ActionItems)
        .collect();

    let mut primary_action_text: Option<&str> = None;
    for note_ref in note_refs {
        let CommitmentSourceRef::Note {
            line_number,
            section_heading,
            line_text,
        } = note_ref
        else {
            unreachable!();
        };
        let Some(matched) = action_items.iter().find(|item| {
            item.citation.line_number == *line_number
                && item.citation.section_heading == *section_heading
                && item.citation.line_text == *line_text
        }) else {
            return Err(Error::CommitmentSource);
        };
        if primary_action_text.is_none() {
            primary_action_text = Some(matched.text.as_str());
        }
    }

    if primary_action_text != Some(quoted_text) {
        return Err(Error::CommitmentSource);
    }
    Ok(())
}

/// Checks whether a stored commitment still matches the meeting's current
/// `notes_revision`, cited source line(s), and verbatim quoted action wording.
pub(super) fn verify_commitment_freshness(
    meeting: &Meeting,
    commitment: &ConfirmedCommitment,
) -> bool {
    commitment.notes_revision == meeting.content.effective_notes_revision()
        && verify_sources_and_quote(meeting, &commitment.sources, &commitment.quoted_text).is_ok()
}

impl Meeting {
    /// How many commitments the Commitments view lists as open.
    pub(super) fn open_commitments(&self) -> usize {
        let from_notes = self.content.commitments.iter().filter(|item| {
            item.status == CommitmentStatus::Open && verify_commitment_freshness(self, item)
        });
        from_notes.count() + self.open_line_commitments()
    }
}

impl Meeting {
    /// The commitments the Commitments view lists as open, as records: open,
    /// and their source still matches.
    pub(super) fn open_commitment_records(&self) -> Vec<CommitmentRecord> {
        let from_notes = self.content.commitments.iter();
        from_notes
            .map(|item| project_record(self, item))
            .chain(self.line_commitment_records())
            .filter(|record| {
                record.status == CommitmentStatus::Open && !record.needs_reconfirmation
            })
            .collect()
    }
}

impl Meeting {
    /// Puts a removed one back in its place. Refused when it is there, when
    /// its note line was confirmed again meanwhile, and at the limit.
    pub(super) fn put_commitment_back(
        &mut self,
        at: usize,
        item: &ConfirmedCommitment,
    ) -> Result<(), Error> {
        let line = |item: &ConfirmedCommitment| {
            let mut sources = item.sources.iter();
            sources.find_map(CommitmentSourceRef::note_line_number)
        };
        let list = &mut self.content.commitments;
        if list.iter().any(|other| other.action_id == item.action_id) {
            return Err(Error::UndoThere);
        }
        if list
            .iter()
            .any(|other| other.notes_revision == item.notes_revision && line(other) == line(item))
        {
            return Err(Error::UndoTaken);
        }
        if self.commitments_full() {
            return Err(Error::UndoFull);
        }
        let list = &mut self.content.commitments;
        list.insert(at.min(list.len()), item.clone());
        Ok(())
    }
}

pub(super) fn project_record(
    meeting: &Meeting,
    commitment: &ConfirmedCommitment,
) -> CommitmentRecord {
    CommitmentRecord {
        id: CommitmentId {
            meeting_id: meeting.id.clone(),
            notes_revision: commitment.notes_revision,
            action_id: commitment.action_id.clone(),
        },
        meeting_title: meeting.title.clone(),
        meeting_revision: meeting.revision,
        meeting_started_at_ms: meeting.content.started_at_ms,
        meeting_archived: meeting.archived,
        sources: commitment.sources.clone(),
        quoted_text: commitment.quoted_text.clone(),
        correction: commitment.correction.clone(),
        status: commitment.status,
        confirmed_at_ms: commitment.confirmed_at_ms,
        updated_at_ms: commitment.updated_at_ms,
        closed_at_ms: commitment.closed_at_ms,
        needs_reconfirmation: !verify_commitment_freshness(meeting, commitment),
    }
}

impl Store {
    /// Confirms an action item from a kept meeting's cited notes, assigning a
    /// stable random `action_id` and keeping the verified source quote
    /// immutable while storing optional user corrections separately.
    pub fn confirm_commitment(
        &self,
        input: ConfirmCommitmentInput,
    ) -> Result<CommitmentRecord, Error> {
        self.confirm_commitment_at(input, now_ms())
    }

    pub(crate) fn confirm_commitment_at(
        &self,
        input: ConfirmCommitmentInput,
        timestamp_ms: u64,
    ) -> Result<CommitmentRecord, Error> {
        if !valid_id(&input.meeting_id) {
            return Err(Error::Missing);
        }
        if input.notes_revision == 0 {
            return Err(Error::CommitmentStale);
        }
        let correction = sanitize_correction(input.correction)?;

        let _guard = self.lock.lock().map_err(|_| Error::Unreadable)?;
        let (root, mut index_data) = self.writable()?;
        let position = index_data
            .meetings
            .iter()
            .position(|entry| entry.id == input.meeting_id)
            .ok_or(Error::Missing)?;
        let mut meeting = match read_meeting(
            &Self::meeting_path(&root, &input.meeting_id),
            &input.meeting_id,
        ) {
            Found::Meeting(meeting) => *meeting,
            Found::Newer => return Err(Error::Newer),
            Found::Unreadable => return Err(Error::Unreadable),
        };
        if meeting.revision != input.meeting_revision {
            return Err(Error::Revision);
        }
        let current_notes_revision = meeting.content.effective_notes_revision();
        if current_notes_revision != input.notes_revision {
            return Err(Error::CommitmentStale);
        }
        if meeting.commitments_full() {
            return Err(Error::CommitmentsFull);
        }

        verify_sources_and_quote(&meeting, &input.sources, &input.quoted_text)?;

        let primary_note_line = input
            .sources
            .iter()
            .find_map(CommitmentSourceRef::note_line_number);
        if let Some(line_number) = primary_note_line {
            let duplicate = meeting.content.commitments.iter().any(|existing| {
                existing.notes_revision == current_notes_revision
                    && existing
                        .sources
                        .iter()
                        .find_map(CommitmentSourceRef::note_line_number)
                        == Some(line_number)
            });
            if duplicate {
                return Err(Error::CommitmentExists);
            }
        }

        let commitment = ConfirmedCommitment {
            action_id: new_id()?,
            notes_revision: current_notes_revision,
            sources: input.sources,
            quoted_text: input.quoted_text,
            correction,
            status: CommitmentStatus::Open,
            confirmed_at_ms: timestamp_ms,
            updated_at_ms: timestamp_ms,
            closed_at_ms: None,
        };

        meeting.folder = index_data.meetings[position].folder.clone();
        meeting.content.commitments.push(commitment.clone());
        meeting.revision = meeting.revision.checked_add(1).ok_or(Error::Invalid)?;
        if !meeting.content.valid() {
            return Err(Error::Invalid);
        }

        let (bytes, outcome) = Self::render_meeting(&mut meeting)?;
        let file = PreparedWrite::new(&Self::meeting_path(&root, &input.meeting_id), &bytes)
            .map_err(|_| Error::Write)?;
        index_data.meetings[position] = meeting.summary();
        let index = Self::prepare_index_data(&root, &index_data)?;
        file.commit().map_err(|_| Error::Write)?;
        index.commit().map_err(|_| Error::Write)?;
        self.record_cue_history_outcome(outcome);

        Ok(project_record(&meeting, &commitment))
    }

    /// Updates a confirmed commitment's separate correction and/or open/closed
    /// status without ever altering its immutable source lines or quoted text.
    /// Rejects stale commitments whose underlying notes changed. One made from
    /// a marked line goes to `update_line_commitment_at`.
    pub fn update_commitment(
        &self,
        input: UpdateCommitmentInput,
    ) -> Result<CommitmentRecord, Error> {
        self.update_commitment_at(input, now_ms())
    }

    pub(crate) fn update_commitment_at(
        &self,
        input: UpdateCommitmentInput,
        timestamp_ms: u64,
    ) -> Result<CommitmentRecord, Error> {
        if !valid_id(&input.id.meeting_id) {
            return Err(Error::Missing);
        }
        if input.id.notes_revision == 0 {
            return self.update_line_commitment_at(input, timestamp_ms);
        }
        if !valid_id(&input.id.action_id) {
            return Err(Error::CommitmentMissing);
        }
        let next_correction = match input.correction {
            Some(correction) => Some(sanitize_correction(correction)?),
            None => None,
        };

        let _guard = self.lock.lock().map_err(|_| Error::Unreadable)?;
        let (root, mut index_data) = self.writable()?;
        let position = index_data
            .meetings
            .iter()
            .position(|entry| entry.id == input.id.meeting_id)
            .ok_or(Error::Missing)?;
        let mut meeting = match read_meeting(
            &Self::meeting_path(&root, &input.id.meeting_id),
            &input.id.meeting_id,
        ) {
            Found::Meeting(meeting) => *meeting,
            Found::Newer => return Err(Error::Newer),
            Found::Unreadable => return Err(Error::Unreadable),
        };
        if meeting.revision != input.meeting_revision {
            return Err(Error::Revision);
        }

        let Some(index) = meeting.content.commitments.iter().position(|c| {
            c.action_id == input.id.action_id && c.notes_revision == input.id.notes_revision
        }) else {
            return Err(Error::CommitmentMissing);
        };

        if !verify_commitment_freshness(&meeting, &meeting.content.commitments[index]) {
            return Err(Error::CommitmentStale);
        }

        let target = &mut meeting.content.commitments[index];
        if let Some(correction) = next_correction {
            target.correction = correction;
        }
        if let Some(status) = input.status {
            match status {
                CommitmentStatus::Open => {
                    target.status = CommitmentStatus::Open;
                    target.closed_at_ms = None;
                }
                CommitmentStatus::Closed => {
                    target.status = CommitmentStatus::Closed;
                    if target.closed_at_ms.is_none() {
                        target.closed_at_ms = Some(timestamp_ms.max(target.confirmed_at_ms));
                    }
                }
            }
        }
        target.updated_at_ms = timestamp_ms.max(target.confirmed_at_ms);
        let updated = target.clone();

        meeting.folder = index_data.meetings[position].folder.clone();
        meeting.revision = meeting.revision.checked_add(1).ok_or(Error::Invalid)?;
        if !meeting.content.valid() {
            return Err(Error::Invalid);
        }

        let (bytes, outcome) = Self::render_meeting(&mut meeting)?;
        let file = PreparedWrite::new(&Self::meeting_path(&root, &input.id.meeting_id), &bytes)
            .map_err(|_| Error::Write)?;
        index_data.meetings[position] = meeting.summary();
        let index = Self::prepare_index_data(&root, &index_data)?;
        file.commit().map_err(|_| Error::Write)?;
        index.commit().map_err(|_| Error::Write)?;
        self.record_cue_history_outcome(outcome);

        Ok(project_record(&meeting, &updated))
    }

    /// Removes (unconfirms) a commitment from its source meeting record.
    /// Permitted even when the commitment is stale so the user can dismiss it.
    pub fn remove_commitment(&self, id: &CommitmentId, meeting_revision: u64) -> Result<(), Error> {
        if !valid_id(&id.meeting_id) {
            return Err(Error::Missing);
        }
        if id.notes_revision == 0 {
            return self.remove_line_commitment(id, meeting_revision);
        }
        if !valid_id(&id.action_id) {
            return Err(Error::CommitmentMissing);
        }

        let _guard = self.lock.lock().map_err(|_| Error::Unreadable)?;
        let (root, mut index_data) = self.writable()?;
        let position = index_data
            .meetings
            .iter()
            .position(|entry| entry.id == id.meeting_id)
            .ok_or(Error::Missing)?;
        let mut meeting =
            match read_meeting(&Self::meeting_path(&root, &id.meeting_id), &id.meeting_id) {
                Found::Meeting(meeting) => *meeting,
                Found::Newer => return Err(Error::Newer),
                Found::Unreadable => return Err(Error::Unreadable),
            };
        if meeting.revision != meeting_revision {
            return Err(Error::Revision);
        }

        let Some(at) = meeting
            .content
            .commitments
            .iter()
            .position(|c| c.action_id == id.action_id && c.notes_revision == id.notes_revision)
        else {
            return Err(Error::CommitmentMissing);
        };

        let removed = meeting.content.commitments.remove(at);
        meeting.folder = index_data.meetings[position].folder.clone();
        meeting.revision = meeting.revision.checked_add(1).ok_or(Error::Invalid)?;

        let (bytes, outcome) = Self::render_meeting(&mut meeting)?;
        let file = PreparedWrite::new(&Self::meeting_path(&root, &id.meeting_id), &bytes)
            .map_err(|_| Error::Write)?;
        index_data.meetings[position] = meeting.summary();
        let index = Self::prepare_index_data(&root, &index_data)?;
        file.commit().map_err(|_| Error::Write)?;
        index.commit().map_err(|_| Error::Write)?;
        self.record_cue_history_outcome(outcome);
        self.hold_removed(id, at, RemovedRecord::FromNotes(removed));
        Ok(())
    }

    /// Lists confirmed commitments across all surviving kept meetings, newest
    /// first, with exact-match person filtering and open/closed filtering.
    /// Derived directly from each surviving `meeting.json`; never reads from a
    /// separate global commitment cache.
    pub fn list_commitments(
        &self,
        filter: Option<CommitmentFilter>,
    ) -> Result<CommitmentsListing, Error> {
        let filter = filter.unwrap_or_default();
        if let Some(ref meeting_id) = filter.meeting_id {
            if !valid_id(meeting_id) {
                return Err(Error::Missing);
            }
        }
        let owner_filter = match filter.owner {
            Some(owner) => {
                if has_controls(&owner) || has_bidi_override(&owner) {
                    return Err(Error::CommitmentField);
                }
                let trimmed = owner.trim();
                if trimmed.is_empty() {
                    None
                } else {
                    Some(trimmed.to_string())
                }
            }
            None => None,
        };

        let _guard = self.lock.lock().map_err(|_| Error::Unreadable)?;
        let Some(root) = self.root.clone() else {
            return Ok(CommitmentsListing {
                availability: self.availability(),
                commitments: Vec::new(),
                owners: Vec::new(),
                deletion_counter: self.deletion_counter(),
            });
        };

        let index = match self.read_index_data(&root) {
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

        let mut commitments = Vec::new();
        let mut owners = BTreeSet::new();

        for entry in &index.meetings {
            // One meeting asked for: only its file is read, so that opening
            // a saved meeting never reads every other one.
            if filter.meeting_id.as_ref().is_some_and(|id| id != &entry.id) {
                continue;
            }
            let Found::Meeting(meeting) =
                read_meeting(&Self::meeting_path(&root, &entry.id), &entry.id)
            else {
                continue;
            };
            let from_notes = meeting.content.commitments.iter();
            let records = from_notes
                .map(|item| project_record(&meeting, item))
                .chain(meeting.line_commitment_records());
            for record in records {
                if !filter.include_stale && record.needs_reconfirmation {
                    continue;
                }
                if let Some(owner) = &record.correction.owner {
                    owners.insert(owner.clone());
                }
                if let Some(ref wanted_meeting) = filter.meeting_id {
                    if &record.id.meeting_id != wanted_meeting {
                        continue;
                    }
                }
                if let Some(wanted_status) = filter.status {
                    if record.status != wanted_status {
                        continue;
                    }
                }
                if let Some(ref wanted_owner) = owner_filter {
                    if record.correction.owner.as_deref() != Some(wanted_owner.as_str()) {
                        continue;
                    }
                }
                commitments.push(record);
            }
        }

        commitments.sort_by(|a, b| {
            (
                Reverse(a.meeting_started_at_ms),
                Reverse(a.confirmed_at_ms),
                a.id.action_id.as_str(),
            )
                .cmp(&(
                    Reverse(b.meeting_started_at_ms),
                    Reverse(b.confirmed_at_ms),
                    b.id.action_id.as_str(),
                ))
        });

        Ok(CommitmentsListing {
            availability: Availability::On,
            commitments,
            owners: owners.into_iter().collect(),
            deletion_counter: self.deletion_counter(),
        })
    }
}

#[cfg(test)]
#[path = "commitments_tests.rs"]
mod tests;
