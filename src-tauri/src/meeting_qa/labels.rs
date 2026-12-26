//! Keeps the IDs lines were sent with out of an answer's text.
//!
//! The instructions ask for IDs only in `citations`, and a model can still
//! write one in a sentence, where it means nothing to the person. Each exact
//! ID becomes the time the page shows for its line. Only the ID is replaced:
//! every other character the model wrote stays.
use super::*;
use std::collections::HashMap;

/// What a sent ID stands for, and when.
struct Sent {
    noun: &'static str,
    at_ms: u64,
}

/// `answer` with each sent ID written as the time of its line or screen.
pub(super) fn relabel(answer: &str, scope: &Scope) -> String {
    let lines = scope.lines.iter().enumerate().map(|(index, line)| {
        let at_ms = line.at_ms;
        let noun = "line";
        (scope.sent_label(index).to_lowercase(), Sent { noun, at_ms })
    });
    let screens = scope.screens.iter().map(|screen| {
        let at_ms = screen.at_ms;
        let noun = "screen";
        (screen.id.clone(), Sent { noun, at_ms })
    });
    let sent: HashMap<String, Sent> = lines.chain(screens).collect();
    let longest = sent.keys().map(String::len).max().unwrap_or(0);
    let mut out = String::with_capacity(answer.len());
    let mut at = 0;
    while let Some(next) = answer[at..].chars().next() {
        let starts = !answer[..at].ends_with(|c: char| c.is_alphanumeric() || c == '_');
        let found = (1..=longest.min(answer.len() - at))
            .rev()
            .filter(|_| starts)
            .filter_map(|len| Some((at + len, answer.get(at..at + len)?)))
            .find_map(|(end, id)| Some((end, sent.get(&id.to_ascii_lowercase())?)))
            .filter(|&(end, _)| ends_word(&answer[end..]));
        let Some((end, Sent { noun, at_ms })) = found else {
            out.push(next);
            at += next.len_utf8();
            continue;
        };
        // `clockTime` in `src/lib/types.ts` writes it the same way.
        let time = screens::clock(*at_ms);
        out.push_str(&match before(&out) {
            _ if only_ids(answer, at, end, &sent) => time,
            Before::Article => time,
            Before::Line => format!("at {time}"),
            Before::Start => format!("The {noun} at {time}"),
            Before::Other => format!("the {noun} at {time}"),
        });
        at = end;
    }
    out
}

/// Whether an ID can end here: `saved-line-4` is not in `saved-line-40`,
/// and `saved-line-4-6` or `saved-line-4.2` is not that ID alone.
fn ends_word(rest: &str) -> bool {
    let mut rest = rest.chars();
    match rest.next() {
        Some('-' | '\u{2013}' | '/' | '.' | ':') => {
            !rest.next().is_some_and(|c| c.is_ascii_digit())
        }
        c => !c.is_some_and(|c| c.is_alphanumeric() || c == '_'),
    }
}

/// Whether the brackets around `at..end` hold only IDs: `[id]`, `(id, id)`.
fn only_ids(answer: &str, at: usize, end: usize, sent: &HashMap<String, Sent>) -> bool {
    let (Some(open), Some(close)) = (
        answer[..at].rfind(['(', '[']),
        answer[end..].find([')', ']']),
    ) else {
        return false;
    };
    answer[open + 1..end + close]
        .split([' ', ',', ';', '&', '\u{2013}'])
        .all(|word| {
            matches!(word, "" | "and" | "or" | "to")
                || sent.contains_key(&word.to_ascii_lowercase())
        })
}

/// What an ID follows, which decides the words that read properly there.
enum Before {
    /// "the last line", "screens": the noun is already there.
    Line,
    /// "an", "the": the ID stands before a noun of its own.
    Article,
    /// The start of the answer, a line, a bullet or a sentence.
    Start,
    Other,
}

fn before(text: &str) -> Before {
    let line = text.rsplit('\n').next().unwrap_or_default().trim_end();
    let word = line.rsplit([' ', '(', '[']).next().unwrap_or_default();
    match word.to_lowercase().as_str() {
        "line" | "lines" | "screen" | "screens" => Before::Line,
        "a" | "an" | "the" => Before::Article,
        "approx." | "cf." | "e.g." | "i.e." | "vs." => Before::Other,
        _ if matches!(line, "" | "-" | "*") || line.ends_with(['.', '!', '?']) => Before::Start,
        _ => Before::Other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAID: [&str; 5] = [
        "We got two quotes for the soup and bread.",
        "Fennel and Rye is cheaper.",
        "Marlow Kitchen can bake without gluten.",
        "Then let's go with Marlow Kitchen.",
        "Fine by me. Odile will confirm by Thursday.",
    ];
    /// The fictional lines at 1:31, 1:38, 1:45, 1:52 and 1:59, sent with a
    /// question about a selection (`id` is none) or with ordinary Ask.
    fn asked(id: Option<&str>) -> Prepared {
        let lines: Vec<Line> = SAID
            .iter()
            .enumerate()
            .map(|(i, text)| Line {
                id: format!("{}{}", id.unwrap_or("c3-0-"), i + 1),
                at_ms: 91_000 + i as u64 * 7_000,
                text: (*text).into(),
            })
            .collect();
        let ids: Vec<String> = lines.iter().map(|line| line.id.clone()).collect();
        let target = ResolvedModel::from_curated(&llm_provider::ANTHROPIC_MODELS[2]);
        let source = Source::Current {
            session: "fictional".into(),
        };
        let mut record = Record::default();
        let ask = "Who confirms?";
        if id.is_some() {
            let scope = record.prepare_source(lines, source, false, target.clone());
            record.begin(&scope.unwrap().ticket, ask, &target).unwrap()
        } else {
            let scope =
                record.prepare_selected(&ids, lines.clone(), source.clone(), target.clone());
            record
                .begin_selected(&scope.unwrap().ticket, ask, &target, &source, lines)
                .unwrap()
        }
    }
    /// The answer shown for `answer`, where `#5` stands for the fifth ID.
    fn shown(p: &Prepared, answer: &str) -> String {
        let id = p.scope.sent_label(4);
        let answer = answer.replace('#', id.strip_suffix('5').unwrap());
        for insufficient in [false, true] {
            let reply = json!({"answer":answer,"insufficient":insufficient,"citations":[id]});
            let checked = validate(&reply.to_string(), p).unwrap();
            assert!(checked.checks.is_empty());
            if insufficient {
                return checked.answer;
            }
        }
        unreachable!()
    }

    #[test]
    fn an_id_in_the_text_becomes_its_lines_time_and_nothing_else_changes() {
        for p in [
            asked(None),
            asked(Some("saved-line-")),
            asked(Some("c3-0-")),
        ] {
            for (answer, expected) in [
                // The form a real model wrote on 25 December 2026.
                (
                    "Odile will confirm by Thursday, according to #5.",
                    "Odile will confirm by Thursday, according to the line at 1:59.",
                ),
                // In brackets.
                ("According to [#5], Odile confirms.", "According to [1:59], Odile confirms."),
                ("[#5] says Odile confirms.", "[1:59] says Odile confirms."),
                ("Both (#4) and (#5) say so.", "Both (1:52) and (1:59) say so."),
                (
                    "The plan is stated in (#4) and confirmed in (#5).",
                    "The plan is stated in (1:52) and confirmed in (1:59).",
                ),
                ("Odile confirms [#4], [#5].", "Odile confirms [1:52], [1:59]."),
                ("Odile confirms [#4] and [#5].", "Odile confirms [1:52] and [1:59]."),
                ("Two quotes [#1][#2] came in (#1, #2).", "Two quotes [1:31][1:38] came in (1:31, 1:38)."),
                ("[#5]", "[1:59]"),
                ("(#5)", "(1:59)"),
                ("#5", "The line at 1:59"),
                ("Agreed (as #5 says).", "Agreed (as the line at 1:59 says)."),
                // In separate clauses.
                (
                    "Marlow Kitchen was chosen in #4, #5 adds that Odile confirms.",
                    "Marlow Kitchen was chosen in the line at 1:52, the line at 1:59 adds that Odile confirms.",
                ),
                (
                    "They chose Marlow Kitchen in #4, and #5 adds a deadline.",
                    "They chose Marlow Kitchen in the line at 1:52, and the line at 1:59 adds a deadline.",
                ),
                (
                    "They chose it in #4; #5 says Odile confirms.",
                    "They chose it in the line at 1:52; the line at 1:59 says Odile confirms.",
                ),
                // After a noun or an article of its own.
                ("The two lines #4 and #5 agree.", "The two lines at 1:52 and the line at 1:59 agree."),
                ("The last line #5 says so.", "The last line at 1:59 says so."),
                ("See the line #5 (line #4).", "See the line at 1:59 (line at 1:52)."),
                ("An #5 remark.", "An 1:59 remark."),
                ("See the #5 line.", "See the 1:59 line."),
                ("It says that #5 is final.", "It says that the line at 1:59 is final."),
                // Where a sentence starts, and where it does not.
                ("Yes. #5 says so.\n\n- #4: agreed", "Yes. The line at 1:59 says so.\n\n- The line at 1:52: agreed"),
                ("It is approx. #5.", "It is approx. the line at 1:59."),
                ("The deadline #5 gives.", "The deadline the line at 1:59 gives."),
            ] {
                assert_eq!(shown(&p, answer), expected);
            }
            // Not a sent ID on its own.
            for same in ["#6 and #50.", "#4-5, #4.2 and #4/5.", "x#5 and #5_b."] {
                let id = p.scope.sent_label(4);
                let written = same.replace('#', id.strip_suffix('5').unwrap());
                assert_eq!(shown(&p, same), written);
            }
        }
    }

    #[test]
    fn a_real_term_is_always_left_as_written() {
        for p in [asked(None), asked(Some("saved-line-"))] {
            for answer in [
                "The switch needs L2 support.",
                "Offer L1 and L2 support.",
                "Ask for L1 or L2 support.",
                "He hurt L2.",
                "Take the L5 (L5), line 5, line-5 or level 5.",
                "Two quotes: $900 at 1:59 \u{2013} İstanbul 🍞.",
            ] {
                assert_eq!(shown(&p, answer), answer);
            }
        }
    }

    #[test]
    fn a_reply_full_of_ids_is_read_to_the_end() {
        let p = asked(None);
        let long = "selected-line-1-".repeat(1_000);
        let read = relabel(&long, &p.scope);
        assert_eq!(read.matches("line at 1:31-").count(), 1_000);
    }
}
