//! Browser PKCE and fixed-origin HTTPS. Nothing in this module logs response text.
use super::{Cancel, Error, Provider, MAX_BODY};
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
}
/// Test seam receives fictional secrets only. Production endpoints are fixed in Rust.
pub trait Transport: Send + Sync {
    fn get(&self, provider: Provider, url: &str, bearer: &str) -> Result<Response, Error>;
    fn post(
        &self,
        provider: Provider,
        url: &str,
        pairs: &[(&str, &str)],
    ) -> Result<Response, Error>;
}
pub struct Network;
fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .https_only(true)
        .max_redirects(0)
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(30)))
        .build()
        .into()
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
fn response(mut r: ureq::http::Response<ureq::Body>) -> Result<Response, Error> {
    let status = r.status().as_u16();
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
    Ok(Response { status, body })
}
impl Transport for Network {
    fn get(&self, p: Provider, url: &str, bearer: &str) -> Result<Response, Error> {
        allowed_api(p, url)?;
        let mut request = agent()
            .get(url)
            .header("Authorization", format!("Bearer {bearer}"));
        if p == Provider::Microsoft {
            request = request.header("Prefer", "outlook.timezone=\"UTC\"");
        }
        response(request.call().map_err(|_| Error::Network)?)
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
                .send_form(pairs)
                .map_err(|_| Error::Network)?,
        )
    }
}
pub fn success(r: Response) -> Result<Value, Error> {
    match r.status {
        200..=299 => Ok(r.body),
        401 | 403 => Err(Error::Authentication),
        410 => Err(Error::ExpiredCursor),
        429 | 500..=599 => Err(Error::Network),
        _ => Err(Error::Invalid),
    }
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
/// Public client ID only. Client secrets are deliberately not accepted.
#[derive(Clone)]
pub struct Registration {
    pub provider: Provider,
    pub client_id: String,
}
impl Registration {
    pub fn shipped(provider: Provider) -> Option<Self> {
        let s = match provider {
            Provider::Google => option_env!("TALKQTE_GOOGLE_CALENDAR_CLIENT_ID"),
            Provider::Microsoft => option_env!("TALKQTE_MICROSOFT_CALENDAR_CLIENT_ID"),
        }?;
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
        success(t.post(
            self.registration.provider,
            self.registration.provider.token_url(),
            &[
                ("client_id", &self.registration.client_id),
                ("grant_type", "authorization_code"),
                ("code", code),
                ("redirect_uri", &self.redirect),
                ("code_verifier", &self.verifier),
            ],
        )?)
    }
}
