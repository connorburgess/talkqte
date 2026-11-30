//! Settings → Check permissions: asks, in one go and while the person is not
//! in a meeting, for what a live session needs, so macOS dialogs appear here
//! rather than during a call.
//!
//! - Each stored provider key is read once. On macOS that read is what opens
//!   the "TalkQTE wants to use your confidential information … in your
//!   keychain" dialog when this copy of the app is not yet on the key's
//!   access list. The key is kept for this app run (see
//!   [`provider_keys::Keys::prepare`]), and nothing is sent to any provider.
//! - Microphone access is requested if macOS has not asked yet; no audio is
//!   captured.
//! - Screen & System Audio Recording has no way to ask ahead without
//!   starting capture, so it is reported as asked at the first session.

use crate::provider_keys::{self, KeyError, Provider};
use serde::Serialize;

/// One line of the check's result.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Check {
    /// Allowed; a session will not ask again in this app run.
    Ready,
    /// The Keychain refused or failed (for example, Deny was chosen).
    Refused,
    /// macOS microphone access is denied in System Settings.
    Denied,
    /// macOS asks the first time a session listens to system audio.
    AtFirstSession,
    /// Not used on this platform, or could not be determined.
    Unavailable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyCheck {
    pub provider: Provider,
    pub state: Check,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionsCheck {
    /// Only keys that are stored; a missing key is not a permission.
    pub keys: Vec<KeyCheck>,
    pub microphone: Check,
    pub system_audio: Check,
}

/// Reads each stored key once, one provider at a time, so one refusal does
/// not hide the others.
pub(crate) fn check_keys(keys: &provider_keys::Keys) -> Vec<KeyCheck> {
    Provider::ALL
        .into_iter()
        .filter(|provider| keys.is_set(*provider))
        .map(|provider| KeyCheck {
            provider,
            state: match keys.prepare(&[provider]) {
                Ok(()) => Check::Ready,
                Err((_, KeyError::NotSet(_))) => Check::Unavailable,
                Err(_) => Check::Refused,
            },
        })
        .collect()
}

/// Microphone access, requested now if macOS has not asked yet. Nothing is
/// captured.
fn microphone() -> Check {
    let (sender, answer) = std::sync::mpsc::channel();
    let sender = std::sync::Mutex::new(Some(sender));
    crate::microphone::native::request_permission(move |result| {
        if let Some(sender) = sender.lock().ok().and_then(|mut slot| slot.take()) {
            let _ = sender.send(result);
        }
    });
    match answer.recv_timeout(std::time::Duration::from_secs(120)) {
        Ok(Ok(())) => Check::Ready,
        Ok(Err(crate::microphone::Failure::Permission)) => Check::Denied,
        _ => Check::Unavailable,
    }
}

#[tauri::command]
pub async fn check_permissions(window: tauri::WebviewWindow) -> Result<PermissionsCheck, String> {
    if window.label() != "main" {
        return Err("Only the notebook can check permissions.".into());
    }
    if crate::settings::lab_run() {
        return Err("Lab runs do not check permissions.".into());
    }
    tauri::async_runtime::spawn_blocking(|| PermissionsCheck {
        keys: check_keys(provider_keys::global()),
        microphone: microphone(),
        system_audio: if cfg!(target_os = "macos") {
            Check::AtFirstSession
        } else {
            Check::Unavailable
        },
    })
    .await
    .map_err(|_| "The permission check could not finish. Try again.".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider_keys::{
        Keys, MemoryStore, Probe, ProbeResult, Secret, SecretStore, StoreError,
    };

    struct Offline;
    impl Probe for Offline {
        fn check(&self, _: Provider, _: &Secret) -> ProbeResult {
            ProbeResult::Unreachable
        }
    }

    /// A Keychain where the Anthropic item exists but its read is refused,
    /// as when the person clicks Deny.
    #[derive(Default)]
    struct DeniesAnthropic(MemoryStore);
    impl SecretStore for DeniesAnthropic {
        fn contains(&self, account: &str) -> Result<bool, StoreError> {
            Ok(self.0.get(account)?.is_some())
        }
        fn get(&self, account: &str) -> Result<Option<Secret>, StoreError> {
            if account == Provider::Anthropic.account() {
                return Err(StoreError::Failed);
            }
            self.0.get(account)
        }
        fn set(&self, account: &str, secret: &Secret) -> Result<(), StoreError> {
            self.0.set(account, secret)
        }
        fn delete(&self, account: &str) -> Result<(), StoreError> {
            self.0.delete(account)
        }
    }

    const DEEPGRAM: &str = "0123456789abcdef0123456789abcdef01234567";
    const ANTHROPIC: &str = "sk-ant-api03-FICTIONALfictional0123456789abcdefghij-_XYZ";

    #[test]
    fn stored_keys_are_each_read_once_and_reported_without_their_text() {
        let keys = Keys::new(Box::new(MemoryStore::default()), Box::new(Offline));
        keys.set(Provider::Deepgram, DEEPGRAM).unwrap();
        keys.set(Provider::Anthropic, ANTHROPIC).unwrap();
        let checks = check_keys(&keys);
        assert_eq!(
            checks,
            [
                KeyCheck {
                    provider: Provider::Deepgram,
                    state: Check::Ready
                },
                KeyCheck {
                    provider: Provider::Anthropic,
                    state: Check::Ready
                },
            ]
        );
        assert!(keys.is_prepared(Provider::Deepgram));
        assert!(keys.is_prepared(Provider::Anthropic));
        let json = serde_json::to_string(&checks).unwrap();
        assert_eq!(
            json,
            r#"[{"provider":"deepgram","state":"ready"},{"provider":"anthropic","state":"ready"}]"#
        );
        assert!(!json.contains(DEEPGRAM) && !json.contains(ANTHROPIC));
    }

    #[test]
    fn a_refused_key_is_reported_and_the_others_still_checked() {
        let store = DeniesAnthropic::default();
        store
            .0
            .set(Provider::Anthropic.account(), &Secret::for_test(ANTHROPIC))
            .unwrap();
        store
            .0
            .set(Provider::Deepgram.account(), &Secret::for_test(DEEPGRAM))
            .unwrap();
        let keys = Keys::new(Box::new(store), Box::new(Offline));
        assert_eq!(
            check_keys(&keys),
            [
                KeyCheck {
                    provider: Provider::Deepgram,
                    state: Check::Ready
                },
                KeyCheck {
                    provider: Provider::Anthropic,
                    state: Check::Refused
                },
            ]
        );
        assert!(!keys.is_prepared(Provider::Anthropic));
    }

    #[test]
    fn no_stored_keys_means_nothing_to_check() {
        let keys = Keys::new(Box::new(MemoryStore::default()), Box::new(Offline));
        assert!(check_keys(&keys).is_empty());
    }
}
