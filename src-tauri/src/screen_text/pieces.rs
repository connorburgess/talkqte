//! From recognised pieces of text to the text of a screen. Recognition gives
//! pieces with their places, in no useful order. What stands on one row goes
//! on one line, so a figure stays beside its label. In a chart the figures
//! stand at different heights over their labels: each goes beside the label it
//! stands over. Where the places do not settle it, the text says so.
use super::MAX_CHARS;

/// The most pieces of one screen that are arranged. A dense page has about
/// 100, and 2,000 characters hold no more than this many short ones.
pub(crate) const MAX_PIECES: usize = 400;
const MIN_WORDS: usize = 12;
const BESIDE: &str = " | ";
const REST: &str = "[The rest of this screen was left out.]";
const HEIGHTS: &str =
    "[The figures above stand at different heights. Which label below each belongs to is not known.]";

/// One piece of recognised text. `x` and `y` are its left and top edge, `w`
/// and `h` its size, all as shares of the window, from its top left corner.
#[derive(Clone, Debug)]
pub(crate) struct Piece {
    pub text: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Piece {
    pub(crate) fn placed(&self) -> bool {
        [self.x, self.y, self.w, self.h]
            .iter()
            .all(|v| v.is_finite() && v.abs() <= 10.0)
            && self.w > 0.0
            && self.h > 0.0
    }

    fn middle(&self) -> f32 {
        self.x + self.w / 2.0
    }

    /// How much of the lower of the two pieces is level with the other.
    fn level(&self, other: &Self) -> f32 {
        let shared = (self.y + self.h).min(other.y + other.h) - self.y.max(other.y);
        shared / self.h.min(other.h)
    }

    /// Reads as a number: "18,420", "£4.2m", "12 %". Not "Q3" or "Room 4".
    fn figure(&self) -> bool {
        let letters = self.text.chars().filter(|c| c.is_alphabetic()).count();
        let first = self.text.chars().find(|c| c.is_alphanumeric());
        letters <= 2 && first.is_some_and(|c| c.is_ascii_digit())
    }

    fn year(&self) -> bool {
        self.text.len() == 4 && self.text.chars().all(|c| c.is_ascii_digit())
    }
}

/// One line, without the characters that could hide or reorder text.
fn clean(text: &str) -> String {
    let hidden = |c: char| {
        matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}'
            | '\u{2060}'..='\u{206F}' | '\u{FEFF}' | '\u{00AD}')
    };
    text.chars()
        .filter(|c| !hidden(*c))
        .map(|c| if c.is_control() { ' ' } else { c })
        // One more than fits, so that `arrange` sees that there was more.
        .take(MAX_CHARS + 1)
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// A line of the arranged text, or a note about it, and where it starts.
struct Unit {
    y: f32,
    row: Vec<Piece>,
    text: Option<String>,
}

impl Unit {
    fn row(mut row: Vec<Piece>) -> Self {
        row.sort_by(|a, b| a.x.total_cmp(&b.x));
        Self {
            y: row.iter().map(|piece| piece.y).fold(f32::MAX, f32::min),
            row,
            text: None,
        }
    }

    fn line(self) -> String {
        self.text.unwrap_or_else(|| {
            let texts: Vec<_> = self.row.into_iter().map(|piece| piece.text).collect();
            texts.join(BESIDE)
        })
    }
}

fn apart(pieces: Vec<Piece>) -> Unit {
    let y = pieces.iter().map(|piece| piece.y).fold(f32::MAX, f32::min);
    let mut text = format!(
        "[The next {} pieces could not be told apart into rows.]",
        pieces.len()
    );
    for piece in pieces {
        text.push('\n');
        text.push_str(&piece.text);
    }
    Unit {
        y,
        row: Vec::new(),
        text: Some(text),
    }
}

/// Two pieces share a row if half of the lower one is level with the other.
/// A piece level with two that are not level with each other, such as a large
/// figure beside two small lines, belongs to neither row for certain.
fn rows(pieces: Vec<Piece>) -> Vec<Unit> {
    let near = |a: &Piece, b: &Piece| a.level(b) >= 0.5;
    let far = |a: &Piece, b: &Piece| a.level(b) < 0.25;
    let between: Vec<bool> = pieces
        .iter()
        .enumerate()
        .map(|(at, piece)| {
            let beside: Vec<&Piece> = pieces
                .iter()
                .enumerate()
                .filter(|(other, p)| *other != at && near(piece, p))
                .map(|(_, p)| p)
                .collect();
            beside
                .iter()
                .enumerate()
                .any(|(i, a)| beside[i + 1..].iter().any(|b| far(a, b)))
        })
        .collect();
    let mut units = Vec::new();
    let mut left = Vec::new();
    for (piece, between) in pieces.into_iter().zip(between) {
        if between {
            units.push(Unit {
                y: piece.y,
                text: Some(format!("{} [beside more than one row]", piece.text)),
                row: Vec::new(),
            });
        } else {
            left.push(piece);
        }
    }
    while let Some(first) = left.pop() {
        let mut row = vec![first];
        let mut at = 0;
        while at < row.len() {
            let (beside, others) = left.into_iter().partition(|p| near(&row[at], p));
            left = others;
            row.extend::<Vec<Piece>>(beside);
            at += 1;
        }
        // Slightly sloping text can link one row to the next.
        let slopes = row
            .iter()
            .enumerate()
            .any(|(i, a)| row[i + 1..].iter().any(|b| far(a, b)));
        units.push(if slopes {
            row.sort_by(|a, b| a.y.total_cmp(&b.y).then(a.x.total_cmp(&b.x)));
            apart(row)
        } else {
            Unit::row(row)
        });
    }
    units.sort_by(|a, b| a.y.total_cmp(&b.y));
    units
}

/// Which label of the row at `below` each figure above it stands over.
enum Chart {
    No,
    /// `(unit, piece in it, label)`.
    Over(Vec<(usize, usize, usize)>),
    Unknown,
}

fn chart(units: &[Unit], below: usize) -> Chart {
    let labels = &units[below].row;
    if labels.len() < 3 || labels.iter().any(|label| label.figure() && !label.year()) {
        return Chart::No;
    }
    let step = labels
        .windows(2)
        .map(|pair| pair[1].middle() - pair[0].middle())
        .fold(f32::MAX, f32::min);
    let over = |piece: &Piece| {
        labels
            .iter()
            .position(|label| (label.middle() - piece.middle()).abs() <= step / 4.0)
    };
    let mut found = Vec::new();
    let mut fullest = 0;
    for (at, unit) in units[..below].iter().enumerate() {
        let before = found.len();
        for (n, piece) in unit.row.iter().enumerate() {
            if let Some(label) = over(piece).filter(|_| piece.figure()) {
                found.push((at, n, label));
            }
        }
        fullest = fullest.max(found.len() - before);
    }
    let heights: std::collections::HashSet<_> = found.iter().map(|(at, ..)| at).collect();
    // The figures of a table, or of tiles, share a row for every label.
    if found.len() < 3 || heights.len() < 2 || fullest == labels.len() {
        return Chart::No;
    }
    let mut taken = std::collections::HashSet::new();
    if found.iter().all(|(.., label)| taken.insert(*label)) {
        Chart::Over(found)
    } else {
        Chart::Unknown
    }
}

/// Puts a chart's figures beside their labels, or says that it cannot.
fn pair_charts(units: &mut Vec<Unit>) {
    let mut below = 0;
    while below < units.len() {
        match chart(units, below) {
            Chart::No => {}
            Chart::Over(mut found) => {
                // From the end, so that the places before stay as they are.
                found.sort_unstable_by(|a, b| b.cmp(a));
                for (at, n, label) in found {
                    let figure = units[at].row.remove(n);
                    let label = &mut units[below].row[label];
                    label.text = format!("{}: {}", label.text, figure.text);
                }
            }
            Chart::Unknown => {
                let y = units[below].y;
                units.insert(
                    below,
                    Unit {
                        y,
                        row: Vec::new(),
                        text: Some(HEIGHTS.into()),
                    },
                );
                below += 1;
            }
        }
        below += 1;
    }
    units.retain(|unit| unit.text.is_some() || !unit.row.is_empty());
}

/// The text of a screen in reading order, within `MAX_CHARS`.
pub(crate) fn arrange(pieces: &[Piece]) -> String {
    let mut whole = pieces.len() <= MAX_PIECES;
    let (placed, loose): (Vec<Piece>, Vec<Piece>) = pieces
        .iter()
        .take(MAX_PIECES)
        .map(|piece| Piece {
            text: clean(&piece.text),
            ..*piece
        })
        .filter(|piece| !piece.text.is_empty())
        .partition(Piece::placed);
    let mut units = rows(placed);
    pair_charts(&mut units);
    if !loose.is_empty() {
        units.push(apart(loose));
    }
    let lines: Vec<String> = units.into_iter().map(Unit::line).collect();
    let mut out = String::new();
    let mut length = 0;
    let room = MAX_CHARS - REST.chars().count() - 1;
    let total: usize = lines.iter().map(|line| line.chars().count() + 1).sum();
    let limit = if whole && total <= MAX_CHARS + 1 {
        MAX_CHARS + 1
    } else {
        room
    };
    for line in lines.iter().flat_map(|line| line.split('\n')) {
        let more = line.chars().count() + 1;
        if length + more > limit {
            // One line longer than a whole screen may be is cut inside.
            if out.is_empty() {
                out = line.chars().take(limit - 1).collect::<String>() + "\n";
            }
            whole = false;
            break;
        }
        out.push_str(line);
        out.push('\n');
        length += more;
    }
    if !whole && !out.is_empty() {
        out.push_str(REST);
    }
    out.trim_end().to_owned()
}

/// What the meeting app's own window says. A piece that is only this is no
/// content; the same word in a sentence is.
const CONTROLS: &[&str] = &[
    "audio",
    "breakout rooms",
    "camera",
    "captions",
    "chat",
    "end",
    "gallery view",
    "leave",
    "leave call",
    "leave meeting",
    "meeting chat",
    "meeting details",
    "more",
    "more options",
    "mute",
    "participants",
    "people",
    "present now",
    "raise hand",
    "react",
    "reactions",
    "record",
    "recording",
    "security",
    "share",
    "share screen",
    "speaker view",
    "start video",
    "stop presenting",
    "stop sharing",
    "stop video",
    "turn off camera",
    "turn off microphone",
    "turn on camera",
    "turn on captions",
    "turn on microphone",
    "unmute",
    "view",
    "view options",
    "you",
    "you are viewing a shared screen",
];

fn words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// Chinese and Japanese have no spaces: two characters count as a word.
fn count(word: &str) -> usize {
    let dense = word
        .chars()
        .filter(|c| matches!(c, '\u{3040}'..='\u{30FF}' | '\u{3400}'..='\u{9FFF}'))
        .count();
    if dense == 0 {
        1
    } else {
        dense.div_ceil(2)
    }
}

/// Whether the pieces hold at least 12 words that are neither in a
/// participant's name nor a control of the meeting window.
pub(crate) fn worth_keeping(pieces: &[Piece], names: &[String]) -> bool {
    let names: std::collections::HashSet<String> =
        names.iter().flat_map(|name| words(name)).collect();
    let said: usize = pieces
        .iter()
        .map(|piece| words(&clean(&piece.text)))
        .filter(|piece| !CONTROLS.contains(&piece.join(" ").as_str()))
        .flatten()
        .filter(|word| !names.contains(word))
        .map(|word| count(&word))
        .sum();
    said >= MIN_WORDS
}
