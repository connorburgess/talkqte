//! Made-up pieces of a browser window of 1,440 by 900 points.
use super::{window::Window, *};

const CHROME: &str = "com.google.Chrome";
const SAFARI: &str = "com.apple.Safari";
const HIGH: f32 = 900.0;
const WIDE: f32 = 1_440.0;

/// A piece at these points, 16 high.
fn at(text: &str, x: f32, y: f32) -> Piece {
    let w = 8.0 * text.chars().count() as f32;
    Piece {
        text: text.into(),
        x: x / WIDE,
        y: y / HIGH,
        w: w / WIDE,
        h: 16.0 / HIGH,
    }
}

fn kept(owner: &str, pieces: Vec<Piece>) -> Option<Vec<String>> {
    let window = Window {
        id: 1,
        pid: 1,
        owner: owner.into(),
        title: None,
        on_screen: true,
        ordinary: true,
        size: (WIDE as u32, HIGH as u32),
    };
    let kept = page::text(&window, pieces)?;
    Some(kept.into_iter().map(|piece| piece.text).collect())
}

/// Chrome with `address` in its bar, private tabs above and bookmarks below.
fn chrome(address: &str) -> Vec<Piece> {
    vec![
        at("Slide title", 200.0, 160.0),
        at("Fictional salary review", 90.0, 12.0),
        at("Meet - abc-defg-hij", 330.0, 12.0),
        at(address, 150.0, 54.0),
        at("Fictional bank", 40.0, 92.0),
        at("Clinic results", 200.0, 92.0),
        at("Last line", 200.0, 860.0),
    ]
}

fn page() -> Option<Vec<String>> {
    Some(vec!["Slide title".into(), "Last line".into()])
}

#[test]
fn tabs_the_address_and_bookmarks_are_left_out() {
    assert_eq!(kept(CHROME, chrome("meet.google.com/abc-defg-hij")), page());
    // Safari: favourites and tabs stand below the address.
    let safari = vec![
        at("meet.google.com", 640.0, 18.0),
        at("Fictional bank", 40.0, 60.0),
        at("Fictional salary review", 90.0, 90.0),
        at("Slide title", 200.0, 160.0),
        at("Last line", 200.0, 860.0),
    ];
    assert_eq!(kept(SAFARI, safari), page());
}

#[test]
fn an_address_is_known_however_recognition_gives_it() {
    for address in [
        "https://meet.google.com/abc-defg-hij",
        "Meet.google.com/abc-defg-hij?authuser=0&pli=1",
        "meet.google.com/abc-de\u{2026}",
        "meet. google.com/abc-defg-hij",
        "meet.google.com /abc-defg-hij",
        "\u{00b0} meet.google.com/abc-defg-hij",
        "a meet.google.com/abc-defg-hij",
        "meet.google.com",
    ] {
        assert_eq!(kept(CHROME, chrome(address)), page(), "{address}");
    }
    let mut split = chrome("meet.google");
    split.push(at(".com/abc-defg-hij", 240.0, 55.0));
    assert_eq!(kept(CHROME, split), page());
}

#[test]
fn another_address_keeps_nothing() {
    for address in [
        "meet.google.com.example.test",
        "meet.google.com.example.test/abc-defg-hij",
        "meet.google.com-example.test",
        "meet.google.com@example.test",
        "meet.google.com\u{2026}",
        "notmeet.google.com/abc-defg-hij",
        "example.test/meet.google.com",
        "example.test/?to=meet.google.com/abc-defg-hij",
        "to meet.google.com/abc-defg-hij",
        "Sharing this tab to meet.google.com",
        "meet.google.com/abc-defg-hij is the link",
        "docs.google.com/document",
        "example.test",
        "",
    ] {
        assert_eq!(kept(CHROME, chrome(address)), None, "{address}");
    }
    // The same, as recognition may split them.
    for (first, second) in [
        ("meet.google.com", ".example.test"),
        ("example.test/", "meet.google.com"),
        ("not", "meet.google.com/abc-defg-hij"),
    ] {
        let mut split = chrome(first);
        let after = 150.0 + 8.0 * first.len() as f32 + 4.0;
        split.push(at(second, after, 54.0));
        assert_eq!(kept(CHROME, split), None, "{first} {second}");
    }
}

#[test]
fn an_address_elsewhere_in_the_window_is_not_the_bars() {
    for (x, y) in [
        (330.0, 12.0),  // a tab's title
        (40.0, 92.0),   // a bookmark
        (200.0, 160.0), // the page
        (200.0, 860.0),
    ] {
        let mut pieces = chrome("example.test/notes");
        pieces.push(at("meet.google.com/abc-defg-hij", x, y));
        assert_eq!(kept(CHROME, pieces), None, "{x} {y}");
    }
    // A bar at the side, level with where the other one would be.
    let mut side = chrome("");
    side.retain(|piece| !piece.text.is_empty());
    side.push(at("meet.google.com/abc-defg-hij", 30.0, 54.0));
    assert_eq!(kept(CHROME, side), None);
    // Safari's own bar is higher up.
    let page = vec![
        at("example.test", 640.0, 18.0),
        at("meet.google.com", 200.0, 60.0),
        at("Slide title", 200.0, 160.0),
    ];
    assert_eq!(kept(SAFARI, page), None);
}

#[test]
fn full_screen_without_a_bar_keeps_nothing() {
    let pieces = vec![at("Slide title", 200.0, 40.0), at("Text", 200.0, 400.0)];
    assert_eq!(kept(CHROME, pieces), None);
    assert_eq!(kept(CHROME, Vec::new()), None);
}

#[test]
fn a_piece_without_a_place_is_left_out() {
    let mut pieces = chrome("meet.google.com/abc-defg-hij");
    let mut lost = at("Lost", 200.0, 400.0);
    lost.y = f32::NAN;
    pieces.push(lost);
    assert_eq!(kept(CHROME, pieces), page());
}

#[test]
fn the_bars_are_the_same_height_in_a_window_of_any_size() {
    // Half as high: as shares of the picture everything stands lower.
    let pieces = |high: f32| {
        let scale = HIGH / high;
        let mut pieces = chrome("meet.google.com/abc-defg-hij");
        pieces.pop();
        for piece in &mut pieces {
            piece.y *= scale;
            piece.h *= scale;
        }
        pieces
    };
    for high in [450.0, 900.0, 1_300.0] {
        let window = Window {
            id: 1,
            pid: 1,
            owner: CHROME.into(),
            title: None,
            on_screen: true,
            ordinary: true,
            size: (WIDE as u32, high as u32),
        };
        let kept = page::text(&window, pieces(high)).unwrap();
        assert_eq!(kept.len(), 1, "{high}");
        assert_eq!(kept[0].text, "Slide title");
    }
}

#[test]
fn zooms_window_has_no_such_bar_and_other_apps_have_no_rule() {
    let pieces = vec![at("Slide title", 200.0, 12.0)];
    assert_eq!(kept("us.zoom.xos", pieces.clone()).unwrap().len(), 1);
    assert_eq!(kept("com.microsoft.teams2", pieces), None);
}
