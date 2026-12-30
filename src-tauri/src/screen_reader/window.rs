//! Which window is the meeting's, from what macOS lists. Pure.
//!
//! Two kinds of window are read, each only while its own title says that it
//! is the call: Google Meet in a browser whose tabs and address stand across
//! the top (`page` then keeps the page's text alone), and Zoom. No window, or
//! more than one with such a title, and nothing is read. What the rules know
//! of each title is from ordinary use of the apps and not from a check
//! against them; a title that is not as expected means that nothing is read.
//!
//! No other app is read. In Teams a chat in its own window has a title of the
//! same form as a meeting, and for the rest no title that marks a call is
//! known, so what is read could be a private chat. Browsers that can keep
//! tabs, the address or chats at the side (Arc, Zen, Dia, Vivaldi, Opera) are
//! left out as well.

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
    /// In points.
    pub size: (u32, u32),
}

impl std::fmt::Debug for Window {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Window({})", self.id)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Choice {
    None,
    One(Window),
    Several,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum App {
    Zoom,
    Safari,
    /// Chrome, Edge, Brave or Firefox: tabs on top, the address below them.
    TabsOnTop,
}

/// The apps that are read, by bundle identifier.
pub(crate) fn app(owner: &str) -> Option<App> {
    Some(match owner {
        "us.zoom.xos" => App::Zoom,
        "com.apple.Safari" => App::Safari,
        "com.google.Chrome"
        | "com.microsoft.edgemac"
        | "com.brave.Browser"
        | "org.mozilla.firefox" => App::TabsOnTop,
        _ => return None,
    })
}

/// The one window to read, from all that are listed. `call` has the apps seen
/// in the session's call (`call_prompt::Watcher::live_call`). A window that
/// is not on screen is never read, but counts as a second one.
pub(crate) fn choose(windows: &[Window], call: &[String], own_pid: i32) -> Choice {
    let mut found = windows.iter().filter(|window| {
        window.pid != own_pid
            && window.ordinary
            && window.size.0 >= LEAST.0
            && window.size.1 >= LEAST.1
            && call.contains(&window.owner)
            && names_call(window)
    });
    match (found.next(), found.next()) {
        (Some(one), None) if one.on_screen => Choice::One(one.clone()),
        (Some(_), Some(_)) => Choice::Several,
        _ => Choice::None,
    }
}

fn names_call(window: &Window) -> bool {
    let Some(title) = window.title.as_deref() else {
        return false;
    };
    match app(&window.owner) {
        Some(App::Zoom) => names_zoom(title),
        Some(App::Safari | App::TabsOnTop) => names_meet(title),
        None => false,
    }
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
    "Mozilla Firefox",
    "Microsoft Edge",
    "Microsoft\u{200b} Edge",
    "Brave",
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
