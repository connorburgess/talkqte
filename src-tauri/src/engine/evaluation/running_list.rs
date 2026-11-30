//! The optional running list: older lines from this session that state a
//! date, a commitment, a decision or a numeric constraint, chosen by fixed
//! phrase rules with no model call. Off unless the reviewed processor opts in
//! (`ProcessorConfiguration::with_running_list`).
//!
//! The rules are the lab's (`scripts/cue-running-list.mjs`, measured in the
//! private transcript-replay harness) translated without change, with the
//! JavaScript regular-expression semantics they were measured under: case is
//! ignored for ASCII letters only, a word boundary is between an ASCII
//! letter, digit or `_` and anything else, `\s` is JavaScript's whitespace
//! set, and the word count is `text.split(/\s+/).length`.
//! `scripts/fixtures/cue-running-list.json` pins both sides to the same
//! answers.

/// At most this many running-list lines are added to one request.
pub(crate) const RUNNING_LIST_LINES: usize = 8;

const DATE_WORDS: &[&str] = &[
    "monday",
    "tuesday",
    "wednesday",
    "thursday",
    "friday",
    "saturday",
    "sunday",
    "january",
    "february",
    "march",
    "april",
    "may",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
    "today",
    "tomorrow",
    "tonight",
    "next week",
    "next month",
    "next quarter",
    "next year",
    "this week",
    "this month",
    "this quarter",
    "end of day",
    "end of week",
    "end of month",
    "end of quarter",
    "end of year",
    "end of the day",
    "end of the week",
    "end of the month",
    "end of the quarter",
    "end of the year",
    "q1",
    "q2",
    "q3",
    "q4",
];
const COMMIT_WORDS: &[&str] = &[
    "i'll",
    "i will",
    "we'll",
    "we will",
    "i'm going to",
    "we're going to",
    "i am going to",
    "let me check",
    "let me see",
    "let me send",
    "let me get",
    "let me look",
    "i can do",
    "i can get",
    "i can send",
    "i can have",
    "we can do",
    "we can get",
    "we can send",
    "we can have",
    "on my plate",
];
const DECIDE_WORDS: &[&str] = &[
    "let's go with",
    "we'll go with",
    "we will go with",
    "decided",
    "agreed",
    "that's the plan",
    "the plan is",
    "mvp",
    "first step",
    "scope",
];
const CONSTRAINT_WORDS: &[&str] = &[
    "must", "have to", "has to", "need to", "needs to", "deadline", "budget", "can't", "cannot",
    "only", "limit", "before", "after", "until", "no later",
];
const NUMBER_UNITS: &[&str] = &[
    "%", "percent", "million", "thousand", "day", "week", "month", "hour",
];

/// JavaScript's `\s`.
fn js_space(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{0b}' | '\u{0c}' | '\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200a}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202f}'
                | '\u{205f}'
                | '\u{3000}'
                | '\u{feff}'
    )
}

/// JavaScript's `\w`, for `\b`.
fn word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn boundary_before(text: &[u8], at: usize) -> bool {
    at == 0 || !word_byte(text[at - 1])
}

fn boundary_after(text: &[u8], end: usize) -> bool {
    end == text.len() || !word_byte(text[end])
}

/// Byte offsets where `phrase` occurs as a whole word or words, in text
/// already lowercased for ASCII (offsets are unchanged by that).
fn whole_word_ends<'a>(
    text: &'a [u8],
    phrase: &'a str,
) -> impl Iterator<Item = (usize, usize)> + 'a {
    let p = phrase.as_bytes();
    (0..text.len().saturating_sub(p.len() - 1)).filter_map(move |at| {
        let end = at + p.len();
        (end <= text.len()
            && &text[at..end] == p
            && boundary_before(text, at)
            && boundary_after(text, end))
        .then_some((at, end))
    })
}

pub(super) fn any_whole_word(text: &[u8], phrases: &[&str]) -> bool {
    phrases
        .iter()
        .any(|phrase| whole_word_ends(text, phrase).next().is_some())
}

/// `\b\d{1,2}(st|nd|rd|th)\b`
fn ordinal_day(text: &[u8]) -> bool {
    (0..text.len()).any(|at| {
        if !boundary_before(text, at) {
            return false;
        }
        let digits = text[at..].iter().take_while(|b| b.is_ascii_digit()).count();
        (1..=2).contains(&digits)
            && ["st", "nd", "rd", "th"].iter().any(|suffix| {
                let end = at + digits + 2;
                end <= text.len()
                    && &text[at + digits..end] == suffix.as_bytes()
                    && boundary_after(text, end)
            })
    })
}

/// `it is\b.*\b(then|done)` inside the decision group's outer `\b…\b`.
fn it_is_then_or_done(text: &str, lower: &[u8]) -> bool {
    whole_word_ends(lower, "it is").any(|(_, end)| {
        // `.` stops at a line terminator.
        let rest = &text[end..];
        let stop = rest
            .find(['\n', '\r', '\u{2028}', '\u{2029}'])
            .map_or(lower.len(), |at| end + at);
        let tail = &lower[..stop];
        whole_word_ends(tail, "then")
            .chain(whole_word_ends(tail, "done"))
            .any(|(at, _)| at >= end)
    })
}

/// `(\$\s?\d|\d+\s?(%|percent|k\b|million|thousand|days?|weeks?|months?|hours?))`
fn number(text: &str, lower: &[u8]) -> bool {
    let after_space = |at: usize| -> Vec<usize> {
        // `\s?` may take one whitespace character or none.
        let mut starts = vec![at];
        if let Some(c) = text[at..].chars().next() {
            if js_space(c) {
                starts.push(at + c.len_utf8());
            }
        }
        starts
    };
    for (at, b) in lower.iter().enumerate() {
        if *b == b'$'
            && after_space(at + 1)
                .into_iter()
                .any(|i| lower.get(i).is_some_and(u8::is_ascii_digit))
        {
            return true;
        }
        // The end of each run of digits; a shorter run is followed by a digit.
        if b.is_ascii_digit() && !lower.get(at + 1).is_some_and(u8::is_ascii_digit) {
            for i in after_space(at + 1) {
                let rest = &lower[i..];
                if NUMBER_UNITS
                    .iter()
                    .any(|unit| rest.starts_with(unit.as_bytes()))
                    || (rest.first() == Some(&b'k') && boundary_after(lower, i + 1))
                {
                    return true;
                }
            }
        }
    }
    false
}

/// `text.split(/\s+/).length`: runs of whitespace plus one.
fn js_word_count(text: &str) -> usize {
    let mut runs = 0;
    let mut in_space = false;
    for c in text.chars() {
        let space = js_space(c);
        if space && !in_space {
            runs += 1;
        }
        in_space = space;
    }
    runs + 1
}

/// Whether a line belongs on the running list (the lab's `ledgerWorthy`).
pub(crate) fn running_list_worthy(text: &str) -> bool {
    let words = js_word_count(text);
    if words < 5 {
        return false;
    }
    let lower = text.to_ascii_lowercase();
    let lower = lower.as_bytes();
    let date = any_whole_word(lower, DATE_WORDS) || ordinal_day(lower);
    let decide = any_whole_word(lower, DECIDE_WORDS) || it_is_then_or_done(text, lower);
    let commit = any_whole_word(lower, COMMIT_WORDS);
    let constraint = any_whole_word(lower, CONSTRAINT_WORDS);
    date || decide || (commit && words >= 6) || (constraint && number(text, lower))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_commitments_decisions_and_numeric_constraints_qualify() {
        for text in [
            "The fictional kiosk opens on Friday morning.",
            "We said the Juniper report is due on the 14th.",
            "Let us aim for the end of the month here.",
            "That leaves Q3 for the fictional garden launch.",
            "I'll send the Harbour budget sheet over later.",
            "We will have the fictional stage plan ready.",
            "Okay, let's go with the smaller hall then.",
            "So we agreed on the blue fictional banners.",
            "Fine, so it is settled and done, moving on.",
            "The fictional festival budget is capped at $4,000.",
            "We cannot spend more than $4,000 on the stage.",
            "Setup needs to finish within 3 days of delivery.",
            "The venue can only hold 40% more people.",
        ] {
            assert!(running_list_worthy(text), "{text}");
        }
    }

    #[test]
    fn small_talk_short_lines_and_lone_signals_do_not() {
        for text in [
            "How was your weekend, all good?",
            "Ha, yes, the coffee here is great.",
            "Can everyone hear me okay now?",
            // Under five words, whatever it says.
            "Due Friday, agreed.",
            // A commitment needs six words.
            "I'll do it right away.",
            // A constraint needs a number, and a number a constraint.
            "We must keep the fictional banners blue.",
            "There were 40 people at the fictional fair.",
            // Whole words only.
            "The sundial and mayonnaise were in the shed.",
            "Our telescope and agreedness are lovely words.",
            // `\d{1,2}` with a boundary before: not a three-digit number.
            "Room 121st is a fictional name for it.",
        ] {
            assert!(!running_list_worthy(text), "{text}");
        }
    }

    #[test]
    fn javascript_details_are_kept() {
        // `may` is a month to the lab's rule, as measured.
        assert!(running_list_worthy("We may want to revisit that one."));
        // `k\b`, but `days?` without a trailing boundary.
        assert!(running_list_worthy("The budget is only 15k for it."));
        assert!(!running_list_worthy("The budget is only 15kg for the set."));
        assert!(running_list_worthy(
            "We need to block 2 dayshifts for this."
        ));
        // One optional whitespace character between number and unit.
        assert!(running_list_worthy(
            "We need to leave 2 days for the review."
        ));
        assert!(!running_list_worthy(
            "We need to leave 2  days for the review."
        ));
        // Spelled-out numbers are not numbers to the rule.
        assert!(!running_list_worthy(
            "We must stay under four thousand pounds."
        ));
        // Leading whitespace adds an empty word, as `split` does.
        assert_eq!(js_word_count(" a b"), 3);
        assert_eq!(js_word_count("a b "), 3);
        assert_eq!(js_word_count(""), 1);
        // `it is … then|done` stops at a line break.
        assert!(!running_list_worthy(
            "Well it is what\nit was then, honestly."
        ));
        // Non-ASCII letters do not fold into ASCII ones.
        assert!(!running_list_worthy("Fine, ſcope is not a word we use."));
    }
}
