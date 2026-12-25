//! Reading the names a Google Meet call shows in Chrome, through the
//! accessibility tree Chrome gives other apps. This module is the boundary
//! and the bounded walk; it knows nothing about macOS or about how Meet lays
//! out its page.
//!
//! - [`Node`] is what a platform adapter supplies for one element
//!   (`meet_names_macos.rs`; other platforms have none and report
//!   unavailable).
//! - [`find_page`] looks for the web page inside a window by role alone and
//!   returns its address. It never asks for an element's text, so a window
//!   that is not a Meet call is refused before any of its text is read.
//! - [`read`] collects the window's accessible text, within [`Limits`] on
//!   elements, depth, children, characters, bytes and time, and stops when
//!   cancelled. It keeps no state: a [`Reading`] lives only as long as its
//!   caller holds it.
//! - [`assumed`] holds every guess about Meet's own structure, in one small
//!   file to replace once a real call has been looked at.
//! - [`check`] is the one-press check in Settings: two readings, and findings
//!   that are numbers and role identifiers, never text from the window.
//! - [`intervals`] turns successive readings into the speaking intervals the
//!   existing matcher takes, so a name that was read is only ever offered.
//!
//! Nothing here runs by itself, writes a file, logs or sends anything.

pub mod assumed;
pub mod check;
pub mod intervals;

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// The three text attributes read from an element.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Attribute {
    Title,
    Description,
    Value,
}

impl Attribute {
    pub const ALL: [Attribute; 3] = [Attribute::Title, Attribute::Description, Attribute::Value];
}

/// One element of another app's accessibility tree, as an adapter exposes it.
/// Every call may be slow or fail; a failure is `None` or an empty list.
pub trait Node: Sized {
    /// The element's role identifier, such as `AXStaticText`.
    fn role(&self) -> Option<String>;
    /// One text attribute, cut by the adapter to at most `max_chars`
    /// characters before it is copied.
    fn text(&self, attribute: Attribute, max_chars: usize) -> Option<String>;
    /// The address of a web page element, cut the same way.
    fn url(&self, max_chars: usize) -> Option<String>;
    /// At most `max` children, in order.
    fn children(&self, max: usize) -> Vec<Self>;
}

/// The role Chrome gives the root of a web page's content.
pub const WEB_AREA: &str = "AXWebArea";

/// Bounds of one walk. Whichever is reached first ends it.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// Elements visited.
    pub nodes: usize,
    /// Depth below the starting element.
    pub depth: usize,
    /// Children taken from one element.
    pub children: usize,
    /// Characters kept from one text attribute.
    pub text_chars: usize,
    /// Bytes of text kept in all.
    pub text_bytes: usize,
    /// Time from the walk's start.
    pub time: Duration,
}

/// Finding the page: roles and one address, no text.
pub const PROBE: Limits = Limits {
    nodes: 600,
    depth: 40,
    children: 200,
    text_chars: 0,
    text_bytes: 0,
    time: Duration::from_millis(1_500),
};

/// One reading of a window's text.
pub const READ: Limits = Limits {
    nodes: 6_000,
    depth: 80,
    children: 400,
    text_chars: 200,
    text_bytes: 512 * 1024,
    time: Duration::from_secs(4),
};

/// Longest address kept from a page element.
pub const MAX_URL_CHARS: usize = 512;
/// Longest role identifier accepted; anything else becomes [`OTHER_ROLE`].
pub const MAX_ROLE_CHARS: usize = 40;
/// Stands in for a role that is missing or is not a plain identifier.
pub const OTHER_ROLE: &str = "other";

/// The walk was cancelled; whatever it had read is dropped.
#[derive(Debug, PartialEq, Eq)]
pub struct Cancelled;

/// One text attribute of one element.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    /// Depth of the element below the window.
    pub depth: usize,
    /// Inside the web page, as opposed to Chrome's own toolbar and tabs.
    pub in_page: bool,
    pub role: String,
    pub attribute: Attribute,
    pub text: String,
}

/// A window's accessible text at one moment, in document order. Held in
/// memory by its caller only.
#[derive(Debug, Default)]
pub struct Reading {
    pub items: Vec<Item>,
    /// Elements visited.
    pub elements: usize,
    /// False when a limit ended the walk early.
    pub complete: bool,
    pub elapsed: Duration,
}

/// A role is shown to the person, so only a plain identifier passes: the
/// page cannot put words on the screen through it.
pub fn clean_role(role: Option<String>) -> String {
    match role {
        Some(role)
            if !role.is_empty()
                && role.len() <= MAX_ROLE_CHARS
                && role.bytes().all(|b| b.is_ascii_alphanumeric()) =>
        {
            role
        }
        _ => OTHER_ROLE.into(),
    }
}

/// Whitespace collapsed, control characters dropped, cut to `max_chars`.
pub fn clean_text(text: &str, max_chars: usize) -> Option<String> {
    let mut cleaned = String::new();
    let mut count = 0;
    let mut gap = false;
    for c in text.chars() {
        if c.is_whitespace() {
            gap = !cleaned.is_empty();
            continue;
        }
        if c.is_control() {
            continue;
        }
        if count + usize::from(gap) + 1 > max_chars {
            break;
        }
        if gap {
            cleaned.push(' ');
            count += 1;
            gap = false;
        }
        cleaned.push(c);
        count += 1;
    }
    (!cleaned.is_empty()).then_some(cleaned)
}

struct Walk<'a> {
    limits: &'a Limits,
    cancel: &'a AtomicBool,
    started: Instant,
    visited: usize,
    complete: bool,
}

impl<'a> Walk<'a> {
    fn new(limits: &'a Limits, cancel: &'a AtomicBool) -> Self {
        Walk {
            limits,
            cancel,
            started: Instant::now(),
            visited: 0,
            complete: true,
        }
    }

    /// Whether another element may be visited.
    fn proceed(&mut self) -> Result<bool, Cancelled> {
        if self.cancel.load(Ordering::Acquire) {
            return Err(Cancelled);
        }
        if self.visited >= self.limits.nodes || self.started.elapsed() >= self.limits.time {
            self.complete = false;
            return Ok(false);
        }
        self.visited += 1;
        Ok(true)
    }

    /// Queues an element's children, never holding more than the elements
    /// still allowed: a node with a million children costs one bounded call.
    fn queue<N: Node, T: Clone>(
        &mut self,
        stack: &mut Vec<(N, usize, T)>,
        node: &N,
        depth: usize,
        tag: T,
    ) {
        if depth >= self.limits.depth {
            self.complete = false;
            return;
        }
        let room = self
            .limits
            .nodes
            .saturating_sub(self.visited)
            .saturating_sub(stack.len());
        let take = self.limits.children.min(room);
        if take == 0 {
            self.complete = false;
            return;
        }
        let mut children = node.children(take);
        if children.len() >= take {
            // There may have been more than were taken.
            self.complete = false;
            children.truncate(take);
        }
        for child in children.into_iter().rev() {
            stack.push((child, depth + 1, tag.clone()));
        }
    }
}

/// What the probe found of the web page inside a window.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Page {
    /// The page element's address, when Chrome exposed one.
    pub url: Option<String>,
}

/// Looks for the window's web page by role only. Reads no text.
pub fn find_page<N: Node>(
    window: N,
    limits: &Limits,
    cancel: &AtomicBool,
) -> Result<Option<Page>, Cancelled> {
    let mut walk = Walk::new(limits, cancel);
    let mut stack = vec![(window, 0, ())];
    while let Some((node, depth, ())) = stack.pop() {
        if !walk.proceed()? {
            break;
        }
        if node.role().as_deref() == Some(WEB_AREA) {
            return Ok(Some(Page {
                url: node
                    .url(MAX_URL_CHARS)
                    .and_then(|url| clean_text(&url, MAX_URL_CHARS)),
            }));
        }
        walk.queue(&mut stack, &node, depth, ());
    }
    Ok(None)
}

/// Reads a window's accessible text within `limits`.
pub fn read<N: Node>(
    window: N,
    limits: &Limits,
    cancel: &AtomicBool,
) -> Result<Reading, Cancelled> {
    let mut walk = Walk::new(limits, cancel);
    let mut items = Vec::new();
    let mut bytes = 0usize;
    let mut stack = vec![(window, 0, false)];
    while let Some((node, depth, in_page)) = stack.pop() {
        if !walk.proceed()? {
            break;
        }
        let raw_role = node.role();
        let in_page = in_page || raw_role.as_deref() == Some(WEB_AREA);
        let role = clean_role(raw_role);
        for attribute in Attribute::ALL {
            let Some(text) = node
                .text(attribute, limits.text_chars)
                .and_then(|text| clean_text(&text, limits.text_chars))
            else {
                continue;
            };
            if bytes + text.len() > limits.text_bytes {
                walk.complete = false;
                continue;
            }
            bytes += text.len();
            items.push(Item {
                depth,
                in_page,
                role: role.clone(),
                attribute,
                text,
            });
        }
        walk.queue(&mut stack, &node, depth, in_page);
    }
    Ok(Reading {
        items,
        elements: walk.visited,
        complete: walk.complete,
        elapsed: walk.started.elapsed(),
    })
}

/// A fictional element tree for tests. Nothing here was observed in a real
/// call.
#[cfg(test)]
pub(crate) mod testing {
    use super::*;
    use std::sync::atomic::AtomicUsize;
    use std::sync::Arc;

    /// Counts what a walk asked of a fake tree.
    #[derive(Default)]
    pub(crate) struct Asked {
        pub text: AtomicUsize,
        pub children: AtomicUsize,
    }

    #[derive(Clone, Default)]
    pub(crate) struct Fake {
        pub role: &'static str,
        pub title: Option<String>,
        pub description: Option<String>,
        pub value: Option<String>,
        pub url: Option<String>,
        pub children: Vec<Fake>,
        pub asked: Option<Arc<Asked>>,
    }

    impl Fake {
        pub(crate) fn new(role: &'static str) -> Self {
            Fake {
                role,
                ..Fake::default()
            }
        }
        pub(crate) fn title(mut self, text: &str) -> Self {
            self.title = Some(text.into());
            self
        }
        pub(crate) fn description(mut self, text: &str) -> Self {
            self.description = Some(text.into());
            self
        }
        pub(crate) fn value(mut self, text: &str) -> Self {
            self.value = Some(text.into());
            self
        }
        pub(crate) fn url(mut self, text: &str) -> Self {
            self.url = Some(text.into());
            self
        }
        pub(crate) fn child(mut self, child: Fake) -> Self {
            self.children.push(child);
            self
        }
        /// Counts every text and children request in this subtree.
        pub(crate) fn counted(mut self, asked: &Arc<Asked>) -> Self {
            self.asked = Some(asked.clone());
            self.children = self
                .children
                .into_iter()
                .map(|child| child.counted(asked))
                .collect();
            self
        }
    }

    impl Node for Fake {
        fn role(&self) -> Option<String> {
            (!self.role.is_empty()).then(|| self.role.to_string())
        }
        fn text(&self, attribute: Attribute, _max_chars: usize) -> Option<String> {
            if let Some(asked) = &self.asked {
                asked.text.fetch_add(1, Ordering::Relaxed);
            }
            match attribute {
                Attribute::Title => self.title.clone(),
                Attribute::Description => self.description.clone(),
                Attribute::Value => self.value.clone(),
            }
        }
        fn url(&self, _max_chars: usize) -> Option<String> {
            self.url.clone()
        }
        fn children(&self, max: usize) -> Vec<Self> {
            if let Some(asked) = &self.asked {
                asked.children.fetch_add(1, Ordering::Relaxed);
            }
            self.children.iter().take(max).cloned().collect()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::testing::Fake;
    use super::*;
    use std::sync::atomic::AtomicUsize;
    use std::sync::Arc;

    fn go() -> AtomicBool {
        AtomicBool::new(false)
    }

    #[test]
    fn a_reading_keeps_text_in_document_order_and_marks_what_is_inside_the_page() {
        let window = Fake::new("AXWindow")
            .title("Fictional window")
            .child(Fake::new("AXToolbar").child(Fake::new("AXButton").description("Reload")))
            .child(
                Fake::new(WEB_AREA)
                    .url("https://meet.google.com/abc-defg-hij")
                    .child(Fake::new("AXStaticText").value("  Ada\n Park\u{7} ")),
            );
        let reading = read(window, &READ, &go()).unwrap();
        let seen: Vec<_> = reading
            .items
            .iter()
            .map(|i| (i.role.as_str(), i.text.as_str(), i.in_page, i.depth))
            .collect();
        assert_eq!(
            seen,
            [
                ("AXWindow", "Fictional window", false, 0),
                ("AXButton", "Reload", false, 2),
                ("AXStaticText", "Ada Park", true, 2),
            ]
        );
        assert_eq!(reading.elements, 5);
        assert!(reading.complete);
    }

    /// A page that never ends: every element has more children than can be
    /// taken, each with text far over the limit, to any depth.
    struct Endless {
        made: Arc<AtomicUsize>,
        largest_ask: Arc<AtomicUsize>,
    }
    impl Node for Endless {
        fn role(&self) -> Option<String> {
            Some("AXGroup <script>".into())
        }
        fn text(&self, _: Attribute, _: usize) -> Option<String> {
            Some("fictional words ".repeat(4_000))
        }
        fn url(&self, _: usize) -> Option<String> {
            None
        }
        fn children(&self, max: usize) -> Vec<Self> {
            self.largest_ask.fetch_max(max, Ordering::Relaxed);
            (0..max)
                .map(|_| {
                    self.made.fetch_add(1, Ordering::Relaxed);
                    Endless {
                        made: self.made.clone(),
                        largest_ask: self.largest_ask.clone(),
                    }
                })
                .collect()
        }
    }

    #[test]
    fn an_endless_hostile_tree_is_read_within_every_bound() {
        let made = Arc::new(AtomicUsize::new(0));
        let largest_ask = Arc::new(AtomicUsize::new(0));
        let root = Endless {
            made: made.clone(),
            largest_ask: largest_ask.clone(),
        };
        let started = Instant::now();
        let reading = read(root, &READ, &go()).unwrap();
        assert!(started.elapsed() < READ.time + Duration::from_secs(2));
        assert!(!reading.complete);
        assert!(reading.elements <= READ.nodes);
        // Elements alive at once, and created in all, stay near the limit
        // instead of growing with the tree's width times its depth.
        assert!(largest_ask.load(Ordering::Relaxed) <= READ.children);
        assert!(made.load(Ordering::Relaxed) <= READ.nodes + READ.children);
        let bytes: usize = reading.items.iter().map(|i| i.text.len()).sum();
        assert!(bytes <= READ.text_bytes);
        assert!(reading
            .items
            .iter()
            .all(|i| i.text.chars().count() <= READ.text_chars && i.depth <= READ.depth));
        // A role that is not a plain identifier is never passed on.
        assert!(reading.items.iter().all(|i| i.role == OTHER_ROLE));
    }

    #[test]
    fn a_chain_deeper_than_the_limit_ends_at_the_limit() {
        let mut node = Fake::new("AXGroup").title("deepest");
        for _ in 0..(READ.depth + 50) {
            node = Fake::new("AXGroup").title("level").child(node);
        }
        let reading = read(node, &READ, &go()).unwrap();
        assert_eq!(reading.elements, READ.depth + 1);
        assert!(!reading.complete);
        assert!(reading.items.iter().all(|i| i.text != "deepest"));
    }

    /// Every call on the element takes a while, as a busy app's would.
    struct Slow(Duration);
    impl Node for Slow {
        fn role(&self) -> Option<String> {
            std::thread::sleep(self.0);
            Some("AXGroup".into())
        }
        fn text(&self, _: Attribute, _: usize) -> Option<String> {
            None
        }
        fn url(&self, _: usize) -> Option<String> {
            None
        }
        fn children(&self, max: usize) -> Vec<Self> {
            (0..max.min(3)).map(|_| Slow(self.0)).collect()
        }
    }

    #[test]
    fn a_slow_tree_stops_at_the_time_limit() {
        let limits = Limits {
            time: Duration::from_millis(150),
            ..READ
        };
        let started = Instant::now();
        let reading = read(Slow(Duration::from_millis(10)), &limits, &go()).unwrap();
        assert!(started.elapsed() < Duration::from_millis(1_000));
        assert!(!reading.complete);
        assert!(reading.elements < 100);
    }

    #[test]
    fn cancelling_ends_a_walk_and_returns_nothing_read() {
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        let stopper = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(60));
            flag.store(true, Ordering::Release);
        });
        let limits = Limits {
            time: Duration::from_secs(30),
            nodes: usize::MAX,
            ..READ
        };
        let started = Instant::now();
        let result = read(Slow(Duration::from_millis(5)), &limits, &cancel);
        stopper.join().unwrap();
        assert_eq!(result.unwrap_err(), Cancelled);
        assert!(started.elapsed() < Duration::from_secs(2));
        // Already cancelled: not one element is asked for.
        assert_eq!(
            find_page(Slow(Duration::from_secs(5)), &PROBE, &cancel),
            Err(Cancelled)
        );
    }

    #[test]
    fn the_probe_finds_the_page_address_without_asking_for_any_text() {
        let asked = Arc::new(testing::Asked::default());
        let window = Fake::new("AXWindow")
            .title("Fictional budget review")
            .child(Fake::new("AXGroup").child(Fake::new("AXTextField").value("fictional draft")))
            .child(Fake::new(WEB_AREA).url("https://example.com/notes"))
            .counted(&asked);
        let page = find_page(window, &PROBE, &go()).unwrap();
        assert_eq!(
            page,
            Some(Page {
                url: Some("https://example.com/notes".into())
            })
        );
        assert_eq!(asked.text.load(Ordering::Relaxed), 0);
        assert_eq!(
            find_page(Fake::new("AXWindow"), &PROBE, &go()).unwrap(),
            None
        );
    }

    #[test]
    fn text_is_cleaned_and_cut_by_characters() {
        assert_eq!(clean_text(" \n\t ", 10), None);
        assert_eq!(clean_text("a\u{0}b  c", 10).as_deref(), Some("ab c"));
        assert_eq!(clean_text("néé néé", 5).as_deref(), Some("néé n"));
        assert_eq!(clean_text("abc   def", 4).as_deref(), Some("abc"));
        assert_eq!(clean_role(Some("AXStaticText".into())), "AXStaticText");
        for role in ["", "AX Group", "AXGroup\u{202e}", &"A".repeat(41)] {
            assert_eq!(clean_role(Some(role.into())), OTHER_ROLE);
        }
        assert_eq!(clean_role(None), OTHER_ROLE);
    }
}
