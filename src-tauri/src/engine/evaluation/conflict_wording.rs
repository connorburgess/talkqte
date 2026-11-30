//! A wording guard on model cues in meeting mode. Under a blind judge, false
//! conflicts were a fifth of the rejected cues; this pattern removed half of
//! them and no cue the judge found useful or partly useful. It is a narrow
//! English word check, not conflict detection: a real contradiction worded
//! without these words is still shown, and a false one worded differently is
//! not caught.
//!
//! The pattern is `\b(conflict|conflicts|versus|vs\.?|which is it|which is
//! right|which is correct|which date|or not|but now|now says)\b`, ignoring
//! case, with an ASCII word boundary as in `running_list`. `vs\.?` matches
//! exactly where the whole word `vs` does. "Earlier … now" is deliberately not
//! in it: that is a correct cue's shape.

const PHRASES: &[&str] = &[
    "conflict",
    "conflicts",
    "versus",
    "vs",
    "which is it",
    "which is right",
    "which is correct",
    "which date",
    "or not",
    "but now",
    "now says",
];

/// Whether a model cue's words match the conflict-wording pattern.
pub(super) fn conflict_wording(cue: &str) -> bool {
    super::running_list::any_whole_word(cue.to_ascii_lowercase().as_bytes(), PHRASES)
}

#[cfg(test)]
mod tests {
    use super::conflict_wording;

    #[test]
    fn every_alternative_matches_in_any_case() {
        for cue in [
            "Is there a conflict with Friday?",
            "These two dates CONFLICTS here.",
            "Friday versus Thursday for the report?",
            "Friday vs Thursday?",
            "Friday vs. Thursday?",
            "Friday or Thursday, which is it?",
            "Which is right: forty or fifty?",
            "Forty or fifty, which is correct?",
            "Which date holds for the fictional fair?",
            "Is the hall booked or not?",
            "It was Friday but now Thursday?",
            "The plan now says Thursday.",
        ] {
            assert!(conflict_wording(cue), "{cue}");
        }
    }

    #[test]
    fn whole_words_only_and_nothing_else() {
        for cue in [
            "Are the dates conflicting?",
            "Conflicted about the fictional venue?",
            "A versatile hall suits both sessions.",
            "The ornate hall seats forty.",
            "Now confirm the Friday delivery.",
            "Is Thursday now the fictional deadline?",
            "Which hall did the fictional team book?",
            "Notify vsmith about the fictional fair.",
            "Order nothing until the budget is set.",
            "Earlier: the hall closes at four; now booked at five.",
            "The hall booking ends before that workshop.",
        ] {
            assert!(!conflict_wording(cue), "{cue}");
        }
    }
}
