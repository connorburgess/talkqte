//! Browser PKCE and fixed-origin HTTPS. Nothing in this module logs response text.
use super::{Cancel, Error, Provider, Refusal, MAX_BODY};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    time::{Duration, Instant},
};
use tauri::Url;
use zeroize::Zeroizing;

pub struct Response {
    pub status: u16,
    pub body: Value,
    pub retry_after: Option<u64>,
}
/// Test seam receives fictional secrets only. Production endpoints are fixed in Rust.
pub trait Transport: Send + Sync {
    fn get(&self, provider: Provider, url: &str, bearer: &str) -> Result<Response, Error>;
    fn get_in_timezone(
        &self,
        _provider: Provider,
        _url: &str,
        _bearer: &str,
        _zone: &str,
    ) -> Result<Response, Error> {
        Err(Error::Invalid)
    }
    fn post(
        &self,
        provider: Provider,
        url: &str,
        pairs: &[(&str, &str)],
    ) -> Result<Response, Error>;
}
pub struct Network;
fn agent() -> ureq::Agent {
    let config = ureq::Agent::config_builder()
        .https_only(true)
        .max_redirects(0)
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(30)));
    // Unit tests answer inside the client, so none can reach a provider.
    #[cfg(test)]
    let config = config.middleware(super::tests::answer_in_process);
    config.build().into()
}
pub fn allowed_api(provider: Provider, value: &str) -> Result<Url, Error> {
    let u = Url::parse(value).map_err(|_| Error::Invalid)?;
    let host = match provider {
        Provider::Google => "www.googleapis.com",
        Provider::Microsoft => "graph.microsoft.com",
    };
    if u.scheme() != "https"
        || u.host_str() != Some(host)
        || u.port().is_some()
        || !u.username().is_empty()
        || u.password().is_some()
        || u.fragment().is_some()
    {
        return Err(Error::Invalid);
    }
    let ok = match provider {
        Provider::Google => {
            u.path() == "/oauth2/v3/userinfo" || u.path().starts_with("/calendar/v3/")
        }
        Provider::Microsoft => {
            u.path().starts_with("/v1.0/me")
                && (u.path() == "/v1.0/me" || u.path().starts_with("/v1.0/me/"))
        }
    };
    if !ok || value.len() > 16_384 {
        return Err(Error::Invalid);
    }
    Ok(u)
}
fn google_calendar_limit(text: &str) -> bool {
    let Ok(body) = serde_json::from_str::<Value>(text) else {
        return false;
    };
    let Some(errors) = body.pointer("/error/errors").and_then(Value::as_array) else {
        return false;
    };
    !errors.is_empty()
        && errors.iter().all(|entry| {
            entry["domain"] == "usageLimits"
                && matches!(
                    entry["reason"].as_str(),
                    Some("rateLimitExceeded" | "userRateLimitExceeded" | "quotaExceeded")
                )
        })
}

/// Google reports some Calendar throttles as 403. Normalize only those
/// documented reasons before the cancellation and provider cooldown checks.
/// No Calendar error message or account detail survives this boundary.
pub(super) fn failed_response(
    api: Option<&Url>,
    status: u16,
    text: &str,
    retry_after: Option<u64>,
) -> Response {
    if status == 403
        && api.is_some_and(|u| {
            u.host_str() == Some("www.googleapis.com") && u.path().starts_with("/calendar/v3/")
        })
        && google_calendar_limit(text)
    {
        return Response {
            status: 429,
            body: Value::Null,
            retry_after,
        };
    }
    Response {
        status,
        body: error_fields(text),
        retry_after,
    }
}

fn response(mut r: ureq::http::Response<ureq::Body>, api: Option<&Url>) -> Result<Response, Error> {
    let status = r.status().as_u16();
    let retry_after = r
        .headers()
        .get("retry-after")
        .and_then(|v| v.to_str().ok())
        .and_then(retry_seconds);
    if !(200..=299).contains(&status) {
        // Keep only the OAuth error fields, so a refusal can be named.
        let text = r
            .body_mut()
            .with_config()
            .limit(MAX_BODY)
            .read_to_string()
            .map(Zeroizing::new)
            .ok();
        return Ok(failed_response(
            api,
            status,
            text.as_ref().map_or("", |t| t.as_str()),
            retry_after,
        ));
    }

    let s = Zeroizing::new(
        r.body_mut()
            .with_config()
            .limit(MAX_BODY)
            .read_to_string()
            .map_err(|_| Error::Limit)?,
    );
    let body = if s.is_empty() {
        Value::Null
    } else {
        serde_json::from_str(&s).map_err(|_| Error::Invalid)?
    };
    Ok(Response {
        status,
        body,
        retry_after,
    })
}
pub fn retry_seconds(value: &str) -> Option<u64> {
    if let Ok(n) = value.parse::<u64>() {
        return Some(n.clamp(1, 31_536_000));
    }
    let date = chrono::DateTime::parse_from_rfc2822(value)
        .ok()?
        .timestamp();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_secs();
    Some(
        u64::try_from(date)
            .ok()?
            .saturating_sub(now)
            .clamp(1, 31_536_000),
    )
}
pub fn valid_zone(zone: &str) -> bool {
    !zone.is_empty()
        && zone.len() <= 128
        && zone.bytes().all(|b| {
            b.is_ascii_alphanumeric() || matches!(b, b' ' | b'/' | b'_' | b'-' | b'+' | b':')
        })
        && !zone.starts_with("tzone:")
}
fn get_with_zone(p: Provider, url: &str, bearer: &str, zone: &str) -> Result<Response, Error> {
    let api = allowed_api(p, url)?;
    if !valid_zone(zone) {
        return Err(Error::Invalid);
    }
    let agent = agent();
    let mut request = agent
        .get(url)
        .header("Authorization", format!("Bearer {bearer}"));
    if p == Provider::Microsoft {
        request = request.header("Prefer", format!("outlook.timezone=\"{zone}\""));
    }
    response(request.call().map_err(|_| Error::Network)?, Some(&api))
}
/// One budget includes refresh, metadata, pagination, reset and original-zone rereads.
pub struct Bounded<'a> {
    inner: &'a dyn Transport,
    cancel: &'a Cancel,
    deadline: Instant,
    calls: std::sync::atomic::AtomicUsize,
    #[cfg(test)]
    clock: Option<std::sync::Arc<dyn Fn() -> Instant + Send + Sync>>,
}
impl<'a> Bounded<'a> {
    pub fn new(inner: &'a dyn Transport, cancel: &'a Cancel) -> Self {
        Self {
            inner,
            cancel,
            deadline: Instant::now() + Duration::from_secs(120),
            calls: std::sync::atomic::AtomicUsize::new(0),
            #[cfg(test)]
            clock: None,
        }
    }
    #[cfg(test)]
    pub(crate) fn with_clock(
        inner: &'a dyn Transport,
        cancel: &'a Cancel,
        clock: std::sync::Arc<dyn Fn() -> Instant + Send + Sync>,
    ) -> Self {
        let mut b = Self::new(inner, cancel);
        b.deadline = clock() + Duration::from_secs(120);
        b.clock = Some(clock);
        b
    }
    fn instant(&self) -> Instant {
        #[cfg(test)]
        if let Some(clock) = &self.clock {
            return clock();
        }
        Instant::now()
    }
    fn begin(&self) -> Result<(), Error> {
        self.cancel.check()?;
        if self.instant() >= self.deadline
            || self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst) >= 100
        {
            return Err(Error::Limit);
        }
        Ok(())
    }
    fn end(&self, r: Result<Response, Error>) -> Result<Response, Error> {
        // Quota observations belong to the provider account even if content retired.
        if r.as_ref().is_ok_and(|r| r.status == 429) {
            return r;
        }
        self.cancel.check()?;
        if self.instant() >= self.deadline {
            return Err(Error::Limit);
        }
        r
    }
}
impl Transport for Bounded<'_> {
    fn get(&self, p: Provider, u: &str, k: &str) -> Result<Response, Error> {
        self.begin()?;
        self.end(self.inner.get(p, u, k))
    }
    fn get_in_timezone(&self, p: Provider, u: &str, k: &str, z: &str) -> Result<Response, Error> {
        self.begin()?;
        self.end(self.inner.get_in_timezone(p, u, k, z))
    }
    fn post(&self, p: Provider, u: &str, v: &[(&str, &str)]) -> Result<Response, Error> {
        self.begin()?;
        self.end(self.inner.post(p, u, v))
    }
}
impl Transport for Network {
    fn get(&self, p: Provider, url: &str, bearer: &str) -> Result<Response, Error> {
        get_with_zone(p, url, bearer, "UTC")
    }
    fn get_in_timezone(
        &self,
        p: Provider,
        url: &str,
        bearer: &str,
        zone: &str,
    ) -> Result<Response, Error> {
        if p != Provider::Microsoft {
            return Err(Error::Invalid);
        }
        get_with_zone(p, url, bearer, zone)
    }
    fn post(&self, p: Provider, url: &str, pairs: &[(&str, &str)]) -> Result<Response, Error> {
        if url != p.token_url()
            && !(p == Provider::Google && url == "https://oauth2.googleapis.com/revoke")
        {
            return Err(Error::Invalid);
        }
        response(
            agent()
                .post(url)
                .send_form(pairs.iter().copied())
                .map_err(|_| Error::Network)?,
            None,
        )
    }
}
pub fn success(r: Response) -> Result<Value, Error> {
    match r.status {
        200..=299 => Ok(r.body),
        401 | 403 => Err(Error::Authentication),
        410 => Err(Error::ExpiredCursor),
        429 => Err(Error::RateLimited(r.retry_after.unwrap_or(60))),
        500..=599 => Err(Error::Network),
        _ => Err(Error::Invalid),
    }
}
/// A token-endpoint reply: OAuth errors (RFC 6749 §5.2, HTTP 400 or 401 with
/// an `error` code) become [`Error::Refused`] with the provider named, never
/// "invalid data".
pub fn token_success(provider: Provider, r: Response) -> Result<Value, Error> {
    if matches!(r.status, 400 | 401) && r.body.get("error").is_some() {
        return Err(Error::Refused(provider, Refusal::from_body(&r.body)));
    }
    success(r)
}
/// The OAuth error fields of a failed reply, sanitized: `error` must be a
/// short lowercase code; `error_description` is printable ASCII, cut to 200
/// characters. Anything else in the body is dropped, and nothing here is
/// logged. Not JSON, or no `error`: `Null`.
pub fn error_fields(text: &str) -> Value {
    let Ok(parsed) = serde_json::from_str::<Value>(text) else {
        return Value::Null;
    };
    let Some(code) = parsed.get("error").and_then(Value::as_str).filter(|c| {
        !c.is_empty() && c.len() <= 64 && c.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
    }) else {
        return Value::Null;
    };
    let mut fields = serde_json::Map::new();
    fields.insert("error".into(), Value::String(code.to_owned()));
    if let Some(description) = parsed.get("error_description").and_then(Value::as_str) {
        let clean: String = description
            .chars()
            .filter(|c| c.is_ascii() && !c.is_ascii_control())
            .take(200)
            .collect();
        fields.insert("error_description".into(), Value::String(clean));
    }
    Value::Object(fields)
}
pub fn random() -> Result<String, Error> {
    let mut b = [0u8; 32];
    getrandom::fill(&mut b).map_err(|_| Error::Invalid)?;
    Ok(base64(&b))
}
fn base64(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for c in bytes.chunks(3) {
        let n = (u32::from(c[0]) << 16)
            | (u32::from(*c.get(1).unwrap_or(&0)) << 8)
            | u32::from(*c.get(2).unwrap_or(&0));
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        if c.len() > 1 {
            out.push(T[(n >> 6) as usize & 63] as char)
        }
        if c.len() > 2 {
            out.push(T[n as usize & 63] as char)
        }
    }
    out
}
pub fn challenge(verifier: &str) -> String {
    base64(&Sha256::digest(verifier.as_bytes()))
}
/// A provider's client registration. Microsoft's is a public client ID only
/// and never carries a secret. Google's "Desktop app" client also needs its
/// client secret at the token endpoint even with PKCE (without it Google
/// answers 400 `invalid_request`, "client_secret is missing."). Google
/// documents that an installed app's secret is embedded in the app and "is
/// obviously not treated as a secret"; TalkQTE still never logs it, never
/// puts it in an error or status, and never sends it anywhere but Google's
/// token endpoint. No `Debug`, so it cannot be formatted by accident.
#[derive(Clone)]
pub struct Registration {
    pub provider: Provider,
    pub client_id: String,
    pub client_secret: Option<Zeroizing<String>>,
}
impl Registration {
    /// The public client ID compiled into this build, if any. Hosted builds
    /// set it from a repository variable; an unset or empty variable leaves
    /// the provider unavailable. See docs/calendar-signin-setup.md.
    /// Google also needs `TALKQTE_GOOGLE_CALENDAR_CLIENT_SECRET` (a
    /// repository secret); a build with the ID but no secret leaves Google
    /// unavailable rather than offering a sign-in Google will refuse.
    pub fn shipped(provider: Provider) -> Option<Self> {
        match provider {
            Provider::Google => Self::from_values(
                provider,
                option_env!("TALKQTE_GOOGLE_CALENDAR_CLIENT_ID"),
                option_env!("TALKQTE_GOOGLE_CALENDAR_CLIENT_SECRET"),
            ),
            Provider::Microsoft => Self::from_values(
                provider,
                option_env!("TALKQTE_MICROSOFT_CALENDAR_CLIENT_ID"),
                None,
            ),
        }
    }
    /// A complete registration: a well-formed client ID and, for Google, a
    /// well-formed client secret. Microsoft never takes a secret.
    pub fn from_values(provider: Provider, id: Option<&str>, secret: Option<&str>) -> Option<Self> {
        let mut registration = Self::from_value(provider, id)?;
        if provider == Provider::Google {
            let secret = secret?;
            if secret.len() < 8
                || secret.len() > 256
                || !secret
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'.'))
            {
                return None;
            }
            registration.client_secret = Some(Zeroizing::new(secret.to_owned()));
        }
        Some(registration)
    }
    /// The client ID part only (a Google registration from this alone has
    /// no secret and is not usable; see [`Self::from_values`]). `None` for a
    /// missing, empty, oversized or malformed value, so the provider stays
    /// unavailable rather than starting a sign-in that cannot succeed.
    pub fn from_value(provider: Provider, value: Option<&str>) -> Option<Self> {
        let s = value?;
        if s.is_empty()
            || s.len() > 256
            || !s
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'.'))
        {
            return None;
        }
        Some(Self {
            provider,
            client_id: s.to_owned(),
            client_secret: None,
        })
    }
}
pub struct BrowserFlow {
    listener: TcpListener,
    pub redirect: String,
    state: Zeroizing<String>,
    verifier: Zeroizing<String>,
    pub registration: Registration,
}
impl BrowserFlow {
    pub fn bind(registration: Registration) -> Result<Self, Error> {
        let listener =
            TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).map_err(|_| Error::Network)?;
        listener.set_nonblocking(true).map_err(|_| Error::Network)?;
        let host = if registration.provider == Provider::Microsoft {
            "localhost"
        } else {
            "127.0.0.1"
        };
        let redirect = format!(
            "http://{host}:{}/calendar/oauth",
            listener.local_addr().map_err(|_| Error::Network)?.port()
        );
        Ok(Self {
            listener,
            redirect,
            state: Zeroizing::new(random()?),
            verifier: Zeroizing::new(random()?),
            registration,
        })
    }
    pub fn authorize_url(&self) -> String {
        let p = self.registration.provider;
        let endpoint = match p {
            Provider::Google => "https://accounts.google.com/o/oauth2/v2/auth",
            Provider::Microsoft => "https://login.microsoftonline.com/common/oauth2/v2.0/authorize",
        };
        let mut url = Url::parse(endpoint).expect("fixed OAuth URL");
        url.query_pairs_mut().extend_pairs([
            ("client_id", self.registration.client_id.as_str()),
            ("response_type", "code"),
            ("redirect_uri", self.redirect.as_str()),
            ("scope", p.scopes()),
            ("state", self.state.as_str()),
            ("code_challenge", challenge(&self.verifier).as_str()),
            ("code_challenge_method", "S256"),
            (
                "prompt",
                if p == Provider::Google {
                    "consent select_account"
                } else {
                    "select_account"
                },
            ),
        ]);
        if p == Provider::Google {
            url.query_pairs_mut().append_pair("access_type", "offline");
        }
        url.into()
    }
    pub fn wait(&self, cancel: &Cancel) -> Result<Zeroizing<String>, Error> {
        let deadline = Instant::now() + Duration::from_secs(300);
        while Instant::now() < deadline {
            cancel.check()?;
            match self.listener.accept() {
                Ok((mut stream, addr)) => {
                    if !addr.ip().is_loopback() {
                        continue;
                    }
                    stream
                        .set_read_timeout(Some(Duration::from_millis(500)))
                        .map_err(|_| Error::Network)?;
                    let result = self.read_callback(&mut stream, cancel);
                    let body = if result.is_ok() {
                        "Return to TalkQTE. You can close this tab."
                    } else {
                        "This sign-in response was not accepted. Return to TalkQTE."
                    };
                    let _=write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: text/plain; charset=utf-8\r\nCache-Control: no-store\r\nContent-Security-Policy: default-src 'none'\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{}",body.len(),body);
                    match result {
                        Ok(c) => {
                            cancel.check()?;
                            return Ok(c);
                        }
                        Err(Error::Denied) => return Err(Error::Denied),
                        Err(_) => {}
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(25))
                }
                Err(_) => return Err(Error::Network),
            }
        }
        Err(Error::Cancelled)
    }
    fn read_callback(
        &self,
        stream: &mut TcpStream,
        cancel: &Cancel,
    ) -> Result<Zeroizing<String>, Error> {
        let mut b = Zeroizing::new(Vec::new());
        let mut chunk = [0u8; 1024];
        let deadline = Instant::now() + Duration::from_secs(3);
        while b.len() < 8192 {
            cancel.check()?;
            if Instant::now() >= deadline {
                return Err(Error::Invalid);
            }
            let n = stream.read(&mut chunk).map_err(|_| Error::Invalid)?;
            if n == 0 {
                break;
            }
            b.extend_from_slice(&chunk[..n]);
            if b.windows(4).any(|w| w == b"\r\n\r\n") {
                break;
            }
        }
        let s = std::str::from_utf8(&b).map_err(|_| Error::Invalid)?;
        self.parse_callback(s)
    }
    pub(crate) fn parse_callback(&self, request: &str) -> Result<Zeroizing<String>, Error> {
        if request.len() > 8192 || request.contains('#') {
            return Err(Error::Invalid);
        }
        let mut lines = request.split("\r\n");
        let first = lines.next().ok_or(Error::Invalid)?;
        let mut words = first.split(' ');
        if words.next() != Some("GET") {
            return Err(Error::Invalid);
        }
        let target = words.next().ok_or(Error::Invalid)?;
        if !target.starts_with("/calendar/oauth?")
            || words.next() != Some("HTTP/1.1")
            || words.next().is_some()
        {
            return Err(Error::Invalid);
        }
        let expected = Url::parse(&self.redirect).map_err(|_| Error::Invalid)?;
        let authority = format!(
            "{}:{}",
            expected.host_str().ok_or(Error::Invalid)?,
            expected.port().ok_or(Error::Invalid)?
        );
        let hosts = lines
            .filter_map(|s| s.split_once(':'))
            .filter(|(k, _)| k.eq_ignore_ascii_case("host"))
            .map(|(_, v)| v.trim())
            .collect::<Vec<_>>();
        if hosts != [authority.as_str()] {
            return Err(Error::Invalid);
        }
        let u = Url::parse(&format!(
            "{}{}",
            &self.redirect[..self.redirect.len() - "/calendar/oauth".len()],
            target
        ))
        .map_err(|_| Error::Invalid)?;
        let pairs = u.query_pairs().collect::<Vec<_>>();
        let mut keys = std::collections::HashSet::new();
        if !pairs.iter().all(|(k, _)| keys.insert(k.as_ref())) {
            return Err(Error::Invalid);
        }
        let one = |key: &str| {
            let values = pairs
                .iter()
                .filter(|(k, _)| k == key)
                .map(|(_, v)| v.as_ref())
                .collect::<Vec<_>>();
            if values.len() == 1 {
                Some(values[0])
            } else {
                None
            }
        };
        if one("state") != Some(self.state.as_str()) {
            return Err(Error::Invalid);
        }
        if one("error").is_some() {
            return Err(Error::Denied);
        }
        let code = one("code").ok_or(Error::Invalid)?;
        if code.is_empty() || code.len() > 4096 || code.chars().any(char::is_control) {
            return Err(Error::Invalid);
        }
        Ok(Zeroizing::new(code.to_owned()))
    }
    pub fn exchange(&self, t: &dyn Transport, code: &str) -> Result<Value, Error> {
        let mut form: Vec<(&str, &str)> = vec![
            ("client_id", &self.registration.client_id),
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", &self.redirect),
            ("code_verifier", &self.verifier),
        ];
        if let Some(secret) = &self.registration.client_secret {
            form.push(("client_secret", secret.as_str()));
        }
        token_success(
            self.registration.provider,
            t.post(
                self.registration.provider,
                self.registration.provider.token_url(),
                &form,
            )?,
        )
    }
}
