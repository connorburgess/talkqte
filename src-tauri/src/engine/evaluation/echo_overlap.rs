//! The echo-overlap guard on model cues: a cue whose content words are
//! nearly all in the lines it cites restates what the listener just heard.
//! Exactly the round 12 lab rule. Each text is lowercased, split into
//! maximal runs of `a-z 0-9 $ % ' .`, each run trimmed of leading and
//! trailing `.` and `'`; a token counts if it is longer than two characters,
//! not a stop word and not a name word, and the tokens form a set. The
//! overlap is the share of the cue's words found among all cited lines'
//! words; at 70% or more the cue is an echo. A cue with no content words is
//! never one.

use std::collections::BTreeSet;

/// The lab's stop words, exactly (114).
pub(super) const STOP_WORDS: &[&str] = &[
    "a", "an", "the", "and", "or", "but", "if", "then", "so", "of", "to", "in", "on", "at", "for",
    "from", "by", "with", "without", "about", "as", "is", "are", "was", "were", "be", "been",
    "being", "do", "does", "did", "done", "have", "has", "had", "it", "its", "this", "that",
    "these", "those", "there", "here", "what", "which", "who", "whom", "whose", "when", "where",
    "why", "how", "not", "no", "yes", "you", "your", "yours", "we", "our", "us", "they", "their",
    "them", "he", "she", "his", "her", "i", "me", "my", "can", "could", "will", "would", "should",
    "shall", "may", "might", "must", "just", "only", "also", "still", "now", "earlier", "said",
    "says", "say", "before", "after", "than", "more", "most", "very", "much", "many", "any",
    "some", "all", "each", "every", "one", "two", "either", "whether", "into", "over", "under",
    "up", "down", "out", "off", "again",
];

/// At this share of the cue's words or more, the cue is an echo.
const THRESHOLD_PERCENT: usize = 70;

/// The lowercased whitespace words of a name or speaker label.
pub(super) fn name_words<'a>(labels: impl IntoIterator<Item = &'a str>) -> BTreeSet<String> {
    labels
        .into_iter()
        .flat_map(str::split_whitespace)
        .map(str::to_lowercase)
        .collect()
}

/// A text's content words.
pub(super) fn words(text: &str, names: &BTreeSet<String>) -> BTreeSet<String> {
    text.to_lowercase()
        .split(|c: char| {
            !(c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '$' | '%' | '\'' | '.'))
        })
        .map(|run| run.trim_matches(|c: char| c == '.' || c == '\''))
        .filter(|token| token.len() > 2 && !STOP_WORDS.contains(token) && !names.contains(*token))
        .map(str::to_string)
        .collect()
}

/// The cue's content words found among the cited lines' words, and how many
/// content words the cue has.
pub(super) fn overlap(cue: &str, cited: &[&str], names: &BTreeSet<String>) -> (usize, usize) {
    let cue = words(cue, names);
    let lines: BTreeSet<String> = cited.iter().flat_map(|line| words(line, names)).collect();
    (cue.intersection(&lines).count(), cue.len())
}

/// Whether the cue restates the cited lines: 70% or more of its words.
pub(super) fn is_echo(cue: &str, cited: &[&str], names: &BTreeSet<String>) -> bool {
    let (found, total) = overlap(cue, cited, names);
    total > 0 && found * 100 >= total * THRESHOLD_PERCENT
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names() -> BTreeSet<String> {
        name_words(["Priya", "Alex", "Sam", "Lena", "Robin"])
    }

    #[test]
    fn the_stop_word_list_is_the_labs() {
        assert_eq!(STOP_WORDS.len(), 114);
        let unique: BTreeSet<_> = STOP_WORDS.iter().collect();
        assert_eq!(unique.len(), 114);
    }

    #[test]
    fn the_five_worked_examples() {
        struct Example {
            cue: &'static str,
            cited: Vec<&'static str>,
            cue_words: &'static [&'static str],
            found: usize,
            total: usize,
            dropped: bool,
        }
        let n = names();
        let legal = "Legal said privacy review takes two full business days.";
        let examples = [
            Example {
                cue: "We only have JPEGs and PNGs for now.",
                cited: vec!["We only have JPEGs and PNGs right now, no vector files."],
                cue_words: &["jpegs", "pngs"],
                found: 2,
                total: 2,
                dropped: true,
            },
            Example {
                cue: "Legal review takes two business days.",
                cited: vec![legal],
                cue_words: &["business", "days", "legal", "review", "takes"],
                found: 5,
                total: 5,
                dropped: true,
            },
            Example {
                cue: "Who owns the release checklist, and by when?",
                cited: vec!["Someone should send the release checklist to QA before Thursday."],
                cue_words: &["checklist", "owns", "release"],
                found: 2,
                total: 3,
                dropped: false,
            },
            Example {
                cue: "Two business days won't fit Thursday to Friday?",
                cited: vec![
                    legal,
                    "I'll send the checklist to legal on Thursday morning so we can ship Friday?",
                ],
                cue_words: &["business", "days", "fit", "friday", "thursday", "won't"],
                found: 4,
                total: 6,
                dropped: false,
            },
            Example {
                cue: "Robin, the endpoint blocks Lena's Thursday staging.",
                cited: vec!["I should have something on staging by Thursday, but the postcode lookup depends on Robin's endpoint."],
                cue_words: &["blocks", "endpoint", "lena's", "staging", "thursday"],
                found: 3,
                total: 5,
                dropped: false,
            },
        ];
        for e in examples {
            let got: Vec<_> = words(e.cue, &n).into_iter().collect();
            assert_eq!(got, e.cue_words, "{}", e.cue);
            assert_eq!(
                overlap(e.cue, &e.cited, &n),
                (e.found, e.total),
                "{}",
                e.cue
            );
            assert_eq!(is_echo(e.cue, &e.cited, &n), e.dropped, "{}", e.cue);
        }
    }

    #[test]
    fn exactly_seventy_percent_is_an_echo_and_just_under_is_not() {
        let n = BTreeSet::new();
        let line = "alpha bravo charlie delta echo foxtrot golf";
        // 7 of 10 = 70%: dropped.
        let cue = "alpha bravo charlie delta echo foxtrot golf hotel india juliet";
        assert_eq!(overlap(cue, &[line], &n), (7, 10));
        assert!(is_echo(cue, &[line], &n));
        // 7 of 11 is under 70%: kept.
        let cue = "alpha bravo charlie delta echo foxtrot golf hotel india juliet kilo";
        assert_eq!(overlap(cue, &[line], &n), (7, 11));
        assert!(!is_echo(cue, &[line], &n));
        // 2 of 3 is under 70%: kept.
        assert!(!is_echo("alpha bravo zulu", &[line], &n));
    }

    #[test]
    fn names_stop_words_and_tokens() {
        let n = names();
        // Names and stop words are not content words; a possessive stays.
        assert_eq!(
            words("Robin and Priya said Lena's budget is now fixed.", &n),
            ["budget", "fixed", "lena's"].map(String::from).into()
        );
        // Only stop words, names and short tokens: never an echo.
        assert!(!is_echo("Can we, Sam?", &["Can we, Sam?"], &n));
        // Every cited line counts, not only the newest.
        let a = "The fictional kiosk opens Friday.";
        let b = "Banners arrive Thursday.";
        assert!(is_echo(
            "Kiosk opens Friday; banners arrive Thursday.",
            &[a, b],
            &n
        ));
        assert!(!is_echo(
            "Kiosk opens Friday; banners arrive Thursday.",
            &[b],
            &n
        ));
        // `$`, `%` and inner `.` stay in a token; edge `.` and `'` go.
        assert_eq!(
            words("'Budget' is $4.5k, up 12%.", &BTreeSet::new()),
            ["$4.5k", "12%", "budget"].map(String::from).into()
        );
        // Other characters separate, curly apostrophes included.
        assert_eq!(
            words("won’t re-plan", &BTreeSet::new()),
            ["plan", "won"].map(String::from).into()
        );
        // The engine's one label is a name word.
        assert!(name_words(["Speaker"]).contains("speaker"));
    }
}
