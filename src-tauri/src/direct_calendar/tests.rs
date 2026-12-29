use super::host::{Disk, Host, Persistence};
use super::oauth::{BrowserFlow, Registration, Response, Transport};
use super::*;
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, VecDeque},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
};
use zeroize::Zeroizing;

#[derive(Default)]
struct Script {
    used_fresh: Mutex<Vec<bool>>,
    responses: Mutex<VecDeque<(u16, Value)>>,
    urls: Mutex<Vec<String>>,
    /// Runs as an event list request is answered, while its sync is under way.
    during_events: Mutex<Option<Box<dyn Fn() + Send>>>,
    forms: Mutex<Vec<Vec<(String, String)>>>,
    posts: Mutex<Vec<String>>,
}
impl Script {
    fn with(values: Vec<Value>) -> Arc<Self> {
        Arc::new(Self {
            responses: Mutex::new(values.into_iter().map(|v| (200, v)).collect()),
            ..Self::default()
        })
    }
}
impl Transport for Arc<Script> {
    fn get(&self, p: Provider, url: &str, key: &str) -> Result<Response, Error> {
        let api = oauth::allowed_api(p, url)?;
        self.used_fresh.lock().unwrap().push(key == "fresh");
        self.urls.lock().unwrap().push(url.into());
        if url.contains("/events?") {
            if let Some(during) = self.during_events.lock().unwrap().take() {
                during();
            }
        }
        let (status, body) = self
            .responses
            .lock()
            .unwrap()
            .pop_front()
            .ok_or(Error::Network)?;
        if status == 403 {
            return Ok(oauth::failed_response(
                Some(&api),
                status,
                &body.to_string(),
                None,
            ));
        }
        Ok(Response {
            status,
            body,
            retry_after: None,
        })
    }
    fn get_in_timezone(
        &self,
        p: Provider,
        url: &str,
        key: &str,
        zone: &str,
    ) -> Result<Response, Error> {
        assert!(oauth::valid_zone(zone));
        assert!(url.contains("/events/"));
        self.get(p, url, key)
    }
    fn post(&self, _p: Provider, url: &str, pairs: &[(&str, &str)]) -> Result<Response, Error> {
        self.posts.lock().unwrap().push(url.into());
        self.forms.lock().unwrap().push(
            pairs
                .iter()
                .map(|(k, v)| ((*k).into(), (*v).into()))
                .collect(),
        );
        if url.ends_with("/revoke") {
            return Ok(Response {
                status: 200,
                body: Value::Null,
                retry_after: None,
            });
        }
        let (status, body) = self
            .responses
            .lock()
            .unwrap()
            .pop_front()
            .ok_or(Error::Network)?;
        Ok(Response {
            status,
            body,
            retry_after: None,
        })
    }
}
#[derive(Default)]
struct Memory {
    values: Mutex<BTreeMap<String, String>>,
    fail: AtomicBool,
}
impl tokens::Store for Arc<Memory> {
    fn get(&self, id: &str) -> Result<Option<Zeroizing<String>>, Error> {
        Ok(self
            .values
            .lock()
            .unwrap()
            .get(id)
            .cloned()
            .map(Zeroizing::new))
    }
    fn set(&self, id: &str, value: &str) -> Result<(), Error> {
        if self.fail.load(Ordering::SeqCst) {
            return Err(Error::CredentialStore);
        }
        self.values.lock().unwrap().insert(id.into(), value.into());
        Ok(())
    }
    fn delete(&self, id: &str) -> Result<(), Error> {
        if self.fail.load(Ordering::SeqCst) {
            return Err(Error::CredentialStore);
        }
        self.values.lock().unwrap().remove(id);
        Ok(())
    }
}
#[derive(Default)]
struct DiskMemory {
    data: Mutex<Disk>,
    fail: AtomicBool,
}
impl Persistence for Arc<DiskMemory> {
    fn load(&self) -> Result<Disk, Error> {
        Ok(self.data.lock().unwrap().clone())
    }
    fn save(&self, d: &Disk) -> Result<(), Error> {
        if self.fail.load(Ordering::SeqCst) {
            return Err(Error::Storage);
        }
        *self.data.lock().unwrap() = d.clone();
        Ok(())
    }
}
/// Fictional values only. Google's Desktop client carries a secret;
/// Microsoft's public client never does.
const FICTIONAL_GOOGLE_SECRET: &str = "GOCSPX-fictional-secret-0000";
fn registration(p: Provider) -> Registration {
    Registration::from_values(
        p,
        Some("fictional-public-client"),
        (p == Provider::Google).then_some(FICTIONAL_GOOGLE_SECRET),
    )
    .unwrap()
}
fn scripted(responses: Vec<(u16, Value)>) -> Arc<Script> {
    Arc::new(Script {
        responses: Mutex::new(responses.into_iter().collect()),
        ..Script::default()
    })
}
fn tokens(now: u64) -> tokens::Tokens {
    tokens::Tokens::parse(json!({"token_type":"Bearer","access_token":"fictional-access","refresh_token":"fictional-refresh","expires_in":3600}),None,now).unwrap()
}
fn calendar() -> Calendar {
    Calendar {
        id: "fictional-calendar".into(),
        name: "Fictional planning".into(),
        selected: false,
    }
}
fn fixture(script: Arc<Script>) -> (Arc<Host>, Arc<Memory>, Arc<DiskMemory>) {
    let store = Arc::new(Memory::default());
    let disk = Arc::new(DiskMemory::default());
    let host = Host::new(
        Box::new(store.clone()),
        Box::new(disk.clone()),
        Box::new(script),
        vec![
            registration(Provider::Google),
            registration(Provider::Microsoft),
        ],
    )
    .unwrap();
    (host, store, disk)
}
fn connected(host: &Host, p: Provider, subject: &str) -> String {
    let op = host.begin_connect(p).unwrap();
    host.finish_connect(
        &op,
        subject,
        "Fictional account".into(),
        vec![calendar()],
        tokens(0),
    )
    .unwrap();
    host.cancel_connect().unwrap();
    host.status().unwrap().accounts.last().unwrap().id.clone()
}
fn google_event(id: &str, title: &str) -> Value {
    json!({"id":id,"summary":title,"start":{"dateTime":"2026-11-29T10:00:00Z"},"end":{"dateTime":"2026-11-29T11:00:00Z"},"description":"never projected","attendees":[{"email":"fictional@example.invalid"}]})
}
fn google_calendars() -> Value {
    json!({"items":[{"id":"fictional-calendar","summary":"Fictional planning","accessRole":"reader"}]})
}
fn window() -> sync::Window {
    sync::Window {
        start: "2026-11-29T00:00:00+00:00".into(),
        end: "2026-12-30T00:00:00+00:00".into(),
    }
}
#[test]
fn pkce_matches_rfc_and_authorization_has_only_public_native_fields() {
    assert_eq!(
        oauth::challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
        "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
    );
    for p in [Provider::Google, Provider::Microsoft] {
        let flow = BrowserFlow::bind(registration(p)).unwrap();
        let url = tauri::Url::parse(&flow.authorize_url()).unwrap();
        let q = url.query_pairs().collect::<BTreeMap<_, _>>();
        assert_eq!(q["code_challenge_method"], "S256");
        assert_eq!(q["response_type"], "code");
        assert!(!q.contains_key("client_secret"));
        assert!(q["scope"].contains(if p == Provider::Google {
            "calendar.events.readonly"
        } else {
            "Calendars.Read"
        }));
        assert!(!q["scope"].contains("ReadWrite"));
    }
}
#[test]
fn callback_rejects_wrong_state_host_path_duplicate_and_denial_is_bound() {
    let flow = BrowserFlow::bind(registration(Provider::Google)).unwrap();
    let u = tauri::Url::parse(&flow.authorize_url()).unwrap();
    let state = u
        .query_pairs()
        .find(|(k, _)| k == "state")
        .unwrap()
        .1
        .into_owned();
    let redirect = tauri::Url::parse(&flow.redirect).unwrap();
    let host = format!("127.0.0.1:{}", redirect.port().unwrap());
    let request =
        |query: &str| format!("GET /calendar/oauth?{query} HTTP/1.1\r\nHost: {host}\r\n\r\n");
    assert_eq!(
        &*flow
            .parse_callback(&request(&format!("state={state}&code=fictional-code")))
            .unwrap(),
        "fictional-code"
    );
    for q in [
        "state=wrong&code=x".to_string(),
        format!("state={state}&state={state}&code=x"),
        format!("state={state}&code=x&code=y"),
    ] {
        assert_eq!(
            flow.parse_callback(&request(&q)).unwrap_err(),
            Error::Invalid
        )
    }
    assert_eq!(
        flow.parse_callback(&request(&format!("state={state}&error=access_denied")))
            .unwrap_err(),
        Error::Denied
    );
    assert_eq!(
        flow.parse_callback(&request("state=wrong&error=access_denied"))
            .unwrap_err(),
        Error::Invalid
    );
    assert_eq!(
        flow.parse_callback(
            &request(&format!("state={state}&code=x"))
                .replace(&format!("Host: {host}"), "Host: attacker.invalid")
        )
        .unwrap_err(),
        Error::Invalid
    );
}
#[test]
fn api_allowlist_rejects_arbitrary_next_links_before_bearer_send() {
    for url in [
        "http://graph.microsoft.com/v1.0/me/calendars",
        "https://graph.microsoft.com.attacker.invalid/v1.0/me/calendars",
        "https://user@graph.microsoft.com/v1.0/me/calendars",
        "https://graph.microsoft.com:444/v1.0/me/calendars",
        "https://graph.microsoft.com/v1.0/me/calendars#secret",
        "https://attacker.invalid/",
    ] {
        assert!(oauth::allowed_api(Provider::Microsoft, url).is_err());
    }
    let script = Script::with(vec![
        json!({"value":[],"@odata.nextLink":"https://attacker.invalid/steal"}),
    ]);
    assert_eq!(
        sync::calendars(
            &script,
            Provider::Microsoft,
            "fictional-token",
            &Cancel::default()
        )
        .unwrap_err(),
        Error::Invalid
    );
    assert_eq!(script.urls.lock().unwrap().len(), 1);
}
#[test]
fn trusted_profile_response_not_decoded_token_claims_binds_identity() {
    let s = Script::with(vec![
        json!({"sub":"fictional-subject","email":"fictional@example.invalid","email_verified":false}),
        json!({"id":"fictional-ms-id","displayName":"Fictional person"}),
    ]);
    assert_eq!(
        sync::identity(&s, Provider::Google, "key", &Cancel::default()).unwrap(),
        ("fictional-subject".into(), "Google account".into())
    );
    assert_eq!(
        sync::identity(&s, Provider::Microsoft, "key", &Cancel::default())
            .unwrap()
            .0,
        "fictional-ms-id"
    );
}
#[test]
fn google_incremental_cancellation_and_update_keep_scoped_identity_and_cursor() {
    let s = Script::with(vec![
        json!({"items":[google_event("one","Earlier")],"nextSyncToken":"first"}),
        json!({"items":[{"id":"one","status":"cancelled"},google_event("two","Changed")],"nextSyncToken":"second"}),
    ]);
    let c = Cancel::default();
    let prior = sync::events(
        &s,
        Provider::Google,
        ("account-a", "cal/a"),
        "key",
        &window(),
        None,
        &c,
    )
    .unwrap();
    let next = sync::events(
        &s,
        Provider::Google,
        ("account-a", "cal/a"),
        "key",
        &window(),
        Some(&prior),
        &c,
    )
    .unwrap();
    assert_eq!(next.events.len(), 1);
    assert!(next.events.contains_key("two"));
    assert_eq!(next.cursor.as_deref(), Some("second"));
    let urls = s.urls.lock().unwrap();
    assert!(urls[0].contains("cal%2Fa"));
    let url = tauri::Url::parse(&urls[1]).unwrap();
    let q = url.query_pairs().collect::<BTreeMap<_, _>>();
    assert_eq!(q["syncToken"], "first");
    assert!(!q.contains_key("timeMin"));
    assert!(!q.contains_key("timeMax"));
    let output = serde_json::to_string(next.events.get("two").unwrap()).unwrap();
    assert!(!output.contains("never projected"));
    assert!(!output.contains("attendees"));
}
#[test]
fn microsoft_full_selected_window_reconciles_missing_and_cancelled_without_fake_delta() {
    let row = |id: &str| json!({"id":id,"subject":"Fictional review","start":{"dateTime":"2026-11-29T10:00:00.0000000","timeZone":"UTC"},"end":{"dateTime":"2026-11-29T11:00:00.0000000","timeZone":"UTC"}});
    let s = Script::with(vec![
        json!({"value":[row("one"),row("two")]}),
        json!({"value":[{"id":"two","isCancelled":true},row("three")]}),
    ]);
    let prior = sync::events(
        &s,
        Provider::Microsoft,
        ("a", "secondary"),
        "key",
        &window(),
        None,
        &Cancel::default(),
    )
    .unwrap();
    let next = sync::events(
        &s,
        Provider::Microsoft,
        ("a", "secondary"),
        "key",
        &window(),
        Some(&prior),
        &Cancel::default(),
    )
    .unwrap();
    assert_eq!(next.events.keys().cloned().collect::<Vec<_>>(), ["three"]);
    assert!(next.cursor.is_none());
    assert!(s
        .urls
        .lock()
        .unwrap()
        .iter()
        .all(|u| u.contains("secondary/calendarView") && !u.contains("delta")));
}
#[test]
fn pagination_cycles_and_partial_failure_never_return_committable_copy() {
    let s = Script::with(vec![
        json!({"items":[google_event("one","Fictional")],"nextPageToken":"same"}),
        json!({"items":[],"nextPageToken":"same"}),
    ]);
    assert_eq!(
        sync::events(
            &s,
            Provider::Google,
            ("a", "c"),
            "key",
            &window(),
            None,
            &Cancel::default()
        )
        .err(),
        Some(Error::Invalid)
    );
    let s = Script::with(vec![
        json!({"items":[google_event("one","Fictional")],"nextPageToken":"next"}),
    ]);
    assert_eq!(
        sync::events(
            &s,
            Provider::Google,
            ("a", "c"),
            "key",
            &window(),
            None,
            &Cancel::default()
        )
        .err(),
        Some(Error::Network)
    );
}
#[test]
fn all_day_exclusive_dates_are_kept_and_unknown_time_zone_refuses() {
    let s = Script::with(vec![
        json!({"items":[{"id":"day","start":{"date":"2026-11-29"},"end":{"date":"2026-11-30"}}],"nextSyncToken":"ok"}),
    ]);
    let copy = sync::events(
        &s,
        Provider::Google,
        ("a", "c"),
        "key",
        &window(),
        None,
        &Cancel::default(),
    )
    .unwrap();
    assert_eq!(
        copy.events["day"].end,
        EventTime::Date {
            date: "2026-11-30".into()
        }
    );
    let s = Script::with(vec![
        json!({"value":[{"id":"tz","start":{"dateTime":"2026-11-29T10:00:00","timeZone":"Mystery"},"end":{"dateTime":"2026-11-29T11:00:00","timeZone":"Mystery"}}]}),
    ]);
    assert_eq!(
        sync::events(
            &s,
            Provider::Microsoft,
            ("a", "c"),
            "key",
            &window(),
            None,
            &Cancel::default()
        )
        .err(),
        Some(Error::Invalid)
    );
}
#[test]
fn calendar_and_event_caps_refuse_without_partial_success() {
    let calendars = (0..101)
        .map(|i| json!({"id":format!("c{i}"),"summary":"Fictional"}))
        .collect::<Vec<_>>();
    let s = Script::with(vec![json!({"items":calendars})]);
    assert_eq!(
        sync::calendars(&s, Provider::Google, "key", &Cancel::default()).unwrap_err(),
        Error::Limit
    );
    let s = Script::with(vec![
        json!({"items":vec![google_event("one","Fictional");5001],"nextSyncToken":"never"}),
    ]);
    assert_eq!(
        sync::events(
            &s,
            Provider::Google,
            ("a", "c"),
            "key",
            &window(),
            None,
            &Cancel::default()
        )
        .err(),
        Some(Error::Limit)
    );
}
#[test]
fn tokens_require_bearer_expiry_refresh_and_rotation_reuses_old_only_when_omitted() {
    assert!(tokens::Tokens::parse(json!({"access_token":"x"}), None, 0).is_err());
    let s = Script::with(vec![
        json!({"token_type":"Bearer","access_token":"fresh","refresh_token":"rotated","expires_in":60}),
    ]);
    let t = tokens::refresh(&s, &registration(Provider::Microsoft), "old", 0).unwrap();
    assert_eq!(&*t.refresh, "rotated");
    let forms = s.forms.lock().unwrap();
    assert!(forms[0].iter().all(|(k, _)| k != "client_secret"));
}
#[test]
fn multiple_accounts_and_explicit_selection_never_read_an_unselected_event() {
    let s = Script::with(vec![google_calendars()]);
    let (h, _, _) = fixture(s.clone());
    let one = connected(&h, Provider::Google, "one");
    let two = connected(&h, Provider::Google, "two");
    let ms = connected(&h, Provider::Microsoft, "one");
    assert_ne!(one, two);
    assert_ne!(one, ms);
    assert!(h
        .status()
        .unwrap()
        .accounts
        .iter()
        .all(|a| !a.calendars[0].selected));
    h.sync(&one, 0).unwrap();
    assert_eq!(s.urls.lock().unwrap().len(), 1);
    assert!(h.status().unwrap().events.is_empty());
}
#[test]
fn reconnect_matches_verified_identity_and_retains_only_still_available_selection() {
    let (h, _, _) = fixture(Script::with(vec![]));
    let id = connected(&h, Provider::Google, "one");
    h.select(&id, &["fictional-calendar".into()]).unwrap();
    let op = h.begin_connect(Provider::Google).unwrap();
    h.finish_connect(&op, "one", "New label".into(), vec![calendar()], tokens(0))
        .unwrap();
    let st = h.status().unwrap();
    assert_eq!(st.accounts.len(), 1);
    assert_eq!(st.accounts[0].id, id);
    assert!(st.accounts[0].calendars[0].selected);
}
#[test]
fn cancel_connect_retirement_prevents_token_or_account_publication() {
    let (h, store, _) = fixture(Script::with(vec![]));
    let op = h.begin_connect(Provider::Google).unwrap();
    h.cancel_connect().unwrap();
    assert_eq!(
        h.finish_connect(&op, "late", "Fictional".into(), vec![calendar()], tokens(0)),
        Err(Error::Cancelled)
    );
    assert!(store.values.lock().unwrap().is_empty());
    assert!(h.status().unwrap().accounts.is_empty());
}
#[test]
fn disconnected_refresh_tokens_never_reach_status_or_disk_and_failed_delete_is_fail_closed() {
    let (h, store, disk) = fixture(Script::with(vec![]));
    let id = connected(&h, Provider::Google, "one");
    let st = serde_json::to_string(&h.status().unwrap()).unwrap();
    let saved = serde_json::to_string(&*disk.data.lock().unwrap()).unwrap();
    for value in [st, saved] {
        assert!(!value.contains("fictional-refresh"));
        assert!(!value.contains("fictional-access"));
    }
    store.fail.store(true, Ordering::SeqCst);
    assert_eq!(h.disconnect(&id), Err(Error::CredentialStore));
    let st = h.status().unwrap();
    assert!(st.events.is_empty());
    assert_eq!(
        serde_json::to_value(st.accounts[0].state).unwrap(),
        "disconnectFailed"
    );
    assert_eq!(h.sync(&id, 0), Err(Error::Missing));
    store.fail.store(false, Ordering::SeqCst);
    h.disconnect(&id).unwrap();
    assert!(h.status().unwrap().accounts.is_empty());
    assert!(store.values.lock().unwrap().is_empty());
}
#[test]
fn selection_rejects_unknown_duplicate_and_capacity_without_widening() {
    let (h, _, _) = fixture(Script::with(vec![]));
    let id = connected(&h, Provider::Google, "one");
    for ids in [
        vec!["unknown".into()],
        vec!["fictional-calendar".into(); 2],
        vec!["x".into(); 11],
    ] {
        assert!(h.select(&id, &ids).is_err())
    }
    assert!(!h.status().unwrap().accounts[0].calendars[0].selected);
}
#[test]
fn missing_registration_does_not_start_browser_or_credential_read() {
    let h = Host::new(
        Box::new(Arc::new(Memory::default())),
        Box::new(Arc::new(DiskMemory::default())),
        Box::new(Script::with(vec![])),
        vec![],
    )
    .unwrap();
    assert!(matches!(
        h.begin_connect(Provider::Google),
        Err(Error::Setup)
    ));
    assert!(!h.status().unwrap().connecting);
}
#[test]
fn public_client_ids_are_validated_before_a_provider_counts_as_configured() {
    // Fictional values shaped like a Google Desktop client ID and an Entra
    // application (client) ID. Neither is a real registration.
    let google = "000000000000-fictionalclientid.apps.googleusercontent.com";
    let microsoft = "00000000-0000-4000-8000-000000000000";
    let g = Registration::from_value(Provider::Google, Some(google)).unwrap();
    assert_eq!(g.provider, Provider::Google);
    assert_eq!(g.client_id, google);
    let m = Registration::from_value(Provider::Microsoft, Some(microsoft)).unwrap();
    assert_eq!(m.provider, Provider::Microsoft);
    assert_eq!(m.client_id, microsoft);
    let long = "a".repeat(257);
    for value in [
        None,
        Some(""),
        Some(long.as_str()),
        Some("fictional client"),
        Some("fictional-client\ncargo:rustc-env=PRIVATE=value"),
        Some("fictional-client&client_secret=value"),
        Some("fictional/client"),
    ] {
        for p in [Provider::Google, Provider::Microsoft] {
            assert!(Registration::from_value(p, value).is_none());
        }
    }
    assert!(Registration::from_value(Provider::Google, Some(&"a".repeat(256))).is_some());
}
#[test]
fn compiled_registration_matches_the_build_environment_either_way() {
    // Hosted CI may build with or without the repository variables; both
    // must hold. An unset or empty variable leaves the provider unavailable.
    for (p, value, secret) in [
        (
            Provider::Google,
            option_env!("TALKQTE_GOOGLE_CALENDAR_CLIENT_ID"),
            option_env!("TALKQTE_GOOGLE_CALENDAR_CLIENT_SECRET"),
        ),
        (
            Provider::Microsoft,
            option_env!("TALKQTE_MICROSOFT_CALENDAR_CLIENT_ID"),
            None,
        ),
    ] {
        let shipped = Registration::shipped(p);
        assert_eq!(
            shipped.as_ref().map(|r| r.client_id.as_str()),
            Registration::from_values(p, value, secret)
                .as_ref()
                .map(|r| r.client_id.as_str())
        );
        // Google is offered only with its client secret too.
        if p == Provider::Google && secret.is_none_or(str::is_empty) {
            assert!(shipped.is_none());
        }
        if value.is_none_or(str::is_empty) {
            assert!(shipped.is_none());
        }
        assert!(shipped.is_none_or(|r| r.provider == p));
    }
}
#[test]
fn status_reports_each_provider_configured_only_with_its_own_registration() {
    let configured = |registrations: Vec<Registration>| {
        let h = Host::new(
            Box::new(Arc::new(Memory::default())),
            Box::new(Arc::new(DiskMemory::default())),
            Box::new(Script::with(vec![])),
            registrations,
        )
        .unwrap();
        let status = h.status().unwrap();
        let flags: Vec<(Provider, bool)> = status
            .providers
            .iter()
            .map(|e| (e.provider, e.configured))
            .collect();
        (h, flags)
    };
    let (_, none) = configured(vec![]);
    assert_eq!(
        none,
        vec![(Provider::Google, false), (Provider::Microsoft, false)]
    );
    let (h, google_only) = configured(vec![registration(Provider::Google)]);
    assert_eq!(
        google_only,
        vec![(Provider::Google, true), (Provider::Microsoft, false)]
    );
    // The unconfigured provider refuses before any browser or listener.
    assert!(matches!(
        h.begin_connect(Provider::Microsoft),
        Err(Error::Setup)
    ));
    assert!(!h.status().unwrap().connecting);
    let (_, both) = configured(vec![
        registration(Provider::Google),
        registration(Provider::Microsoft),
    ]);
    assert_eq!(
        both,
        vec![(Provider::Google, true), (Provider::Microsoft, true)]
    );
    let value = serde_json::to_value(
        configured(vec![registration(Provider::Microsoft)])
            .0
            .status()
            .unwrap(),
    )
    .unwrap();
    // Status says whether a provider is configured, never the client ID.
    assert!(!value.to_string().contains("fictional-public-client"));
}

struct Held {
    entered: Mutex<Option<std::sync::mpsc::Sender<()>>>,
    release: Mutex<std::sync::mpsc::Receiver<()>>,
    refresh: bool,
    quota: bool,
    calls: std::sync::atomic::AtomicUsize,
}
impl Transport for Arc<Held> {
    fn get(&self, _p: Provider, _url: &str, key: &str) -> Result<Response, Error> {
        // Hold the refresh POST, whether proactive or after a rejected GET.
        if self.refresh && !self.quota && key == "fictional-access" {
            return Ok(Response {
                status: 401,
                body: Value::Null,
                retry_after: None,
            });
        }
        self.calls.fetch_add(1, Ordering::SeqCst);
        if let Some(tx) = self.entered.lock().unwrap().take() {
            tx.send(()).unwrap();
            self.release.lock().unwrap().recv().unwrap();
        }
        Ok(Response {
            status: if self.quota { 429 } else { 200 },
            body: google_calendars(),
            retry_after: if self.quota { Some(120) } else { None },
        })
    }
    fn post(&self, _p: Provider, url: &str, _pairs: &[(&str, &str)]) -> Result<Response, Error> {
        if url.ends_with("/revoke") {
            return Ok(Response {
                status: 200,
                body: Value::Null,
                retry_after: None,
            });
        }
        assert!(self.refresh);
        if let Some(tx) = self.entered.lock().unwrap().take() {
            tx.send(()).unwrap();
            self.release.lock().unwrap().recv().unwrap();
        }
        Ok(Response {
            status: if self.quota { 429 } else { 200 },
            retry_after: if self.quota { Some(120) } else { None },
            body: json!({"token_type":"Bearer","access_token":"late-access","refresh_token":"late-refresh","expires_in":3600}),
        })
    }
}
fn held_fixture(
    refresh: bool,
) -> (
    Arc<Host>,
    Arc<Memory>,
    std::sync::mpsc::Receiver<()>,
    std::sync::mpsc::Sender<()>,
) {
    let (tx, rx) = std::sync::mpsc::channel();
    let (release, wait) = std::sync::mpsc::channel();
    let held = Arc::new(Held {
        entered: Mutex::new(Some(tx)),
        release: Mutex::new(wait),
        refresh,
        quota: false,
        calls: Default::default(),
    });
    let store = Arc::new(Memory::default());
    let h = Host::new(
        Box::new(store.clone()),
        Box::new(Arc::new(DiskMemory::default())),
        Box::new(held),
        vec![registration(Provider::Google)],
    )
    .unwrap();
    (h, store, rx, release)
}
#[test]
fn held_sync_then_deselect_cannot_publish_or_clear_new_intent() {
    let (h, _, entered, release) = held_fixture(false);
    let id = connected(&h, Provider::Google, "one");
    h.select(&id, &["fictional-calendar".into()]).unwrap();
    let worker = h.clone();
    let target = id.clone();
    let task = std::thread::spawn(move || worker.sync(&target, 0));
    entered.recv().unwrap();
    h.select(&id, &[]).unwrap();
    assert_eq!(h.sync(&id, 0), Err(Error::Busy));
    release.send(()).unwrap();
    assert_eq!(task.join().unwrap(), Err(Error::Cancelled));
    let st = h.status().unwrap();
    assert!(!st.accounts[0].calendars[0].selected);
    assert!(st.events.is_empty());
    assert!(st.accounts[0].last_issue.is_none());
}
#[test]
fn held_refresh_then_disconnect_cannot_restore_rotated_tokens() {
    for now in [0, 4_000_000] {
        let (h, store, entered, release) = held_fixture(true);
        let id = connected(&h, Provider::Google, "one");
        let worker = h.clone();
        let target = id.clone();
        let task = std::thread::spawn(move || worker.sync(&target, now));
        entered
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap();
        h.disconnect(&id).unwrap();
        release.send(()).unwrap();
        assert_eq!(task.join().unwrap(), Err(Error::Cancelled));
        assert!(store.values.lock().unwrap().is_empty());
        assert!(h.status().unwrap().accounts.is_empty());
    }
}

#[test]
fn pending_old_signin_cannot_recreate_identity_after_completed_disconnect() {
    let (h, store, _) = fixture(Script::with(vec![]));
    let id = connected(&h, Provider::Google, "one");
    let pending = h.begin_connect(Provider::Google).unwrap();
    h.disconnect(&id).unwrap();
    assert_eq!(
        h.finish_connect(
            &pending,
            "one",
            "Late account".into(),
            vec![calendar()],
            tokens(0)
        ),
        Err(Error::Cancelled)
    );
    assert!(h.status().unwrap().accounts.is_empty());
    assert!(store.values.lock().unwrap().is_empty());
    let fresh = h.begin_connect(Provider::Google).unwrap();
    h.finish_connect(
        &fresh,
        "one",
        "New explicit consent".into(),
        vec![calendar()],
        tokens(0),
    )
    .unwrap();
    assert_eq!(h.status().unwrap().accounts.len(), 1);
}
#[test]
fn confirmed_calendar_removal_retires_old_events_even_when_remaining_fetch_fails() {
    let listing = json!({"items":[{"id":"one","summary":"First"},{"id":"two","summary":"Second"}]});
    let script = Script::with(vec![
        listing.clone(),
        json!({"items":[google_event("event-one","First")],"nextSyncToken":"a"}),
        json!({"items":[google_event("event-two","Second")],"nextSyncToken":"b"}),
        json!({"items":[{"id":"one","summary":"First"}]}),
    ]);
    let (h, _, _) = fixture(script);
    let op = h.begin_connect(Provider::Google).unwrap();
    h.finish_connect(
        &op,
        "one",
        "Fictional".into(),
        vec![
            Calendar {
                id: "one".into(),
                name: "First".into(),
                selected: false,
            },
            Calendar {
                id: "two".into(),
                name: "Second".into(),
                selected: false,
            },
        ],
        tokens(1_796_000_000_000),
    )
    .unwrap();
    h.cancel_connect().unwrap();
    let id = h.status().unwrap().accounts[0].id.clone();
    h.select(&id, &["one".into(), "two".into()]).unwrap();
    // Pin to the fictional event day, with an access token valid for this window.
    let now = chrono::DateTime::parse_from_rfc3339("2026-11-29T00:00:00Z")
        .unwrap()
        .timestamp_millis() as u64;
    // Refresh first if the fictional token has expired: use a fresh explicit connection.
    let op = h.begin_connect(Provider::Google).unwrap();
    h.finish_connect(
        &op,
        "one",
        "Fictional".into(),
        vec![
            Calendar {
                id: "one".into(),
                name: "First".into(),
                selected: false,
            },
            Calendar {
                id: "two".into(),
                name: "Second".into(),
                selected: false,
            },
        ],
        tokens(now),
    )
    .unwrap();
    h.cancel_connect().unwrap();
    h.sync(&id, now).unwrap();
    assert_eq!(h.status().unwrap().events.len(), 2);
    assert_eq!(h.sync(&id, now + 1), Err(Error::Network));
    let status = h.status().unwrap();
    assert_eq!(status.events.len(), 1);
    assert_eq!(status.events[0].calendar_id, "one");
    assert_eq!(status.accounts[0].calendars.len(), 1);
}
#[test]
fn original_zone_reread_preserves_non_utc_all_day_dates_across_dst() {
    for (zone, start, end) in [
        ("Pacific Standard Time", "2026-03-08", "2026-03-09"),
        ("Europe/Berlin", "2026-03-29", "2026-03-30"),
    ] {
        let view = json!({"id":"day","subject":"Fictional day","isAllDay":true,"originalStartTimeZone":zone,"originalEndTimeZone":zone,"start":{"dateTime":format!("{start}T08:00:00"),"timeZone":"UTC"},"end":{"dateTime":format!("{end}T07:00:00"),"timeZone":"UTC"}});
        let original = json!({"id":"day","isAllDay":true,"originalStartTimeZone":zone,"originalEndTimeZone":zone,"start":{"dateTime":format!("{start}T00:00:00"),"timeZone":zone},"end":{"dateTime":format!("{end}T00:00:00"),"timeZone":zone}});
        let s = Script::with(vec![json!({"value":[view]}), original]);
        let w = sync::Window {
            start: "2026-03-01T00:00:00+00:00".into(),
            end: "2026-04-01T00:00:00+00:00".into(),
        };
        let c = Cancel::default();
        let budget = oauth::Bounded::new(&s, &c);
        let copy = sync::events(
            &budget,
            Provider::Microsoft,
            ("a", "calendar/one"),
            "key",
            &w,
            None,
            &c,
        )
        .unwrap();
        assert_eq!(
            copy.events["day"].start,
            EventTime::Date { date: start.into() }
        );
        assert_eq!(copy.events["day"].end, EventTime::Date { date: end.into() });
        assert!(s.urls.lock().unwrap()[1].contains("calendar%2Fone/events/day"));
    }
    for zone in [
        "x\r\nAuthorization: bad",
        "tzone://Microsoft/Custom",
        &"x".repeat(129),
    ] {
        assert!(!oauth::valid_zone(zone));
    }
}
#[test]
fn cancelled_during_original_zone_reread_is_removed_and_moved_identity_refuses() {
    let base = json!({"id":"day","isAllDay":true,"originalStartTimeZone":"UTC","originalEndTimeZone":"UTC","start":{"dateTime":"2026-11-29T00:00:00","timeZone":"UTC"},"end":{"dateTime":"2026-11-30T00:00:00","timeZone":"UTC"}});
    let s = Script::with(vec![
        json!({"value":[base.clone()]}),
        json!({"id":"day","isCancelled":true}),
    ]);
    let copy = sync::events(
        &s,
        Provider::Microsoft,
        ("a", "c"),
        "key",
        &window(),
        None,
        &Cancel::default(),
    )
    .unwrap();
    assert!(copy.events.is_empty());
    let mut moved = base.clone();
    moved["id"] = json!("different");
    let s = Script::with(vec![json!({"value":[base]}), moved]);
    assert_eq!(
        sync::events(
            &s,
            Provider::Microsoft,
            ("a", "c"),
            "key",
            &window(),
            None,
            &Cancel::default()
        )
        .err(),
        Some(Error::Invalid)
    );
}
#[test]
fn whole_operation_budget_caps_original_zone_and_page_requests_together() {
    let s = Script::with(vec![json!({"items":[]}); 101]);
    let c = Cancel::default();
    let budget = oauth::Bounded::new(&s, &c);
    for _ in 0..100 {
        budget
            .get(
                Provider::Google,
                "https://www.googleapis.com/calendar/v3/users/me/calendarList",
                "key",
            )
            .unwrap();
    }
    assert!(matches!(
        budget.get(
            Provider::Google,
            "https://www.googleapis.com/calendar/v3/users/me/calendarList",
            "key"
        ),
        Err(Error::Limit)
    ));
    assert_eq!(s.urls.lock().unwrap().len(), 100);
}
#[test]
fn connected_accounts_sync_by_default_at_connect_and_after_restart() {
    let script = Script::with(vec![]);
    let (h, store, disk) = fixture(script.clone());
    let id = connected(&h, Provider::Google, "one");
    // Due at once after connecting, with no opt-in.
    assert_eq!(h.due(0).unwrap().as_slice(), std::slice::from_ref(&id));
    assert!(h.status().unwrap().accounts[0].auto_sync_enabled);
    // A changed selection is due at once, even if the interval has not passed.
    let ids = vec!["fictional-calendar".to_string()];
    h.select(&id, &ids).unwrap();
    assert_eq!(h.due(0).unwrap().as_slice(), std::slice::from_ref(&id));
    let restart = Host::new(
        Box::new(store),
        Box::new(disk),
        Box::new(script.clone()),
        vec![registration(Provider::Google)],
    )
    .unwrap();
    // After a restart the account is still on and due at launch.
    assert_eq!(
        restart.due(0).unwrap().as_slice(),
        std::slice::from_ref(&id)
    );
    assert!(restart.status().unwrap().accounts[0].auto_sync_enabled);
    // Being due reads nothing by itself; only a sync does.
    assert!(script.urls.lock().unwrap().is_empty());
}
#[test]
fn held_429_after_deselect_or_disconnect_preserves_quota_without_old_content() {
    for disconnect in [false, true] {
        let (tx, entered) = std::sync::mpsc::channel();
        let (release, wait) = std::sync::mpsc::channel();
        let transport = Arc::new(Held {
            entered: Mutex::new(Some(tx)),
            release: Mutex::new(wait),
            refresh: false,
            quota: true,
            calls: Default::default(),
        });
        let store = Arc::new(Memory::default());
        let disk = Arc::new(DiskMemory::default());
        let h = Host::new(
            Box::new(store.clone()),
            Box::new(disk.clone()),
            Box::new(transport),
            vec![registration(Provider::Google)],
        )
        .unwrap();
        let id = connected(&h, Provider::Google, "one");
        let worker = h.clone();
        let target = id.clone();
        let task = std::thread::spawn(move || worker.sync(&target, 0));
        entered.recv().unwrap();
        if disconnect {
            h.disconnect(&id).unwrap()
        } else {
            h.select(&id, &[]).unwrap()
        }
        release.send(()).unwrap();
        assert_eq!(task.join().unwrap(), Err(Error::RateLimited(120)));
        assert!(h.status().unwrap().events.is_empty());
        if disconnect {
            connected(&h, Provider::Google, "one");
        }
        assert!(matches!(h.sync(&id, 1), Err(Error::RateLimited(n)) if (120..=121).contains(&n)));
        let restart = Host::new(
            Box::new(store),
            Box::new(disk),
            Box::new(Script::with(vec![])),
            vec![registration(Provider::Google)],
        )
        .unwrap();
        assert!(
            matches!(restart.sync(&id, 1), Err(Error::RateLimited(n)) if (120..=121).contains(&n))
        );
    }
}

#[test]
fn queued_auto_account_is_rechecked_after_other_account_finishes_and_toggle_off() {
    let (tx, entered) = std::sync::mpsc::channel();
    let (release, wait) = std::sync::mpsc::channel();
    let held = Arc::new(Held {
        entered: Mutex::new(Some(tx)),
        release: Mutex::new(wait),
        refresh: false,
        quota: false,
        calls: Default::default(),
    });
    let h = Host::new(
        Box::new(Arc::new(Memory::default())),
        Box::new(Arc::new(DiskMemory::default())),
        Box::new(held.clone()),
        vec![registration(Provider::Google)],
    )
    .unwrap();
    let a = connected(&h, Provider::Google, "a");
    let b = connected(&h, Provider::Google, "b");
    h.set_auto_sync(&a, true, 0).unwrap();
    h.set_auto_sync(&b, true, 0).unwrap();
    let due = h.due(0).unwrap();
    assert_eq!(due, [a, b.clone()]);
    let worker = h.clone();
    let task = std::thread::spawn(move || {
        due.into_iter()
            .map(|id| worker.sync_auto(&id, 0))
            .collect::<Vec<_>>()
    });
    entered.recv().unwrap();
    h.set_auto_sync(&b, false, 0).unwrap();
    release.send(()).unwrap();
    assert_eq!(task.join().unwrap(), [Ok(()), Err(Error::Cancelled)]);
    assert_eq!(held.calls.load(Ordering::SeqCst), 1);
}
#[test]
fn request_completing_beyond_deadline_cannot_publish_without_waiting_real_minutes() {
    struct Advancing(Arc<Mutex<std::time::Instant>>);
    impl Transport for Advancing {
        fn get(&self, _p: Provider, _u: &str, _k: &str) -> Result<Response, Error> {
            let mut now = self.0.lock().unwrap();
            *now += std::time::Duration::from_secs(121);
            Ok(Response {
                status: 200,
                body: json!({"items":[]}),
                retry_after: None,
            })
        }
        fn post(&self, _p: Provider, _u: &str, _v: &[(&str, &str)]) -> Result<Response, Error> {
            unreachable!()
        }
    }
    let clock = Arc::new(Mutex::new(std::time::Instant::now()));
    let transport = Advancing(clock.clone());
    let read = clock.clone();
    let c = Cancel::default();
    let budget =
        oauth::Bounded::with_clock(&transport, &c, Arc::new(move || *read.lock().unwrap()));
    assert!(matches!(
        budget.get(
            Provider::Google,
            "https://www.googleapis.com/calendar/v3/users/me/calendarList",
            "key"
        ),
        Err(Error::Limit)
    ));
    assert!(matches!(
        budget.get(
            Provider::Google,
            "https://www.googleapis.com/calendar/v3/users/me/calendarList",
            "key"
        ),
        Err(Error::Limit)
    ));
}
fn respond_to_fictional_browser(url: &str) -> Result<(), Error> {
    use std::io::Write;
    let u = tauri::Url::parse(url).unwrap();
    let q = u.query_pairs().collect::<BTreeMap<_, _>>();
    let redirect = tauri::Url::parse(&q["redirect_uri"]).unwrap();
    let state = q["state"].to_string();
    std::thread::spawn(move || {
        let address = format!("127.0.0.1:{}", redirect.port().unwrap());
        let mut stream = std::net::TcpStream::connect(&address).unwrap();
        write!(stream,"GET /calendar/oauth?state={state}&code=fictional-code HTTP/1.1\r\nHost: {address}\r\n\r\n").unwrap();
    });
    Ok(())
}
#[test]
fn late_signin_429_survives_cancel_or_disconnect_and_blocks_reconnect_and_restart() {
    for disconnect in [false, true] {
        let (tx, entered) = std::sync::mpsc::channel();
        let (release, wait) = std::sync::mpsc::channel();
        let held = Arc::new(Held {
            entered: Mutex::new(Some(tx)),
            release: Mutex::new(wait),
            refresh: true,
            quota: true,
            calls: Default::default(),
        });
        let store = Arc::new(Memory::default());
        let disk = Arc::new(DiskMemory::default());
        let h = Host::new(
            Box::new(store.clone()),
            Box::new(disk.clone()),
            Box::new(held),
            vec![registration(Provider::Google)],
        )
        .unwrap();
        let id = connected(&h, Provider::Google, "one");
        let pending = h.begin_connect_at(Provider::Google, 0).unwrap();
        let worker = h.clone();
        let task =
            std::thread::spawn(move || worker.connect(pending, respond_to_fictional_browser, || 0));
        entered.recv().unwrap();
        if disconnect {
            h.disconnect(&id).unwrap()
        } else {
            h.cancel_connect().unwrap()
        }
        release.send(()).unwrap();
        assert_eq!(task.join().unwrap(), Err(Error::RateLimited(120)));
        assert!(!h.status().unwrap().connecting);
        assert!(matches!(
            h.begin_connect_at(Provider::Google, 1),
            Err(Error::RateLimited(120))
        ));
        if disconnect {
            assert!(h.status().unwrap().accounts.is_empty());
        }
        let restarted = Host::new(
            Box::new(store),
            Box::new(disk),
            Box::new(Script::with(vec![])),
            vec![registration(Provider::Google)],
        )
        .unwrap();
        assert!(matches!(
            restarted.begin_connect_at(Provider::Google, 1),
            Err(Error::RateLimited(120))
        ));
    }
}
#[test]
fn rotated_token_store_failure_never_accepts_new_access_or_starts_calendar_reads() {
    let script = Script::with(vec![
        json!({"token_type":"Bearer","access_token":"rotated-access","refresh_token":"rotated-refresh","expires_in":3600}),
        json!({"sub":"one"}),
    ]);
    let (h, store, _) = fixture(script.clone());
    let id = connected(&h, Provider::Google, "one");
    h.set_auto_sync(&id, true, 4_000_000).unwrap();
    store.fail.store(true, Ordering::SeqCst);
    assert_eq!(h.sync_auto(&id, 4_000_000), Err(Error::CredentialStore));
    let status = h.status().unwrap();
    assert_eq!(
        serde_json::to_value(status.accounts[0].state).unwrap(),
        "reconnectRequired"
    );
    assert!(!status.accounts[0].auto_sync_enabled);
    assert!(status.events.is_empty());
    assert_eq!(script.urls.lock().unwrap().len(), 1);
    assert!(script.urls.lock().unwrap()[0].contains("userinfo"));
}
#[test]
fn refreshed_account_identity_must_match_before_rotation_or_calendar_reads() {
    let script = Script::with(vec![
        json!({"token_type":"Bearer","access_token":"other-access","refresh_token":"other-refresh","expires_in":3600}),
        json!({"sub":"different-account"}),
    ]);
    let (h, store, _) = fixture(script.clone());
    let id = connected(&h, Provider::Google, "one");
    assert_eq!(h.sync(&id, 4_000_000), Err(Error::Authentication));
    assert_eq!(store.values.lock().unwrap()[&id], "fictional-refresh");
    assert_eq!(script.urls.lock().unwrap().len(), 1);
}

#[test]
fn retired_snapshot_orders_before_disconnect_notification_and_final_status() {
    let mut row = google_event("one", "Fictional old event");
    row["start"]["dateTime"] = json!("1970-01-01T10:00:00Z");
    row["end"]["dateTime"] = json!("1970-01-01T11:00:00Z");
    let script = Script::with(vec![
        google_calendars(),
        json!({"items":[row],"nextSyncToken":"first"}),
    ]);
    let (h, store, _) = fixture(script.clone());
    let id = connected(&h, Provider::Google, "one");
    h.select(&id, &["fictional-calendar".into()]).unwrap();
    h.sync(&id, 0).unwrap();
    let old_command = h.status().unwrap();
    assert_eq!(old_command.events.len(), 1);
    let mut interim = None;
    h.disconnect_notifying(&id, || {
        let retired = h.status().unwrap();
        assert!(retired.events.is_empty());
        assert_eq!(retired.lifetime, old_command.lifetime);
        assert!(retired.revision > old_command.revision);
        assert!(script.forms.lock().unwrap().is_empty());
        assert!(store.values.lock().unwrap().is_empty());
        interim = Some(retired);
    })
    .unwrap();
    let interim = interim.unwrap();
    let final_status = h.status().unwrap();
    assert!(final_status.revision > interim.revision);
    assert!(final_status.accounts.is_empty());
    // A client already holding final_status can reject this delayed event/command
    // snapshot by exact lifetime+revision without examining private event text.
    assert!(old_command.revision < final_status.revision);
    assert_eq!(script.forms.lock().unwrap().len(), 1);
    let other = fixture(Script::with(vec![])).0;
    assert_ne!(other.status().unwrap().lifetime, final_status.lifetime);
}

#[test]
fn google_needs_its_client_secret_and_microsoft_never_takes_one() {
    let id = Some("000000000000-fictional.apps.googleusercontent.com");
    // An ID without a secret is not a usable Google registration.
    assert!(Registration::from_values(Provider::Google, id, None).is_none());
    for bad in ["", "short", "has space-0000000", "semi;colon-000000"] {
        assert!(Registration::from_values(Provider::Google, id, Some(bad)).is_none());
    }
    let google =
        Registration::from_values(Provider::Google, id, Some(FICTIONAL_GOOGLE_SECRET)).unwrap();
    assert_eq!(
        google.client_secret.as_deref().map(String::as_str),
        Some(FICTIONAL_GOOGLE_SECRET)
    );
    let microsoft = Registration::from_values(
        Provider::Microsoft,
        Some("00000000-0000-4000-8000-000000000000"),
        Some(FICTIONAL_GOOGLE_SECRET),
    )
    .unwrap();
    assert!(microsoft.client_secret.is_none());
}
#[test]
fn google_exchange_and_refresh_send_the_secret_and_microsoft_never_does() {
    let ok = json!({"token_type":"Bearer","access_token":"fictional-access","refresh_token":"fictional-refresh","expires_in":3600});
    for p in [Provider::Google, Provider::Microsoft] {
        let s = scripted(vec![(200, ok.clone()), (200, ok.clone())]);
        let flow = BrowserFlow::bind(registration(p)).unwrap();
        flow.exchange(&s, "fictional-code").unwrap();
        tokens::refresh(&s, &registration(p), "fictional-refresh", 0).unwrap();
        let forms = s.forms.lock().unwrap();
        for form in forms.iter() {
            let secret = form.iter().find(|(k, _)| k == "client_secret");
            if p == Provider::Google {
                assert_eq!(
                    secret.map(|(_, v)| v.as_str()),
                    Some(FICTIONAL_GOOGLE_SECRET)
                );
            } else {
                assert!(secret.is_none());
            }
        }
    }
}
#[test]
fn token_endpoint_refusals_are_named_and_never_reported_as_invalid_data() {
    let exchange = |status: u16, body: Value| {
        let s = scripted(vec![(status, body)]);
        BrowserFlow::bind(registration(Provider::Google))
            .unwrap()
            .exchange(&s, "fictional-code")
            .unwrap_err()
    };
    // The body Google returned for this Desktop client without a secret.
    let missing = exchange(
        400,
        oauth::error_fields(
            r#"{"error":"invalid_request","error_description":"client_secret is missing."}"#,
        ),
    );
    assert_eq!(
        missing,
        Error::Refused(Provider::Google, Refusal::ClientSecretMissing)
    );
    assert!(missing.message().starts_with("Google refused the sign-in:"));
    assert!(!missing.message().contains("invalid data"));
    assert_eq!(
        exchange(
            401,
            oauth::error_fields(r#"{"error":"invalid_client","error_description":"Unauthorized"}"#)
        ),
        Error::Refused(Provider::Google, Refusal::InvalidClient)
    );
    let grant = exchange(
        400,
        oauth::error_fields(r#"{"error":"invalid_grant","error_description":"Bad Request"}"#),
    );
    assert_eq!(
        grant,
        Error::Refused(Provider::Google, Refusal::InvalidGrant)
    );
    assert!(grant.message().contains("Retry"));
    // Not JSON, or JSON without an OAuth error: still not a named refusal,
    // and the body is never kept.
    assert_eq!(oauth::error_fields("<html>Bad Request</html>"), Value::Null);
    assert_eq!(
        exchange(400, oauth::error_fields("<html>Bad Request</html>")),
        Error::Invalid
    );
    assert_eq!(
        exchange(400, oauth::error_fields(r#"{"message":"x"}"#)),
        Error::Invalid
    );
    // Messages never carry provider text or the secret.
    for refusal in [
        Refusal::ClientSecretMissing,
        Refusal::InvalidClient,
        Refusal::InvalidGrant,
        Refusal::RedirectMismatch,
        Refusal::Other,
    ] {
        for p in [Provider::Google, Provider::Microsoft] {
            let text = Error::Refused(p, refusal).message();
            assert!(!text.contains(FICTIONAL_GOOGLE_SECRET) && !text.contains("Bad Request"));
        }
    }
}
#[test]
fn error_fields_keep_only_a_short_code_and_a_bounded_printable_description() {
    let long = "x".repeat(500);
    let value = oauth::error_fields(&format!(
        r#"{{"error":"invalid_request","error_description":"{long}\u0007","extra":"dropped"}}"#
    ));
    assert_eq!(value["error"], "invalid_request");
    assert_eq!(value["error_description"].as_str().unwrap().len(), 200);
    assert!(value.get("extra").is_none());
    assert_eq!(
        oauth::error_fields(r#"{"error":"Not-A-Code"}"#),
        Value::Null
    );
}
#[test]
fn a_refresh_refused_for_the_client_is_named_and_an_expired_grant_asks_to_reconnect() {
    let refresh = |body: &str| {
        let s = scripted(vec![(400, oauth::error_fields(body))]);
        tokens::refresh(&s, &registration(Provider::Google), "fictional-refresh", 0)
            .err()
            .expect("the refresh is refused")
    };
    assert_eq!(
        refresh(r#"{"error":"invalid_request","error_description":"client_secret is missing."}"#),
        Error::Refused(Provider::Google, Refusal::ClientSecretMissing)
    );
    assert_eq!(
        refresh(r#"{"error":"invalid_grant"}"#),
        Error::Authentication
    );
    assert_eq!(refresh("not json"), Error::Authentication);
}
/// 2026-11-29T00:00:00Z, so the fictional events fall in the sync window.
const PREPARE_AT: u64 = 1_795_910_400_000;
fn prepared_account(h: &Host, p: Provider, label: &str) -> String {
    let op = h.begin_connect(p).unwrap();
    h.finish_connect(
        &op,
        "fictional-subject",
        label.into(),
        vec![calendar()],
        tokens(PREPARE_AT),
    )
    .unwrap();
    h.cancel_connect().unwrap();
    let id = h.status().unwrap().accounts.last().unwrap().id.clone();
    h.select(&id, &["fictional-calendar".into()]).unwrap();
    id
}
#[test]
fn attendees_are_read_only_for_a_synced_event_as_names_and_domains() {
    let s = Script::with(vec![
        google_calendars(),
        json!({"items":[google_event("evt-1","Fictional review")],"nextSyncToken":"t"}),
        json!({"id":"evt-1","attendees":[
            {"email":"self@example.com","displayName":"Fictional Self","self":true},
            {"email":"ben.ortiz@example.com","displayName":"Ben Ortiz"},
            {"email":"cleo@Example.ORG","displayName":"Cleo Ruiz","organizer":true},
            {"email":"room-4@resource.calendar.google.com","displayName":"Room 4","resource":true},
            {"email":"fay@gmail.com"}
        ]}),
    ]);
    let (h, _, _) = fixture(s.clone());
    let id = prepared_account(&h, Provider::Google, "self@example.com");
    // An event not in the synced copy is never requested.
    assert_eq!(
        h.attendees(&id, "fictional-calendar", "evt-1", PREPARE_AT)
            .err(),
        Some(Error::Missing)
    );
    h.sync(&id, PREPARE_AT).unwrap();
    let synced = s.urls.lock().unwrap().len();
    // Background sync still asks for no attendee field.
    assert!(s
        .urls
        .lock()
        .unwrap()
        .iter()
        .all(|u| !u.contains("attendees")));
    assert_eq!(
        h.attendees(&id, "fictional-calendar", "other-event", PREPARE_AT)
            .err(),
        Some(Error::Missing)
    );
    assert_eq!(s.urls.lock().unwrap().len(), synced);

    let (own, list) = h
        .attendees(&id, "fictional-calendar", "evt-1", PREPARE_AT)
        .unwrap();
    assert_eq!(own.as_deref(), Some("example.com"));
    let url = s.urls.lock().unwrap().last().unwrap().clone();
    let url = tauri::Url::parse(&url).unwrap();
    assert!(url.path().ends_with("/events/evt-1"));
    let fields = url.query_pairs().find(|(k, _)| k == "fields").unwrap().1;
    assert_eq!(fields, "id,attendees(displayName,email,self,resource)");
    // Rooms are skipped; local parts never kept.
    assert_eq!(list.len(), 4);
    assert!(format!("{list:?}").contains("example.org"));
    assert!(!format!("{list:?}").contains("ben.ortiz") && !format!("{list:?}").contains("fay@"));
    assert!(!format!("{list:?}").contains("Room 4"));
    let roster = crate::speaker_name_suggestions::attendees::Roster::classify(own.as_deref(), list);
    use crate::speaker_name_suggestions::attendees::Side;
    assert_eq!(roster.side_of("Ben"), Some(Side::Ours));
    assert_eq!(roster.side_of("Cleo"), Some(Side::Theirs));
    assert_eq!(roster.side_of("Fictional Self"), None);

    // Expired access reads nothing and leaves the account as it was.
    let later = PREPARE_AT + 3_600_000;
    let before = s.urls.lock().unwrap().len();
    assert_eq!(
        h.attendees(&id, "fictional-calendar", "evt-1", later).err(),
        Some(Error::Authentication)
    );
    assert_eq!(s.urls.lock().unwrap().len(), before);
}
#[test]
fn attendee_reads_refuse_outlook_and_a_mismatched_event() {
    let c = Cancel::default();
    let s = Script::with(vec![json!({"id":"evt-2","attendees":[]})]);
    assert_eq!(
        sync::attendees(&s, Provider::Microsoft, ("cal", "evt-1"), "key", &c).err(),
        Some(Error::Missing)
    );
    assert!(s.urls.lock().unwrap().is_empty());
    assert_eq!(
        sync::attendees(&s, Provider::Google, ("cal", "evt-1"), "key", &c).err(),
        Some(Error::Invalid)
    );
    let s = Script::with(vec![json!({"id":"evt-1"})]);
    assert!(
        sync::attendees(&s, Provider::Google, ("cal", "evt-1"), "key", &c)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn attendees_stay_in_memory_and_never_persist_to_accounts_disk_or_status() {
    use super::host::Files;
    use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!(
        "talkqte-direct-cal-privacy-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, AtomicOrdering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&dir);

    let s = Script::with(vec![
        google_calendars(),
        json!({"items":[google_event("evt-1","Fictional review")],"nextSyncToken":"t"}),
        json!({"id":"evt-1","attendees":[
            {"email":"self@northwind.example","displayName":"Fictional Self","self":true},
            {"email":"ben.ortiz@northwind.example","displayName":"Ben Ortiz"},
            {"email":"cleo.ruiz@contoso.example","displayName":"Cleo Ruiz"}
        ]}),
    ]);
    let store = Arc::new(Memory::default());
    let h = Host::new(
        Box::new(store),
        Box::new(Files(dir.clone())),
        Box::new(s),
        vec![registration(Provider::Google)],
    )
    .unwrap();
    let id = prepared_account(&h, Provider::Google, "self@northwind.example");
    h.sync(&id, PREPARE_AT).unwrap();
    let (_own, list) = h
        .attendees(&id, "fictional-calendar", "evt-1", PREPARE_AT)
        .unwrap();
    assert_eq!(list.len(), 3);

    // Neither persisted accounts.json nor serialized Host::status() may contain attendees.
    let accounts_json = std::fs::read_to_string(dir.join("accounts.json")).unwrap();
    let status_json = serde_json::to_string(&h.status().unwrap()).unwrap();
    for payload in [&accounts_json, &status_json] {
        for forbidden in [
            "Ben Ortiz",
            "Cleo Ruiz",
            "ben.ortiz",
            "cleo.ruiz",
            "contoso.example",
            "attendees",
            "never projected",
        ] {
            assert!(
                !payload.contains(forbidden),
                "unexpected attendee/private data `{forbidden}` persisted or exposed"
            );
        }
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(dir.join("accounts.json"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    // Corrupted/truncated accounts.json fails closed with Error::Storage without panicking.
    std::fs::write(dir.join("accounts.json"), b"{\"accounts\":[").unwrap();
    assert_eq!(Files(dir.clone()).load().err(), Some(Error::Storage));

    let _ = std::fs::remove_dir_all(&dir);
}

/// 29 November (aa84e0b9): `accounts.json` before `rateUntil` was added.
/// A connected account and its calendar choices load in this build.
#[test]
fn accounts_saved_before_rate_limits_were_kept_still_load() {
    use super::host::Files;
    use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!(
        "talkqte-direct-cal-upgrade-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, AtomicOrdering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("accounts.json"),
        br#"{"accounts":[{"id":"fictional-account-1","provider":"google","label":"rowan@orchard.example","calendars":[{"id":"fictional-calendar","name":"Orchard","selected":true},{"id":"fictional-holidays","name":"Holidays","selected":false}],"disabled":false}]}"#,
    )
    .unwrap();

    let h = Host::new(
        Box::new(Arc::new(Memory::default())),
        Box::new(Files(dir.clone())),
        Box::new(Script::with(vec![])),
        vec![registration(Provider::Google)],
    )
    .unwrap();
    let status = h.status().unwrap();
    assert_eq!(status.accounts.len(), 1);
    let account = &status.accounts[0];
    assert_eq!(account.label, "rowan@orchard.example");
    assert_eq!(account.provider, Provider::Google);
    assert_eq!(
        account
            .calendars
            .iter()
            .map(|c| (c.name.as_str(), c.selected))
            .collect::<Vec<_>>(),
        vec![("Orchard", true), ("Holidays", false)]
    );
    let _ = std::fs::remove_dir_all(&dir);
}

// Google Calendar privacy boundary checks (docs/direct-calendars.md#google-calendar-privacy-boundary-checks).
// Fictional accounts, calendars, events and tokens only.

#[test]
fn google_sign_in_asks_for_exactly_identity_and_two_read_only_calendar_scopes() {
    let flow = BrowserFlow::bind(registration(Provider::Google)).unwrap();
    let url = tauri::Url::parse(&flow.authorize_url()).unwrap();
    let scope = url
        .query_pairs()
        .find(|(k, _)| k == "scope")
        .unwrap()
        .1
        .into_owned();
    let mut scopes: Vec<&str> = scope.split(' ').collect();
    scopes.sort_unstable();
    assert_eq!(
        scopes,
        [
            "email",
            "https://www.googleapis.com/auth/calendar.calendarlist.readonly",
            "https://www.googleapis.com/auth/calendar.events.readonly",
            "openid",
        ]
    );
}

fn private_dir(tag: &str) -> std::path::PathBuf {
    use std::sync::atomic::AtomicU64;
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!(
        "talkqte-google-cal-{tag}-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

#[test]
fn google_disconnect_revokes_with_the_refresh_token_only_and_leaves_no_account_on_disk() {
    use super::host::Files;
    let dir = private_dir("disconnect");
    let s = Script::with(vec![
        google_calendars(),
        json!({"items":[google_event("evt-1","Fictional orchard review")],"nextSyncToken":"t"}),
    ]);
    let store = Arc::new(Memory::default());
    let h = Host::new(
        Box::new(store.clone()),
        Box::new(Files(dir.clone())),
        Box::new(s.clone()),
        vec![registration(Provider::Google)],
    )
    .unwrap();
    let id = prepared_account(&h, Provider::Google, "fictional.person@northwind.example");
    h.sync(&id, PREPARE_AT).unwrap();
    assert_eq!(h.status().unwrap().events.len(), 1);
    assert!(store.values.lock().unwrap().contains_key(&id));

    // While connected, the account file holds the account label and calendar
    // choices, never an event, a description, an attendee or a token.
    let saved = std::fs::read_to_string(dir.join("accounts.json")).unwrap();
    assert!(saved.contains("fictional.person@northwind.example"));
    assert!(saved.contains("Fictional planning"));
    for absent in [
        "Fictional orchard review",
        "evt-1",
        "never projected",
        "fictional@example.invalid",
        "fictional-refresh",
        "fictional-access",
    ] {
        assert!(!saved.contains(absent), "accounts.json holds `{absent}`");
    }

    h.disconnect(&id).unwrap();
    // The one request Disconnect sends is the revocation, carrying only the
    // refresh token, in the form body.
    assert_eq!(
        s.posts.lock().unwrap().last().map(String::as_str),
        Some("https://oauth2.googleapis.com/revoke")
    );
    assert_eq!(
        s.forms.lock().unwrap().last().unwrap(),
        &vec![("token".to_string(), "fictional-refresh".to_string())]
    );
    // Keychain item, events, account and its saved label and calendars are gone.
    assert!(store.values.lock().unwrap().is_empty());
    let st = h.status().unwrap();
    assert!(st.accounts.is_empty() && st.events.is_empty());
    let saved = std::fs::read_to_string(dir.join("accounts.json")).unwrap();
    for absent in [
        "fictional.person@northwind.example",
        "northwind",
        "Fictional planning",
        "fictional-calendar",
        &id,
    ] {
        assert!(
            !saved.contains(absent),
            "accounts.json still holds `{absent}`"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn google_cached_access_401_refreshes_once_and_replays_only_the_rejected_page() {
    for on_list in [true, false] {
        let mut pages = vec![];
        if !on_list {
            pages.push((200, google_calendars()));
        }
        pages.extend([
            (401, Value::Null),
            (200, json!({"token_type":"Bearer","access_token":"fresh","refresh_token":"rotated","expires_in":3600})),
            (200, json!({"sub":"fictional-subject"})),
        ]);
        if on_list {
            pages.push((200, google_calendars()));
        }
        pages.push((200, json!({"items":[google_event("evt-1","Fictional orchard review")],"nextSyncToken":"first"})));
        let script = scripted(pages);
        let (h, store, _) = fixture(script.clone());
        let id = prepared_account(&h, Provider::Google, "fictional.person@northwind.example");
        h.sync_auto(&id, PREPARE_AT).unwrap();
        assert_eq!(script.posts.lock().unwrap().len(), 1);
        assert_eq!(store.values.lock().unwrap()[&id], "rotated");
        let urls = script.urls.lock().unwrap();
        let failed = usize::from(!on_list);
        assert_eq!(urls.len(), 4);
        let fresh = script.used_fresh.lock().unwrap();
        assert!(fresh[..=failed].iter().all(|used| !used));
        assert!(fresh[failed + 1..].iter().all(|used| *used));
        assert_eq!(urls[failed], urls[failed + 2]);
        assert!(urls[failed + 1].contains("/userinfo"));
        assert_eq!(h.status().unwrap().events.len(), 1);
        assert_eq!(h.due(PREPARE_AT + 300_000).unwrap(), vec![id]);
    }
}

#[test]
fn google_sync_does_not_loop_on_failed_refresh_or_retry() {
    let refreshed = (
        200,
        json!({"token_type":"Bearer","access_token":"fresh","refresh_token":"rotated","expires_in":3600}),
    );
    let identity = (200, json!({"sub":"fictional-subject"}));
    let denied = (401, Value::Null);
    for (expired, pages) in [
        (
            false,
            vec![denied.clone(), (400, json!({"error":"invalid_grant"}))],
        ),
        (
            false,
            vec![
                denied.clone(),
                refreshed.clone(),
                (200, json!({"sub":"other"})),
            ],
        ),
        (
            false,
            vec![
                denied.clone(),
                refreshed.clone(),
                identity.clone(),
                denied.clone(),
            ],
        ),
        (true, vec![refreshed, identity, denied]),
    ] {
        let count = pages.len();
        let script = scripted(pages);
        let (h, _, _) = fixture(script.clone());
        let id = prepared_account(&h, Provider::Google, "fictional.person@northwind.example");
        let now = PREPARE_AT + if expired { 4_000_000 } else { 0 };
        assert_eq!(h.sync(&id, now), Err(Error::Authentication));
        assert_eq!(script.posts.lock().unwrap().len(), 1);
        assert_eq!(script.urls.lock().unwrap().len(), count - 1);
        let status = h.status().unwrap();
        assert!(!status.accounts[0].auto_sync_enabled);
        assert_eq!(
            serde_json::to_value(status.accounts[0].state).unwrap(),
            "reconnectRequired"
        );
    }
}

#[test]
fn only_google_calendar_quota_reasons_use_retry_after() {
    let api = oauth::allowed_api(
        Provider::Google,
        "https://www.googleapis.com/calendar/v3/users/me/calendarList",
    )
    .unwrap();
    let profile = oauth::allowed_api(
        Provider::Google,
        "https://www.googleapis.com/oauth2/v3/userinfo",
    )
    .unwrap();
    let graph = oauth::allowed_api(
        Provider::Microsoft,
        "https://graph.microsoft.com/v1.0/me/calendars",
    )
    .unwrap();
    let limit =
        json!({"domain":"usageLimits","reason":"rateLimitExceeded","message":"fictional detail"});
    let body = json!({"error":{"errors":[limit]}}).to_string();
    let reply = oauth::failed_response(Some(&api), 403, &body, Some(120));
    assert_eq!(reply.body, Value::Null);
    assert_eq!(oauth::success(reply), Err(Error::RateLimited(120)));
    for url in [None, Some(&profile), Some(&graph)] {
        assert_eq!(
            oauth::success(oauth::failed_response(url, 403, &body, None)),
            Err(Error::Authentication)
        );
    }
    for errors in [
        json!([]),
        json!([limit,{"reason":"forbidden"}]),
        json!([{"domain":"global","reason":"rateLimitExceeded"}]),
    ] {
        let body = json!({"error":{"errors":errors}}).to_string();
        assert_eq!(
            oauth::success(oauth::failed_response(Some(&api), 403, &body, None)),
            Err(Error::Authentication)
        );
    }
}

#[test]
fn google_calendar_quota_403_preserves_sync_and_recovers_without_sign_in() {
    for reason in [
        "rateLimitExceeded",
        "userRateLimitExceeded",
        "quotaExceeded",
    ] {
        let script = scripted(vec![
            (200, google_calendars()),
            (
                200,
                json!({"items":[google_event("evt-1","Fictional orchard review")],"nextSyncToken":"first"}),
            ),
            (200, google_calendars()),
            (
                403,
                json!({"error":{"code":403,"errors":[{"domain":"usageLimits","reason":reason}]}}),
            ),
            (200, google_calendars()),
            (200, json!({"items":[],"nextSyncToken":"second"})),
        ]);
        let (h, _, _) = fixture(script.clone());
        let id = prepared_account(&h, Provider::Google, "fictional.person@northwind.example");
        h.sync(&id, PREPARE_AT).unwrap();
        let now = PREPARE_AT + 300_000;
        assert_eq!(h.sync_auto(&id, now), Err(Error::RateLimited(60)));
        let stale = h.status().unwrap();
        assert_eq!(
            serde_json::to_value(stale.accounts[0].state).unwrap(),
            "stale"
        );
        assert_eq!(stale.events.len(), 1);
        assert!(matches!(h.sync(&id, now + 1), Err(Error::RateLimited(_))));
        assert_eq!(script.urls.lock().unwrap().len(), 4);
        let later = now + 300_000;
        assert_eq!(h.due(later).unwrap(), vec![id.clone()]);
        h.sync_auto(&id, later).unwrap();
        let recovered = h.status().unwrap();
        assert_eq!(
            serde_json::to_value(recovered.accounts[0].state).unwrap(),
            "ready"
        );
        assert_eq!(recovered.events.len(), 1);
        assert!(script.posts.lock().unwrap().is_empty());
    }
}

/// A wait shorter than the five-minute schedule: status carries the wait's own
/// deadline, apart from the next automatic sync, and a restart keeps the
/// deadline but not the events.
#[test]
fn status_gives_the_wait_deadline_apart_from_the_schedule_and_after_a_restart() {
    let limit = json!({"error":{"code":403,"errors":[{"domain":"usageLimits","reason":"rateLimitExceeded"}]}});
    let script = scripted(vec![
        (200, google_calendars()),
        (
            200,
            json!({"items":[google_event("evt-1","Fictional orchard review")],"nextSyncToken":"first"}),
        ),
        (403, limit),
    ]);
    let (h, store, disk) = fixture(script);
    let id = prepared_account(&h, Provider::Google, "fictional.person@northwind.example");
    let account =
        |h: &Host| serde_json::to_value(h.status().unwrap()).unwrap()["accounts"][0].clone();
    h.sync(&id, PREPARE_AT).unwrap();
    assert_eq!(account(&h)["waitUntil"], Value::Null);

    let now = PREPARE_AT + 300_000;
    assert_eq!(h.sync_auto(&id, now), Err(Error::RateLimited(60)));
    let waiting = account(&h);
    assert_eq!(waiting["nextSyncAt"], json!(now + 300_000));
    let until = waiting["waitUntil"].as_u64().expect("a wait deadline");
    assert!((now + 60_000..now + 90_000).contains(&until));
    assert!(!waiting["lastIssue"].as_str().unwrap().contains("displayed"));

    let restarted = Host::new(
        Box::new(store),
        Box::new(disk),
        Box::new(scripted(vec![])),
        vec![registration(Provider::Google)],
    )
    .unwrap();
    let after = account(&restarted);
    assert!(restarted.status().unwrap().events.is_empty());
    assert_eq!(after["state"], "stale");
    assert_eq!(after["lastSyncedAt"], Value::Null);
    assert_eq!(after["lastIssue"], Value::Null);
    assert_eq!(after["waitUntil"], json!(until));
    assert!(restarted.due(until - 1).unwrap().is_empty());
    assert_eq!(restarted.due(until).unwrap(), vec![id]);
}

/// A new connection syncs with nothing ticked, so a sync time does not mean a
/// ticked calendar has loaded. A loaded calendar with no events counts.
#[test]
fn status_counts_ticked_calendars_not_loaded_and_accounts_share_a_wait() {
    let lists = json!({"items":[
        {"id":"fictional-calendar","summary":"Fictional planning","accessRole":"reader"},
        {"id":"fictional-garden","summary":"Fictional garden","accessRole":"reader"}]});
    let empty = json!({"items":[],"nextSyncToken":"first"});
    let limit = json!({"error":{"code":403,"errors":[{"domain":"usageLimits","reason":"rateLimitExceeded"}]}});
    let script = scripted(vec![
        (200, lists.clone()),
        (403, limit.clone()),
        (200, lists.clone()),
        (200, empty),
        (403, limit),
    ]);
    let (h, _, _) = fixture(script);
    let id = prepared_account(&h, Provider::Google, "fictional.person@northwind.example");
    connected(&h, Provider::Google, "fictional-other-subject");
    h.select(&id, &[]).unwrap();
    let accounts = || serde_json::to_value(h.status().unwrap()).unwrap()["accounts"].clone();
    h.sync(&id, PREPARE_AT).unwrap();
    assert_eq!(accounts()[0]["lastSyncedAt"], json!(PREPARE_AT));
    assert_eq!(accounts()[0]["calendarsNotLoaded"], json!(0));

    h.select(&id, &["fictional-calendar".into()]).unwrap();
    assert_eq!(h.sync_auto(&id, PREPARE_AT), Err(Error::RateLimited(60)));
    let waiting = accounts();
    assert_eq!(waiting[0]["lastSyncedAt"], json!(PREPARE_AT));
    assert_eq!(waiting[0]["calendarsNotLoaded"], json!(1));
    assert!(waiting[0]["waitUntil"].is_u64());
    assert_eq!(waiting[0]["waitUntil"], waiting[1]["waitUntil"]);

    let later = PREPARE_AT + 300_000;
    h.sync(&id, later).unwrap();
    assert!(h.status().unwrap().events.is_empty());
    assert_eq!(accounts()[0]["calendarsNotLoaded"], json!(0));

    h.select(
        &id,
        &["fictional-calendar".into(), "fictional-garden".into()],
    )
    .unwrap();
    assert_eq!(h.sync_auto(&id, later), Err(Error::RateLimited(60)));
    assert_eq!(accounts()[0]["calendarsNotLoaded"], json!(1));
}

#[test]
fn a_revoked_google_grant_stops_sync_asks_to_reconnect_and_reads_nothing_more() {
    let s = scripted(vec![
        (200, google_calendars()),
        (
            200,
            json!({"items":[google_event("evt-1","Fictional orchard review")],"nextSyncToken":"t"}),
        ),
        // The refresh after access expires: the person removed TalkQTE's
        // access in their Google account.
        (400, oauth::error_fields(r#"{"error":"invalid_grant"}"#)),
    ]);
    let (h, store, _) = fixture(s.clone());
    let id = prepared_account(&h, Provider::Google, "fictional.person@northwind.example");
    h.sync(&id, PREPARE_AT).unwrap();
    let reads = s.urls.lock().unwrap().len();

    let later = PREPARE_AT + 2 * 3_600_000;
    assert_eq!(h.sync(&id, later), Err(Error::Authentication));
    // No calendar or event read follows the refused refresh.
    assert_eq!(s.urls.lock().unwrap().len(), reads);
    let st = h.status().unwrap();
    let account = &st.accounts[0];
    assert_eq!(
        serde_json::to_value(account.state).unwrap(),
        "reconnectRequired"
    );
    assert!(!account.auto_sync_enabled);
    assert_eq!(
        account.last_issue.as_deref(),
        Some(Error::Authentication.message())
    );
    // Automatic sync no longer picks it up, and attendee reads are refused.
    assert!(h.due(later + 3_600_000).unwrap().is_empty());
    assert_eq!(
        h.attendees(&id, "fictional-calendar", "evt-1", later).err(),
        Some(Error::Authentication)
    );
    assert_eq!(s.urls.lock().unwrap().len(), reads);
    // The copy synced before the refusal stays in memory until reconnect,
    // disconnect or quit; no token reaches the status.
    assert_eq!(st.events.len(), 1);
    let json = serde_json::to_string(&st).unwrap();
    assert!(!json.contains("fictional-refresh") && !json.contains("fictional-access"));

    // Disconnect then removes the Keychain item and the remaining copy.
    assert!(store.values.lock().unwrap().contains_key(&id));
    h.disconnect(&id).unwrap();
    assert!(store.values.lock().unwrap().is_empty());
    assert!(h.status().unwrap().events.is_empty());
}

#[test]
fn in_flight_attendee_read_is_rejected_when_account_disconnects() {
    use std::sync::Barrier;

    struct BlockingAttendeeTransport {
        inner: Arc<Script>,
        entered_attendees: Arc<Barrier>,
        release_attendees: Arc<Barrier>,
    }

    impl Transport for Arc<BlockingAttendeeTransport> {
        fn get(&self, p: Provider, url: &str, key: &str) -> Result<Response, Error> {
            let response = self.inner.get(p, url, key)?;
            if url.contains("/events/evt-1") {
                self.entered_attendees.wait();
                self.release_attendees.wait();
            }
            Ok(response)
        }
        fn get_in_timezone(
            &self,
            p: Provider,
            url: &str,
            key: &str,
            zone: &str,
        ) -> Result<Response, Error> {
            self.inner.get_in_timezone(p, url, key, zone)
        }
        fn post(&self, p: Provider, url: &str, pairs: &[(&str, &str)]) -> Result<Response, Error> {
            self.inner.post(p, url, pairs)
        }
    }

    let inner = Script::with(vec![
        google_calendars(),
        json!({"items":[google_event("evt-1","Fictional orchard review")],"nextSyncToken":"t"}),
        json!({"id":"evt-1","attendees":[
            {"email":"ben.ortiz@northwind.example","displayName":"Ben Ortiz"},
            {"email":"cleo.ruiz@contoso.example","displayName":"Cleo Ruiz"}
        ]}),
    ]);
    let entered_attendees = Arc::new(Barrier::new(2));
    let release_attendees = Arc::new(Barrier::new(2));
    let transport = Arc::new(BlockingAttendeeTransport {
        inner,
        entered_attendees: entered_attendees.clone(),
        release_attendees: release_attendees.clone(),
    });
    let store = Arc::new(Memory::default());
    let disk = Arc::new(DiskMemory::default());
    let h = Arc::new(
        Host::new(
            Box::new(store),
            Box::new(disk),
            Box::new(transport),
            vec![registration(Provider::Google)],
        )
        .unwrap(),
    );
    let id = prepared_account(&h, Provider::Google, "self@northwind.example");
    h.sync(&id, PREPARE_AT).unwrap();

    let h_reader = h.clone();
    let id_reader = id.clone();
    let reader = std::thread::spawn(move || {
        h_reader.attendees(&id_reader, "fictional-calendar", "evt-1", PREPARE_AT)
    });

    // Wait until the attendee HTTP read is in flight, then disconnect.
    entered_attendees.wait();
    h.disconnect(&id).unwrap();
    release_attendees.wait();

    // The stale in-flight attendee read must be rejected after disconnect.
    assert_eq!(reader.join().unwrap().err(), Some(Error::Cancelled));
}

#[test]
fn google_401_then_a_temporary_refresh_failure_recovers_on_the_next_sync() {
    // An empty script fails the token request as a network error.
    for refresh_failure in [None, Some((503, Value::Null))] {
        let mut pages = vec![(401, Value::Null)];
        pages.extend(refresh_failure);
        let script = scripted(pages);
        let (h, store, _) = fixture(script.clone());
        let id = prepared_account(&h, Provider::Google, "fictional.person@northwind.example");

        assert_eq!(h.sync_auto(&id, PREPARE_AT), Err(Error::Network));
        assert_eq!(script.posts.lock().unwrap().len(), 1);
        assert_eq!(*script.used_fresh.lock().unwrap(), [false]);
        let status = h.status().unwrap();
        assert_eq!(
            serde_json::to_value(status.accounts[0].state).unwrap(),
            "stale"
        );
        assert!(status.accounts[0].auto_sync_enabled);
        assert_eq!(store.values.lock().unwrap()[&id], "fictional-refresh");

        // The rejected access has not expired by the next sync.
        let next = PREPARE_AT + 300_000;
        assert_eq!(h.due(next).unwrap(), vec![id.clone()]);
        script.responses.lock().unwrap().extend([
            (200, json!({"token_type":"Bearer","access_token":"fresh","refresh_token":"rotated","expires_in":3600})),
            (200, json!({"sub":"fictional-subject"})),
            (200, google_calendars()),
            (200, json!({"items":[google_event("evt-1","Fictional orchard review")],"nextSyncToken":"first"})),
        ]);
        h.sync_auto(&id, next).unwrap();
        assert_eq!(script.posts.lock().unwrap().len(), 2);
        assert_eq!(
            *script.used_fresh.lock().unwrap(),
            [false, true, true, true]
        );
        assert_eq!(store.values.lock().unwrap()[&id], "rotated");
        let status = h.status().unwrap();
        assert_eq!(
            serde_json::to_value(status.accounts[0].state).unwrap(),
            "ready"
        );
        assert_eq!(status.events.len(), 1);
    }
}

thread_local! {
    static CLIENT_REPLY: std::cell::RefCell<Option<(u16, String)>> =
        const { std::cell::RefCell::new(None) };
}
/// Installed in the real HTTP client under test. Never calls `next`, which
/// would open a connection; without a prepared reply the request fails.
pub(super) fn answer_in_process(
    _request: ureq::http::Request<ureq::SendBody>,
    _next: ureq::middleware::MiddlewareNext,
) -> Result<ureq::http::Response<ureq::Body>, ureq::Error> {
    let (status, body) = CLIENT_REPLY.take().ok_or(ureq::Error::ConnectionFailed)?;
    Ok(ureq::http::Response::builder()
        .status(status)
        .header("retry-after", "120")
        .body(ureq::Body::builder().data(body))?)
}

#[test]
fn the_network_client_applies_the_quota_rule_to_the_requested_url() {
    let body = json!({"error":{"errors":[{"domain":"usageLimits","reason":"rateLimitExceeded"}]}})
        .to_string();
    for (provider, url, expected) in [
        (
            Provider::Google,
            "https://www.googleapis.com/calendar/v3/users/me/calendarList",
            Error::RateLimited(120),
        ),
        (
            Provider::Google,
            "https://www.googleapis.com/oauth2/v3/userinfo",
            Error::Authentication,
        ),
        (
            Provider::Microsoft,
            "https://graph.microsoft.com/v1.0/me/calendars",
            Error::Authentication,
        ),
    ] {
        CLIENT_REPLY.set(Some((403, body.clone())));
        let reply = oauth::Network
            .get(provider, url, "fictional-access")
            .unwrap();
        assert_eq!(oauth::success(reply), Err(expected), "{url}");
    }
}

#[test]
fn microsoft_cached_access_syncs_without_a_refresh() {
    let script = Script::with(vec![
        json!({"value":[{"id":"fictional-calendar","name":"Fictional planning"}]}),
        json!({"value":[{"id":"evt-1","subject":"Fictional orchard review","start":{"dateTime":"2026-11-29T10:00:00.0000000","timeZone":"UTC"},"end":{"dateTime":"2026-11-29T11:00:00.0000000","timeZone":"UTC"}}]}),
    ]);
    let (h, _, _) = fixture(script.clone());
    let id = prepared_account(&h, Provider::Microsoft, "Fictional person");
    h.sync_auto(&id, PREPARE_AT).unwrap();
    assert!(script.posts.lock().unwrap().is_empty());
    assert_eq!(script.urls.lock().unwrap().len(), 2);
    let status = h.status().unwrap();
    assert_eq!(
        serde_json::to_value(status.accounts[0].state).unwrap(),
        "ready"
    );
    assert_eq!(status.events.len(), 1);
}

#[test]
fn microsoft_cached_access_401_does_not_enter_the_google_retry() {
    // Replies that would let a refresh and replay succeed if one were tried.
    let script = scripted(vec![
        (401, Value::Null),
        (
            200,
            json!({"token_type":"Bearer","access_token":"fresh","refresh_token":"rotated","expires_in":3600}),
        ),
        (200, json!({"id":"fictional-subject"})),
        (200, json!({"value":[]})),
    ]);
    let (h, store, _) = fixture(script.clone());
    let id = prepared_account(&h, Provider::Microsoft, "Fictional person");
    assert_eq!(h.sync_auto(&id, PREPARE_AT), Err(Error::Authentication));
    assert!(script.posts.lock().unwrap().is_empty());
    assert_eq!(script.urls.lock().unwrap().len(), 1);
    assert_eq!(store.values.lock().unwrap()[&id], "fictional-refresh");
}

/// A fictional repeating event's ID, searched for wherever it must not be.
const REPEATING: &str = "evt-plan-fictional-repeating";
fn occurrence(id: &str, title: &str, hour: u8, repeating: Option<&str>) -> Value {
    let mut event = json!({"id":id,"summary":title,
        "start":{"dateTime":format!("2026-11-30T{hour:02}:00:00Z")},
        "end":{"dateTime":format!("2026-11-30T{hour:02}:30:00Z")}});
    if let Some(repeating) = repeating {
        event["recurringEventId"] = json!(repeating);
    }
    event
}
fn planning_week() -> Value {
    json!({"items":[
        occurrence("occ-1", "Thursday planning", 9, Some(REPEATING)),
        // Moved to another time on its own: Google keeps the repeating ID.
        occurrence("occ-2-moved", "Thursday planning", 16, Some(REPEATING)),
        // A different repeating event with the same title.
        occurrence("other-1", "Thursday planning", 11, Some("evt-other-fictional")),
        occurrence("one-off", "Supplier review", 13, None),
        occurrence("odd", "Thursday planning", 14, Some("evt\u{7}control")),
    ],"nextSyncToken":"first"})
}

#[test]
fn the_repeating_event_is_one_more_field_in_the_same_request_only_while_the_setting_is_on() {
    let s = scripted(vec![
        (200, google_calendars()),
        (200, planning_week()),
        (200, google_calendars()),
        (200, planning_week()),
    ]);
    let (h, _, _) = fixture(s.clone());
    let id = prepared_account(&h, Provider::Google, "fictional.person@northwind.example");
    let fingerprint =
        |event: &str| h.series_fingerprint(Provider::Google, &id, "fictional-calendar", event);

    // Off: the field is not asked for, and one a provider sent anyway is not kept.
    h.sync(&id, PREPARE_AT).unwrap();
    {
        let urls = s.urls.lock().unwrap();
        assert_eq!(urls.len(), 2);
        assert!(urls.iter().all(|url| !url.contains("recurringEventId")));
    }
    assert!(fingerprint("occ-1").is_none());
    assert!(h.series_account_tags().is_empty());

    // On: no request is made by the switch. The next ordinary sync is a full
    // one (the cursor went) and names the field in the same list request.
    h.set_series_hints(true).unwrap();
    assert_eq!(s.urls.lock().unwrap().len(), 2);
    assert!(fingerprint("occ-1").is_none());
    h.sync(&id, PREPARE_AT + 300_000).unwrap();
    {
        let urls = s.urls.lock().unwrap();
        assert_eq!(
            urls.len(),
            4,
            "the calendar list and one event list, as before"
        );
        assert!(urls[3].contains("recurringEventId"));
        assert!(!urls[3].contains("syncToken"));
        assert!(
            urls[3].contains("/events?"),
            "the list request, not one per event"
        );
    }
    assert!(fingerprint("occ-1").is_some());

    // The page's copy of the events never holds the repeating event's ID.
    let status = serde_json::to_string(&h.status().unwrap()).unwrap();
    assert!(!status.contains(REPEATING) && !status.contains("recurring"));

    // Off again: every held ID goes at once, with no request.
    h.set_series_hints(false).unwrap();
    assert!(fingerprint("occ-1").is_none());
    assert_eq!(s.urls.lock().unwrap().len(), 4);
    // They are gone, not hidden: on again, with no sync yet, there is still
    // nothing to make a fingerprint from.
    h.set_series_hints(true).unwrap();
    assert!(fingerprint("occ-1").is_none());
    assert_eq!(s.urls.lock().unwrap().len(), 4);
}

#[test]
fn a_sync_under_way_when_the_setting_changes_keeps_no_event_id_and_no_cursor() {
    // Turned on while a sync asked without the field: its events hold no ID,
    // so the cursor it returned must not stand, or the IDs would never come.
    let s = scripted(vec![
        (200, google_calendars()),
        (200, planning_week()),
        (200, google_calendars()),
        (200, planning_week()),
    ]);
    let (h, _, _) = fixture(s.clone());
    let id = prepared_account(&h, Provider::Google, "fictional.person@northwind.example");
    let host = h.clone();
    *s.during_events.lock().unwrap() = Some(Box::new(move || host.set_series_hints(true).unwrap()));
    h.sync(&id, PREPARE_AT).unwrap();
    assert!(!s.urls.lock().unwrap()[1].contains("recurringEventId"));
    assert!(h
        .series_fingerprint(Provider::Google, &id, "fictional-calendar", "occ-1")
        .is_none());
    h.sync(&id, PREPARE_AT + 300_000).unwrap();
    {
        let urls = s.urls.lock().unwrap();
        assert!(urls[3].contains("recurringEventId"));
        assert!(
            !urls[3].contains("syncToken"),
            "a full read, not a change list"
        );
    }
    assert!(h
        .series_fingerprint(Provider::Google, &id, "fictional-calendar", "occ-1")
        .is_some());

    // Turned off while a sync asked with the field: the IDs it read are not
    // kept, so turning it on again finds none until the next sync.
    let s = scripted(vec![(200, google_calendars()), (200, planning_week())]);
    let (h, _, _) = fixture(s.clone());
    h.set_series_hints(true).unwrap();
    let id = prepared_account(&h, Provider::Google, "fictional.person@northwind.example");
    let host = h.clone();
    *s.during_events.lock().unwrap() =
        Some(Box::new(move || host.set_series_hints(false).unwrap()));
    h.sync(&id, PREPARE_AT).unwrap();
    assert!(s.urls.lock().unwrap()[1].contains("recurringEventId"));
    h.set_series_hints(true).unwrap();
    assert!(h
        .series_fingerprint(Provider::Google, &id, "fictional-calendar", "occ-1")
        .is_none());
}

#[test]
fn an_earlier_on_reads_no_repeating_event_until_the_person_turns_it_on() {
    use crate::calendar_series_commands::{agreed, answer};
    let dir = std::env::temp_dir().join(format!("talkqte-series-agreed-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("settings.json");
    // As #993 wrote it on any save, while on was the default.
    std::fs::write(&file, br#"{"version": 1, "suggestCalendarSeries": true}"#).unwrap();
    let (settings, _) = crate::settings::Store::open(Some(file), false);
    let history = crate::meeting_history::Store::open(None, false);

    // Every answer carries the field although nothing asked for it: Google
    // does not say whether a sync token remembers the `fields` it began with.
    let changed = |id: &str, token: &str| {
        json!({"items":[occurrence(id, "Thursday planning", 9, Some(REPEATING))],
            "nextSyncToken":token})
    };
    let s = scripted(vec![
        (200, google_calendars()),
        (200, planning_week()),
        (200, google_calendars()),
        (200, changed("occ-3", "second")),
        (200, google_calendars()),
        (200, planning_week()),
        (200, google_calendars()),
        (200, changed("occ-1", "third")),
    ]);
    let (h, _, _) = fixture(s.clone());
    let id = prepared_account(&h, Provider::Google, "fictional.person@northwind.example");
    let held = |event: &str| {
        h.series_fingerprint(Provider::Google, &id, "fictional-calendar", event)
            .is_some()
    };
    let asked = |n: usize| {
        let url = s.urls.lock().unwrap()[n].clone();
        (url.contains("recurringEventId"), url.contains("syncToken"))
    };

    // The first sync after launch, before the saved setting is applied, and
    // an incremental one after it.
    h.sync(&id, PREPARE_AT).unwrap();
    h.set_series_hints(agreed(&settings)).unwrap();
    h.sync(&id, PREPARE_AT + 300_000).unwrap();
    assert_eq!((asked(1), asked(3)), ((false, false), (false, true)));
    assert!(!held("occ-1") && !held("occ-3"));
    assert!(h.series_account_tags().is_empty());

    // Turned on: what those answers carried was not kept, and the next sync
    // reads the window in full with the field.
    answer(&history, &settings, true).unwrap();
    h.set_series_hints(agreed(&settings)).unwrap();
    assert!(!held("occ-1") && !held("occ-3"));
    h.sync(&id, PREPARE_AT + 600_000).unwrap();
    assert_eq!(asked(5), (true, false));
    assert!(held("occ-1"));

    // Turned off: the token made with the field is not used again, and an
    // answer that carries it anyway leaves nothing.
    answer(&history, &settings, false).unwrap();
    h.set_series_hints(agreed(&settings)).unwrap();
    h.sync(&id, PREPARE_AT + 900_000).unwrap();
    assert_eq!(asked(7), (false, false));
    h.set_series_hints(true).unwrap();
    assert!(!held("occ-1"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn only_occurrences_of_one_repeating_event_share_a_fingerprint_never_a_repeated_title() {
    let s = scripted(vec![
        (200, google_calendars()),
        (200, planning_week()),
        (200, google_calendars()),
        (200, planning_week()),
    ]);
    let (h, _, disk) = fixture(s);
    h.set_series_hints(true).unwrap();
    let id = prepared_account(&h, Provider::Google, "fictional.person@northwind.example");
    h.sync(&id, PREPARE_AT).unwrap();
    let fingerprint = |account: &str, event: &str| {
        h.series_fingerprint(Provider::Google, account, "fictional-calendar", event)
    };

    let first = fingerprint(&id, "occ-1").expect("an occurrence of a repeating event");
    // A moved occurrence counts with the others.
    assert_eq!(fingerprint(&id, "occ-2-moved").as_ref(), Some(&first));
    // Same title, same calendar, another repeating event: never the same.
    let other = fingerprint(&id, "other-1").unwrap();
    assert_ne!(other, first);
    assert_eq!(other.account(), first.account());
    // A one-off event, an ID that is not a plain one, an unknown event, Outlook.
    assert!(fingerprint(&id, "one-off").is_none());
    assert!(fingerprint(&id, "odd").is_none());
    assert!(fingerprint(&id, "missing").is_none());
    assert!(h
        .series_fingerprint(Provider::Microsoft, &id, "fictional-calendar", "occ-1")
        .is_none());

    // Two shortened hashes that hold no ID, and print as nothing.
    let hex = |s: &str, len: usize| s.len() == len && s.bytes().all(|b| b.is_ascii_hexdigit());
    assert!(hex(first.event(), 32) && hex(first.account(), 16));
    assert_eq!(first.account(), SeriesFingerprint::account_tag(&id));
    assert_eq!(format!("{first:?}"), "SeriesFingerprint(..)");
    // The title is no part of it: the same IDs under any title give it again.
    assert_eq!(
        SeriesFingerprint::of(Provider::Google, &id, "fictional-calendar", REPEATING),
        first
    );

    // The same event through a second account is a different fingerprint.
    let op = h.begin_connect(Provider::Google).unwrap();
    h.finish_connect(
        &op,
        "fictional-second-subject",
        "fictional.other@northwind.example".into(),
        vec![calendar()],
        tokens(PREPARE_AT),
    )
    .unwrap();
    h.cancel_connect().unwrap();
    let second = h.status().unwrap().accounts.last().unwrap().id.clone();
    h.select(&second, &["fictional-calendar".into()]).unwrap();
    h.sync(&second, PREPARE_AT).unwrap();
    let through_second = fingerprint(&second, "occ-1").unwrap();
    // The event hash is what records are matched on: it alone must differ.
    assert_ne!(through_second.event(), first.event());
    assert_ne!(through_second.account(), first.account());
    // The same repeating event ID on another calendar of the same account is
    // a different event hash too, under the same account tag.
    let on_second_calendar = SeriesFingerprint::of(
        Provider::Google,
        &id,
        "fictional-second-calendar",
        REPEATING,
    );
    assert_ne!(on_second_calendar.event(), first.event());
    assert_eq!(on_second_calendar.account(), first.account());
    assert_eq!(h.series_account_tags().len(), 2);

    // An account being disconnected gives no fingerprint, even from event
    // copies it still held.
    h.disable_keeping_copies_for_test(&second);
    assert!(fingerprint(&second, "occ-1").is_none());
    assert!(h.series_account_tags() == vec![first.account().to_owned()]);

    // Disconnect whose write fails: that account's events and tag are gone at once.
    disk.fail.store(true, Ordering::SeqCst);
    assert!(h.disconnect(&id).is_err());
    assert!(fingerprint(&id, "occ-1").is_none());
    assert!(h.series_account_tags().is_empty());
}
