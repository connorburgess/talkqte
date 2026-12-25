//! ASSUMED, NOT OBSERVED. Every guess about how Google Meet appears in
//! Chrome's accessibility tree is in this file, and nowhere else. Nobody has
//! yet looked at a real call from an outside app; the check in Settings
//! exists to find out. Replace this file, and its fixtures, with what a call
//! actually shows.
//!
//! The guesses:
//!
//! 1. A Meet call is a web page whose address is on `meet.google.com`. When
//!    Chrome exposes no page address, a window title starting with "Meet"
//!    is taken instead.
//! 2. Each participant tile is a group inside the page whose title or
//!    description is the name Meet shows, and the same name appears again as
//!    text inside the tile.
//! 3. While Meet shows that participant speaking, some text inside the tile
//!    contains the word "speaking".
//! 4. The listener's own tile is labelled "You" or ends with "(You)".
//! 5. A presentation or screen-share tile's label contains "presentation"
//!    or "presenting".

use super::{Attribute, Item, Reading};

/// Tiles taken from one reading; more are ignored.
pub const MAX_TILES: usize = 64;

/// One participant tile as Meet showed it at one moment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tile {
    /// The name on the tile.
    pub name: String,
    /// Meet marked this participant as speaking.
    pub speaking: bool,
    /// The listener's own tile.
    pub own: bool,
    /// A presentation or screen share, not a person.
    pub presentation: bool,
}

/// Guess 1. `url` is the page's address when Chrome exposed one; `title` is
/// the window's title and is only consulted without an address.
pub fn is_meet(url: Option<&str>, title: Option<&str>) -> bool {
    match url {
        Some(url) => {
            let rest = url.strip_prefix("https://").unwrap_or("");
            let host = rest.split(['/', '?', '#']).next().unwrap_or("");
            host == "meet.google.com"
        }
        None => title.is_some_and(|title| {
            title == "Meet" || title.starts_with("Meet ") || title.starts_with("Meet-")
        }),
    }
}

fn lower(text: &str) -> String {
    text.to_lowercase()
}

/// Guesses 2 to 5.
pub fn tiles(reading: &Reading) -> Vec<Tile> {
    let items = &reading.items;
    let mut found = Vec::new();
    let mut index = 0;
    while index < items.len() && found.len() < MAX_TILES {
        let label = &items[index];
        index += 1;
        let is_label = label.in_page
            && label.role == "AXGroup"
            && matches!(label.attribute, Attribute::Title | Attribute::Description);
        if !is_label {
            continue;
        }
        // Everything deeper than the group, until the tree comes back up.
        let inside: Vec<&Item> = items[index..]
            .iter()
            .take_while(|item| item.depth > label.depth)
            .collect();
        if !inside.iter().any(|item| item.text == label.text) {
            continue;
        }
        let name = lower(&label.text);
        found.push(Tile {
            name: label.text.clone(),
            speaking: inside
                .iter()
                .any(|item| lower(&item.text).contains("speaking")),
            own: name == "you" || name.ends_with("(you)"),
            presentation: name.contains("presentation") || name.contains("presenting"),
        });
        index += inside.len();
    }
    found
}

/// Fictional trees shaped as the guesses above expect. They show what the
/// parser was written against, not what Meet does.
#[cfg(test)]
pub(crate) mod fixtures {
    use crate::meet_names::testing::Fake;
    use crate::meet_names::WEB_AREA;

    /// ASSUMED tile: a labelled group holding the name as text, and the
    /// word "speaking" while that participant talks.
    pub(crate) fn tile(name: &str, speaking: bool) -> Fake {
        let mut tile = Fake::new("AXGroup")
            .description(name)
            .child(Fake::new("AXStaticText").value(name));
        if speaking {
            tile = tile.child(Fake::new("AXImage").description(&format!("{name} is speaking")));
        }
        tile
    }

    /// ASSUMED Chrome window showing a Meet call with these tiles.
    pub(crate) fn call(tiles: Vec<Fake>) -> Fake {
        let mut page = Fake::new(WEB_AREA).url("https://meet.google.com/abc-defg-hij");
        for tile in tiles {
            page = page.child(tile);
        }
        Fake::new("AXWindow")
            .title("Meet - abc-defg-hij - Google Chrome")
            .child(Fake::new("AXToolbar").child(Fake::new("AXButton").description("Reload")))
            .child(Fake::new("AXGroup").child(page))
    }
}

#[cfg(test)]
mod tests {
    use super::fixtures::{call, tile};
    use super::*;
    use crate::meet_names::testing::Fake;
    use crate::meet_names::{read, READ};
    use std::sync::atomic::AtomicBool;

    fn seen(window: Fake) -> Vec<Tile> {
        tiles(&read(window, &READ, &AtomicBool::new(false)).unwrap())
    }

    #[test]
    fn only_a_meet_address_or_without_one_a_meet_title_counts_as_a_call() {
        assert!(is_meet(Some("https://meet.google.com/abc-defg-hij"), None));
        assert!(is_meet(Some("https://meet.google.com"), Some("Anything")));
        for url in [
            "https://meet.google.com.example.com/abc",
            "https://example.com/meet.google.com",
            "http://meet.google.com/abc",
            "https://docs.google.com/document/d/fictional",
            "",
        ] {
            assert!(!is_meet(Some(url), Some("Meet - abc")), "{url}");
        }
        assert!(is_meet(None, Some("Meet - abc-defg-hij - Google Chrome")));
        for title in ["Meeting notes - Google Docs", "Inbox", ""] {
            assert!(!is_meet(None, Some(title)), "{title}");
        }
        assert!(!is_meet(None, None));
    }

    #[test]
    fn assumed_tiles_give_names_the_speaker_the_own_tile_and_presentations() {
        let found = seen(call(vec![
            tile("Ada Park", true),
            tile("Ben Ortiz", false),
            tile("You", false),
            tile("Ada Park (presenting)", false),
        ]));
        let rows: Vec<_> = found
            .iter()
            .map(|t| (t.name.as_str(), t.speaking, t.own, t.presentation))
            .collect();
        assert_eq!(
            rows,
            [
                ("Ada Park", true, false, false),
                ("Ben Ortiz", false, false, false),
                ("You", false, true, false),
                ("Ada Park (presenting)", false, false, true),
            ]
        );
    }

    #[test]
    fn groups_outside_the_page_or_without_their_name_inside_are_not_tiles() {
        let window = call(vec![
            Fake::new("AXGroup").description("Call controls"),
            tile("Ada Park", false),
        ])
        .child(tile("Bookmarks", false));
        let found = seen(window);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].name, "Ada Park");
    }

    #[test]
    fn at_most_the_tile_limit_is_taken() {
        let many = (0..MAX_TILES + 20)
            .map(|n| tile(&format!("Guest {n}"), false))
            .collect();
        assert_eq!(seen(call(many)).len(), MAX_TILES);
    }
}
