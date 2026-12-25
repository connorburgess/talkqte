//! Bounded complete-page commit input. Cursors are never accepted from IPC.
use super::{
    oauth::{allowed_api, success, Transport},
    text, Calendar, Cancel, Error, Event, EventTime, Provider, MAX_CALENDARS, MAX_EVENTS,
    MAX_PAGES,
};
use chrono::{DateTime, NaiveDate, NaiveDateTime, Utc};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use tauri::Url;

#[derive(Clone, Debug)]
pub struct Window {
    pub start: String,
    pub end: String,
}
impl Window {
    pub fn at(now: u64) -> Result<Self, Error> {
        let day = (now / 86_400_000) * 86_400_000;
        let start =
            DateTime::<Utc>::from_timestamp_millis(i64::try_from(day).map_err(|_| Error::Invalid)?)
                .ok_or(Error::Invalid)?;
        let end = start
            .checked_add_signed(chrono::Duration::days(31))
            .ok_or(Error::Invalid)?;
        Ok(Self {
            start: start.to_rfc3339(),
            end: end.to_rfc3339(),
        })
    }
}
#[derive(Clone)]
pub struct Copy {
    pub window: Window,
    pub cursor: Option<String>,
    pub events: BTreeMap<String, Event>,
}
fn string<'a>(v: &'a Value, key: &str) -> Result<&'a str, Error> {
    v.get(key).and_then(Value::as_str).ok_or(Error::Invalid)
}
fn page_url(p: Provider, next: &str, path: &str) -> Result<String, Error> {
    let u = allowed_api(p, next)?;
    if u.path() != path {
        return Err(Error::Invalid);
    }
    Ok(next.to_owned())
}
fn request(
    t: &dyn Transport,
    p: Provider,
    url: &str,
    key: &str,
    cancel: &Cancel,
) -> Result<Value, Error> {
    cancel.check()?;
    let v = success(t.get(p, url, key)?)?;
    cancel.check()?;
    Ok(v)
}
pub fn identity(
    t: &dyn Transport,
    p: Provider,
    key: &str,
    cancel: &Cancel,
) -> Result<(String, String), Error> {
    let url = match p {
        Provider::Google => "https://www.googleapis.com/oauth2/v3/userinfo",
        Provider::Microsoft => "https://graph.microsoft.com/v1.0/me?$select=id,displayName",
    };
    let v = request(t, p, url, key, cancel)?;
    let id = text(
        string(&v, if p == Provider::Google { "sub" } else { "id" })?,
        256,
    )?;
    let label = if p == Provider::Google {
        v.get("email")
            .and_then(Value::as_str)
            .filter(|_| v.get("email_verified") == Some(&Value::Bool(true)))
    } else {
        v.get("displayName").and_then(Value::as_str)
    };
    Ok((
        id,
        label
            .map(|s| text(s, 256))
            .transpose()?
            .unwrap_or_else(|| format!("{} account", p.name())),
    ))
}
pub fn calendars(
    t: &dyn Transport,
    p: Provider,
    key: &str,
    cancel: &Cancel,
) -> Result<Vec<Calendar>, Error> {
    let initial=match p {Provider::Google=>"https://www.googleapis.com/calendar/v3/users/me/calendarList?maxResults=100&fields=items(id,summary,deleted,accessRole),nextPageToken",Provider::Microsoft=>"https://graph.microsoft.com/v1.0/me/calendars?$top=100&$select=id,name"};
    let path = Url::parse(initial)
        .map_err(|_| Error::Invalid)?
        .path()
        .to_owned();
    let mut next = initial.to_owned();
    let mut seen = HashSet::new();
    let mut rows = BTreeMap::new();
    for _ in 0..MAX_PAGES {
        if !seen.insert(next.clone()) {
            return Err(Error::Invalid);
        }
        let v = request(t, p, &next, key, cancel)?;
        for row in v
            .get(if p == Provider::Google {
                "items"
            } else {
                "value"
            })
            .and_then(Value::as_array)
            .ok_or(Error::Invalid)?
        {
            if row.get("deleted") == Some(&Value::Bool(true)) {
                continue;
            }
            if p == Provider::Google
                && row.get("accessRole").and_then(Value::as_str) == Some("freeBusyReader")
            {
                continue;
            }
            let id = text(string(row, "id")?, 1024)?;
            let name = text(
                string(
                    row,
                    if p == Provider::Google {
                        "summary"
                    } else {
                        "name"
                    },
                )?,
                256,
            )?;
            rows.insert(
                id.clone(),
                Calendar {
                    id,
                    name,
                    selected: false,
                },
            );
            if rows.len() > MAX_CALENDARS {
                return Err(Error::Limit);
            }
        }
        match next_page(p, &v, &next, &path)? {
            Some(url) => next = url,
            None => return Ok(rows.into_values().collect()),
        }
    }
    Err(Error::Limit)
}
fn next_page(p: Provider, v: &Value, current: &str, path: &str) -> Result<Option<String>, Error> {
    match p {
        Provider::Microsoft => v
            .get("@odata.nextLink")
            .map(|s| page_url(p, s.as_str().ok_or(Error::Invalid)?, path))
            .transpose(),
        Provider::Google => {
            let Some(token) = v.get("nextPageToken") else {
                return Ok(None);
            };
            let token = text(token.as_str().ok_or(Error::Invalid)?, 8192)?;
            let mut u = allowed_api(p, current)?;
            let query = u
                .query_pairs()
                .filter(|(k, _)| k != "pageToken")
                .map(|(k, v)| (k.into_owned(), v.into_owned()))
                .collect::<Vec<_>>();
            u.set_query(None);
            u.query_pairs_mut()
                .extend_pairs(query)
                .append_pair("pageToken", &token);
            Ok(Some(u.into()))
        }
    }
}
pub fn events(
    t: &dyn Transport,
    p: Provider,
    identity: (&str, &str),
    key: &str,
    window: &Window,
    prior: Option<&Copy>,
    cancel: &Cancel,
) -> Result<Copy, Error> {
    events_with(t, p, identity, key, window, prior, cancel, false)
}
/// `events`, and with `repeating` also which repeating event each Google
/// occurrence belongs to: one more field in the same list request, never
/// another request. Outlook is hidden and is never asked for it.
#[allow(clippy::too_many_arguments)]
pub fn events_with(
    t: &dyn Transport,
    p: Provider,
    identity: (&str, &str),
    key: &str,
    window: &Window,
    prior: Option<&Copy>,
    cancel: &Cancel,
    repeating: bool,
) -> Result<Copy, Error> {
    let (account, calendar) = identity;
    let same = prior.filter(|old| old.window.start == window.start && old.window.end == window.end);
    let cursor = if p == Provider::Google {
        same.and_then(|s| s.cursor.as_ref())
    } else {
        None
    };
    let mut u = Url::parse(match p {
        Provider::Google => "https://www.googleapis.com/calendar/v3/calendars/",
        Provider::Microsoft => "https://graph.microsoft.com/v1.0/me/calendars/",
    })
    .map_err(|_| Error::Invalid)?;
    u.path_segments_mut()
        .map_err(|_| Error::Invalid)?
        .pop_if_empty()
        .push(calendar)
        .push(if p == Provider::Google {
            "events"
        } else {
            "calendarView"
        });
    let path = u.path().to_owned();
    match p {
        Provider::Google => {
            u.query_pairs_mut().extend_pairs([
                ("maxResults", "250"),
                ("singleEvents", "true"),
                ("showDeleted", "true"),
                (
                    "fields",
                    if repeating {
                        "items(id,status,summary,start,end,hangoutLink,recurringEventId),nextPageToken,nextSyncToken"
                    } else {
                        "items(id,status,summary,start,end,hangoutLink),nextPageToken,nextSyncToken"
                    },
                ),
            ]);
            if let Some(c) = cursor {
                u.query_pairs_mut().append_pair("syncToken", c);
            } else {
                u.query_pairs_mut()
                    .append_pair("timeMin", &window.start)
                    .append_pair("timeMax", &window.end);
            }
        }
        Provider::Microsoft => {
            u.query_pairs_mut().extend_pairs([
                ("$top", "250"),
                (
                    "$select",
                    "id,subject,start,end,isAllDay,isCancelled,onlineMeeting,originalStartTimeZone,originalEndTimeZone",
                ),
                ("startDateTime", window.start.as_str()),
                ("endDateTime", window.end.as_str()),
            ]);
        }
    }
    let mut next: String = u.into();
    let mut seen = HashSet::new();
    let mut scanned = 0usize;
    let mut events = if cursor.is_some() {
        same.map(|s| s.events.clone()).unwrap_or_default()
    } else {
        BTreeMap::new()
    };
    for _ in 0..MAX_PAGES {
        if !seen.insert(next.clone()) {
            return Err(Error::Invalid);
        }
        let v = request(t, p, &next, key, cancel)?;
        let rows = v
            .get(if p == Provider::Google {
                "items"
            } else {
                "value"
            })
            .and_then(Value::as_array)
            .ok_or(Error::Invalid)?;
        scanned = scanned.checked_add(rows.len()).ok_or(Error::Limit)?;
        if scanned > MAX_EVENTS {
            return Err(Error::Limit);
        }
        for row in rows {
            let id = text(string(row, "id")?, 1024)?;
            if row.get("status").and_then(Value::as_str) == Some("cancelled")
                || row.get("isCancelled") == Some(&Value::Bool(true))
                || row.get("@removed").is_some()
            {
                events.remove(&id);
                continue;
            }
            let (start, end) = if p == Provider::Microsoft
                && row.get("isAllDay") == Some(&Value::Bool(true))
            {
                let zone = string(row, "originalStartTimeZone")?;
                if !super::oauth::valid_zone(zone) || string(row, "originalEndTimeZone")? != zone {
                    return Err(Error::Invalid);
                }
                let mut url = Url::parse("https://graph.microsoft.com/v1.0/me/calendars/")
                    .map_err(|_| Error::Invalid)?;
                url.path_segments_mut()
                    .map_err(|_| Error::Invalid)?
                    .pop_if_empty()
                    .push(calendar)
                    .push("events")
                    .push(&id);
                url.query_pairs_mut().append_pair(
                    "$select",
                    "id,start,end,isAllDay,isCancelled,originalStartTimeZone,originalEndTimeZone",
                );
                cancel.check()?;
                let original = success(t.get_in_timezone(p, url.as_str(), key, zone)?)?;
                cancel.check()?;
                if string(&original, "id")? != id {
                    return Err(Error::Invalid);
                }
                if original.get("isCancelled") == Some(&Value::Bool(true)) {
                    events.remove(&id);
                    continue;
                }
                if original.get("isAllDay") != Some(&Value::Bool(true))
                    || string(&original, "originalStartTimeZone")? != zone
                    || string(&original, "originalEndTimeZone")? != zone
                {
                    return Err(Error::Invalid);
                }
                let start = original.get("start").ok_or(Error::Invalid)?;
                let end = original.get("end").ok_or(Error::Invalid)?;
                if string(start, "timeZone")? != zone || string(end, "timeZone")? != zone {
                    return Err(Error::Invalid);
                }
                (time(p, start, true)?, time(p, end, true)?)
            } else {
                (
                    time(p, row.get("start").ok_or(Error::Invalid)?, false)?,
                    time(p, row.get("end").ok_or(Error::Invalid)?, false)?,
                )
            };
            if !ordered(&start, &end) {
                return Err(Error::Invalid);
            }
            let in_window = match (&start, &end) {
                (EventTime::Date { date: s }, EventTime::Date { date: e }) => {
                    e.as_str() > &window.start[..10] && s.as_str() < &window.end[..10]
                }
                (EventTime::DateTime { date_time: s }, EventTime::DateTime { date_time: e }) => {
                    DateTime::parse_from_rfc3339(e).map_err(|_| Error::Invalid)?
                        > DateTime::parse_from_rfc3339(&window.start).map_err(|_| Error::Invalid)?
                        && DateTime::parse_from_rfc3339(s).map_err(|_| Error::Invalid)?
                            < DateTime::parse_from_rfc3339(&window.end)
                                .map_err(|_| Error::Invalid)?
                }
                _ => false,
            };
            if !in_window {
                events.remove(&id);
                continue;
            }
            let title = row
                .get(if p == Provider::Google {
                    "summary"
                } else {
                    "subject"
                })
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .unwrap_or("Untitled event");
            let url = match p {
                Provider::Google => row.get("hangoutLink").and_then(Value::as_str),
                Provider::Microsoft => row
                    .pointer("/onlineMeeting/joinUrl")
                    .and_then(Value::as_str),
            }
            .and_then(meeting_url);
            // Absent on a one-off event. A value that is not a plain bounded
            // ID reads as none, so the event is treated as one that does not
            // repeat; it never fails the sync.
            let recurring_event_id = (repeating && p == Provider::Google)
                .then(|| row.get("recurringEventId").and_then(Value::as_str))
                .flatten()
                .and_then(|id| text(id, 1024).ok());
            events.insert(
                id.clone(),
                Event {
                    account_id: account.to_owned(),
                    provider: p,
                    calendar_id: calendar.to_owned(),
                    id,
                    title: text(title, 1000)?,
                    start,
                    end,
                    meeting_url: url,
                    recurring_event_id,
                },
            );
            if events.len() > MAX_EVENTS {
                return Err(Error::Limit);
            }
        }
        match next_page(p, &v, &next, &path)? {
            Some(url) => next = url,
            None => {
                let cursor = if p == Provider::Google {
                    Some(text(string(&v, "nextSyncToken")?, 8192)?)
                } else {
                    None
                };
                return Ok(Copy {
                    window: window.clone(),
                    cursor,
                    events,
                });
            }
        }
    }
    Err(Error::Limit)
}
fn time(p: Provider, v: &Value, all_day: bool) -> Result<EventTime, Error> {
    if let Some(date) = v.get("date").and_then(Value::as_str) {
        if p != Provider::Google {
            return Err(Error::Invalid);
        }
        valid_date(date)?;
        return Ok(EventTime::Date { date: date.into() });
    }
    let s = string(v, "dateTime")?;
    if s.len() > 64 {
        return Err(Error::Invalid);
    }
    if p == Provider::Microsoft {
        if !all_day && v.get("timeZone").and_then(Value::as_str) != Some("UTC") {
            return Err(Error::Invalid);
        }
        let d =
            NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S%.f").map_err(|_| Error::Invalid)?;
        if all_day {
            if d.time() != chrono::NaiveTime::from_hms_opt(0, 0, 0).ok_or(Error::Invalid)? {
                return Err(Error::Invalid);
            }
            return Ok(EventTime::Date {
                date: d.date().to_string(),
            });
        }
        return Ok(EventTime::DateTime {
            date_time: d.and_utc().to_rfc3339(),
        });
    }
    let d = DateTime::parse_from_rfc3339(s)
        .map_err(|_| Error::Invalid)?
        .with_timezone(&Utc);
    Ok(EventTime::DateTime {
        date_time: d.to_rfc3339(),
    })
}
fn valid_date(s: &str) -> Result<(), Error> {
    if s.len() != 10 {
        return Err(Error::Invalid);
    }
    NaiveDate::parse_from_str(s, "%Y-%m-%d")
        .map(|_| ())
        .map_err(|_| Error::Invalid)
}
fn ordered(s: &EventTime, e: &EventTime) -> bool {
    match (s, e) {
        (EventTime::Date { date: s }, EventTime::Date { date: e }) => s < e,
        (EventTime::DateTime { date_time: s }, EventTime::DateTime { date_time: e }) => match (
            DateTime::parse_from_rfc3339(s),
            DateTime::parse_from_rfc3339(e),
        ) {
            (Ok(s), Ok(e)) => s < e,
            _ => false,
        },
        _ => false,
    }
}
pub fn meeting_url(s: &str) -> Option<String> {
    let u = Url::parse(s).ok()?;
    if s.len() > 4096
        || u.scheme() != "https"
        || u.port().is_some()
        || !u.username().is_empty()
        || u.password().is_some()
        || !matches!(
            u.host_str(),
            Some("meet.google.com" | "teams.microsoft.com" | "teams.live.com" | "zoom.us")
        )
    {
        return None;
    }
    Some(u.into())
}
/// The attendees of one event, read only when a session is prepared from it.
/// Asks Google for nothing but each attendee's display name, email, `self`
/// and `resource` flags; keeps each name and the email's domain, dropping the
/// part before `@` at once, and skips rooms. Google only: Outlook is hidden.
pub fn attendees(
    t: &dyn Transport,
    p: Provider,
    (calendar, event): (&str, &str),
    key: &str,
    cancel: &Cancel,
) -> Result<Vec<crate::speaker_name_suggestions::attendees::Attendee>, Error> {
    use crate::speaker_name_suggestions::attendees::{
        clean_name, email_domain, Attendee, MAX_ATTENDEES,
    };
    if p != Provider::Google {
        return Err(Error::Missing);
    }
    let mut u = Url::parse("https://www.googleapis.com/calendar/v3/calendars/")
        .map_err(|_| Error::Invalid)?;
    u.path_segments_mut()
        .map_err(|_| Error::Invalid)?
        .pop_if_empty()
        .push(calendar)
        .push("events")
        .push(event);
    u.query_pairs_mut()
        .append_pair("fields", "id,attendees(displayName,email,self,resource)");
    let v = request(t, p, u.as_str(), key, cancel)?;
    if string(&v, "id")? != event {
        return Err(Error::Invalid);
    }
    let Some(rows) = v.get("attendees") else {
        return Ok(Vec::new());
    };
    let rows = rows.as_array().ok_or(Error::Invalid)?;
    Ok(rows
        .iter()
        .filter(|row| row.get("resource") != Some(&Value::Bool(true)))
        .take(MAX_ATTENDEES)
        .map(|row| Attendee {
            name: row
                .get("displayName")
                .and_then(Value::as_str)
                .and_then(clean_name),
            domain: row
                .get("email")
                .and_then(Value::as_str)
                .and_then(email_domain),
            is_self: row.get("self") == Some(&Value::Bool(true)),
        })
        .collect())
}
