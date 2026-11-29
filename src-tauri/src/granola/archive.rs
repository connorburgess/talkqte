//! Offline normalization of the documented Granola REST note/list responses.
//! This is not a network client or an enabled integration. In particular no
//! documented stable account/workspace response has yet been verified here.

use crate::integration_catalog::{valid_source_date, Component, Error, SourceRecord};
use serde_json::Value;

#[derive(Debug, PartialEq, Eq)]
pub struct NoteRef {
    pub id: String,
    pub deleted: bool,
}
#[derive(Debug, PartialEq, Eq)]
pub struct Listing {
    pub notes: Vec<NoteRef>,
    pub next_cursor: Option<String>,
}

/// REST /v1/notes uses hasMore + cursor, not MCP remaining_count.
/// Do not turn a malformed/partial response into an empty completed scan.
pub fn listing(value: &Value) -> Result<Listing, Error> {
    let notes = value
        .get("notes")
        .and_then(Value::as_array)
        .ok_or(Error::Invalid)?;
    if notes.len() > 30 {
        return Err(Error::Capacity);
    }
    let more = value
        .get("hasMore")
        .and_then(Value::as_bool)
        .ok_or(Error::Invalid)?;
    let cursor = value.get("cursor").ok_or(Error::Invalid)?;
    let next_cursor = match (more, cursor) {
        (true, Value::String(cursor)) if !cursor.is_empty() && cursor.len() <= 4096 => {
            Some(cursor.clone())
        }
        (false, Value::Null) => None,
        _ => return Err(Error::Invalid),
    };
    let mut result = vec![];
    for note in notes {
        let id = note_id(note)?;
        let deleted = match note.get("deleted_at") {
            Some(Value::Null) => false,
            Some(Value::String(date)) if chrono::DateTime::parse_from_rfc3339(date).is_ok() => true,
            _ => return Err(Error::Invalid),
        };
        if result.iter().any(|old: &NoteRef| old.id == id) {
            return Err(Error::Invalid);
        }
        result.push(NoteRef { id, deleted });
    }
    Ok(Listing {
        notes: result,
        next_cursor,
    })
}
fn note_id(value: &Value) -> Result<String, Error> {
    let id = value
        .get("id")
        .and_then(Value::as_str)
        .ok_or(Error::Invalid)?;
    if !id.is_ascii()
        || id.len() != 18
        || !id[..4].eq_ignore_ascii_case("not_")
        || !id[4..].bytes().all(|b| b.is_ascii_alphanumeric())
    {
        return Err(Error::Invalid);
    }
    // The API documents case-insensitive IDs.
    Ok(id.to_ascii_lowercase())
}
fn timestamp(value: &Value, field: &str) -> Option<i64> {
    value
        .get(field)
        .and_then(Value::as_str)
        .and_then(|date| chrono::DateTime::parse_from_rfc3339(date).ok())
        .map(|date| date.timestamp_millis())
}

/// Preserve complete available text/metadata, never make a bounded cue excerpt.
/// Null transcript/private notes is a coverage gap, not proof of empty content.
/// Attachments are references only; this mapper does not download image URLs.
pub fn note(value: &Value) -> Result<SourceRecord, Error> {
    let source_id = note_id(value)?;
    if !matches!(value.get("deleted_at"), Some(Value::Null)) {
        return Err(Error::Invalid);
    }
    let title = match value.get("title") {
        Some(Value::String(title)) if !title.trim().is_empty() => title.clone(),
        Some(Value::Null) => "Untitled note".into(),
        _ => return Err(Error::Invalid),
    };
    // Scheduled calendar time is not represented as actual recording start.
    // Current get-note schema does not specify meeting_at; do not invent it.
    let meeting_date = value
        .pointer("/calendar_event/scheduled_start_time")
        .and_then(Value::as_str)
        .filter(|date| valid_source_date(date))
        .map(str::to_owned);
    let date_basis = meeting_date
        .as_ref()
        .map(|_| "calendarScheduledStart".into());
    let mut components = vec![];
    let mut coverage = vec!["generatedSummariesOnly".into(), "workspaceScopeOnly".into()];
    for (field, kind) in [
        ("summary_text", "summaryText"),
        ("summary_markdown", "summaryMarkdown"),
        ("private_notes_text", "privateNotesText"),
        ("private_notes_markdown", "privateNotesMarkdown"),
    ] {
        match value.get(field) {
            Some(Value::String(text)) => components.push(Component {
                kind: kind.into(),
                text: text.clone(),
            }),
            Some(Value::Null) => coverage.push(format!("{kind}Unavailable")),
            _ => return Err(Error::Invalid),
        }
    }
    for (field, kind) in [
        ("transcript", "transcriptJson"),
        ("attendees", "attendeesJson"),
        ("calendar_event", "calendarEventJson"),
        ("folder_membership", "foldersJson"),
        ("attachments", "attachmentReferencesJson"),
    ] {
        match value.get(field) {
            Some(Value::Array(_) | Value::Object(_)) => components.push(Component {
                kind: kind.into(),
                text: value[field].to_string(),
            }),
            Some(Value::Null) => coverage.push(format!("{kind}Unavailable")),
            _ => return Err(Error::Invalid),
        }
    }
    if value
        .get("attachments")
        .and_then(Value::as_array)
        .is_some_and(|items| !items.is_empty())
    {
        coverage.push("attachmentBytesNotFetched".into());
    }
    if meeting_date.is_none() {
        coverage.push("meetingDateUnknown".into());
    }
    let record = SourceRecord {
        source_id,
        title,
        meeting_date,
        date_basis,
        provider_created_at_ms: timestamp(value, "created_at"),
        provider_updated_at_ms: timestamp(value, "updated_at"),
        components,
        coverage,
    };
    if record
        .components
        .iter()
        .map(|part| part.text.len())
        .sum::<usize>()
        > crate::integration_catalog::MAX_RECORD_BYTES
    {
        return Err(Error::Capacity);
    }
    Ok(record)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn fictional() -> Value {
        json!({"id":"not_1234567890abcd", "title":"Garden shed plan", "deleted_at":null,
            "created_at":"2026-11-01T12:00:00Z", "updated_at":"2026-11-29T12:00:00Z",
            "summary_text":"Review the roof", "summary_markdown":"## Review the roof",
            "private_notes_text":"Bring a map", "private_notes_markdown":"- Bring a map",
            "transcript":[{"text":"The roof needs repair", "start_time":"2026-10-31T23:30:00-07:00", "speaker":{"source":"microphone"}}],
            "calendar_event":{"scheduled_start_time":"2026-10-31T23:30:00-07:00"},
            "attendees":[], "folder_membership":[], "attachments":[]})
    }
    #[test]
    fn preserves_full_text_separate_components_and_source_offset() {
        let mut value = fictional();
        value["private_notes_text"] = json!("Fictional garden plan. ".repeat(1000));
        let record = note(&value).unwrap();
        assert_eq!(
            record.meeting_date.as_deref(),
            Some("2026-10-31T23:30:00-07:00")
        );
        assert_eq!(record.date_basis.as_deref(), Some("calendarScheduledStart"));
        assert_eq!(
            record
                .components
                .iter()
                .find(|part| part.kind == "privateNotesText")
                .unwrap()
                .text,
            value["private_notes_text"].as_str().unwrap()
        );
        let transcript: Value = serde_json::from_str(
            &record
                .components
                .iter()
                .find(|part| part.kind == "transcriptJson")
                .unwrap()
                .text,
        )
        .unwrap();
        assert_eq!(transcript[0]["start_time"], "2026-10-31T23:30:00-07:00");
    }
    #[test]
    fn missing_meeting_date_and_restricted_content_are_not_fabricated() {
        let mut value = fictional();
        value["calendar_event"] = Value::Null;
        value["transcript"] = Value::Null;
        value["private_notes_text"] = Value::Null;
        let record = note(&value).unwrap();
        assert_eq!(record.meeting_date, None);
        assert!(record.provider_created_at_ms.is_some());
        assert!(record
            .coverage
            .contains(&"transcriptJsonUnavailable".into()));
        assert!(record.coverage.contains(&"meetingDateUnknown".into()));
    }
    #[test]
    fn pagination_and_deletion_are_explicit_and_fail_closed() {
        let listed = listing(&json!({"notes":[{"id":"NOT_1234567890ABCD","deleted_at":null}],"hasMore":true,"cursor":"next"})).unwrap();
        assert_eq!(listed.notes[0].id, "not_1234567890abcd");
        assert_eq!(listed.next_cursor.as_deref(), Some("next"));
        for value in [
            json!({"notes":[],"hasMore":true,"cursor":null}),
            json!({"notes":[],"hasMore":false,"cursor":"still-more"}),
            json!({"notes":[]}),
        ] {
            assert!(listing(&value).is_err());
        }
        assert!(listing(&json!({"notes":[{"id":"not_1234567890abcd","deleted_at":"2026-11-29T12:00:00Z"}],"hasMore":false,"cursor":null})).unwrap().notes[0].deleted);
        let mut value = fictional();
        value["deleted_at"] = json!("2026-11-29T12:00:00Z");
        assert_eq!(note(&value), Err(Error::Invalid));
    }
    #[test]
    fn invalid_ids_and_oversized_notes_are_refused_without_truncation() {
        let mut value = fictional();
        value["id"] = json!("🌱🌱🌱🌱ab");
        assert!(note(&value).is_err());
        let mut value = fictional();
        value["summary_text"] = json!("x".repeat(crate::integration_catalog::MAX_RECORD_BYTES + 1));
        assert_eq!(note(&value), Err(Error::Capacity));
    }
}
