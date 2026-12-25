//! Pairs of cited entries the person chose from two linked meetings.
//!
//! A pair lives inside its series in `index.json`. Each side is a pointer and
//! a fingerprint of the entry, never its words: every read finds the entry
//! again in the saved notes. A side shows the exact words that were chosen or
//! nothing, and no code compares the two sides or suggests a pair.

use super::series::extract_meeting_loose_ends;
use super::{
    new_id, read_meeting, valid_id, Error, Found, LooseEndCitation, LooseEndItem, LooseEndSection,
    Series, SeriesMeetingEntry, Store,
};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{collections::HashSet, fs};

/// Most pairs the whole index holds.
pub const MAX_SERIES_CHANGES: usize = 200;

/// No pair is added to an index that would be larger than this. A pair must
/// never be what makes the meetings list too large to read.
const MAX_INDEX_BYTES_WITH_CHANGES: u64 = 768 * 1024;

/// More than one pair takes in the index.
const CHANGE_BYTES: u64 = 1024;

/// A series as the index stores it. `Series` is what commands return, so what
/// is stored for a pair cannot leave with it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct StoredSeries {
    #[serde(flatten)]
    pub(super) links: Series,
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        deserialize_with = "lenient_changes"
    )]
    pub(super) changes: Vec<StoredChange>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct StoredChange {
    id: String,
    sides: [StoredSide; 2],
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredSide {
    meeting_id: String,
    section: LooseEndSection,
    /// 1-based line in the kept notes when the pair was made.
    line_number: usize,
    /// Fingerprint of the entry's text.
    words: String,
}

/// A pair as the page shows it, the earlier meeting first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SeriesChange {
    pub id: String,
    pub sides: [SeriesChangeSide; 2],
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SeriesChangeSide {
    pub meeting_id: String,
    pub section: LooseEndSection,
    /// The entry as the saved notes hold it now. Absent when the chosen words
    /// are no longer there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<LooseEndItem>,
}

/// A damaged value is no pairs, and a damaged pair is only itself: neither may
/// make the meetings list unreadable.
fn lenient_changes<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<StoredChange>, D::Error> {
    let Value::Array(values) = Value::deserialize(d)? else {
        return Ok(Vec::new());
    };
    Ok(values
        .into_iter()
        .filter_map(|value| serde_json::from_value(value).ok())
        .collect())
}

/// The first 128 bits of the SHA-256 of an entry's text, in hex.
fn fingerprint(text: &str) -> String {
    Sha256::digest(text.as_bytes())
        .iter()
        .take(16)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

impl StoredChange {
    fn well_formed(&self) -> bool {
        valid_id(&self.id)
            && self.sides[0].meeting_id != self.sides[1].meeting_id
            && self
                .sides
                .iter()
                .all(|side| side.line_number > 0 && valid_id(&side.words))
    }
}

/// Drops every pair with a side outside the series. Returns whether any went.
pub(super) fn drop_unlinked_changes(series: &mut StoredSeries) -> bool {
    let before = series.changes.len();
    let members = &series.links.meeting_ids;
    series.changes.retain(|change| {
        change
            .sides
            .iter()
            .all(|side| members.contains(&side.meeting_id))
    });
    series.changes.len() != before
}

/// Drops pairs that cannot be shown. This never asks for a repair write: a bad
/// pair must not be able to make linked meetings unavailable.
pub(super) fn sanitize_changes(series: &mut StoredSeries, seen: &mut HashSet<String>) {
    drop_unlinked_changes(series);
    series.changes.retain(|change| {
        change.well_formed() && seen.len() < MAX_SERIES_CHANGES && seen.insert(change.id.clone())
    });
}

/// Where the side's words are now: at the stored line, or at the only entry in
/// that section with the same words. Never a guess at a nearby line.
fn find<'a>(side: &StoredSide, meetings: &'a [SeriesMeetingEntry]) -> Option<&'a LooseEndItem> {
    let same: Vec<&LooseEndItem> = meetings
        .iter()
        .find(|meeting| meeting.meeting_id == side.meeting_id)?
        .items
        .iter()
        .filter(|item| item.section == side.section && fingerprint(&item.text) == side.words)
        .collect();
    match same.as_slice() {
        [only] => Some(only),
        several => several
            .iter()
            .find(|item| item.citation.line_number == side.line_number)
            .copied(),
    }
}

/// The pairs of one series, from the same newest-first `meetings` the page
/// shows. The pair with the newest later meeting comes first.
pub(super) fn resolve_changes(
    changes: Vec<StoredChange>,
    meetings: &[SeriesMeetingEntry],
) -> Vec<SeriesChange> {
    let place = |id: &str| meetings.iter().position(|meeting| meeting.meeting_id == id);
    let mut placed: Vec<_> = changes
        .into_iter()
        .filter_map(|mut change| {
            let mut at = [
                place(&change.sides[0].meeting_id)?,
                place(&change.sides[1].meeting_id)?,
            ];
            if at[0] < at[1] {
                at.reverse();
                change.sides.reverse();
            }
            let sides = change.sides.map(|side| SeriesChangeSide {
                item: find(&side, meetings).cloned(),
                meeting_id: side.meeting_id,
                section: side.section,
            });
            let id = change.id;
            Some(((at[1], at[0]), SeriesChange { id, sides }))
        })
        .collect();
    placed.sort_by_key(|(at, _)| *at);
    placed.into_iter().map(|(_, change)| change).collect()
}

impl Store {
    /// Keeps two cited entries as a pair and returns its id. Both meetings
    /// must be linked in the series and still hold the cited lines. A higher
    /// revision alone does not refuse. The same two entries again return the
    /// pair there is.
    pub fn add_series_change(
        &self,
        series_id: &str,
        sides: &[LooseEndCitation; 2],
    ) -> Result<String, Error> {
        if !valid_id(series_id) {
            return Err(Error::SeriesMissing);
        }
        if sides[0].meeting_id == sides[1].meeting_id {
            return Err(Error::ChangeSides);
        }
        let _guard = self.lock.lock().map_err(|_| Error::Unreadable)?;
        let root = self.root.clone().ok_or(Error::Off)?;
        self.ensure_current_deletion_epoch(&root)?;
        let mut index = self.reconcile_series_locked(&root)?;
        let total: usize = index.series.iter().map(|series| series.changes.len()).sum();
        let series = index
            .series
            .iter_mut()
            .find(|series| series.links.id == series_id)
            .ok_or(Error::SeriesMissing)?;

        let mut meetings = Vec::with_capacity(2);
        let mut stored = Vec::with_capacity(2);
        for side in sides {
            if !series.links.meeting_ids.contains(&side.meeting_id) {
                return Err(Error::ChangeSides);
            }
            let entry = match read_meeting(
                &Self::meeting_path(&root, &side.meeting_id),
                &side.meeting_id,
            ) {
                Found::Meeting(meeting) => extract_meeting_loose_ends(&meeting),
                Found::Newer => return Err(Error::Newer),
                Found::Unreadable => return Err(Error::Unreadable),
            };
            let item = entry
                .items
                .iter()
                .find(|item| {
                    item.section == side.section
                        && item.citation.line_number == side.line_number
                        && item.citation.line_text == side.line_text
                })
                .ok_or(Error::ChangeStale)?;
            stored.push(StoredSide {
                meeting_id: side.meeting_id.clone(),
                section: side.section,
                line_number: side.line_number,
                words: fingerprint(&item.text),
            });
            meetings.push(entry);
        }

        // An existing pair may have been made when a line was elsewhere, so
        // compare where its sides are now.
        let is_same = |change: &StoredChange| {
            sides.iter().all(|side| {
                change.sides.iter().any(|kept| {
                    kept.meeting_id == side.meeting_id
                        && find(kept, &meetings).is_some_and(|item| {
                            item.section == side.section
                                && item.citation.line_number == side.line_number
                        })
                })
            })
        };
        if let Some(same) = series.changes.iter().find(|change| is_same(change)) {
            return Ok(same.id.clone());
        }
        if total >= MAX_SERIES_CHANGES {
            return Err(Error::ChangesFull);
        }
        let size = fs::metadata(Self::index_path(&root))
            .map_err(|_| Error::Unreadable)?
            .len();
        if size + CHANGE_BYTES > MAX_INDEX_BYTES_WITH_CHANGES {
            return Err(Error::ChangesNoRoom);
        }

        let id = new_id()?;
        series.changes.push(StoredChange {
            id: id.clone(),
            sides: stored.try_into().map_err(|_| Error::ChangeSides)?,
        });
        Self::write_index_data(&root, &index).map_err(|_| Error::ChangeWrite)?;
        Ok(id)
    }

    /// Removes a pair. One that is already gone is not an error.
    pub fn remove_series_change(&self, series_id: &str, change_id: &str) -> Result<(), Error> {
        let _guard = self.lock.lock().map_err(|_| Error::Unreadable)?;
        let root = self.root.clone().ok_or(Error::Off)?;
        self.ensure_current_deletion_epoch(&root)?;
        let mut index = self.reconcile_series_locked(&root)?;
        let series = index
            .series
            .iter_mut()
            .find(|series| series.links.id == series_id)
            .ok_or(Error::SeriesMissing)?;
        let before = series.changes.len();
        series.changes.retain(|change| change.id != change_id);
        if series.changes.len() == before {
            return Ok(());
        }
        Self::write_index_data(&root, &index).map_err(|_| Error::ChangeWrite)
    }
}

#[cfg(test)]
#[path = "series_changes_tests.rs"]
mod tests;
