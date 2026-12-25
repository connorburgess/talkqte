//! The one-press check in Settings: what does Chrome expose of a Google Meet
//! call to an outside app? It reads the page in Chrome's front window twice,
//! a few seconds apart, and reports whether a name the person typed is there,
//! whether anything changed between the readings, and how long each took.
//!
//! Both readings live inside [`run`] and are dropped when it returns. The
//! [`Findings`] hold numbers and role identifiers only: no text from the
//! window, and not the name that was typed. Nothing is written, logged or
//! sent, and nothing here starts by itself.

use super::{assumed, find_page, read, Attribute, Cancelled, Node, Reading, PROBE, READ};
use serde::Serialize;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Time between the two readings, in which the person changes who talks.
pub const PAUSE: Duration = Duration::from_secs(8);
/// Longest name to look for, in characters.
pub const MAX_NAME_CHARS: usize = 80;
/// Roles listed for the name; the rest are left out.
pub const MAX_ROLES: usize = 8;

/// Whether this app may read other apps' windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    Granted,
    NotGranted,
    /// Not this platform.
    Unavailable,
}

/// Why no window could be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoWindow {
    ChromeNotRunning,
    NoWindow,
    /// The system would not take the time limit on each request, so no
    /// request was made.
    NoTimeLimit,
}

/// The platform side: permission and Chrome's front window.
pub trait Backend {
    type Window: Node + Clone;
    /// Asks nothing of the person.
    fn access(&self) -> Access;
    /// Chrome's front window, without reading anything in it. The adapter
    /// puts its time limit on each request before it makes the first one.
    fn chrome_window(&self) -> Result<Self::Window, NoWindow>;
}

/// Where the check is, for the notebook's status line. Carries no content.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Phase {
    First,
    Pause,
    Second,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadingStats {
    pub elements: u32,
    pub texts: u32,
    pub millis: u32,
    /// Requests to Chrome that failed or timed out. What they would have
    /// returned is missing from the reading.
    pub failed: u32,
    /// False when the reading stopped at a limit or a request failed.
    pub complete: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RoleCount {
    pub role: String,
    pub count: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NameFindings {
    /// Text items containing the name, in each reading.
    pub first: u32,
    pub second: u32,
    /// Of those, in either reading: the name alone, or with other words.
    pub alone: u32,
    pub with_other_words: u32,
    /// Which kinds of element carried it, most frequent first.
    pub roles: Vec<RoleCount>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Changes {
    /// Text items in the second reading that the first did not have.
    pub appeared: u32,
    /// Text items in the first reading that the second did not have.
    pub disappeared: u32,
    /// Of both, those containing the name.
    pub with_name: u32,
}

/// What the untested guess at Meet's layout made of the readings.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Guess {
    pub tiles: u32,
    pub speaking_first: u32,
    pub speaking_second: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Findings {
    pub first: ReadingStats,
    pub second: ReadingStats,
    pub name: NameFindings,
    pub changes: Changes,
    pub guess: Guess,
}

/// How a check ended.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "outcome", rename_all = "camelCase")]
pub enum Outcome {
    Read(Findings),
    /// The Accessibility permission is not held. Nothing was read.
    PermissionNeeded,
    ChromeNotRunning,
    NoWindow,
    /// Chrome's front window gave no web page element within the probe's
    /// limits. No text was read.
    NoPage,
    /// The page was found, but Chrome gave no address for it, so it cannot
    /// be told from any other page. Its text was not read.
    NoPageAddress,
    /// The page is not on Google Meet. Its text was not read.
    NotMeet,
    /// The time limit on requests could not be set. Nothing was read.
    NoTimeLimit,
    Unavailable,
    Cancelled,
}

/// The name to look for, as typed: trimmed, one to [`MAX_NAME_CHARS`]
/// characters, no control characters.
pub fn clean_name(raw: &str) -> Result<String, String> {
    let name = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty()
        || name.chars().count() > MAX_NAME_CHARS
        || name.chars().any(char::is_control)
    {
        return Err("Enter a name shown in the call, up to 80 characters.".into());
    }
    Ok(name)
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

fn stats(reading: &Reading) -> ReadingStats {
    ReadingStats {
        elements: count(reading.elements),
        texts: count(reading.items.len()),
        millis: u32::try_from(reading.elapsed.as_millis()).unwrap_or(u32::MAX),
        failed: count(reading.failed),
        complete: reading.complete,
    }
}

type Key<'a> = (&'a str, Attribute, &'a str);

fn tally(reading: &Reading) -> BTreeMap<Key<'_>, u32> {
    let mut seen = BTreeMap::new();
    for item in &reading.items {
        *seen
            .entry((item.role.as_str(), item.attribute, item.text.as_str()))
            .or_insert(0) += 1;
    }
    seen
}

/// Compares two readings. `name` is already cleaned.
pub fn compare(first: &Reading, second: &Reading, name: &str) -> Findings {
    let wanted = name.to_lowercase();
    let has_name = |text: &str| text.to_lowercase().contains(&wanted);

    let mut found = NameFindings::default();
    let mut roles: BTreeMap<&str, u32> = BTreeMap::new();
    for (reading, total) in [(first, &mut found.first), (second, &mut found.second)] {
        for item in reading.items.iter().filter(|item| has_name(&item.text)) {
            *total += 1;
            if item.text.to_lowercase() == wanted {
                found.alone += 1;
            } else {
                found.with_other_words += 1;
            }
            *roles.entry(item.role.as_str()).or_insert(0) += 1;
        }
    }
    let mut roles: Vec<RoleCount> = roles
        .into_iter()
        .map(|(role, count)| RoleCount {
            role: role.to_string(),
            count,
        })
        .collect();
    roles.sort_by(|a, b| b.count.cmp(&a.count).then(a.role.cmp(&b.role)));
    roles.truncate(MAX_ROLES);
    found.roles = roles;

    let (before, after) = (tally(first), tally(second));
    let mut changes = Changes::default();
    for (key, n) in &after {
        let more = n.saturating_sub(before.get(key).copied().unwrap_or(0));
        changes.appeared += more;
        if has_name(key.2) {
            changes.with_name += more;
        }
    }
    for (key, n) in &before {
        let fewer = n.saturating_sub(after.get(key).copied().unwrap_or(0));
        changes.disappeared += fewer;
        if has_name(key.2) {
            changes.with_name += fewer;
        }
    }

    let (tiles_first, tiles_second) = (assumed::tiles(first), assumed::tiles(second));
    let speaking = |tiles: &[assumed::Tile]| count(tiles.iter().filter(|t| t.speaking).count());
    Findings {
        first: stats(first),
        second: stats(second),
        name: found,
        changes,
        guess: Guess {
            tiles: count(tiles_first.len().max(tiles_second.len())),
            speaking_first: speaking(&tiles_first),
            speaking_second: speaking(&tiles_second),
        },
    }
}

/// A check that ended without findings.
struct Refused(Outcome);

impl From<Cancelled> for Refused {
    fn from(_: Cancelled) -> Self {
        Refused(Outcome::Cancelled)
    }
}

/// One reading of the page in Chrome's front window, refused before any of
/// its text is read unless the page's address is on Google Meet. The rest
/// of the window (other tabs' titles, the address bar, bookmarks) is never
/// read.
fn read_call<B: Backend>(backend: &B, cancel: &AtomicBool) -> Result<Reading, Refused> {
    let window = backend.chrome_window().map_err(|none| {
        Refused(match none {
            NoWindow::ChromeNotRunning => Outcome::ChromeNotRunning,
            NoWindow::NoWindow => Outcome::NoWindow,
            NoWindow::NoTimeLimit => Outcome::NoTimeLimit,
        })
    })?;
    let Some(page) = find_page(window, &PROBE, cancel)? else {
        return Err(Refused(Outcome::NoPage));
    };
    let Some(url) = page.url.as_deref() else {
        return Err(Refused(Outcome::NoPageAddress));
    };
    if !assumed::is_meet(url) {
        return Err(Refused(Outcome::NotMeet));
    }
    let mut reading = read(page.element.clone(), &READ, cancel)?;
    // Counted from the window's first request, the search for the page
    // included. A request that failed took its answer with it, so the
    // reading is not whole.
    reading.failed = page.element.failures();
    if reading.failed > 0 {
        reading.complete = false;
    }
    Ok(reading)
}

fn wait(pause: Duration, cancel: &AtomicBool) -> Result<(), Cancelled> {
    let until = Instant::now() + pause;
    loop {
        if cancel.load(Ordering::Acquire) {
            return Err(Cancelled);
        }
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Ok(());
        }
        std::thread::sleep(left.min(Duration::from_millis(50)));
    }
}

/// Runs the whole check. `name` is already cleaned. `phase` is told where
/// the check is; it receives no content.
pub fn run<B: Backend>(
    backend: &B,
    name: &str,
    pause: Duration,
    cancel: &AtomicBool,
    phase: &dyn Fn(Phase),
) -> Outcome {
    match backend.access() {
        Access::Unavailable => return Outcome::Unavailable,
        Access::NotGranted => return Outcome::PermissionNeeded,
        Access::Granted => {}
    }
    let steps = || -> Result<Findings, Refused> {
        phase(Phase::First);
        let first = read_call(backend, cancel)?;
        phase(Phase::Pause);
        wait(pause, cancel)?;
        phase(Phase::Second);
        let second = read_call(backend, cancel)?;
        Ok(compare(&first, &second, name))
    };
    match steps() {
        Ok(findings) => Outcome::Read(findings),
        Err(Refused(outcome)) => outcome,
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::meet_names::assumed::fixtures::{call, tile};
    use crate::meet_names::testing::{Asked, Fake};
    use crate::meet_names::WEB_AREA;
    use std::sync::atomic::AtomicUsize;
    use std::sync::{Arc, Mutex};

    /// A fictional Chrome: hands out its windows in turn, the last one again
    /// once they run out.
    pub(crate) struct Chrome {
        pub access: Access,
        pub windows: Result<Vec<Fake>, NoWindow>,
        pub asked_for_window: AtomicUsize,
    }

    impl Chrome {
        pub(crate) fn showing(windows: Vec<Fake>) -> Self {
            Chrome {
                access: Access::Granted,
                windows: Ok(windows),
                asked_for_window: AtomicUsize::new(0),
            }
        }
    }

    impl Backend for Chrome {
        type Window = Fake;
        fn access(&self) -> Access {
            self.access
        }
        fn chrome_window(&self) -> Result<Fake, NoWindow> {
            let reading = self.asked_for_window.fetch_add(1, Ordering::Relaxed);
            let windows = self.windows.clone()?;
            Ok(windows[reading.min(windows.len() - 1)].clone())
        }
    }

    fn check(chrome: &Chrome, name: &str) -> (Outcome, Vec<Phase>) {
        let phases = Mutex::new(Vec::new());
        let outcome = run(
            chrome,
            name,
            Duration::from_millis(5),
            &AtomicBool::new(false),
            &|phase| phases.lock().unwrap().push(phase),
        );
        (outcome, phases.into_inner().unwrap())
    }

    /// Text only a window could have supplied; no finding may carry it.
    pub(crate) const MARKER: &str = "Fictional-Marker-Kestrel";

    pub(crate) fn talking_then_quiet() -> Chrome {
        let chat = || Fake::new("AXStaticText").value(&format!("{MARKER} said in chat"));
        Chrome::showing(vec![
            call(vec![
                tile("Ada Park", true),
                tile("Ben Ortiz", false),
                chat(),
            ]),
            call(vec![
                tile("Ada Park", false),
                tile("Ben Ortiz", false),
                chat(),
            ]),
        ])
    }

    #[test]
    fn two_readings_report_the_name_the_change_and_the_time_as_numbers() {
        let chrome = talking_then_quiet();
        let (outcome, phases) = check(&chrome, "ada park");
        assert_eq!(phases, [Phase::First, Phase::Pause, Phase::Second]);
        let Outcome::Read(found) = outcome else {
            panic!("{outcome:?}");
        };
        // The tile's label and printed name in each reading, plus the
        // speaking marker in the first.
        assert_eq!((found.name.first, found.name.second), (3, 2));
        assert_eq!((found.name.alone, found.name.with_other_words), (4, 1));
        assert_eq!(
            found.name.roles,
            [
                RoleCount {
                    role: "AXGroup".into(),
                    count: 2
                },
                RoleCount {
                    role: "AXStaticText".into(),
                    count: 2
                },
                RoleCount {
                    role: "AXImage".into(),
                    count: 1
                },
            ]
        );
        assert_eq!(
            found.changes,
            Changes {
                appeared: 0,
                disappeared: 1,
                with_name: 1
            }
        );
        assert_eq!(
            found.guess,
            Guess {
                tiles: 2,
                speaking_first: 1,
                speaking_second: 0
            }
        );
        assert!(found.first.complete && found.first.elements > 5);
        assert_eq!(found.first.failed, 0);
        // The speaking tile's label, name and marker, the other tile's label
        // and name, and the chat line. The toolbar and the other tab are
        // outside the page.
        assert_eq!(found.first.texts, 6);
    }

    #[test]
    fn only_the_page_is_read_never_the_rest_of_the_window() {
        use crate::meet_names::assumed::fixtures::OTHER_TAB;
        let asked = Arc::new(Asked::default());
        let window = call(vec![tile("Ben Ortiz", false)]).counted(&asked);
        // The other tab's title holds this name; the page does not.
        assert!(OTHER_TAB.contains("Ada Park"));
        let (outcome, _) = check(&Chrome::showing(vec![window]), "Ada Park");
        let Outcome::Read(found) = outcome else {
            panic!("{outcome:?}");
        };
        assert_eq!((found.name.first, found.name.second), (0, 0));
        // The page, the tile, its name and nothing else: 3 elements, each
        // asked for its three text attributes, in each of two readings.
        assert_eq!(found.first.elements, 3);
        assert_eq!(asked.text.load(Ordering::Relaxed), 18);
    }

    #[test]
    fn a_request_that_failed_is_counted_and_the_reading_is_not_called_whole() {
        let asked = Arc::new(Asked::default());
        let whole = call(vec![tile("Ada Park", true), tile("Ben Ortiz", false)]);
        // In the second reading the request for one tile's contents fails,
        // as it would when Chrome is too busy to answer in time.
        let holed = call(vec![
            tile("Ada Park", true).broken(),
            tile("Ben Ortiz", false),
        ])
        .counted(&asked);
        let (outcome, _) = check(&Chrome::showing(vec![whole, holed]), "Ada Park");
        let Outcome::Read(found) = outcome else {
            panic!("{outcome:?}");
        };
        assert_eq!((found.first.failed, found.first.complete), (0, true));
        assert_eq!((found.second.failed, found.second.complete), (1, false));
        // The texts the failed request took with it still count as gone;
        // the failed count beside them is what says not to trust that.
        assert_eq!(found.changes.disappeared, 2);
    }

    #[test]
    fn the_result_carries_no_text_from_the_window_and_not_the_typed_name() {
        let (outcome, _) = check(&talking_then_quiet(), "Ada Park");
        let json = serde_json::to_string(&outcome).unwrap();
        for text in [
            MARKER, "Ada", "Park", "Ben", "Ortiz", "chat", "Reload", "Meet", "abc-defg",
        ] {
            assert!(!json.contains(text), "{text} in {json}");
        }
        // Everything that is not a digit, a field name or a role identifier
        // would show here.
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        let mut strings = Vec::new();
        fn collect(value: &serde_json::Value, strings: &mut Vec<String>) {
            match value {
                serde_json::Value::String(s) => strings.push(s.clone()),
                serde_json::Value::Array(a) => a.iter().for_each(|v| collect(v, strings)),
                serde_json::Value::Object(o) => o.values().for_each(|v| collect(v, strings)),
                _ => {}
            }
        }
        collect(&value, &mut strings);
        strings.sort();
        assert_eq!(strings, ["AXGroup", "AXImage", "AXStaticText", "read"]);
    }

    #[test]
    fn without_permission_nothing_is_asked_of_chrome() {
        for (access, expected) in [
            (Access::NotGranted, Outcome::PermissionNeeded),
            (Access::Unavailable, Outcome::Unavailable),
        ] {
            let chrome = Chrome {
                access,
                ..talking_then_quiet()
            };
            let (outcome, phases) = check(&chrome, "Ada Park");
            assert_eq!(outcome, expected);
            assert!(phases.is_empty());
            assert_eq!(chrome.asked_for_window.load(Ordering::Relaxed), 0);
        }
    }

    #[test]
    fn a_page_that_is_not_on_meet_is_refused_before_any_text_is_read() {
        let asked = Arc::new(Asked::default());
        let document = Fake::new("AXWindow")
            .title("Fictional salary review - Google Docs - Google Chrome")
            .child(
                Fake::new(WEB_AREA)
                    .url("https://docs.google.com/document/d/fictional")
                    .child(Fake::new("AXStaticText").value(MARKER)),
            )
            .counted(&asked);
        let (outcome, _) = check(&Chrome::showing(vec![document]), "Ada Park");
        assert_eq!(outcome, Outcome::NotMeet);
        assert_eq!(asked.text.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn a_window_title_that_says_meet_does_not_stand_in_for_a_missing_address() {
        // A page with no address, in a window whose title starts with
        // "Meet": any site can choose that title.
        let asked = Arc::new(Asked::default());
        let unnamed = Fake::new("AXWindow")
            .title("Meet - fictional lookalike - Google Chrome")
            .child(Fake::new(WEB_AREA).child(Fake::new("AXStaticText").value(MARKER)))
            .counted(&asked);
        let (outcome, _) = check(&Chrome::showing(vec![unnamed]), "Ada Park");
        assert_eq!(outcome, Outcome::NoPageAddress);
        assert_eq!(asked.text.load(Ordering::Relaxed), 0);

        // No page element at all.
        let asked = Arc::new(Asked::default());
        let bare = Fake::new("AXWindow")
            .title("Meet - Google Chrome")
            .child(Fake::new("AXGroup").child(Fake::new("AXStaticText").value(MARKER)))
            .counted(&asked);
        let (outcome, _) = check(&Chrome::showing(vec![bare]), "Ada Park");
        assert_eq!(outcome, Outcome::NoPage);
        assert_eq!(asked.text.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn no_chrome_no_window_and_a_call_that_left_the_front_each_refuse() {
        for (none, expected) in [
            (NoWindow::ChromeNotRunning, Outcome::ChromeNotRunning),
            (NoWindow::NoWindow, Outcome::NoWindow),
            (NoWindow::NoTimeLimit, Outcome::NoTimeLimit),
        ] {
            let chrome = Chrome {
                windows: Err(none),
                ..talking_then_quiet()
            };
            assert_eq!(check(&chrome, "Ada Park").0, expected);
        }
        // The Meet tab is replaced between the readings: the second refuses
        // and the first is dropped with it.
        let chrome = Chrome::showing(vec![
            call(vec![tile("Ada Park", true)]),
            Fake::new("AXWindow").child(Fake::new(WEB_AREA).url("https://example.com/")),
        ]);
        assert_eq!(check(&chrome, "Ada Park").0, Outcome::NotMeet);
    }

    #[test]
    fn stopping_during_the_pause_ends_the_check_with_nothing() {
        let chrome = talking_then_quiet();
        let cancel = AtomicBool::new(false);
        let started = Instant::now();
        let outcome = run(
            &chrome,
            "Ada Park",
            Duration::from_secs(30),
            &cancel,
            &|phase| {
                if phase == Phase::Pause {
                    cancel.store(true, Ordering::Release);
                }
            },
        );
        assert_eq!(outcome, Outcome::Cancelled);
        assert!(started.elapsed() < Duration::from_secs(2));
        assert_eq!(chrome.asked_for_window.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn the_name_to_look_for_is_bounded() {
        assert_eq!(clean_name("  Ada \t Park ").unwrap(), "Ada Park");
        assert!(clean_name("   ").is_err());
        assert!(clean_name(&"a".repeat(MAX_NAME_CHARS + 1)).is_err());
        assert!(clean_name("Ada\u{0}Park").is_err());
        assert!(clean_name(&"é".repeat(MAX_NAME_CHARS)).is_ok());
    }
}
