//! Which of a window's text may leave the reader's thread. Pure.
//!
//! A picture of a browser window also shows the titles of other tabs, the
//! address and the bookmarks. So text is kept only if the address in the
//! browser's own bar is on meet.google.com, and only what stands well below
//! that bar. Without such an address nothing is kept.
//!
//! The heights are in points, from how these browsers usually look, and not
//! measured in each. If a bar stands elsewhere, nothing is kept.
//!
//! What this can't tell: anything beside the page. A list of tabs, a side
//! panel or a second page in the same window reads like the page's own
//! columns, so its text is kept (docs/architecture.md, "Screen text
//! boundary").
use super::window::{app, App, Window};
use crate::screen_text::pieces::Piece;

/// Where a browser keeps its address, and what else its bars take up.
struct Bar {
    /// The middle of the address is between these.
    from: f32,
    to: f32,
    /// What is left out below the address: the rest of its bar and one for
    /// bookmarks; in Safari also one for tabs.
    strip: f32,
}

const TABS_ON_TOP: Bar = Bar {
    from: 46.0,
    to: 84.0,
    strip: 56.0,
};
const SAFARI: Bar = Bar {
    from: 12.0,
    to: 44.0,
    strip: 100.0,
};
/// Left of this are the window's buttons, Back and Reload. An address there
/// stands in a bar at the side.
const LEFT: f32 = 100.0;

/// The text of `window` that may be kept. None if the picture does not show
/// that the page is a Google Meet call.
pub(crate) fn text(window: &Window, pieces: Vec<Piece>) -> Option<Vec<Piece>> {
    let bar = match app(&window.owner)? {
        App::Zoom => return Some(pieces),
        App::Safari => SAFARI,
        App::TabsOnTop => TABS_ON_TOP,
    };
    let (width, height) = (window.size.0 as f32, window.size.1 as f32);
    // One without a place could be from anywhere in the window.
    let pieces: Vec<Piece> = pieces.into_iter().filter(Piece::placed).collect();
    let bottom = pieces
        .iter()
        .filter(|piece| {
            let middle = (piece.y + piece.h / 2.0) * height;
            (bar.from..=bar.to).contains(&middle)
                && piece.x * width >= LEFT
                && on_meet(&run(piece, &pieces, width, height))
        })
        .map(|piece| (piece.y + piece.h) * height)
        .reduce(f32::max)?;
    let below = |piece: &Piece| piece.y * height >= bottom + bar.strip;
    Some(pieces.into_iter().filter(below).collect())
}

/// `piece` with what stands right beside it on its line: recognition can
/// split an address, and "meet.google.com" can be the start or the end of
/// another one.
fn run(piece: &Piece, pieces: &[Piece], width: f32, height: f32) -> String {
    let mut line: Vec<&Piece> = pieces
        .iter()
        .filter(|other| {
            let shared = (piece.y + piece.h).min(other.y + other.h) - piece.y.max(other.y);
            shared >= piece.h.min(other.h) / 2.0
        })
        .collect();
    line.sort_by(|a, b| a.x.total_cmp(&b.x));
    let near = 1.5 * piece.h * height;
    let mut runs: Vec<Vec<&Piece>> = Vec::new();
    for next in line {
        let joins = runs.last().and_then(|run| run.last()).is_some_and(|last| {
            let gap = (next.x - last.x - last.w) * width;
            gap < near
        });
        match runs.last_mut() {
            Some(run) if joins => run.push(next),
            _ => runs.push(vec![next]),
        }
    }
    let own = runs
        .iter()
        .find(|run| run.iter().any(|one| std::ptr::eq(*one, piece)));
    let texts: Vec<&str> = own.into_iter().flatten().map(|p| p.text.as_str()).collect();
    texts.join(" ")
}

/// Whether `text` is an address of a call on meet.google.com: the host alone,
/// as Safari shows it, or with one short path, which may be cut off. Not
/// "meet.google.com.example.test", "example.test/meet.google.com" or words
/// around an address.
fn on_meet(text: &str) -> bool {
    let text = text.to_lowercase();
    let mut words: Vec<&str> = text.split_whitespace().collect();
    // The sign before the address can be read as a letter or a mark.
    let sign = |word: &str| word.chars().count() <= 2 && !word.contains(['.', '/', '@', '-']);
    let letters = |word: &str| word.chars().filter(|c| c.is_alphabetic()).count();
    if words.len() > 1 && sign(words[0]) && letters(words[0]) <= 1 {
        words.remove(0);
    }
    let address = words.concat();
    let address = address.strip_prefix("https://").unwrap_or(&address);
    let Some(path) = address.strip_prefix("meet.google.com") else {
        return false;
    };
    let Some(path) = path.strip_prefix('/') else {
        return path.is_empty();
    };
    // "abc-defg-hij" with a little room for a misread sign.
    let code = path.split(['?', '#']).next().unwrap_or_default();
    code.chars().count() <= 14
        && code
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '-' | '\u{2013}' | '.' | '\u{2026}'))
}
