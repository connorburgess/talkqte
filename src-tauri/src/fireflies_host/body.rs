//! Explicit, scoped, bounded read of one retained meeting's stored summary.
//!
//! The read only opens the local archive that a sync already retained. It
//! makes no Fireflies request, reads no credential, advances no revision and
//! grants nothing to a cue provider. Returned text must never be logged or
//! formatted with `Debug`; both public types here print counts only.
use super::{catalog, Error, Host};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Upper bound on characters returned by one read, across the local summary
/// overlay and every provider summary section together.
pub const MAX_BODY_READ_CHARS: usize = 20_000;

/// Fireflies summary fields returned, in display order. Transcript chapters and
/// any field not listed here are not returned by this slice.
const SUMMARY_SECTIONS: [&str; 12] = [
    "overview",
    "short_summary",
    "action_items",
    "outline",
    "shorthand_bullet",
    "bullet_gist",
    "gist",
    "short_overview",
    "notes",
    "topics_discussed",
    "keywords",
    "meeting_type",
];

/// Only the summary may be read. Transcript reads need a separate product
/// decision and are not representable in this request.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BodyPart {
    Summary,
}

/// One explicit selection. `lifetime` and `after_revision` come from the host
/// version the person was looking at when they confirmed the read; the scope,
/// source ID and entry revision must still match the retained catalog exactly.
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BodyReadRequest {
    pub lifetime: String,
    pub after_revision: u64,
    pub scope: catalog::Scope,
    pub source_id: String,
    pub entry_revision: u64,
    pub part: BodyPart,
}

#[derive(Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SummarySection {
    pub key: &'static str,
    pub text: String,
}

#[derive(Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BodyRead {
    pub lifetime: String,
    /// Host revision captured under the state lock when the read finished.
    pub revision: u64,
    pub source_id: String,
    pub entry_revision: u64,
    pub local_summary_revision: u64,
    pub part: BodyPart,
    pub max_chars: usize,
    pub provider_summary_stored: bool,
    /// The person's local summary overlay, kept separate from provider text.
    pub local_summary: Option<String>,
    pub sections: Vec<SummarySection>,
    pub returned_chars: usize,
    pub stored_chars: usize,
    pub truncated: bool,
}
impl std::fmt::Debug for BodyRead {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "BodyRead(redacted; {} sections, {} of {} chars)",
            self.sections.len(),
            self.returned_chars,
            self.stored_chars
        )
    }
}

/// Text copied out under the lock; bounded and shaped after the lock is released.
pub(super) struct PendingBodyRead {
    fence: u64,
    source_id: String,
    entry_revision: u64,
    local_summary_revision: u64,
    part: BodyPart,
    summary_json: Option<String>,
    local_summary: Option<String>,
}
impl std::fmt::Debug for PendingBodyRead {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PendingBodyRead(redacted)")
    }
}

fn valid_source_id(value: &str) -> bool {
    !value.is_empty() && value.len() <= 256 && !value.chars().any(char::is_control)
}

/// Takes at most `budget` characters, on a character boundary.
fn bounded(text: &str, budget: &mut usize, truncated: &mut bool) -> String {
    let mut out = String::new();
    for (taken, ch) in text.chars().enumerate() {
        if taken == *budget {
            *truncated = true;
            break;
        }
        out.push(ch);
    }
    *budget -= out.chars().count();
    out
}

fn section_text(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Array(items) => {
            let lines: Vec<&str> = items.iter().filter_map(Value::as_str).collect();
            (!lines.is_empty()).then(|| lines.join("\n"))
        }
        _ => None,
    }
}

impl Host {
    /// Explicit read of one selected entry's stored summary from the local
    /// archive. Works while paused or disconnected, because retained copies
    /// stay readable; a read requested before Stop, Disconnect or a new setup
    /// is refused as `Cancelled`, and so is one those happen during.
    pub fn read_body(&self, request: BodyReadRequest) -> Result<BodyRead, Error> {
        let pending = self.begin_body_read(request)?;
        self.finish_body_read(pending)
    }

    pub(super) fn begin_body_read(
        &self,
        request: BodyReadRequest,
    ) -> Result<PendingBodyRead, Error> {
        if request.lifetime != self.lifetime {
            return Err(Error::Cancelled);
        }
        if !valid_source_id(&request.source_id) {
            return Err(Error::NotFound);
        }
        let s = self.state.lock().map_err(|_| Error::Storage)?;
        if request.after_revision > s.revision || request.after_revision < s.read_fence {
            return Err(Error::Cancelled);
        }
        if s.saved.scope.as_ref() != Some(&request.scope) {
            return Err(Error::ScopeChanged);
        }
        let sync = s.sync.as_ref().ok_or(Error::Storage)?;
        let entry = sync
            .catalog()
            .entries()
            .iter()
            .find(|e| e.source.source_id == request.source_id)
            .ok_or(Error::NotFound)?;
        if entry.revision != request.entry_revision {
            return Err(Error::StalePage);
        }
        if !entry.available {
            return Err(Error::Withheld);
        }
        let summary_json = match request.part {
            BodyPart::Summary => entry
                .source
                .components
                .iter()
                .find(|c| c.kind == "summaryJson")
                .map(|c| c.text.clone()),
        };
        Ok(PendingBodyRead {
            fence: s.read_fence,
            source_id: request.source_id,
            entry_revision: entry.revision,
            local_summary_revision: entry.local_summary_revision,
            part: request.part,
            summary_json,
            local_summary: entry.local_summary.clone(),
        })
    }

    pub(super) fn finish_body_read(&self, pending: PendingBodyRead) -> Result<BodyRead, Error> {
        let mut budget = MAX_BODY_READ_CHARS;
        let mut truncated = false;
        let mut stored_chars = 0usize;
        let local_summary = pending.local_summary.as_deref().map(|text| {
            stored_chars += text.chars().count();
            bounded(text, &mut budget, &mut truncated)
        });
        let summary = pending
            .summary_json
            .as_deref()
            .map(|text| match serde_json::from_str::<Value>(text) {
                Ok(Value::Object(map)) => Ok(map),
                _ => Err(Error::Storage),
            })
            .transpose()?;
        let mut sections = Vec::new();
        if let Some(map) = &summary {
            for key in SUMMARY_SECTIONS {
                let Some(text) = map.get(key).and_then(section_text) else {
                    continue;
                };
                if text.trim().is_empty() {
                    continue;
                }
                stored_chars += text.chars().count();
                if budget == 0 {
                    truncated = true;
                    continue;
                }
                let text = bounded(&text, &mut budget, &mut truncated);
                sections.push(SummarySection { key, text });
            }
        }
        let returned_chars = MAX_BODY_READ_CHARS - budget;
        // Re-check under the lock: Stop, Disconnect, setup or a newer sync of
        // this entry while the text was being shaped retires this result.
        let s = self.state.lock().map_err(|_| Error::Storage)?;
        if s.read_fence != pending.fence {
            return Err(Error::Cancelled);
        }
        let current = s
            .sync
            .as_ref()
            .ok_or(Error::Storage)?
            .catalog()
            .entries()
            .iter()
            .find(|e| e.source.source_id == pending.source_id)
            .ok_or(Error::NotFound)?;
        if current.revision != pending.entry_revision
            || current.local_summary_revision != pending.local_summary_revision
        {
            return Err(Error::StalePage);
        }
        if !current.available {
            return Err(Error::Withheld);
        }
        Ok(BodyRead {
            lifetime: self.lifetime.clone(),
            revision: s.revision,
            source_id: pending.source_id,
            entry_revision: pending.entry_revision,
            local_summary_revision: pending.local_summary_revision,
            part: pending.part,
            max_chars: MAX_BODY_READ_CHARS,
            provider_summary_stored: summary.is_some(),
            local_summary,
            sections,
            returned_chars,
            stored_chars,
            truncated,
        })
    }
}
