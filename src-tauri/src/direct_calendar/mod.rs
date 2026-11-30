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
}
impl Error {
    pub fn message(self) -> &'static str {
        match self {
        Self::Revocation => "The local connection was removed, but Google grant revocation could not be confirmed. Remove TalkQTE access in your Google account if needed.",
        Self::RateLimited(_) => "The calendar provider asked TalkQTE to wait. Sync is paused until the displayed retry time.",
        Self::Setup => "Signing in to this calendar isn't available in this version of TalkQTE yet.",
        Self::Busy => "A calendar operation is still finishing. Try again shortly.",
        Self::Cancelled => "The calendar operation was cancelled or its selection changed.",
        Self::Invalid => "The calendar provider returned unsupported or invalid data. The previous copy was retained.",
        Self::Limit => "Calendar results exceeded this connection's limits. The previous copy was retained; narrow the calendar selection.",
        Self::Network => "The calendar provider could not be reached. The previous copy may be out of date. Try syncing again.",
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
