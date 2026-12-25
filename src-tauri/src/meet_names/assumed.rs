//! ASSUMED, NOT OBSERVED. Every guess about how Google Meet appears in
//! Chrome's accessibility tree is in this file, and nowhere else. Nobody has
//! yet looked at a real call from an outside app; the check in Settings
//! exists to find out. Replace this file, and its fixtures, with what a call
//! actually shows.
//!
//! The guesses:
//!
//! 1. A Meet call is a web page whose address is on `meet.google.com`. Any
//!    page there passes, the one before joining included. A page with no
//!    address is never taken for Meet.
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

/// Guess 1. `url` is the address Chrome exposed for the page.
pub fn is_meet(url: &str) -> bool {
    let rest = url.strip_prefix("https://").unwrap_or("");
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    host == "meet.google.com"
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
        let is_label = label.role == "AXGroup"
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

    /// ASSUMED Chrome window showing a Meet call with these tiles. Around
    /// the page it has what any Chrome window has: a toolbar, and another
    /// tab whose title a reading of the call must not include.
    pub(crate) fn call(tiles: Vec<Fake>) -> Fake {
        let mut page = Fake::new(WEB_AREA).url("https://meet.google.com/abc-defg-hij");
        for tile in tiles {
            page = page.child(tile);
        }
        Fake::new("AXWindow")
            .title("Meet - abc-defg-hij - Google Chrome")
            .child(
                Fake::new("AXToolbar")
                    .child(Fake::new("AXButton").description("Reload"))
                    .child(Fake::new("AXRadioButton").title(OTHER_TAB)),
            )
            .child(Fake::new("AXGroup").child(page))
    }

    /// The title of another tab in the fictional window.
    pub(crate) const OTHER_TAB: &str = "Ada Park - fictional payroll";

    /// One reading of the page inside a fictional window, as the check
    /// takes it.
    pub(crate) fn reading(window: Fake) -> crate::meet_names::Reading {
        use crate::meet_names::{find_page, read, PROBE, READ};
        let go = std::sync::atomic::AtomicBool::new(false);
        let page = find_page(window, &PROBE, &go).unwrap().unwrap();
        read(page.element, &READ, &go).unwrap()
    }
}

#[cfg(test)]
mod tests {
    use super::fixtures::{call, reading, tile};
    use super::*;
    use crate::meet_names::testing::Fake;

    fn seen(window: Fake) -> Vec<Tile> {
        tiles(&reading(window))
    }

    #[test]
    fn only_a_page_on_the_meet_host_counts() {
        assert!(is_meet("https://meet.google.com/abc-defg-hij"));
        // The page before joining is on the same host and passes too.
        assert!(is_meet("https://meet.google.com"));
        assert!(is_meet("https://meet.google.com/landing?authuser=0"));
        for url in [
            "https://meet.google.com.example.com/abc",
            "https://example.com/meet.google.com",
            "http://meet.google.com/abc",
            "https://docs.google.com/document/d/fictional",
            "meet.google.com/abc",
            "",
        ] {
            assert!(!is_meet(url), "{url}");
        }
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
    fn a_group_without_its_name_inside_is_not_a_tile() {
        let found = seen(call(vec![
            Fake::new("AXGroup").description("Call controls"),
            tile("Ada Park", false),
        ]));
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
