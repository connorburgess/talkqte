//! Keeps the request's own line labels out of an answer.
//!
//! Every line is sent with a label for citing it: `L5` in a selection, the
//! line's own ID in ordinary Ask. The instructions ask for labels only in
//! `citations`, and a model can still write "according to L5", which means
//! nothing to the person. [`relabel`] drops labels that stand alone in
//! brackets, since the sources under the answer already name those lines, and
//! writes any other as the time the page shows beside that line: "according
//! to the line at 1:59". A noun stays a noun, so the sentence still reads.
//!
//! A label that is also something said is left alone. If the sent lines or the
//! question hold "L5", "L-5", "L five" or "level 5", then L5 in the answer may
//! be that part, road or floor, and nothing here can tell which was meant.
use super::*;
use std::collections::HashMap;

/// A sent label in the answer: its bytes, and which line it names.
#[derive(Clone, Copy)]
struct Found {
    start: usize,
    end: usize,
    line: usize,
}

/// `answer` with no sent label left in it, except one that may be a real
/// term. Text without a label comes back unchanged.
pub(super) fn relabel(answer: &str, scope: &Scope, question: &str) -> String {
    let found = find(answer, scope, question);
    let mut out = String::with_capacity(answer.len());
    let mut from = 0;
    let mut at = 0;
    while at < found.len() {
        // "L1, L3 and L5" is one mention of three lines.
        let mut last = at;
        while last + 1 < found.len()
            && joiner(&answer[found[last].end..found[last + 1].start]).is_some()
        {
            last += 1;
        }
        let run = &found[at..=last];
        at = last + 1;
        out.push_str(&answer[from..run[0].start]);
        let after = &answer[run[run.len() - 1].end..];
        from = answer.len() - after.len();
        if let Some(open) = bracket(&out, after) {
            // Only labels in the brackets: nothing is said there.
            out.truncate(open);
            from += after.find([')', ']']).map_or(0, |close| close + 1);
            if out.ends_with(' ') {
                out.pop();
            } else if out.is_empty() || out.ends_with('\n') {
                from += answer[from..].len() - answer[from..].trim_start_matches(' ').len();
            }
            continue;
        }
        let (keep, the) = lead(&out);
        out.truncate(keep);
        // "the L5 line" would otherwise end with a second "line".
        if the {
            from += [" lines", " line"]
                .iter()
                .find(|word| {
                    answer[from..]
                        .strip_prefix(**word)
                        .is_some_and(|rest| !rest.starts_with(|c: char| c.is_alphanumeric()))
                })
                .map_or(0, |word| word.len());
        }
        out.push_str(if starts_sentence(&out) { "The" } else { "the" });
        out.push_str(if run.len() > 1 {
            " lines at "
        } else {
            " line at "
        });
        for (n, label) in run.iter().enumerate() {
            if n > 0 {
                let between = &answer[run[n - 1].end..label.start];
                out.push_str(joiner(between).unwrap_or(between));
            }
            out.push_str(&shown_time(scope.lines[label.line].at_ms));
        }
    }
    out.push_str(&answer[from..]);
    out
}

/// A line's time as the page writes it (`clockTime` in `src/lib/types.ts`).
fn shown_time(ms: u64) -> String {
    format!("{}:{:02}", ms / 60_000, ms / 1_000 % 60)
}

/// Every sent label written in `answer` as a word of its own, in order.
fn find(answer: &str, scope: &Scope, question: &str) -> Vec<Found> {
    let sent: HashMap<String, usize> = (0..scope.lines.len())
        .map(|index| (scope.sent_label(index).to_lowercase(), index))
        .collect();
    let longest = sent.keys().map(String::len).max().unwrap_or(0);
    let mut said: Option<Vec<Vec<String>>> = None;
    let mut real: HashMap<usize, bool> = HashMap::new();
    let mut out: Vec<Found> = Vec::new();
    let mut from = 0;
    while from < answer.len() {
        let opens = out
            .last()
            .is_some_and(|label| label.end < from && joiner(&answer[label.end..from]).is_some())
            || !joined(answer[..from].chars().rev());
        let label = answer[from..]
            .starts_with(|c: char| c.is_ascii_alphanumeric())
            .then_some(())
            .filter(|_| opens)
            .and_then(|_| longest_label(answer, from, longest, &sent));
        let Some(label) = label else {
            from += answer[from..].chars().next().map_or(1, char::len_utf8);
            continue;
        };
        let held = *real.entry(label.line).or_insert_with(|| {
            let said = said.get_or_insert_with(|| {
                scope
                    .lines
                    .iter()
                    .map(|line| line.text.as_str())
                    .chain([question])
                    .map(spoken)
                    .collect()
            });
            let term = spoken(&scope.sent_label(label.line));
            said.iter()
                .any(|words| words.windows(term.len()).any(|at| at == term))
        });
        from = label.end;
        if !held {
            out.push(label);
        }
    }
    out
}

/// The longest sent label that starts at `from` and ends where a word does.
fn longest_label(
    answer: &str,
    from: usize,
    longest: usize,
    sent: &HashMap<String, usize>,
) -> Option<Found> {
    let run = answer[from..]
        .bytes()
        .take(longest)
        .take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b':'))
        .count();
    (1..=run).rev().find_map(|len| {
        let end = from + len;
        let line = *sent.get(&answer[from..end].to_lowercase())?;
        let rest = &answer[end..];
        // "L5-certified" and "L5.2" are other words. "L1-L5" is two labels.
        let range =
            rest.starts_with(['-', '/']) && longest_label(answer, end + 1, longest, sent).is_some();
        (range || !joined(rest.chars())).then_some(Found {
            start: from,
            end,
            line,
        })
    })
}

/// Whether the word next to a label runs on into it: a letter or digit, or
/// one behind a mark that joins words. Read outwards from the label.
fn joined(mut outwards: impl Iterator<Item = char>) -> bool {
    match outwards.next() {
        Some(c) if c.is_alphanumeric() || c == '_' => true,
        Some('-' | '/' | '.' | ':' | '#' | '@') => {
            outwards.next().is_some_and(char::is_alphanumeric)
        }
        _ => false,
    }
}

/// What stands between two labels of one mention, without a repeated "line".
fn joiner(between: &str) -> Option<&str> {
    let text = [" lines ", " line "]
        .iter()
        .find_map(|word| between.strip_suffix(word))
        .map_or(between, |text| &between[..text.len() + 1]);
    [
        ",", ";", "&", "/", "-", "\u{2013}", "\u{2014}", "and", "or", "to", "through", ", and",
        ", or",
    ]
    .contains(&text.trim_matches(' '))
    .then_some(text)
}

/// Where the brackets around a mention open, when they hold nothing else but
/// a word that introduces it: "(L5)", "[see lines L1, L2]".
fn bracket(before: &str, after: &str) -> Option<usize> {
    let open = before.rfind(['(', '['])?;
    let close = if before[open..].starts_with('(') {
        ')'
    } else {
        ']'
    };
    let word = before[open + 1..].trim().to_lowercase();
    let introduces = word.split([' ', ':']).all(|word| {
        [
            "", "see", "from", "per", "source", "sources", "line", "lines",
        ]
        .contains(&word)
    });
    (introduces && after.starts_with(close)).then_some(open)
}

/// Where the words that belong to a label start ("the line L5", "lines L1"),
/// and whether "the" stood right before the label.
fn lead(before: &str) -> (usize, bool) {
    let strip = |text: &str, word: &str| {
        let keep = text.len().checked_sub(word.len())?;
        let same = text
            .get(keep..)
            .is_some_and(|end| end.eq_ignore_ascii_case(word));
        (same && !text[..keep].ends_with(|c: char| c.is_alphanumeric())).then_some(keep)
    };
    let line = strip(before, "lines ").or_else(|| strip(before, "line "));
    let mut keep = line.unwrap_or(before.len());
    if line.is_some() {
        keep = strip(&before[..keep], "selected ").unwrap_or(keep);
    }
    match strip(&before[..keep], "the ") {
        Some(the) => (the, line.is_none()),
        None => (keep, false),
    }
}

/// Whether the next word would be the first of a sentence, line or bullet.
fn starts_sentence(before: &str) -> bool {
    let text = before.trim_end_matches([' ', '"', '\u{201C}', '(']);
    text.is_empty()
        || text.ends_with(['\n', '.', '!', '?'])
        || matches!(text.rsplit('\n').next(), Some("-" | "*" | "\u{2022}"))
}

/// Words as they could have been said, so a label can be looked for in them:
/// lower case, letters apart from digits, small numbers as digits and "level"
/// as L. "L5", "L-5", "l five" and "Level 5" are all `l`, `5`.
fn spoken(text: &str) -> Vec<String> {
    const NUMBERS: [&str; 21] = [
        "zero",
        "one",
        "two",
        "three",
        "four",
        "five",
        "six",
        "seven",
        "eight",
        "nine",
        "ten",
        "eleven",
        "twelve",
        "thirteen",
        "fourteen",
        "fifteen",
        "sixteen",
        "seventeen",
        "eighteen",
        "nineteen",
        "twenty",
    ];
    let mut words: Vec<String> = Vec::new();
    let mut last: Option<char> = None;
    for c in text.chars().flat_map(char::to_lowercase) {
        if c.is_alphanumeric() {
            match (last, words.last_mut()) {
                (Some(before), Some(word)) if before.is_numeric() == c.is_numeric() => word.push(c),
                _ => words.push(c.to_string()),
            }
        }
        last = c.is_alphanumeric().then_some(c);
    }
    for word in &mut words {
        if word == "level" {
            *word = "l".into();
        } else if let Some(n) = NUMBERS.iter().position(|number| number == word) {
            *word = n.to_string();
        }
    }
    words
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target() -> ResolvedModel {
        ResolvedModel::from_curated(&llm_provider::ANTHROPIC_MODELS[2])
    }
    const SAID: [&str; 5] = [
        "We got two quotes for the soup and bread.",
        "Fennel and Rye is cheaper.",
        "Marlow Kitchen can bake without gluten.",
        "Then let's go with Marlow Kitchen.",
        "Fine by me. Odile will confirm by Thursday.",
    ];
    /// Fictional lines at 1:31, 1:38, 1:45, 1:52 and 1:59.
    fn lines(id: &str, said: &[&str]) -> Vec<Line> {
        said.iter()
            .enumerate()
            .map(|(i, text)| Line {
                id: format!("{id}{i}"),
                at_ms: 91_000 + i as u64 * 7_000,
                text: (*text).into(),
            })
            .collect()
    }
    fn source() -> Source {
        Source::Current {
            session: "fictional".into(),
        }
    }
    fn selected(said: &[&str], question: &str) -> Prepared {
        let lines = lines("c3-0-", said);
        let ids: Vec<String> = lines.iter().map(|line| line.id.clone()).collect();
        let mut record = Record::default();
        let scope = record
            .prepare_selected(&ids, lines.clone(), source(), target())
            .unwrap();
        record
            .begin_selected(&scope.ticket, question, &target(), &source(), lines)
            .unwrap()
    }
    fn whole(id: &str) -> Prepared {
        let mut record = Record::default();
        let scope = record
            .prepare_source(lines(id, &SAID), source(), false, target())
            .unwrap();
        record
            .begin(&scope.ticket, "Who confirms?", &target())
            .unwrap()
    }
    fn shown(p: &Prepared, answer: &str, cited: &str) -> String {
        let reply = json!({"answer":answer,"insufficient":false,"citations":[cited]});
        let checked = validate(&reply.to_string(), p).unwrap();
        assert!(checked.checks.is_empty());
        checked.answer
    }

    #[test]
    fn a_label_in_a_selected_answer_becomes_the_time_of_its_line() {
        let p = selected(&SAID, "Who confirms, and by when?");
        for (answer, expected) in [
            // What a real model wrote on 25 December 2026.
            (
                "Odile will confirm the order with Marlow Kitchen by Thursday, according to L5.",
                "Odile will confirm the order with Marlow Kitchen by Thursday, according to the line at 1:59.",
            ),
            // In brackets it says nothing the sources don't.
            ("Odile confirms (L5).", "Odile confirms."),
            ("Odile confirms [see lines L4, L5].", "Odile confirms."),
            ("Two quotes [L1][L2] came in.", "Two quotes came in."),
            ("(L5) Odile confirms.", "Odile confirms."),
            ("- (L4) Marlow Kitchen\n- [L5] Odile", "- Marlow Kitchen\n- Odile"),
            // Anywhere else the sentence needs its noun.
            ("L5 says Odile confirms.", "The line at 1:59 says Odile confirms."),
            ("Yes. Line L5 says so.", "Yes. The line at 1:59 says so."),
            ("- L5: Odile confirms.", "- The line at 1:59: Odile confirms."),
            ("See the L5 line for that.", "See the line at 1:59 for that."),
            ("In the selected line L5, she agrees.", "In the line at 1:59, she agrees."),
            ("It is L5's point.", "It is the line at 1:59's point."),
            ("They agree in l5.", "They agree in the line at 1:59."),
            (
                "Lines L1, L3 and L4 cover it.",
                "The lines at 1:31, 1:45 and 1:52 cover it.",
            ),
            ("L1-L5 cover it.", "The lines at 1:31-1:59 cover it."),
            ("From L1 to line L5.", "From the lines at 1:31 to 1:59."),
            ("Quotes (from Marlow, L1) came.", "Quotes (from Marlow, the line at 1:31) came."),
        ] {
            assert_eq!(shown(&p, answer, "L5"), expected);
        }
        // Not a label that was sent, or part of another word.
        for same in [
            "Nothing about L6, L0, L50 or L05.",
            "An L5-certified XL5 with CSL-L5, L5.2 and L5s.",
            "Two quotes, 1:59 and $900.\n\n- Odile",
        ] {
            assert_eq!(shown(&p, same, "L5"), same);
        }
        // An answer that says the lines don't say is read the same way.
        let reply = json!({"answer":"L5 doesn't say.","insufficient":true,"citations":[]});
        let checked = validate(&reply.to_string(), &p).unwrap();
        assert_eq!(checked.answer, "The line at 1:59 doesn't say.");
        // Nothing but labels is no answer.
        let reply = json!({"answer":"(L4, L5).","insufficient":false,"citations":["L5"]});
        let error = validate(&reply.to_string(), &p).unwrap_err();
        assert!(error.contains("empty answer"), "{error}");
    }

    #[test]
    fn a_real_term_that_looks_like_a_label_survives() {
        let answer = "Take the L2 to the depot (L2), then fit it.";
        for heard in [
            "Take the L2 past the fictional depot.",
            "The part is an L-2.",
            "The l two bracket is loose.",
            "Ask level two support.",
        ] {
            let p = selected(&["Which one?", heard], "Which one?");
            assert_eq!(shown(&p, answer, "L2"), answer, "{heard}");
            // Another label is still replaced beside it.
            assert_eq!(
                shown(&p, "L1 asks about the L2.", "L2"),
                "The line at 1:31 asks about the L2."
            );
        }
        // The person's own word is one they understand.
        let p = selected(&SAID, "What about the L2?");
        assert_eq!(shown(&p, answer, "L2"), answer);
        // "L20" and "two" alone are not L2.
        let p = selected(&["The L20 is shut.", "All two of them."], "Which?");
        assert_eq!(shown(&p, "So L2 says.", "L2"), "So the line at 1:38 says.");
    }

    #[test]
    fn ordinary_ask_shows_no_line_id() {
        for id in ["saved-line-", "c3-0-"] {
            let p = whole(id);
            let cited = format!("{id}4");
            assert_eq!(
                shown(&p, &format!("Odile confirms, according to {id}4."), &cited),
                "Odile confirms, according to the line at 1:59."
            );
            assert_eq!(
                shown(&p, &format!("Odile confirms ({id}3, {id}4)."), &cited),
                "Odile confirms."
            );
            // A longer ID is not the shorter one that starts it.
            let longer = format!("Nothing in {id}40.");
            assert_eq!(shown(&p, &longer, &cited), longer);
        }
    }
}
