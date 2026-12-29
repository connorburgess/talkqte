//! Which saved meetings came from the same repeating calendar event, so that
//! TalkQTE can offer, once, to link them as a series.
//!
//! One optional list, `calendarSeries`, in `index.json`. A record names a
//! repeating event only by a fingerprint (`direct_calendar::SeriesFingerprint`:
//! two shortened hashes, never an ID, a title or any calendar text) and is in
//! one of three states: collecting the IDs of saved meetings, linked to a
//! series the person agreed to, or declined. Nothing here links by itself, and
//! nothing compares titles, dates or people: only meeting IDs recorded under
//! the same fingerprint are ever offered together.
//!
//! The list is read leniently. A damaged list is no records and a damaged
//! record is only itself; neither may make Meetings unavailable, and no
//! clean-up of a record ever asks for a repair write.

use super::series::{valid_series_name, MeetingRef, Series, MAX_SERIES_NAME_CHARS};
use super::series_changes::StoredSeries;
use super::{
    read_bounded, read_meeting, render, valid_id, version_of, write_atomic, Deleted, Error, Found,
    IndexData, Store, MAX_INDEX_BYTES, MAX_SERIES, MAX_SERIES_MEMBERS, SERIES_VERSION, VERSION,
};
use crate::direct_calendar::SeriesFingerprint;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use std::collections::HashSet;
use std::path::PathBuf;

/// Most repeating events remembered. When full, the oldest record still
/// collecting goes; if none is collecting, a new event is not recorded.
pub const MAX_CALENDAR_SERIES: usize = 100;

/// Most saved meetings one collecting record names; the newest are kept.
pub const MAX_CALENDAR_SERIES_MEETINGS: usize = 20;

/// One repeating calendar event, as `index.json` stores it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct StoredCalendarSeries {
    /// Fingerprint of the repeating event: 32 hex characters.
    event: String,
    /// Tag of the connected account it was read through: 16 hex characters.
    account: String,
    /// Collecting: the saved meetings from this event, oldest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    meeting_ids: Vec<String>,
    /// Linked: the series later meetings from this event join.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    series_id: Option<String>,
    /// Declined: never asked about again, and nothing more is recorded.
    #[serde(default, skip_serializing_if = "is_false")]
    declined: bool,
}

fn is_false(value: &bool) -> bool {
    !*value
}

/// Never prints the hashes or the meeting IDs.
impl std::fmt::Debug for StoredCalendarSeries {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.declined {
            "CalendarSeries(declined)"
        } else if self.series_id.is_some() {
            "CalendarSeries(linked)"
        } else {
            "CalendarSeries(collecting)"
        })
    }
}

fn hex(value: &str, len: usize) -> bool {
    value.len() == len
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

impl StoredCalendarSeries {
    /// Exactly one state, with well-formed hashes and IDs.
    fn well_formed(&self) -> bool {
        hex(&self.event, 32)
            && hex(&self.account, 16)
            && match (&self.series_id, self.declined) {
                (None, true) => self.meeting_ids.is_empty(),
                (Some(series), false) => valid_id(series) && self.meeting_ids.is_empty(),
                (None, false) => {
                    !self.meeting_ids.is_empty() && self.meeting_ids.iter().all(|id| valid_id(id))
                }
                (Some(_), true) => false,
            }
    }

    fn collecting(&self) -> bool {
        !self.declined && self.series_id.is_none()
    }

    fn decline(&mut self) {
        self.declined = true;
        self.series_id = None;
        self.meeting_ids.clear();
    }
}

/// A value that is not a list is no records, and an entry this build cannot
/// read is dropped alone. `deletions.rs` parses the whole file strictly, so
/// this field must never be able to fail that parse.
pub(super) fn lenient<'de, D: Deserializer<'de>>(
    d: D,
) -> Result<Vec<StoredCalendarSeries>, D::Error> {
    let Value::Array(values) = Value::deserialize(d)? else {
        return Ok(Vec::new());
    };
    Ok(values
        .into_iter()
        .filter_map(|value| serde_json::from_value::<StoredCalendarSeries>(value).ok())
        .filter(StoredCalendarSeries::well_formed)
        .collect())
}

/// The records as this launch may use them: one per event, within the bounds,
/// naming only listed meetings. `raw_series` are the series IDs the file
/// stated and `series` those that survived the read.
///
/// A record linked to a series the read dropped (its meetings were deleted)
/// is removed, so two later occurrences can bring the question back once. A
/// record linked to a series the file never had becomes declined: a record
/// never points at a missing series, and nothing is rebuilt by itself.
pub(super) fn sanitize(
    raw: Vec<StoredCalendarSeries>,
    live_ids: &HashSet<&str>,
    deleted: &Deleted,
    raw_series: &HashSet<String>,
    series: &[StoredSeries],
) -> Vec<StoredCalendarSeries> {
    let mut seen = HashSet::new();
    let mut clean = Vec::new();
    for mut record in raw {
        if clean.len() >= MAX_CALENDAR_SERIES {
            break;
        }
        if !record.well_formed() || !seen.insert(record.event.clone()) {
            continue;
        }
        if let Some(id) = record.series_id.clone() {
            if !series.iter().any(|s| s.links.id == id) {
                if raw_series.contains(&id) {
                    continue;
                }
                record.decline();
            }
        } else if !record.declined {
            let mut members = HashSet::new();
            record.meeting_ids.retain(|id| {
                live_ids.contains(id.as_str())
                    && !deleted.contains(id)
                    && members.insert(id.clone())
            });
            keep_newest(&mut record.meeting_ids);
            if record.meeting_ids.is_empty() {
                continue;
            }
        }
        clean.push(record);
    }
    clean
}

fn keep_newest(ids: &mut Vec<String>) {
    if ids.len() > MAX_CALENDAR_SERIES_MEETINGS {
        ids.drain(..ids.len() - MAX_CALENDAR_SERIES_MEETINGS);
    }
}

/// Removes meetings from every series and every record in one step, for
/// each path that deletes a meeting. A series that falls below two members
/// is dissolved as before, and the record that pointed at it is removed with
/// it. Returns whether the series changed and whether the records did.
pub(super) fn prune_meetings(
    series: &mut Vec<StoredSeries>,
    records: &mut Vec<StoredCalendarSeries>,
    is_removed: impl Fn(&str) -> bool,
) -> (bool, bool) {
    let before: Vec<String> = series.iter().map(|s| s.links.id.clone()).collect();
    let series_changed = super::series::prune_meetings_from_series(series, &is_removed);
    let dissolved: HashSet<&str> = before
        .iter()
        .map(String::as_str)
        .filter(|id| !series.iter().any(|s| s.links.id == *id))
        .collect();
    let mut records_changed = false;
    records.retain_mut(|record| {
        if record
            .series_id
            .as_deref()
            .is_some_and(|id| dissolved.contains(id))
        {
            records_changed = true;
            return false;
        }
        let len = record.meeting_ids.len();
        record.meeting_ids.retain(|id| !is_removed(id));
        if record.meeting_ids.len() != len {
            records_changed = true;
        }
        !(record.collecting() && record.meeting_ids.is_empty())
    });
    (series_changed, records_changed)
}

/// The person took this series apart: its record becomes a no, so the series
/// is not rebuilt and the question is not asked again.
pub(super) fn decline_for_series(records: &mut [StoredCalendarSeries], series_id: &str) {
    for record in records
        .iter_mut()
        .filter(|record| record.series_id.as_deref() == Some(series_id))
    {
        record.decline();
    }
}

/// What the page is told about an offer: saved meetings and a series name.
/// Never a fingerprint, an account tag or anything from the calendar.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CalendarSeriesOffer {
    /// The name the new series would get (the newest meeting's saved title),
    /// or the name of the series the meetings would be added to.
    pub name: String,
    /// The existing series one press adds to. Absent for a new series.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub series_id: Option<String>,
    /// Every meeting of this event with the revision the offer was made at.
    /// Sent back with the press, which is refused if any of it changed.
    pub members: Vec<MeetingRef>,
    /// When the other meetings of this event started, newest first.
    pub other_started_at_ms: Vec<u64>,
    /// How many of `members` the existing series already holds.
    pub in_series: usize,
    /// Whether the meeting asked about is one of those.
    pub this_in_series: bool,
}

enum Plan {
    Create { name: String },
    Add { series_id: String, name: String },
}

/// What one press would do for this record's meetings, or nothing: all of
/// them already share one series, or they are spread over two or more, which
/// the person sorts by hand. Being in a series never blocks adding to it and
/// nothing is ever removed.
fn plan(record: &StoredCalendarSeries, index: &IndexData) -> Option<Plan> {
    if !record.collecting() || record.meeting_ids.len() < 2 {
        return None;
    }
    let touching: Vec<&StoredSeries> = index
        .series
        .iter()
        .filter(|s| {
            record
                .meeting_ids
                .iter()
                .any(|id| s.links.meeting_ids.contains(id))
        })
        .collect();
    match touching.as_slice() {
        [] => {
            let newest = record
                .meeting_ids
                .iter()
                .filter_map(|id| index.meetings.iter().find(|m| &m.id == id))
                .max_by_key(|m| m.started_at_ms)?;
            let cut: String = newest.title.chars().take(MAX_SERIES_NAME_CHARS).collect();
            Some(Plan::Create {
                name: valid_series_name(&cut).ok()?,
            })
        }
        [one] => record
            .meeting_ids
            .iter()
            .any(|id| !one.links.meeting_ids.contains(id))
            .then(|| Plan::Add {
                series_id: one.links.id.clone(),
                name: one.links.name.clone(),
            }),
        _ => None,
    }
}

/// The record still collecting that names this meeting and was read through
/// an account connected now.
fn record_of(index: &IndexData, meeting_id: &str, connected: &[String]) -> Option<usize> {
    index.calendar_series.iter().position(|record| {
        record.collecting()
            && connected.contains(&record.account)
            && record.meeting_ids.iter().any(|id| id == meeting_id)
    })
}

impl Store {
    fn calendar_index(&self) -> Result<(PathBuf, IndexData), Error> {
        let root = self.root.clone().ok_or(Error::Off)?;
        self.ensure_current_deletion_epoch(&root)?;
        let index = self.reconcile_series_locked(&root)?;
        Ok((root, index))
    }

    /// A session prepared from an occurrence of a repeating event was saved
    /// as `meeting_id`. Counts it under the event's fingerprint, or, after an
    /// earlier yes, adds it to that series and returns the series. A declined
    /// event records nothing. One write; if it fails the meeting is simply
    /// not counted.
    pub fn record_calendar_occurrence(
        &self,
        fingerprint: &SeriesFingerprint,
        meeting_id: &str,
    ) -> Result<Option<Series>, Error> {
        let _guard = self.lock.lock().map_err(|_| Error::Unreadable)?;
        let (root, mut index) = self.calendar_index()?;
        if !index.meetings.iter().any(|m| m.id == meeting_id) {
            return Ok(None);
        }
        let position = index
            .calendar_series
            .iter()
            .position(|record| record.event == fingerprint.event());
        let mut joined = None;
        match position {
            Some(position) => {
                let record = &mut index.calendar_series[position];
                if record.declined {
                    return Ok(None);
                }
                if let Some(series_id) = record.series_id.clone() {
                    let Some(series) = index.series.iter_mut().find(|s| s.links.id == series_id)
                    else {
                        return Ok(None);
                    };
                    if series.links.meeting_ids.iter().any(|id| id == meeting_id)
                        || series.links.meeting_ids.len() >= MAX_SERIES_MEMBERS
                    {
                        return Ok(None);
                    }
                    series.links.meeting_ids.push(meeting_id.to_owned());
                    joined = Some(series.links.clone());
                } else {
                    if record.meeting_ids.iter().any(|id| id == meeting_id) {
                        return Ok(None);
                    }
                    record.meeting_ids.push(meeting_id.to_owned());
                    keep_newest(&mut record.meeting_ids);
                }
            }
            None => {
                if index.calendar_series.len() >= MAX_CALENDAR_SERIES {
                    let Some(oldest) = index
                        .calendar_series
                        .iter()
                        .position(StoredCalendarSeries::collecting)
                    else {
                        return Ok(None);
                    };
                    index.calendar_series.remove(oldest);
                }
                index.calendar_series.push(StoredCalendarSeries {
                    event: fingerprint.event().to_owned(),
                    account: fingerprint.account().to_owned(),
                    meeting_ids: vec![meeting_id.to_owned()],
                    series_id: None,
                    declined: false,
                });
            }
        }
        Self::write_index_data(&root, &index)?;
        Ok(joined)
    }

    /// The standing offer for this saved meeting, if there is one: it and at
    /// least one other saved meeting came from the same repeating event, read
    /// through an account in `connected`, and the person has not answered.
    /// `after_stop` is the ended session, which asks only for the newest
    /// meeting of the second and third saved occurrence.
    pub fn calendar_series_offer(
        &self,
        meeting_id: &str,
        after_stop: bool,
        connected: &[String],
    ) -> Result<Option<CalendarSeriesOffer>, Error> {
        if !valid_id(meeting_id) {
            return Ok(None);
        }
        let _guard = self.lock.lock().map_err(|_| Error::Unreadable)?;
        let Some(root) = self.root.clone() else {
            return Ok(None);
        };
        let index = self.reconcile_series_locked(&root)?;
        let Some(position) = record_of(&index, meeting_id, connected) else {
            return Ok(None);
        };
        let record = &index.calendar_series[position];
        if after_stop
            && (record.meeting_ids.len() > 3
                || record.meeting_ids.last().map(String::as_str) != Some(meeting_id))
        {
            return Ok(None);
        }
        let Some(plan) = plan(record, &index) else {
            return Ok(None);
        };
        let listed = |id: &String| index.meetings.iter().find(|m| &m.id == id);
        let members: Vec<MeetingRef> = record
            .meeting_ids
            .iter()
            .filter_map(listed)
            .map(|m| MeetingRef {
                id: m.id.clone(),
                revision: m.revision,
            })
            .collect();
        if members.len() != record.meeting_ids.len() {
            return Ok(None);
        }
        let mut other_started_at_ms: Vec<u64> = record
            .meeting_ids
            .iter()
            .filter(|id| id.as_str() != meeting_id)
            .filter_map(listed)
            .map(|m| m.started_at_ms)
            .collect();
        other_started_at_ms.sort_unstable_by(|a, b| b.cmp(a));
        let (name, series_id) = match plan {
            Plan::Create { name } => (name, None),
            Plan::Add { series_id, name } => (name, Some(series_id)),
        };
        let held = |id: &str| {
            series_id.as_deref().is_some_and(|series_id| {
                index
                    .series
                    .iter()
                    .any(|s| s.links.id == series_id && s.links.meeting_ids.iter().any(|m| m == id))
            })
        };
        Ok(Some(CalendarSeriesOffer {
            in_series: record.meeting_ids.iter().filter(|id| held(id)).count(),
            this_in_series: held(meeting_id),
            name,
            series_id,
            members,
            other_started_at_ms,
        }))
    }

    /// One press of **Link meetings** or **Add to series**: links exactly the
    /// record's meetings and marks the record linked, in one write. Refused,
    /// with nothing written, if anything differs from what the offer showed:
    /// a meeting saved, deleted, renamed or edited since, or a series made or
    /// changed.
    pub fn accept_calendar_series(
        &self,
        meeting_id: &str,
        members: &[MeetingRef],
        series_id: Option<&str>,
        connected: &[String],
    ) -> Result<Series, Error> {
        let _guard = self.lock.lock().map_err(|_| Error::Unreadable)?;
        let (root, mut index) = self.calendar_index()?;
        let position =
            record_of(&index, meeting_id, connected).ok_or(Error::CalendarSeriesStale)?;
        let ids = index.calendar_series[position].meeting_ids.clone();
        if ids.len() != members.len() || ids.iter().zip(members).any(|(id, m)| id != &m.id) {
            return Err(Error::CalendarSeriesStale);
        }
        let plan =
            plan(&index.calendar_series[position], &index).ok_or(Error::CalendarSeriesStale)?;
        for member in members {
            if !index.meetings.iter().any(|m| m.id == member.id) {
                return Err(Error::CalendarSeriesStale);
            }
            match read_meeting(&Self::meeting_path(&root, &member.id), &member.id) {
                Found::Meeting(meeting) if meeting.revision == member.revision => {}
                Found::Meeting(_) => return Err(Error::CalendarSeriesStale),
                Found::Newer => return Err(Error::Newer),
                Found::Unreadable => return Err(Error::Unreadable),
            }
        }
        let linked = match (plan, series_id) {
            (Plan::Create { name }, None) => {
                if index.series.len() >= MAX_SERIES {
                    return Err(Error::SeriesFull);
                }
                let created = Series {
                    id: super::new_id()?,
                    name,
                    meeting_ids: ids,
                };
                index.series.push(StoredSeries {
                    links: created.clone(),
                    changes: Vec::new(),
                });
                created
            }
            (
                Plan::Add {
                    series_id: planned, ..
                },
                Some(asked),
            ) if planned == asked => {
                let series = index
                    .series
                    .iter_mut()
                    .find(|s| s.links.id == planned)
                    .ok_or(Error::CalendarSeriesStale)?;
                let added: Vec<String> = ids
                    .into_iter()
                    .filter(|id| !series.links.meeting_ids.contains(id))
                    .collect();
                if series.links.meeting_ids.len() + added.len() > MAX_SERIES_MEMBERS {
                    return Err(Error::CalendarSeriesRoom);
                }
                series.links.meeting_ids.extend(added);
                series.links.clone()
            }
            _ => return Err(Error::CalendarSeriesStale),
        };
        let record = &mut index.calendar_series[position];
        record.series_id = Some(linked.id.clone());
        record.meeting_ids.clear();
        Self::write_index_data(&root, &index)?;
        Ok(linked)
    }

    /// **Not a series**: the record keeps only its fingerprint and the
    /// answer. Nothing is asked or recorded for that event again.
    pub fn decline_calendar_series(&self, meeting_id: &str) -> Result<(), Error> {
        let _guard = self.lock.lock().map_err(|_| Error::Unreadable)?;
        let (root, mut index) = self.calendar_index()?;
        let mut changed = false;
        for record in index.calendar_series.iter_mut().filter(|record| {
            record.collecting() && record.meeting_ids.iter().any(|id| id == meeting_id)
        }) {
            record.decline();
            changed = true;
        }
        if changed {
            Self::write_index_data(&root, &index)?;
        }
        Ok(())
    }

    /// Keeps only the records `keep` allows and writes the list if any went.
    fn retain_calendar_series(
        &self,
        keep: impl Fn(&StoredCalendarSeries) -> bool,
    ) -> Result<(), Error> {
        let _guard = self.lock.lock().map_err(|_| Error::Unreadable)?;
        if self.root.is_none() {
            return Ok(());
        }
        let (root, mut index) = self.writable()?;
        let before = index.calendar_series.len();
        index.calendar_series.retain(keep);
        if index.calendar_series.len() != before {
            Self::write_index_data(&root, &index)?;
        }
        Ok(())
    }

    /// A calendar account was disconnected: every record read through it
    /// goes. Series already linked are ordinary series and stay.
    pub fn remove_calendar_series_account(&self, account_tag: &str) -> Result<(), Error> {
        self.retain_calendar_series(|record| record.account != account_tag)
    }

    /// There is no agreement to keep fingerprints: the whole stored list goes,
    /// with any damaged or leftover record a read would only leave out.
    /// Nothing else in the file is changed, not even what this build does not
    /// know or would tidy, and nothing is written when there is no list. A
    /// file that cannot be read, or from a newer build, is left as it is.
    pub fn clear_calendar_series(&self) -> Result<(), Error> {
        let _guard = self.lock.lock().map_err(|_| Error::Unreadable)?;
        let Some(root) = self.root.clone() else {
            return Ok(());
        };
        self.ensure_current_deletion_epoch(&root)?;
        let path = Self::index_path(&root);
        if !path.try_exists().map_err(|_| Error::Unreadable)? {
            return Ok(());
        }
        let bytes = read_bounded(&path, MAX_INDEX_BYTES).ok_or(Error::Unreadable)?;
        let mut index: Value = serde_json::from_slice(&bytes).map_err(|_| Error::Unreadable)?;
        let newer = |version: Option<u64>, known| version.is_some_and(|version| version > known);
        if newer(version_of(&index), VERSION)
            || newer(index["seriesVersion"].as_u64(), SERIES_VERSION)
        {
            return Err(Error::Newer);
        }
        if version_of(&index) != Some(VERSION) {
            return Err(Error::Unreadable);
        }
        let list = index
            .as_object_mut()
            .and_then(|index| index.remove("calendarSeries"));
        if list.is_none() {
            return Ok(());
        }
        write_atomic(&path, &render(&index)).map_err(|_| Error::Write)
    }

    /// At launch, before anything is shown: records of accounts that are no
    /// longer connected go. This finishes a disconnect whose write failed.
    pub fn retain_calendar_series_accounts(&self, connected: &[String]) -> Result<(), Error> {
        self.retain_calendar_series(|record| connected.contains(&record.account))
    }
}

#[cfg(test)]
#[path = "calendar_series_tests.rs"]
mod tests;
