//! Which window is the meeting's, from what macOS lists. Pure.
//!
//! One rule for each application, and none for most. A window is read only if
//! it is certain which one it is: no window, or more than one that could be
//! the meeting, and nothing is read. What the rules know of each title is
//! from ordinary use of the apps and not from a check against them; a title
//! that is not as expected means that nothing is read.
//!
//! - **By name.** Google Meet in a browser, and Zoom: the title itself says
//!   that this is the call. A browser's title is that of the tab it shows, so
//!   the title is looked at again around every picture (`super::take`).
//! - **By elimination.** Teams, and three apps that have only call windows:
//!   the title is the meeting's own, so what is left is the meeting. Only
//!   while that app itself holds the microphone.
//! - **Never.** Every other app the call prompt knows (Slack, Discord,
//!   WhatsApp and so on, and FaceTime): its window can be a private chat, and
//!   no title that marks a call is known.

/// Smaller windows are palettes, thumbnails and notices.
const LEAST: (u32, u32) = (400, 300);

/// A window as macOS lists it. `Debug` leaves out the title.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Window {
    pub id: u32,
    pub pid: i32,
    /// The owner's bundle identifier.
    pub owner: String,
    /// None if it has none or it can't be read.
    pub title: Option<String>,
    /// Neither minimised nor on a Space that is not in view.
    pub on_screen: bool,
    /// An ordinary window, not a panel, a menu or the desktop.
    pub ordinary: bool,
    pub size: (u32, u32),
}

impl std::fmt::Debug for Window {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Window({})", self.id)
    }
}

impl Window {
    fn plausible(&self) -> bool {
        self.ordinary && self.size.0 >= LEAST.0 && self.size.1 >= LEAST.1
    }
}

/// The applications the session's call is in, by bundle identifier
/// (`call_prompt::Watcher::live_call`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Call {
    /// Seen to hold the microphone at some time in this session.
    pub known: Vec<String>,
    /// Those that hold it now.
    pub holding: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Choice {
    None,
    One(Window),
    Several,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Rule {
    /// Any browser: the title of a Google Meet call.
    Meet,
    Zoom,
    Teams,
    /// An app whose windows are all calls.
    OnlyCalls,
}

fn rule(owner: &str) -> Option<Rule> {
    Some(match owner {
        "us.zoom.xos" => Rule::Zoom,
        "com.microsoft.teams2" | "com.microsoft.teams" => Rule::Teams,
        "com.cisco.webexmeetingsapp" | "app.tuple.app" | "co.around.Around" => Rule::OnlyCalls,
        _ if crate::call_prompt::kind(owner) == Some(crate::call_prompt::Kind::Browser) => {
            Rule::Meet
        }
        _ => return None,
    })
}

/// Whether a window of `owner` says by its title that it is a call, so that
/// it is enough to have seen `owner` in front during one.
pub(crate) fn named_by_title(owner: &str) -> bool {
    matches!(rule(owner), Some(Rule::Meet | Rule::Zoom))
}

/// The one window of `call` to read, from all that are listed. Also those not
/// on screen count as a second candidate: a minimised meeting beside an open
/// chat must not leave the chat as the only one.
pub(crate) fn choose(windows: &[Window], call: &Call, own_pid: i32) -> Choice {
    let mut found: Vec<&Window> = Vec::new();
    for window in windows {
        if window.pid == own_pid
            || crate::call_prompt::is_self_bundle(&window.owner)
            || !window.plausible()
        {
            continue;
        }
        let Some(rule) = rule(&window.owner) else {
            continue;
        };
        let apps = match rule {
            Rule::Meet | Rule::Zoom => &call.known,
            Rule::Teams | Rule::OnlyCalls => &call.holding,
        };
        if apps.contains(&window.owner) && candidate(rule, window) {
            found.push(window);
        }
    }
    match found[..] {
        [] => Choice::None,
        [one] if one.on_screen && certain(one) => Choice::One(one.clone()),
        [_] => Choice::None,
        _ => Choice::Several,
    }
}

/// Whether `window` could be the meeting.
fn candidate(rule: Rule, window: &Window) -> bool {
    let title = window.title.as_deref();
    match rule {
        Rule::Meet => title.is_some_and(names_meet),
        Rule::Zoom => title.is_some_and(names_zoom),
        // A window without a title is no meeting to read, but if it can be
        // seen it may be the one, and then no other is certain.
        Rule::Teams => title.map_or(window.on_screen, |title| teams(title) != Teams::Main),
        Rule::OnlyCalls => title.is_some() || window.on_screen,
    }
}

/// Whether the only candidate is one by its title.
fn certain(window: &Window) -> bool {
    let Some(title) = window.title.as_deref() else {
        return false;
    };
    rule(&window.owner) != Some(Rule::Teams) || teams(title) == Teams::Meeting
}

/// "Meet - abc-defg-hij", or "Meet - Weekly sync" for a meeting with a name,
/// each with or without the browser's own name after it. Any site can choose
/// such a title. So a name is taken only if nothing follows it: "Meet - notes
/// - Google Docs" is a document.
fn names_meet(title: &str) -> bool {
    const DASHES: [&str; 3] = [" - ", " \u{2013} ", " \u{2014} "];
    let Some(rest) = DASHES
        .iter()
        .find_map(|dash| title.trim().strip_prefix("Meet")?.strip_prefix(dash))
    else {
        return false;
    };
    let mut parts = vec![rest];
    for dash in DASHES {
        parts = parts.iter().flat_map(|part| part.split(dash)).collect();
    }
    if meeting_code(parts[0].trim()) {
        return true;
    }
    // Chrome can add the profile's name after its own.
    let browser = parts.iter().position(|part| BROWSER_NAMES.contains(part));
    let named = &parts[..browser.unwrap_or(parts.len())];
    matches!(named, [name] if !name.trim().is_empty()
        && !name.contains('|')
        && !name.trim().starts_with("Google "))
}

const BROWSER_NAMES: &[&str] = &[
    "Google Chrome",
    "Safari",
    "Arc",
    "Mozilla Firefox",
    "Microsoft Edge",
    "Microsoft\u{200b} Edge",
    "Brave",
    "Vivaldi",
    "Opera",
    "Zen Browser",
    "Dia",
];

/// "abc-defg-hij".
fn meeting_code(text: &str) -> bool {
    let parts: Vec<&str> = text.split('-').collect();
    matches!(parts[..], [a, b, c] if (a.len(), b.len(), c.len()) == (3, 4, 3))
        && text.bytes().all(|b| b.is_ascii_lowercase() || b == b'-')
}

/// "Zoom Meeting", "Zoom Meeting 40-Minutes", "Zoom Webinar". Not "Zoom
/// Workplace", the app's main window, and not "Chat".
fn names_zoom(title: &str) -> bool {
    ["Zoom Meeting", "Zoom Webinar"].iter().any(|name| {
        title
            .trim()
            .strip_prefix(name)
            .is_some_and(|rest| !rest.starts_with(char::is_alphanumeric))
    })
}

#[derive(PartialEq, Eq)]
enum Teams {
    /// The main window, in one of its sections.
    Main,
    /// "Weekly sync | Microsoft Teams". A chat in its own window has this
    /// form too; beside a meeting that makes two.
    Meeting,
    Unknown,
}

fn teams(title: &str) -> Teams {
    const SECTIONS: &[&str] = &[
        "activity",
        "apps",
        "approvals",
        "assignments",
        "calendar",
        "calls",
        "chat",
        "communities",
        "copilot",
        "files",
        "new chat",
        "onedrive",
        "people",
        "planner",
        "search",
        "settings",
        "shifts",
        "teams",
        "teams and channels",
    ];
    let parts: Vec<String> = title
        .split('|')
        .map(|part| part.trim().to_lowercase())
        .collect();
    if parts.iter().any(|part| SECTIONS.contains(&part.as_str())) {
        return Teams::Main;
    }
    match &parts[..] {
        [name, app] if !name.is_empty() && app == "microsoft teams" => Teams::Meeting,
        _ => Teams::Unknown,
    }
}
