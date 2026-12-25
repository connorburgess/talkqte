//! Direct, explicitly selected read-only calendars. No capture/model authority.
pub mod host;
pub mod oauth;
pub mod sync;
pub mod tokens;

use serde::{Deserialize, Serialize};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

pub const MAX_ACCOUNTS: usize = 8;
pub const MAX_CALENDARS: usize = 100;
pub const MAX_SELECTED: usize = 10;
pub const MAX_EVENTS: usize = 5_000;
pub const MAX_PAGES: usize = 20;
pub const MAX_BODY: u64 = 1 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    Google,
    Microsoft,
}
impl Provider {
    pub fn name(self) -> &'static str {
        match self {
            Self::Google => "Google",
            Self::Microsoft => "Microsoft",
        }
    }
    pub fn scopes(self) -> &'static str {
        match self {
        Self::Google => "openid email https://www.googleapis.com/auth/calendar.calendarlist.readonly https://www.googleapis.com/auth/calendar.events.readonly",
        Self::Microsoft => "offline_access https://graph.microsoft.com/User.Read https://graph.microsoft.com/Calendars.Read",
    }
    }
    pub fn token_url(self) -> &'static str {
        match self {
            Self::Google => "https://oauth2.googleapis.com/token",
            Self::Microsoft => "https://login.microsoftonline.com/common/oauth2/v2.0/token",
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Setup,
    Busy,
    Cancelled,
    Invalid,
    Limit,
    Network,
    Authentication,
    Denied,
    Storage,
    CredentialStore,
    Missing,
    ExpiredCursor,
    Revocation,
    RateLimited(u64),
    /// The provider's token endpoint refused the request with an OAuth
    /// error (RFC 6749 §5.2). Only the error code is kept, as a fixed kind.
    Refused(Provider, Refusal),
}
/// Why a provider refused a token request, from its OAuth `error` code and,
/// for a missing client secret, its `error_description`. Fixed kinds only:
/// provider text is never shown or stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// `invalid_request` naming `client_secret`: the build has no secret for
    /// a client type that needs one.
    ClientSecretMissing,
    /// `invalid_client` or `unauthorized_client`.
    InvalidClient,
    /// `invalid_grant`: the approval expired, was already used, or the code
    /// verifier did not match.
    InvalidGrant,
    /// `redirect_uri_mismatch`.
    RedirectMismatch,
    /// Any other `error` code, or none.
    Other,
}
impl Refusal {
    /// From a sanitized token-error body (`error`, `error_description`).
    pub fn from_body(body: &serde_json::Value) -> Self {
        let code = body.get("error").and_then(|v| v.as_str()).unwrap_or("");
        let description = body
            .get("error_description")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        match code {
            "invalid_request" if description.contains("client_secret") => Self::ClientSecretMissing,
            "invalid_client" | "unauthorized_client" => Self::InvalidClient,
            "invalid_grant" => Self::InvalidGrant,
            "redirect_uri_mismatch" => Self::RedirectMismatch,
            _ => Self::Other,
        }
    }
    fn message(self, provider: Provider) -> &'static str {
        match (provider, self) {
            (Provider::Google, Self::ClientSecretMissing) => "Google refused the sign-in: this version of TalkQTE is missing the client secret Google needs (invalid_request). Nothing was connected; a TalkQTE update fixes this.",
            (Provider::Google, Self::InvalidClient) => "Google refused the sign-in: it did not accept TalkQTE's Google client (invalid_client). Nothing was connected; a TalkQTE update fixes this.",
            (Provider::Google, Self::InvalidGrant) => "Google refused the sign-in: the approval expired or was already used (invalid_grant). Nothing was connected; choose Retry to sign in again.",
            (Provider::Google, Self::RedirectMismatch) => "Google refused the sign-in: the return address did not match TalkQTE's Google client (redirect_uri_mismatch). Nothing was connected.",
            (Provider::Google, Self::Other) => "Google refused the sign-in. Nothing was connected; choose Retry to try again.",
            (Provider::Microsoft, Self::ClientSecretMissing | Self::InvalidClient) => "Microsoft refused the sign-in: it did not accept TalkQTE's Microsoft app registration (invalid_client). Nothing was connected; a TalkQTE update fixes this.",
            (Provider::Microsoft, Self::InvalidGrant) => "Microsoft refused the sign-in: the approval expired or was already used (invalid_grant). Nothing was connected; choose Retry to sign in again.",
            (Provider::Microsoft, Self::RedirectMismatch) => "Microsoft refused the sign-in: the return address did not match TalkQTE's Microsoft app registration. Nothing was connected.",
            (Provider::Microsoft, Self::Other) => "Microsoft refused the sign-in. Nothing was connected; choose Retry to try again.",
        }
    }
}
impl Error {
    pub fn message(self) -> &'static str {
        match self {
        Self::Revocation => "The local connection was removed, but Google grant revocation could not be confirmed. Remove TalkQTE access in your Google account if needed.",
        Self::RateLimited(_) => "The calendar provider asked TalkQTE to wait before trying again.",
        Self::Refused(provider, refusal) => refusal.message(provider),
        Self::Setup => "Signing in to this calendar isn't available in this version of TalkQTE yet.",
        Self::Busy => "A calendar operation is still finishing. Try again shortly.",
        Self::Cancelled => "The calendar operation was cancelled or its selection changed.",
        Self::Invalid => "The calendar provider returned unsupported or invalid data.",
        Self::Limit => "Calendar results exceeded this connection's limits. Narrow the calendar selection.",
        Self::Network => "The calendar provider could not be reached. Try syncing again.",
        Self::Authentication => "Calendar authorization expired or was refused. Sign in again to reconnect.",
        Self::Denied => "Calendar sign-in was not approved. Nothing was connected.",
        Self::Storage => "Calendar settings could not be saved. Check local storage and retry.",
        Self::CredentialStore => "Calendar tokens could not be stored or removed securely. Reconnect or retry disconnect; no file fallback is used.",
        Self::Missing => "This calendar account is no longer connected.",
        Self::ExpiredCursor => "The calendar sync cursor expired. Sync again for a fresh copy.",
    }
    }
}
#[derive(Clone, Default)]
pub struct Cancel(Arc<AtomicBool>);
impl Cancel {
    pub fn retire(&self) {
        self.0.store(true, Ordering::SeqCst);
    }
    pub fn check(&self) -> Result<(), Error> {
        if self.0.load(Ordering::SeqCst) {
            Err(Error::Cancelled)
        } else {
            Ok(())
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Calendar {
    pub id: String,
    pub name: String,
    pub selected: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(untagged)]
pub enum EventTime {
    Date {
        date: String,
    },
    DateTime {
        #[serde(rename = "dateTime")]
        date_time: String,
    },
}
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Event {
    pub account_id: String,
    pub provider: Provider,
    pub calendar_id: String,
    pub id: String,
    pub title: String,
    pub start: EventTime,
    pub end: EventTime,
    pub meeting_url: Option<String>,
    /// For an occurrence of a repeating Google event, the ID of that
    /// repeating event. Memory only: it is never sent to the page, written
    /// to disk or logged, and only its fingerprint leaves this module.
    #[serde(skip)]
    pub recurring_event_id: Option<String>,
}
/// Which repeating calendar event a saved meeting came from, as two hashes:
/// the first 128 bits of a SHA-256 over the provider, account, calendar and
/// repeating event IDs, and the first 64 bits of a SHA-256 of the account ID,
/// kept only so one account's records can be removed. Neither can be turned
/// back into an ID, and no title or other calendar text goes into them.
#[derive(Clone, PartialEq, Eq)]
pub struct SeriesFingerprint {
    event: String,
    account: String,
}
impl SeriesFingerprint {
    pub fn of(provider: Provider, account_id: &str, calendar_id: &str, recurring_id: &str) -> Self {
        Self {
            event: hash(
                &[
                    "talkqte-calendar-series-event-v1",
                    &provider.name().to_lowercase(),
                    account_id,
                    calendar_id,
                    recurring_id,
                ],
                16,
            ),
            account: Self::account_tag(account_id),
        }
    }
    /// The tag every fingerprint of this account carries.
    pub fn account_tag(account_id: &str) -> String {
        hash(&["talkqte-calendar-series-account-v1", account_id], 8)
    }
    /// 32 hex characters.
    pub fn event(&self) -> &str {
        &self.event
    }
    /// 16 hex characters.
    pub fn account(&self) -> &str {
        &self.account
    }
}
/// Never prints the hashes, so a fingerprint cannot reach a log or a panic
/// message through `{:?}`.
impl std::fmt::Debug for SeriesFingerprint {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SeriesFingerprint(..)")
    }
}
/// The first `bytes` bytes, in hex, of a SHA-256 over length-prefixed parts.
fn hash(parts: &[&str], bytes: usize) -> String {
    use sha2::{Digest, Sha256};
    let mut hash = Sha256::new();
    for part in parts {
        hash.update(part.len().to_be_bytes());
        hash.update(part.as_bytes());
    }
    hash.finalize()
        .iter()
        .take(bytes)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}
/// IDs are opaque and bounded; display text cannot smuggle control characters.
pub(crate) fn text(value: &str, max: usize) -> Result<String, Error> {
    if value.is_empty() || value.len() > max || value.chars().any(char::is_control) {
        Err(Error::Invalid)
    } else {
        Ok(value.to_owned())
    }
}
#[cfg(test)]
mod tests;
