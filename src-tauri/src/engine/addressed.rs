//! Whether a line speaks to the listener by name, in the shapes streamed
//! transcription produces: no comma beside the name, the name at the end or
//! in the middle, a request without a question mark, a lower-case or
//! respelled name, and the name and its question in separate fragments
//! (the caller joins those). Used after the stricter `asked_of`, which keeps
//! its own forms; this rule only adds to what it finds.
//!
//! These are word rules, not judgments of meaning. Everything here is
//! fictional-text tested only.

/// Greetings and fillers said before a name ("Hey Mara", "So Mara",
/// "Thanks Mara").
const LEAD_INS: &[&str] = &[
    "hey", "hi", "hello", "so", "ok", "okay", "alright", "and", "um", "uh", "er", "oh", "well",
    "right", "yeah", "yes", "thanks", "cool", "great", "sorry", "actually", "also", "then", "now",
    "but", "perfect", "nice", "good", "yo", "listen", "look",
];

/// Words that, just before the name, make it the object or the subject of
/// something else ("send it to Mara", "as Mara said", "ask Mara"), not the
/// person being spoken to.
const NOT_VOCATIVE_BEFORE: &[&str] = &[
    "to", "with", "for", "and", "or", "nor", "from", "about", "by", "at", "of", "than", "like",
    "the", "a", "an", "ask", "asked", "asks", "asking", "tell", "told", "tells", "thank", "cc",
    "call", "called", "ping", "pinged", "email", "emailed", "let", "maybe", "said", "says", "saw",
    "see", "met", "meet", "know", "knows", "is", "was", "as", "if", "via", "per", "invite",
    "invited", "include", "included", "get", "got", "give", "gave", "send", "sent", "copy",
    "copied", "loop", "looped", "without", "other", "another", "when", "where", "while", "until",
    "before", "after", "because", "since", "unless", "whether", "that", "which", "who", "whom",
    "whose", "mr", "ms", "mrs", "dr", "on", "in", "over", "under", "behind", "beside", "near",
    "what", "how", "why", "does", "do", "did", "can", "could", "will", "would", "should",
];

/// Openers that ask something of "you" when "you" or "your" follows.
const OPENERS: &[&str] = &[
    "can",
    "could",
    "will",
    "would",
    "do",
    "does",
    "did",
    "is",
    "are",
    "was",
    "were",
    "should",
    "shall",
    "have",
    "has",
    "had",
    "may",
    "might",
    "must",
    "didn't",
    "don't",
    "doesn't",
    "can't",
    "couldn't",
    "won't",
    "wouldn't",
    "shouldn't",
    "aren't",
    "isn't",
    "wasn't",
    "weren't",
    "haven't",
    "hasn't",
];

const WH: &[&str] = &["what", "who", "when", "which", "how", "why", "where"];

/// After a question word, words that make it a question rather than a
/// relative clause ("Mara who joined last week" is not asked of her).
const AFTER_WH: &[&str] = &[
    "is", "are", "was", "were", "do", "does", "did", "can", "could", "would", "will", "should",
    "shall", "have", "has", "had", "many", "much", "long", "soon", "often", "about", "far", "else",
    "come", "you", "your",
];

/// A request put to the person just named, at the start of what follows
/// the name.
const REQUESTS: &[&[&str]] = &[
    &["please"],
    &["i", "need"],
    &["we", "need"],
    &["i'd", "need"],
    &["i'll", "need"],
    &["i'd", "like"],
    &["we'd", "like"],
    &["i", "want"],
    &["we", "want"],
    &["let", "me", "know"],
    &["let", "us", "know"],
    &["tell", "me"],
    &["tell", "us"],
    &["you", "need"],
    &["you", "should"],
    &["you", "have", "to"],
    &["you'll", "need"],
    &["you", "can"],
    &["you", "could"],
    &["you", "might"],
    &["you", "there"],
    &["you", "around"],
    &["any", "chance"],
    &["any", "thoughts"],
    &["any", "update"],
    &["any", "updates"],
    &["any", "news"],
    &["any", "idea"],
    &["any", "ideas"],
    &["thoughts"],
    &["quick", "question"],
    &["got", "a", "minute"],
    &["got", "a", "sec"],
    &["over", "to", "you"],
    &["your", "turn"],
    &["your", "thoughts"],
    &["your", "take"],
];

/// Base-form verbs that, straight after the name, tell the person to do
/// something ("Mara send me the deck"). "Mara sent", "Mara takes" and
/// "Mara will send" are statements and do not match.
const IMPERATIVES: &[&str] = &[
    "send", "share", "check", "confirm", "grab", "give", "take", "look", "update", "ping", "email",
    "call", "bring", "review", "follow", "put", "pull", "walk", "help", "remind", "add", "make",
    "get", "go", "jump", "keep", "loop", "circle", "drop", "chase", "sort", "fill", "run", "join",
];

/// Said straight after a name, these are not part of what is asked of it.
const AFTER_NAME_FILLERS: &[&str] = &[
    "um", "uh", "er", "so", "just", "and", "also", "actually", "now", "then", "sorry", "real",
];

/// Words that follow a name without being someone else's surname.
const NOT_SURNAMES: &[&str] = &[
    "i", "you", "we", "they", "he", "she", "it", "the", "a", "an", "and", "so", "um", "uh", "if",
    "please", "thanks", "hey", "hi", "okay", "ok", "just", "quick", "any", "let", "tell", "what",
    "who", "when", "which", "how", "why", "where", "can", "could", "will", "would", "do", "does",
    "did", "is", "are", "was", "were", "should", "have", "has", "had", "may", "might", "must",
];

/// First names that are also everyday words. As a mention they count only
/// written with a capital, and not as a sentence's first word, so "we
/// will see" never mentions a listener called Will.
const WORD_NAMES: &[&str] = &[
    "will", "grace", "joy", "hope", "faith", "mark", "bill", "rose", "june", "may", "april",
    "summer", "dawn", "sky", "art", "pat", "sue", "rob", "frank", "jack", "max", "ray", "gene",
    "chase", "hunter", "mason", "page", "iris", "lily", "ruby", "amber", "rich", "sandy", "penny",
    "holly", "ivy", "guy", "don", "ken", "sunny", "star", "brook", "cliff", "dale", "glen", "lee",
    "drew", "bob", "harper", "reed", "wade", "miles", "jean", "carol", "pearl", "crystal",
];

#[derive(Clone, Debug)]
struct Word {
    norm: String,
    capital: bool,
}

fn normal(word: &str) -> String {
    word.replace(['’', '‘'], "'")
        .trim_matches(|character: char| !character.is_alphanumeric() && character != '\'')
        .trim_matches('\'')
        .to_lowercase()
}

fn words(text: &str) -> Vec<Word> {
    text.split(|c: char| c.is_whitespace() || c == ',' || c == ';' || c == ':' || c == '—')
        .filter_map(|raw| {
            let norm = normal(raw);
            let capital = raw
                .trim_start_matches(|c: char| !c.is_alphanumeric())
                .chars()
                .next()
                .is_some_and(char::is_uppercase);
            (!norm.is_empty()).then_some(Word { norm, capital })
        })
        .collect()
}

/// A spelling-tolerant key for a name, so the respellings a transcriber
/// produces match ("Marra" and "Mara", "Conor" and "Connor", "Katy" and
/// "Katie", "Jon" and "John", "Stephen" and "Steven"). Different names
/// ("Maya", "Mark") keep different keys.
pub(super) fn name_key(word: &str) -> String {
    let lower = word.to_lowercase().replace("ph", "f");
    let mut key = String::new();
    for (index, character) in lower.chars().enumerate() {
        if !character.is_alphabetic() {
            continue;
        }
        let character = match character {
            'y' => 'i',
            'k' => 'c',
            'z' => 's',
            'v' => 'f',
            other => other,
        };
        if character == 'h' && index > 0 {
            continue;
        }
        if key.ends_with(character) {
            continue;
        }
        key.push(character);
    }
    if key.ends_with("ie") || key.ends_with("ei") {
        key.truncate(key.len() - 2);
        key.push('i');
    }
    key
}

/// The listener's name as words to match.
struct Listener {
    first: String,
    surname: Option<String>,
}

impl Listener {
    fn new(name: &str) -> Option<Self> {
        let parts: Vec<String> = name
            .split_whitespace()
            .map(normal)
            .filter(|w| !w.is_empty())
            .collect();
        let first = parts.first()?.clone();
        Some(Self {
            surname: parts
                .get(1..)
                .filter(|rest| !rest.is_empty())
                .map(|rest| rest.join(" ")),
            first,
        })
    }

    /// Whether a word is the listener's first name, as written or respelled.
    /// Short names (three letters or fewer) match only exactly, so "Al"
    /// never matches "all".
    fn is_first(&self, word: &str) -> bool {
        // "Mara's" or "Tobias's" is a possessive, not the person spoken to.
        if word.contains('\'') {
            return false;
        }
        if self.first.chars().count() <= 3 {
            word == self.first
        } else {
            word == self.first || name_key(word) == name_key(&self.first)
        }
    }

    fn is_surname(&self, word: &str) -> bool {
        self.surname
            .as_deref()
            .and_then(|surname| surname.split(' ').next())
            .is_some_and(|surname| word == surname || name_key(word) == name_key(surname))
    }

    /// Where the listener's name stands in `words`: the index of its first
    /// word and one past its last (a following surname is included).
    fn spans(&self, words: &[Word]) -> Vec<(usize, usize)> {
        let mut found = Vec::new();
        let mut index = 0;
        while index < words.len() {
            if self.is_first(&words[index].norm) {
                let end = if words
                    .get(index + 1)
                    .is_some_and(|next| self.is_surname(&next.norm))
                {
                    index + 2
                } else {
                    index + 1
                };
                found.push((index, end));
                index = end;
            } else {
                index += 1;
            }
        }
        found
    }

    /// The context shows another person with the same first name: "the
    /// other Mara", "Mara from finance", "Mara in Accounts", or a different
    /// surname when the listener gave one ("Mara Lopez" for Mara Chen).
    fn someone_else(&self, words: &[Word], (start, end): (usize, usize)) -> bool {
        let before = start
            .checked_sub(1)
            .and_then(|index| words.get(index))
            .map(|word| word.norm.as_str());
        if matches!(before, Some("other" | "another" | "different")) {
            return true;
        }
        let next = words.get(end);
        let after = words.get(end + 1);
        match next.map(|word| word.norm.as_str()) {
            Some("from") => return true,
            Some("over") if after.is_some_and(|word| word.norm == "in") => return true,
            Some("in" | "at") if after.is_some_and(|word| word.capital) => return true,
            _ => {}
        }
        end == start + 1
            && self.surname.is_some()
            && next.is_some_and(|word| {
                word.capital
                    && !NOT_SURNAMES.contains(&word.norm.as_str())
                    && !LEAD_INS.contains(&word.norm.as_str())
                    && !self.is_surname(&word.norm)
            })
    }
}

fn starts_with(words: &[&str], phrase: &[&str]) -> bool {
    words.len() >= phrase.len() && words[..phrase.len()] == *phrase
}

/// Whether the words after the name ask something of the person named.
fn asks(after: &[&str]) -> bool {
    let start = after
        .iter()
        .take_while(|word| AFTER_NAME_FILLERS.contains(*word))
        .count();
    let words = &after[start..];
    match words {
        [] => false,
        [first, second, ..] if *first == "what" && (*second == "a" || *second == "an") => false,
        [first, second, ..]
            if OPENERS.contains(first) && (*second == "you" || *second == "your") =>
        {
            true
        }
        [first, ..]
            if first.contains('\'') && WH.iter().any(|wh| first.starts_with(&format!("{wh}'"))) =>
        {
            true
        }
        [first, second, ..] if WH.contains(first) && AFTER_WH.contains(second) => true,
        [first, ..] if IMPERATIVES.contains(first) => true,
        _ => REQUESTS.iter().any(|phrase| starts_with(words, phrase)),
    }
}

/// Whether the words before a closing name ask something ("what do you
/// think Mara", "any thoughts Mara", "can you take that Mara").
fn asks_before(before: &[&str]) -> bool {
    asks(before) || {
        let start = before
            .iter()
            .take_while(|word| LEAD_INS.contains(*word))
            .count();
        let words = &before[start..];
        words.first().is_some_and(|first| {
            (OPENERS.contains(first) || WH.contains(first))
                && words
                    .iter()
                    .take(4)
                    .any(|word| *word == "you" || *word == "your")
        })
    }
}

/// Lead-ins at the start, with "thank you" taken as one.
fn lead_in_count(words: &[&str]) -> usize {
    let mut index = 0;
    loop {
        if starts_with(&words[index..], &["thank", "you"]) {
            index += 2;
        } else if words.get(index).is_some_and(|word| LEAD_INS.contains(word)) {
            index += 1;
        } else {
            return index;
        }
    }
}

/// The sentences of `text`, each kept with its closing mark. A sentence
/// that is only the name, perhaps after a greeting ("Mara." or "Thanks,
/// Mara."), is joined to the next: transcripts often end one there.
fn sentences(listener: &Listener, text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut carry = String::new();
    for sentence in text.split_inclusive(['.', '?', '!']) {
        let sentence = sentence.trim();
        if sentence.is_empty() {
            continue;
        }
        let joined = if carry.is_empty() {
            sentence.to_string()
        } else {
            format!("{carry} {sentence}")
        };
        let all = words(sentence);
        let norms: Vec<&str> = all.iter().map(|word| word.norm.as_str()).collect();
        let lead = lead_in_count(&norms);
        let only_name = listener
            .spans(&all)
            .first()
            .is_some_and(|&(start, end)| start == lead && end == all.len());
        if only_name && !sentence.ends_with('?') {
            carry = joined;
        } else {
            out.push(joined);
            carry.clear();
        }
    }
    if !carry.is_empty() {
        out.push(carry);
    }
    out
}

fn quoted(sentence: &str) -> String {
    sentence
        .trim_matches(['"', '“', '”', '‘', '’', '\''])
        .chars()
        .take(200)
        .collect()
}

/// The sentence, if any, in which `text` asks something of the listener
/// by name. The name opens the sentence (after any greeting), ends it, or
/// stands in the middle as the person spoken to; what follows (or, for a
/// closing name, what comes before) asks a question or makes a request,
/// with or without "?". Quiet for a name that is the object or subject of
/// something else, someone else with the same first name, and a name
/// inside another word.
pub(super) fn asked(name: &str, text: &str) -> Option<String> {
    let listener = Listener::new(name)?;
    // A name that is also an everyday word ("Will", "Grace") is too easily
    // the word: "Priya will take it". Only the stricter comma forms of
    // `asked_of` apply to it.
    if WORD_NAMES.contains(&listener.first.as_str()) {
        return None;
    }
    sentences(&listener, text).into_iter().find_map(|sentence| {
        let all = words(&sentence);
        let norms: Vec<&str> = all.iter().map(|word| word.norm.as_str()).collect();
        let question = sentence.trim_end().ends_with('?');
        let lead = lead_in_count(&norms);
        listener
            .spans(&all)
            .into_iter()
            .filter(|&span| !listener.someone_else(&all, span))
            .any(|(start, end)| {
                let after = &norms[end..];
                let before_word = start.checked_sub(1).map(|index| norms[index]);
                if start == lead {
                    // "Mara can you send that over", "Hey Mara what's the status".
                    return asks(after);
                }
                if before_word.is_some_and(|word| NOT_VOCATIVE_BEFORE.contains(&word)) {
                    return false;
                }
                // Another capitalized name straight before: that person is
                // the one spoken to ("Alex Mara can…" is too unclear).
                if start > 0 && all[start - 1].capital && start - 1 > lead {
                    return false;
                }
                if end == all.len() {
                    // "What do you think Mara", "Any thoughts Mara?"
                    return question || asks_before(&norms[lead.min(start)..start]);
                }
                // "The deadline moved Mara can you confirm it".
                asks(after)
            })
            .then(|| quoted(&sentence))
    })
}

/// Whether `text` names the listener at all, as a word of its own: a plain
/// mention ("Mara did that last week"), a statement put to them ("Mara, I'm
/// still chasing the supplier"), or a possessive ("Mara's slides"). Quiet
/// for a name inside another word ("Marathon"), someone else with the same
/// first name, and, for a name that is also an everyday word ("Will"), the
/// word written in lower case or opening a sentence.
pub(super) fn mentions(name: &str, text: &str) -> bool {
    let Some(listener) = Listener::new(name) else {
        return false;
    };
    let everyday = WORD_NAMES.contains(&listener.first.as_str());
    text.split_inclusive(['.', '?', '!']).any(|sentence| {
        let all: Vec<Word> = words(sentence)
            .into_iter()
            .map(|word| Word {
                norm: word
                    .norm
                    .strip_suffix("'s")
                    .unwrap_or(&word.norm)
                    .to_string(),
                ..word
            })
            .collect();
        listener.spans(&all).into_iter().any(|span| {
            !listener.someone_else(&all, span) && (!everyday || (all[span.0].capital && span.0 > 0))
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const NAME: &str = "Mara";

    fn asks_mara(text: &str) -> bool {
        asked(NAME, text).is_some()
    }

    #[test]
    fn spoken_forms_without_commas_or_question_marks_are_asked() {
        for line in [
            "Mara can you send that over",
            "mara can you send that over",
            "Marra can you send that over",
            "what do you think Mara",
            "So what do you think Mara?",
            "any thoughts Mara",
            "the deadline moved Mara can you confirm the new date",
            "Mara I need the numbers by Friday",
            "Mara please send the deck",
            "Mara send me the deck after this",
            "Hey Mara what's the status on the venue",
            "Mara when is the review",
            "Mara. Do you have the latest numbers?",
            "Thanks Mara. Could you share the deck?",
            "Mara do you have the latest numbers",
            "What about you Mara, can you cover Saturday morning?",
        ] {
            assert!(asks_mara(line), "{line}");
        }
    }

    #[test]
    fn plain_mentions_others_and_lookalikes_are_not_asked() {
        for line in [
            "Mara did that last week",
            "Mara, I am still chasing the supplier; they are busy with other work",
            "Alex can you send that to Mara",
            "Did you ask Mara about the venue",
            "As Mara said, the hall is booked from ten",
            "Mara can take it?",
            "Maybe Mara takes it.",
            "Mara who joined last week is running the stall",
            "Mara from finance can you send the invoice",
            "the other Mara can you check the van",
            "Marathon training starts Monday, can you join?",
            "Tamara can you send that over",
            "Maya can you send that over",
            "Idris, do you know whether the urn still works?",
            "Mara's group already looked at the quotes, didn't they?",
            "Thank you Mara.",
            "Mara what a day.",
        ] {
            assert!(!asks_mara(line), "{line}");
        }
    }

    #[test]
    fn a_different_surname_is_someone_else_when_the_listener_gave_one() {
        assert!(asked("Mara Chen", "Mara Chen can you send that over").is_some());
        assert!(asked("Mara Chen", "Mara can you send that over").is_some());
        assert!(asked("Mara Chen", "Mara Lopez can you send that over").is_none());
        // An everyday-word name keeps only the comma forms.
        assert!(asked("Will", "Priya will take it by Friday").is_none());
        assert!(asked("Will", "Will can you check the gate").is_none());
        assert!(!mentions("Mara Chen", "Mara Lopez did that last week"));
        assert!(mentions("Mara Chen", "Mara did that last week"));
    }

    #[test]
    fn mentions_are_whole_words_and_everyday_names_need_a_capital() {
        assert!(mentions(NAME, "Mara did that last week"));
        assert!(mentions(NAME, "Mara, I am still chasing the supplier"));
        assert!(mentions(NAME, "the slides are Mara's"));
        assert!(mentions(NAME, "send it to marra"));
        assert!(!mentions(NAME, "Marathon training starts Monday"));
        assert!(!mentions(NAME, "Tamara has the keys"));
        assert!(!mentions(NAME, "the other Mara has the keys"));
        assert!(!mentions("Will", "We will see on Friday"));
        assert!(!mentions("Will", "Will we see it on Friday?"));
        assert!(mentions("Will", "I sent the deck to Will yesterday"));
    }

    #[test]
    fn respellings_share_a_key_and_different_names_do_not() {
        for (a, b) in [
            ("Mara", "Marra"),
            ("Connor", "Conor"),
            ("Katie", "Katy"),
            ("John", "Jon"),
            ("Stephen", "Steven"),
            ("Sarah", "Sara"),
        ] {
            assert_eq!(name_key(a), name_key(b), "{a} {b}");
        }
        for (a, b) in [("Mara", "Maya"), ("Mara", "Mark"), ("Mara", "Tamara")] {
            assert_ne!(name_key(a), name_key(b), "{a} {b}");
        }
    }
}
