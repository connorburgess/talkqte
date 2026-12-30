//! Made-up pictures only: headers of a JPEG around filler. No capture.
use super::*;
use crate::screen_text::{
    fit, pieces::Piece, settle, shed, MAX_BYTES, NO_TEXT, SPACING_MS, TEXT_LEFT_OUT,
};

/// A JPEG of this size, `length` bytes long or a little more, that says
/// `words` in a comment, so that a test can find its file.
pub(crate) fn jpeg_bytes(width: u16, height: u16, words: &str, length: usize) -> Vec<u8> {
    let mut bytes = vec![0xff, 0xd8];
    let mut segment = |marker: u8, body: &[u8]| {
        bytes.extend([0xff, marker]);
        bytes.extend(u16::try_from(body.len() + 2).unwrap().to_be_bytes());
        bytes.extend(body);
    };
    segment(0xfe, words.as_bytes());
    let [w1, w2] = width.to_be_bytes();
    let [h1, h2] = height.to_be_bytes();
    segment(0xc0, &[8, h1, h2, w1, w2, 1, 1, 0x11, 0]);
    segment(0xda, &[1, 1, 0, 0, 63, 0]);
    bytes.resize(bytes.len().max(length.saturating_sub(2)), 0x20);
    bytes.extend([0xff, 0xd9]);
    bytes
}

pub(crate) fn jpeg(words: &str) -> Jpeg {
    Jpeg::check(jpeg_bytes(1_600, 900, words, 2_000)).unwrap()
}

/// Two samples with other numbers never look alike.
pub(crate) fn sample(look: u8) -> settle::Sample {
    settle::Sample(std::array::from_fn(|cell| {
        if (cell / 8) % 8 == usize::from(look % 8) || cell % 64 < usize::from(look) {
            230
        } else {
            20
        }
    }))
}

pub(crate) fn piece(text: &str) -> Piece {
    Piece {
        text: text.into(),
        x: 0.1,
        y: 0.1,
        w: 0.5,
        h: 0.04,
    }
}

fn pictured(n: usize, text: &str, bytes: u32) -> Screen {
    Screen {
        id: format!("{n:032x}"),
        at_ms: n as u64 * SPACING_MS,
        text: text.into(),
        picture: Some(Picture {
            width: 1_600,
            height: 900,
            bytes,
        }),
    }
}

#[test]
fn only_a_whole_jpeg_within_the_limits_is_a_picture() {
    let good = jpeg_bytes(1_920, 1_080, "Quillhaven", 5_000);
    let size = Jpeg::check(good.clone()).unwrap().picture();
    assert_eq!((size.width, size.height, size.bytes), (1_920, 1_080, 5_000));
    assert!(Jpeg::check(jpeg_bytes(1_080, 1_920, "", 0)).is_some());
    let full = jpeg_bytes(1_920, 1_080, "", MAX_PICTURE_BYTES);
    assert_eq!(full.len(), MAX_PICTURE_BYTES);
    assert!(Jpeg::check(full).is_some());
    let mut cut = good.clone();
    cut.truncate(4_000);
    let mut no_size = good[..14].to_vec();
    no_size.extend([0xff, 0xd9]);
    for bad in [
        jpeg_bytes(1_921, 1_080, "", 0),
        jpeg_bytes(1_080, 1_921, "", 0),
        jpeg_bytes(0, 900, "", 0),
        jpeg_bytes(1_920, 1_080, "", MAX_PICTURE_BYTES + 1),
        cut,
        no_size,
        vec![],
        vec![0xff, 0xd8, 0xff, 0xd9],
        vec![0xff; 4_000],
        b"\x89PNG\r\n\x1a\n fictional".to_vec(),
    ] {
        assert!(Jpeg::check(bad).is_none());
    }
}

#[test]
fn a_large_picture_loses_quality_first_and_then_size() {
    // What each try costs, by a made-up rule.
    let tries = |width, height, full: f64| {
        let mut asked = Vec::new();
        let made = Jpeg::fit(width, height, |w, h, quality| {
            asked.push((w, h, quality));
            let cost = f64::from(w * h) / (1_920.0 * 1_080.0) * f64::from(quality) * full;
            let side = |side| u16::try_from(side).unwrap();
            Some(jpeg_bytes(side(w), side(h), "", cost as usize))
        });
        (made.map(|made| made.picture()), asked)
    };
    // A small one is not made larger.
    let (made, asked) = tries(800, 600, 100_000.0);
    assert_eq!(asked, [(800, 600, 0.8)]);
    assert_eq!(made.unwrap().width, 800);
    let (_, asked) = tries(3_840, 2_160, 100_000.0);
    assert_eq!(asked, [(1_920, 1_080, 0.8)]);
    let (made, asked) = tries(3_840, 2_160, 900_000.0);
    assert_eq!(asked.len(), 3);
    assert_eq!((made.unwrap().width, asked[2].2), (1_920, 0.5));
    let (made, asked) = tries(1_080, 3_840, 2_500_000.0);
    assert!(made.unwrap().height < 1_920 && asked.last().unwrap().2 == 0.5);
    assert!(made.unwrap().bytes as usize <= MAX_PICTURE_BYTES);
    assert_eq!(tries(3_840, 2_160, 1e8).0, None);
    assert!(Jpeg::fit(0, 900, |_, _, _| unreachable!()).is_none());
    assert!(Jpeg::fit(900, 900, |_, _, _| None).is_none());
}

#[test]
fn a_meeting_has_room_for_200_pictures_or_60_mb() {
    let some = |count: usize, bytes| (0..count).map(move |n| pictured(n, "Slide", bytes));
    let room = |screens: Vec<Screen>| super::room(screens.iter());
    assert!(room(vec![]));
    assert!(room(some(MAX_PICTURES - 1, 1_000).collect()));
    assert!(!room(some(MAX_PICTURES, 1_000).collect()));
    // Whatever the size of the next one, the total stays within the limit.
    assert!(room(some(119, 500_000).collect()));
    assert!(!room(some(120, 500_000).collect()));
    // Text alone takes no room.
    let mut text: Vec<_> = some(400, 500_000).collect();
    text.iter_mut().for_each(|screen| screen.picture = None);
    assert!(room(text));
}

#[test]
fn text_makes_room_before_any_picture_goes() {
    let text = "z".repeat(1_900);
    let mut screens: Vec<_> = (0..MAX_PICTURES)
        .map(|n| pictured(n, &text, 1_000))
        .collect();
    // Without a picture, between them.
    for n in (1..60).step_by(2) {
        screens[n].picture = None;
    }
    let pictures = |screens: &[Screen]| screens.iter().filter(|s| s.picture.is_some()).count();
    let had = pictures(&screens);
    assert!(fit(&mut screens) > 0);
    assert!(screens.iter().map(Screen::bytes).sum::<usize>() <= MAX_BYTES);
    assert_eq!(pictures(&screens), had);
    assert_eq!(screens.len(), had);
    // The oldest say so, and the latest keep theirs.
    assert_eq!(screens[0].text, TEXT_LEFT_OUT);
    assert_eq!(screens.last().unwrap().text, text);
    assert_eq!(fit(&mut screens), 0);
    // A save that needs the room of all of them still gets it.
    let all = screens.iter().map(Screen::bytes).sum();
    shed(&mut screens, all);
    assert!(screens.is_empty());
}

#[test]
fn damaged_numbers_cost_a_screen_its_picture_and_not_its_text() {
    let sound = serde_json::json!(pictured(1, "Slide", 900));
    assert_eq!(sound["picture"]["bytes"], 900);
    for bad in [
        serde_json::json!({ "width": 1_600, "height": 900 }),
        serde_json::json!({ "width": 99_999, "height": 900, "bytes": 900 }),
        serde_json::json!({ "width": 1_600, "height": 900, "bytes": 500_001 }),
        serde_json::json!({ "width": -1, "height": 900, "bytes": 900 }),
        serde_json::json!("../../elsewhere.jpg"),
        serde_json::json!(null),
    ] {
        let mut file = sound.clone();
        file["picture"] = bad;
        let screen: Screen = serde_json::from_value(file).unwrap();
        assert_eq!((screen.text.as_str(), screen.picture), ("Slide", None));
    }
    let back: Screen = serde_json::from_value(sound).unwrap();
    assert_eq!(back, pictured(1, "Slide", 900));
    // Without one, a screen is written as before there were any.
    let mut plain = pictured(1, "Slide", 900);
    plain.picture = None;
    let plain = serde_json::to_string(&plain).unwrap();
    assert!(!plain.contains("picture"));
}

/// A build from before pictures takes an entry only with text in it.
#[test]
fn the_notes_that_stand_for_text_are_valid_text_and_no_words() {
    for note in [NO_TEXT, TEXT_LEFT_OUT] {
        let screen = pictured(1, note, 900);
        assert!(!screen.has_words() && crate::screen_text::valid(&[screen]));
    }
    assert!(pictured(1, "Slide", 900).has_words());
}
