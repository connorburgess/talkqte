//! A command the page calls works in a built app only if it is in three
//! places: the handler list (`src/lib.rs`), the command list in `build.rs`,
//! and a window's capability file. Miss the last two and the built app
//! refuses the call, while the browser tests still pass because their
//! stand-in answers every command. These checks read the four sources as
//! text and fail when they disagree.
//!
//! Both windows load the same page bundle, so which window makes a call is
//! not decided here: a command the page names must be allowed for the
//! notebook or the companion. What the companion may call is pinned in
//! `privacy_boundaries.rs`.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

/// Commands in the handler list that no window may call, on purpose. Each
/// needs its reason. The page may name one (to be ready for it), and the
/// built app refuses the call.
const CLOSED: &[(&str, &str)] = &[
    (
        "marks_draft_scope",
        "reviews the lines a follow-up drafted from marks would send; its \
         screen is not built, so no window may call it until that change \
         allows it",
    ),
    (
        "draft_from_marks",
        "sends the lines around marks to a provider; its screen is not \
         built, so no window may call it until that change allows it",
    ),
];

/// Commands allowed outside the capability files. Each needs its reason.
const ALLOWED_AT_STARTUP: &[(&str, &str)] = &[(
    "application_audio",
    "only macOS and Windows builds have it: build.rs adds the command there \
     and application_audio_host allows it for the notebook at startup",
)];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).to_path_buf()
}

fn read(relative: &str) -> String {
    let path = root().join(relative);
    std::fs::read_to_string(&path).unwrap_or_else(|_| panic!("readable {}", path.display()))
}

fn names(list: &[(&str, &str)]) -> BTreeSet<String> {
    list.iter()
        .map(|(name, reason)| {
            assert!(!reason.trim().is_empty(), "{name} needs a reason");
            name.to_string()
        })
        .collect()
}

fn is_command_name(text: &str) -> bool {
    !text.is_empty()
        && text
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// The commands the app answers: the last path segment of every entry in
/// the app's `generate_handler!` list, which is the longest one in the file
/// (tests build short ones).
fn handlers() -> BTreeSet<String> {
    let source = read("src/lib.rs");
    let open = "generate_handler![";
    let list = source
        .match_indices(open)
        .map(|(at, _)| {
            let rest = &source[at + open.len()..];
            &rest[..rest.find("])").expect("the handler list closes")]
        })
        .max_by_key(|list| list.len())
        .expect("a handler list");
    let found: BTreeSet<String> = list
        .lines()
        .map(|line| line.split("//").next().unwrap_or("").trim())
        .filter(|line| !line.is_empty() && !line.starts_with("#["))
        .map(|line| {
            let name = line.trim_end_matches(',').rsplit("::").next().unwrap_or("");
            assert!(is_command_name(name), "unreadable handler entry: {line}");
            name.to_string()
        })
        .collect();
    assert!(found.len() > 100, "the app's handler list was not found");
    found
}

/// The commands `build.rs` gives the release app's manifest. Only a command
/// here can be allowed for a window at all.
fn manifest() -> BTreeSet<String> {
    let source = read("build.rs");
    let open = "with_development_commands(&[";
    let at = source.rfind(open).expect("the command list in build.rs");
    let rest = &source[at + open.len()..];
    let list = &rest[..rest.find("])").expect("the command list closes")];
    let found: BTreeSet<String> = list
        .split('"')
        .skip(1)
        .step_by(2)
        .map(|name| {
            assert!(is_command_name(name), "unreadable command: {name}");
            name.to_string()
        })
        .collect();
    assert!(found.len() > 100, "the command list was not found");
    found
}

/// For each capability file, the windows it covers and the app commands it
/// allows (`allow-some-command` allows `some_command`).
fn allowed_by_window() -> BTreeMap<String, BTreeSet<String>> {
    let mut by_window: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let folder = root().join("capabilities");
    for entry in std::fs::read_dir(&folder).expect("the capabilities folder") {
        let path = entry.expect("a capability file").path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let file: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).expect("readable capability"))
                .expect("valid JSON");
        let strings = |key: &str| -> Vec<String> {
            file[key]
                .as_array()
                .unwrap_or_else(|| panic!("{key} in {}", path.display()))
                .iter()
                .map(|value| value.as_str().expect("a string").to_string())
                .collect()
        };
        let commands: BTreeSet<String> = strings("permissions")
            .iter()
            // `core:…` permissions belong to Tauri, not to an app command.
            .filter(|permission| !permission.contains(':'))
            .map(|permission| {
                permission
                    .strip_prefix("allow-")
                    .unwrap_or_else(|| panic!("unexpected permission {permission}"))
                    .replace('-', "_")
            })
            .collect();
        for window in strings("windows") {
            by_window
                .entry(window)
                .or_default()
                .extend(commands.clone());
        }
    }
    by_window
}

fn allowed_anywhere() -> BTreeSet<String> {
    let mut all: BTreeSet<String> = allowed_by_window().into_values().flatten().collect();
    all.extend(names(ALLOWED_AT_STARTUP));
    all
}

/// The page's own source files: `src/**/*.ts(x)`, without its unit tests.
fn page_sources() -> Vec<(String, String)> {
    fn walk(folder: &Path, out: &mut Vec<(String, String)>) {
        for entry in std::fs::read_dir(folder).expect("a readable folder") {
            let path = entry.expect("an entry").path();
            let name = path.file_name().unwrap().to_string_lossy().to_string();
            if path.is_dir() {
                walk(&path, out);
            } else if (name.ends_with(".ts") || name.ends_with(".tsx"))
                && !name.contains(".test.")
                && !name.contains(".spec.")
            {
                let text = std::fs::read_to_string(&path).expect("readable source");
                out.push((format!("src/…/{name}"), text));
            }
        }
    }
    let mut out = Vec::new();
    walk(&root().join("../src"), &mut out);
    assert!(out.len() > 50, "the page's source was not found");
    out
}

/// The name in each `invoke('name', …)` or `invoke<T>('name', …)` call. A
/// call that passes a variable is covered by `quoted` instead.
fn invoked(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    for (at, _) in text.match_indices("invoke") {
        let before = text[..at].chars().next_back();
        if before.is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '.') {
            continue;
        }
        let mut rest = text[at + "invoke".len()..].trim_start();
        if rest.starts_with('<') {
            let mut depth = 0i32;
            let mut end = None;
            let mut previous = ' ';
            for (index, c) in rest.char_indices() {
                match c {
                    '<' => depth += 1,
                    // `=>` in a function type closes nothing.
                    '>' if previous != '=' => {
                        depth -= 1;
                        if depth == 0 {
                            end = Some(index + 1);
                            break;
                        }
                    }
                    ';' => break,
                    _ => {}
                }
                previous = c;
            }
            let Some(end) = end else { continue };
            rest = rest[end..].trim_start();
        }
        let Some(rest) = rest.strip_prefix('(') else {
            continue;
        };
        let rest = rest.trim_start();
        let Some(quote) = rest.chars().next().filter(|c| "'\"`".contains(*c)) else {
            continue;
        };
        if let Some(end) = rest[1..].find(quote) {
            found.push(rest[1..1 + end].to_string());
        }
    }
    found
}

/// Whether the text holds `name` as a whole quoted string. This also finds a
/// command passed through a helper, such as `bridge.command('merge_speaker')`.
fn quoted(text: &str, name: &str) -> bool {
    ['\'', '"', '`']
        .iter()
        .any(|quote| text.contains(&format!("{quote}{name}{quote}")))
}

#[test]
fn every_command_the_app_answers_is_allowed_for_a_window_or_closed_on_purpose() {
    let handlers = handlers();
    let manifest = manifest();
    let allowed = allowed_anywhere();
    let closed = names(CLOSED);
    let at_startup = names(ALLOWED_AT_STARTUP);

    let stale: Vec<_> = closed
        .union(&at_startup)
        .filter(|name| !handlers.contains(*name))
        .collect();
    assert!(stale.is_empty(), "listed here but not a command: {stale:?}");
    let both: Vec<_> = closed.intersection(&allowed).collect();
    assert!(
        both.is_empty(),
        "closed, yet allowed for a window: {both:?}"
    );

    let unlisted: Vec<_> = handlers
        .iter()
        .filter(|name| !manifest.contains(*name))
        .filter(|name| !closed.contains(*name) && !at_startup.contains(*name))
        .collect();
    assert!(
        unlisted.is_empty(),
        "in the handler list but not in build.rs, so the built app refuses \
         them. Add each to build.rs and to a capability file, or to CLOSED \
         with its reason: {unlisted:?}"
    );
    let unreachable: Vec<_> = handlers
        .iter()
        .filter(|name| !allowed.contains(*name) && !closed.contains(*name))
        .collect();
    assert!(
        unreachable.is_empty(),
        "no window is allowed to call these, so the built app refuses them. \
         Add each to a capability file, or to CLOSED with its reason: \
         {unreachable:?}"
    );
}

#[test]
fn every_command_listed_or_allowed_exists() {
    let handlers = handlers();
    let manifest = manifest();

    let no_handler: Vec<_> = manifest.difference(&handlers).collect();
    assert!(
        no_handler.is_empty(),
        "in build.rs but not in the handler list: {no_handler:?}"
    );
    // Tauri's build also refuses a permission for a command that build.rs
    // does not list; this says so before a full build does.
    for (window, commands) in allowed_by_window() {
        let unknown: Vec<_> = commands.difference(&manifest).collect();
        assert!(
            unknown.is_empty(),
            "allowed for the {window} window but not in build.rs: {unknown:?}"
        );
    }
}

#[test]
fn every_command_the_page_calls_exists_and_is_allowed_for_a_window() {
    let handlers = handlers();
    let allowed = allowed_anywhere();
    let closed = names(CLOSED);
    let mut unknown = BTreeSet::new();
    let mut refused = BTreeSet::new();
    let mut calls = 0;

    for (path, text) in page_sources() {
        for name in invoked(&text) {
            calls += 1;
            if !handlers.contains(&name) {
                unknown.insert(format!("{name} ({path})"));
            }
        }
        for name in &handlers {
            if quoted(&text, name) && !allowed.contains(name) && !closed.contains(name) {
                refused.insert(format!("{name} ({path})"));
            }
        }
    }
    assert!(calls > 100, "the page's invoke calls were not found");
    assert!(
        unknown.is_empty(),
        "the page calls commands the app does not answer: {unknown:?}"
    );
    assert!(
        refused.is_empty(),
        "the page names commands no window may call, so the built app \
         refuses them: {refused:?}"
    );
}

#[test]
fn text_from_a_shared_screen_is_for_the_notebook_alone() {
    let by_window = allowed_by_window();
    for name in [
        "remove_kept_screens",
        "session_screens",
        "remove_session_screens",
        "screen_reading_status",
        "allow_screen_reading",
        "set_screen_reading",
        "open_screen_reading_settings",
        "stop_screen_reading",
    ] {
        let windows: Vec<_> = by_window
            .iter()
            .filter(|(_, commands)| commands.contains(name))
            .map(|(window, _)| window.as_str())
            .collect();
        assert_eq!(windows, ["main"], "{name}");
    }
}

/// The switches for meetings that AI apps may read are pressed in the
/// notebook: in Settings and on a kept meeting. The companion is on screen
/// during a call and must not be able to share anything.
#[test]
fn sharing_meetings_with_ai_apps_is_for_the_notebook_alone() {
    let by_window = allowed_by_window();
    for name in [
        "meetings_for_ai_apps_status",
        "set_meetings_for_ai_apps",
        "set_kept_meeting_shared_with_ai_apps",
    ] {
        let windows: Vec<_> = by_window
            .iter()
            .filter(|(_, commands)| commands.contains(name))
            .map(|(window, _)| window.as_str())
            .collect();
        assert_eq!(windows, ["main"], "{name}");
    }
}

#[test]
fn invoke_calls_are_read_in_each_form_the_page_uses() {
    let text = "await invoke('snapshot');\n\
                invoke<Map<string, () => Item[]>>(\n  'context_items',\n);\n\
                return invoke<void>(name, args);\n\
                bridge.command(\"merge_speaker\", {});\n\
                reinvoke('not_a_call'); host.invoke('nor_this');";
    assert_eq!(invoked(text), ["snapshot", "context_items"]);
    assert!(quoted(text, "merge_speaker"));
    assert!(!quoted(text, "speaker"));
}
