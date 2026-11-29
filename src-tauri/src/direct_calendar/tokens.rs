//! OAuth refresh tokens only, separate OS service. No plaintext fallback.
use super::{oauth, Error, Provider};
#[cfg(all(not(test), any(windows, target_os = "linux")))]
use crate::provider_keys::{Secret, SecretStore};
use serde_json::Value;
use zeroize::Zeroizing;
pub const SERVICE: &str = "app.talkqte.direct-calendar";

pub trait Store: Send + Sync {
    fn get(&self, account: &str) -> Result<Option<Zeroizing<String>>, Error>;
    fn set(&self, account: &str, refresh: &str) -> Result<(), Error>;
    fn delete(&self, account: &str) -> Result<(), Error>;
}
pub struct SystemStore;
#[cfg(all(not(test), windows))]
fn platform() -> impl SecretStore {
    crate::provider_keys::windows::CredentialManager::new(SERVICE)
}
#[cfg(all(not(test), target_os = "linux"))]
fn platform() -> impl SecretStore {
    crate::provider_keys::secret_service::SecretService::new(SERVICE)
}
impl Store for SystemStore {
    fn get(&self, account: &str) -> Result<Option<Zeroizing<String>>, Error> {
        #[cfg(all(not(test), target_os = "macos"))]
        {
            return match security_framework::passwords::get_generic_password(SERVICE, account) {
                Ok(b) => {
                    let b = Zeroizing::new(b);
                    Ok(Some(Zeroizing::new(
                        std::str::from_utf8(&b)
                            .map_err(|_| Error::CredentialStore)?
                            .into(),
                    )))
                }
                Err(e) if e.code() == -25300 => Ok(None),
                Err(_) => Err(Error::CredentialStore),
            };
        }
        #[cfg(all(not(test), any(windows, target_os = "linux")))]
        {
            return platform()
                .get(account)
                .map(|s| s.map(|s| Zeroizing::new(s.expose().into())))
                .map_err(|_| Error::CredentialStore);
        }
        #[cfg(any(test, not(any(target_os = "macos", windows, target_os = "linux"))))]
        {
            let _ = account;
            Err(Error::CredentialStore)
        }
    }
    fn set(&self, account: &str, refresh: &str) -> Result<(), Error> {
        #[cfg(all(not(test), target_os = "macos"))]
        {
            return security_framework::passwords::set_generic_password(
                SERVICE,
                account,
                refresh.as_bytes(),
            )
            .map_err(|_| Error::CredentialStore);
        }
        #[cfg(all(not(test), any(windows, target_os = "linux")))]
        {
            return platform()
                .set(account, &Secret::integration_token(refresh.into()))
                .map_err(|_| Error::CredentialStore);
        }
        #[cfg(any(test, not(any(target_os = "macos", windows, target_os = "linux"))))]
        {
            let _ = (account, refresh);
            Err(Error::CredentialStore)
        }
    }
    fn delete(&self, account: &str) -> Result<(), Error> {
        #[cfg(all(not(test), target_os = "macos"))]
        {
            return match security_framework::passwords::delete_generic_password(SERVICE, account) {
                Ok(()) => Ok(()),
                Err(e) if e.code() == -25300 => Ok(()),
                Err(_) => Err(Error::CredentialStore),
            };
        }
        #[cfg(all(not(test), any(windows, target_os = "linux")))]
        {
            return platform()
                .delete(account)
                .map_err(|_| Error::CredentialStore);
        }
        #[cfg(any(test, not(any(target_os = "macos", windows, target_os = "linux"))))]
        {
            let _ = account;
            Err(Error::CredentialStore)
        }
    }
}
/// Access is never serialized or Debug-formatted; the store receives only refresh.
#[derive(Clone)]
pub struct Tokens {
    pub access: Zeroizing<String>,
    pub refresh: Zeroizing<String>,
    pub expires_at: u64,
}
impl Tokens {
    pub fn parse(value: Value, prior: Option<&str>, now: u64) -> Result<Self, Error> {
        let s = |key: &str| value.get(key).and_then(Value::as_str);
        if !s("token_type").is_some_and(|s| s.eq_ignore_ascii_case("bearer")) {
            return Err(Error::Invalid);
        }
        let token = |s: &str| -> Result<Zeroizing<String>, Error> {
            if s.is_empty() || s.len() > 16_384 || s.chars().any(char::is_control) {
                Err(Error::Invalid)
            } else {
                Ok(Zeroizing::new(s.into()))
            }
        };
        let seconds = value
            .get("expires_in")
            .and_then(Value::as_u64)
            .filter(|n| (1..=86400).contains(n))
            .ok_or(Error::Invalid)?;
        Ok(Self {
            access: token(s("access_token").ok_or(Error::Invalid)?)?,
            refresh: token(s("refresh_token").or(prior).ok_or(Error::Authentication)?)?,
            expires_at: now.checked_add(seconds * 1000).ok_or(Error::Invalid)?,
        })
    }
}
pub fn refresh(
    t: &dyn oauth::Transport,
    p: Provider,
    client: &str,
    prior: &str,
    now: u64,
) -> Result<Tokens, Error> {
    if prior.is_empty() || prior.len() > 16_384 || prior.chars().any(char::is_control) {
        return Err(Error::CredentialStore);
    }
    let response = t.post(
        p,
        p.token_url(),
        &[
            ("client_id", client),
            ("grant_type", "refresh_token"),
            ("refresh_token", prior),
        ],
    )?;
    if response.status == 400 {
        return Err(Error::Authentication);
    }
    Tokens::parse(oauth::success(response)?, Some(prior), now)
}
