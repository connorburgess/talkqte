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
    "hey",
    "hi",
    "hello",
    "so",
    "ok",
    "okay",
    "alright",
    "and",
    "um",
    "uh",
    "er",
    "oh",
    "well",
    "right",
    "yeah",
    "yes",
    "thanks",
    "cool",
    "great",
    "sorry",
    "actually",
    "also",
    "then",
    "now",
    "but",
    "perfect",
    "nice",
    "good",
    "yo",
    "listen",
    "look",
    "anyway",
    "anyways",
    "plus",
    "meanwhile",
    "besides",
    "basically",
    "like",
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

/// Requests put indirectly, at the start of what follows the name or
/// anywhere in a line that opens a sentence with the name: "I'd like you
/// to…", "it would be great if you…", "if you could…".
const INDIRECT: &[&[&str]] = &[
    &["i'd", "like", "you"],
    &["i", "would", "like", "you"],
    &["i'd", "love", "you"],
    &["i", "want", "you"],
    &["i", "need", "you"],
    &["we", "need", "you"],
    &["we'd", "like", "you"],
    &["if", "you", "could"],
    &["if", "you", "can"],
];

/// "It would be great if you…", "it'd be good if you…", "would be nice if
/// you…": a request with "you" in its first few words.
fn would_be_if_you(words: &[&str]) -> bool {
    let opens = starts_with(words, &["it", "would", "be"])
        || starts_with(words, &["it'd", "be"])
        || starts_with(words, &["would", "be"]);
    opens && words.iter().take(8).any(|word| *word == "you")
}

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
    /// A comma, semicolon, colon or dash straight after it: a pause.
    pause_after: bool,
    /// A period, question mark or exclamation mark straight after it.
    sentence_end: bool,
}

fn normal(word: &str) -> String {
    word.replace(['’', '‘'], "'")
        .trim_matches(|character: char| !character.is_alphanumeric() && character != '\'')
        .trim_matches('\'')
        .to_lowercase()
}

fn words(text: &str) -> Vec<Word> {
    let mut out: Vec<Word> = Vec::new();
    for raw in text.split_whitespace() {
        let pieces: Vec<&str> = raw.split([',', ';', ':', '—']).collect();
        let count = pieces.len();
        for (index, piece) in pieces.into_iter().enumerate() {
            let norm = normal(piece);
            if norm.is_empty() {
                if count > 1 || piece == "-" || piece == "–" {
                    if let Some(last) = out.last_mut() {
                        last.pause_after = true;
                    }
                }
                continue;
            }
            let capital = piece
                .trim_start_matches(|c: char| !c.is_alphanumeric())
                .chars()
                .next()
                .is_some_and(char::is_uppercase);
            let sentence_end = piece
                .trim_end_matches(['"', '“', '”', '‘', '’', '\'', ')', ']'])
                .ends_with(['.', '?', '!']);
            out.push(Word {
                norm,
                capital,
                pause_after: index + 1 < count,
                sentence_end,
            });
        }
    }
    out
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
            && !words[start].pause_after
            && !words[start].sentence_end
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
        // "Mara, what we'll want to do is…": a task, not a relative clause.
        [first, second, ..]
            if *first == "what"
                && matches!(*second, "we'll" | "we" | "we'd" | "we're" | "i'd" | "i'll") =>
        {
            true
        }
        _ if would_be_if_you(words) || INDIRECT.iter().any(|phrase| starts_with(words, phrase)) => {
            true
        }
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
        if starts_with(&words[index..], &["thank", "you"])
            || starts_with(&words[index..], &["you", "know"])
            || starts_with(&words[index..], &["i", "mean"])
        {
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
    sentences(&listener, text)
        .into_iter()
        .find_map(|sentence| {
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
                    // The listener and one other person, by name: "Mara and Dana
                    // can you…", "Dana and Mara, can you…".
                    let with_other = |at: usize| {
                        all.get(at).is_some_and(|word| word.capital)
                            && !NOT_SURNAMES.contains(&norms[at])
                    };
                    if start == lead {
                        // "Mara can you send that over", "Hey Mara what's the status".
                        if after.first() == Some(&"and") && with_other(end + 1) {
                            return asks(&norms[end + 2..]);
                        }
                        return asks(after);
                    }
                    if start == lead + 2 && before_word == Some("and") && with_other(lead) {
                        return asks(after);
                    }
                    if super::asked_of_someone(name, &sentence) {
                        return false;
                    }
                    // The pair later in the sentence, then a pause and a request
                    // to "you": "…but I'm passing it to Mara and Dana, you could
                    // take this banner."
                    let pair_end = if after.first() == Some(&"and") && with_other(end + 1) {
                        Some(end + 2)
                    } else if start >= 2 && before_word == Some("and") && with_other(start - 2) {
                        Some(end)
                    } else {
                        None
                    };
                    if let Some(pair_end) = pair_end {
                        if all[pair_end - 1].pause_after && asks(&norms[pair_end..]) {
                            return true;
                        }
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
        .or_else(|| asked_in_line(&listener, text))
}

/// A line with a sentence that opens on the listener's name and a pause
/// ("Anyway, Mara, …", "You know, Mara, …") and, anywhere in the line, a
/// request to "you": an opener with "you" ("can you", "don't you"), "I'd
/// like you to…", "it would be great if you…". The whole line is quoted.
fn asked_in_line(listener: &Listener, text: &str) -> Option<String> {
    let spoken_to = sentences(listener, text).iter().any(|sentence| {
        let all = words(sentence);
        let norms: Vec<&str> = all.iter().map(|word| word.norm.as_str()).collect();
        let lead = lead_in_count(&norms);
        listener
            .spans(&all)
            .into_iter()
            .filter(|&span| !listener.someone_else(&all, span))
            .any(|(start, end)| start == lead && end < all.len() && all[end - 1].pause_after)
    });
    if !spoken_to {
        return None;
    }
    let all = words(text);
    let norms: Vec<&str> = all.iter().map(|word| word.norm.as_str()).collect();
    (0..norms.len())
        .any(|at| {
            let rest = &norms[at..];
            matches!(rest, [first, second, ..]
                if OPENERS.contains(first) && (*second == "you" || *second == "your"))
                || would_be_if_you(rest)
                || INDIRECT.iter().any(|phrase| starts_with(rest, phrase))
        })
        .then(|| quoted(text.trim()))
}

/// Whether the sentence asks nothing of substance: thanks with only a
/// short fragment ("Thanks again for what, Mara?") or a bare question word
/// ("Dana, what now, Mara?"), and no "you" in it.
pub(super) fn empty_ask(name: &str, sentence: &str) -> bool {
    let Some(listener) = Listener::new(name) else {
        return false;
    };
    let all = words(sentence);
    let spans = listener.spans(&all);
    let rest: Vec<&Word> = all
        .iter()
        .enumerate()
        .filter(|(index, _)| {
            !spans
                .iter()
                .any(|&(start, end)| (start..end).contains(index))
        })
        .map(|(_, word)| word)
        .collect();
    if rest.iter().any(|word| {
        matches!(
            word.norm.as_str(),
            "you" | "your" | "you're" | "you'll" | "you've" | "you'd"
        )
    }) {
        return false;
    }
    let content: Vec<&str> = rest
        .iter()
        .map(|word| (word.norm.as_str(), word.capital))
        .skip_while(|(word, capital)| {
            LEAD_INS.contains(word) || (*capital && !NOT_SURNAMES.contains(word))
        })
        .map(|(word, _)| word)
        .filter(|word| *word != "again")
        .collect();
    let thanked = rest
        .iter()
        .any(|word| word.norm == "thanks" || word.norm == "thank");
    match content.as_slice() {
        _ if thanked && content.len() <= 3 => true,
        [first] => WH.contains(first),
        [first, second] => {
            WH.contains(first) && matches!(*second, "now" | "then" | "else" | "next" | "so")
        }
        _ => false,
    }
}

/// Greetings, small talk and checks that someone is there or can hear: put
/// to the listener by name, but not a question for a card ("Hi Mara, how
/// are you?", "Mara, are you there?", "Mara can you hear us").
const SMALL_TALK: &[&[&str]] = &[
    &["how", "are", "you"],
    &["how", "are", "you", "doing"],
    &["how", "you", "doing"],
    &["how's", "it", "going"],
    &["how", "is", "it", "going"],
    &["how", "are", "things"],
    &["how's", "things"],
    &["how", "have", "you", "been"],
    &["how", "was", "your", "weekend"],
    &["how", "was", "the", "weekend"],
    &["how", "was", "your", "holiday"],
    &["how", "was", "your", "trip"],
    &["how", "was", "your", "break"],
    &["how", "was", "your", "day"],
    &["good", "morning"],
    &["good", "afternoon"],
    &["welcome"],
    &["welcome", "back"],
    &["nice", "to", "see", "you"],
    &["good", "to", "see", "you"],
    &["good", "to", "have", "you"],
    &["you", "good"],
    &["you", "alright"],
    &["you", "okay"],
    &["you", "ok"],
    &["are", "you", "there"],
    &["are", "you", "here"],
    &["are", "you", "on"],
    &["are", "you", "with", "us"],
    &["are", "you", "back"],
    &["are", "you", "around"],
    &["are", "you", "joining"],
    &["are", "you", "muted"],
    &["you", "there"],
    &["you", "here"],
    &["you", "on"],
    &["you", "with", "us"],
    &["you", "back"],
    &["you", "joining"],
    &["have", "you", "joined"],
    &["did", "you", "join"],
    &["can", "you", "hear"],
    &["could", "you", "hear"],
    &["can", "you", "see", "my", "screen"],
    &["can", "you", "see", "the", "screen"],
    &["you're", "on", "mute"],
    &["you're", "muted"],
    &["you", "are", "muted"],
    &["is", "that", "you"],
];

/// Words that may follow small talk without making it a real question.
const SMALL_TALK_TAIL: &[&str] = &[
    "me",
    "us",
    "ok",
    "okay",
    "alright",
    "now",
    "there",
    "here",
    "fine",
    "well",
    "today",
    "doing",
    "this",
    "morning",
    "afternoon",
    "then",
    "mate",
    "all",
    "everyone",
    "guys",
    "yet",
    "still",
    "again",
    "too",
    "properly",
    "ok?",
    "at",
];

/// Words that, just before the name, put it in an example or imagined
/// speech ("say Mara asks…", "if Mara wanted…", "for example Mara").
const IMAGINED: &[&str] = &[
    "say",
    "imagine",
    "suppose",
    "supposing",
    "pretend",
    "hypothetically",
    "if",
    "example",
    "instance",
    "e.g",
    "eg",
];

/// Words that open praise or thanks rather than tell the person something.
const CREDIT: &[&str] = &[
    "thanks",
    "thank",
    "great",
    "nice",
    "good",
    "perfect",
    "cool",
    "well",
    "awesome",
    "amazing",
    "brilliant",
    "congrats",
    "congratulations",
    "love",
    "lovely",
    "cheers",
    "bravo",
    "kudos",
];

/// After a name opening a statement, words that show it is said to them
/// ("Mara I'm still chasing the supplier", "Mara you'll have it Friday").
const TO_YOU: &[&str] = &[
    "i",
    "i'm",
    "i've",
    "i'll",
    "i'd",
    "we",
    "we're",
    "we've",
    "we'll",
    "we'd",
    "you",
    "you're",
    "you've",
    "you'll",
    "you'd",
    "your",
    "just",
    "quick",
    "fyi",
    "heads",
    "sorry",
    "listen",
    "honestly",
    "basically",
];

fn without_name(listener: &Listener, all: &[Word]) -> Vec<String> {
    let spans = listener.spans(all);
    all.iter()
        .enumerate()
        .filter(|(index, _)| {
            !spans
                .iter()
                .any(|&(start, end)| (start..end).contains(index))
        })
        .map(|(_, word)| word.norm.clone())
        .collect()
}

/// Whether a sentence put to the listener is only a greeting, small talk,
/// or a check that they are there or can hear.
pub(super) fn small_talk(name: &str, sentence: &str) -> bool {
    let Some(listener) = Listener::new(name) else {
        return false;
    };
    let rest = without_name(&listener, &words(sentence));
    let rest: Vec<&str> = rest.iter().map(String::as_str).collect();
    let rest = &rest[lead_in_count(&rest)..];
    rest.is_empty()
        || (0..rest.len()).any(|at| {
            SMALL_TALK.iter().any(|phrase| {
                starts_with(&rest[at..], phrase)
                    && rest[at + phrase.len()..]
                        .iter()
                        .all(|word| SMALL_TALK_TAIL.contains(word) || LEAD_INS.contains(word))
            })
        })
}

/// Whether the listener's name stands in an example or imagined speech in
/// this sentence: just after "say", "imagine", "if", "for example"…, or
/// inside quotation marks that do not take in the whole sentence.
pub(super) fn imagined(name: &str, sentence: &str) -> bool {
    let Some(listener) = Listener::new(name) else {
        return false;
    };
    let all = words(sentence);
    let norms: Vec<&str> = all.iter().map(|word| word.norm.as_str()).collect();
    let marked = listener.spans(&all).iter().any(|&(start, _)| {
        norms[start.saturating_sub(2)..start]
            .iter()
            .any(|word| IMAGINED.contains(word))
    });
    let parts: Vec<&str> = sentence.split(['"', '“', '”']).collect();
    let quoted = parts.len() >= 3
        && parts
            .iter()
            .skip(1)
            .step_by(2)
            .any(|inside| !listener.spans(&words(inside)).is_empty())
        && parts
            .iter()
            .step_by(2)
            .any(|outside| !words(outside).is_empty());
    marked || quoted
}

/// Whether `text` says something to the listener by name without asking:
/// the name opens a sentence (after a greeting, not after thanks or praise)
/// and a pause or "I", "we", "you"… follows ("Mara, the supplier is late",
/// "Mara I'm still chasing it"), or the name closes a sentence that speaks
/// to "you" ("I'll send you the deck later Mara"). Not a third-person
/// mention ("Mara did that", "as Mara said"), credit or thanks ("great job
/// Mara", "Mara, great work"), small talk, an example or quoted speech,
/// someone else with the same first name, or an everyday-word name.
pub(super) fn told(name: &str, text: &str) -> bool {
    let Some(listener) = Listener::new(name) else {
        return false;
    };
    if WORD_NAMES.contains(&listener.first.as_str()) {
        return false;
    }
    sentences(&listener, text).into_iter().any(|sentence| {
        if small_talk(name, &sentence) || imagined(name, &sentence) {
            return false;
        }
        let all = words(&sentence);
        let norms: Vec<&str> = all.iter().map(|word| word.norm.as_str()).collect();
        let lead = lead_in_count(&norms);
        let second_person = |part: &[&str]| {
            part.iter().any(|word| {
                matches!(
                    *word,
                    "you" | "your" | "you're" | "you'll" | "you've" | "you'd"
                )
            })
        };
        listener
            .spans(&all)
            .into_iter()
            .filter(|&span| !listener.someone_else(&all, span))
            .any(|(start, end)| {
                if norms[..start].iter().any(|word| CREDIT.contains(word)) {
                    return false;
                }
                if start == lead && end < all.len() {
                    let next = norms[end..]
                        .iter()
                        .find(|word| !AFTER_NAME_FILLERS.contains(*word));
                    return next.is_some_and(|next| {
                        !CREDIT.contains(next)
                            && (all[end - 1].pause_after || TO_YOU.contains(next))
                    });
                }
                end == all.len()
                    && start > lead
                    && !NOT_VOCATIVE_BEFORE.contains(&norms[start - 1])
                    && second_person(&norms[lead..start])
            })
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

    #[test]
    fn small_talk_presence_and_imagined_speech() {
        for sentence in [
            "Hi Mara, how are you?",
            "Mara, are you there?",
            "Mara can you hear us",
            "Welcome back Mara",
            "Hey Mara",
        ] {
            assert!(small_talk(NAME, sentence), "{sentence}");
        }
        for sentence in [
            "Mara, how are you getting on with the budget?",
            "Mara can you hear the difference in the two mixes",
            "Mara can you send that over",
        ] {
            assert!(!small_talk(NAME, sentence), "{sentence}");
        }
        assert!(imagined(NAME, "For example Mara, can you send the deck?"));
        assert!(imagined(NAME, "If Mara wanted to, could she send it?"));
        assert!(imagined(
            NAME,
            "He wrote \"Mara, can you send the deck?\" in the chat."
        ));
        assert!(!imagined(NAME, "\"Mara, can you send the deck?\""));
        assert!(!imagined(NAME, "If you get a chance Mara can you send it"));
    }

    #[test]
    fn the_listener_and_one_other_person_are_asked_together() {
        assert!(asks_mara("Mara and Dana, can you check the van?"));
        assert!(asks_mara("Dana and Mara can you check the van"));
        assert!(!asks_mara("Mara and Dana were both at the site visit."));
    }

    #[test]
    fn told_is_a_statement_put_to_the_listener() {
        for text in [
            "Mara, the supplier is busy with other work.",
            "Mara I am still chasing the figures",
            "I'll send you the deck later Mara",
        ] {
            assert!(told(NAME, text), "{text}");
        }
        for text in [
            "Mara did that last week",
            "Great job Mara",
            "Mara, great work on the deck",
            "Thank you Mara.",
            "Say Mara books the hall, then what?",
            "Hi Mara",
            "Mara, are you there?",
            "Marathon training is fun.",
        ] {
            assert!(!told(NAME, text), "{text}");
        }
        assert!(!told("Will", "Will, I am still chasing the figures"));
    }

    #[test]
    fn indirect_requests_lead_ins_and_the_pair_mid_sentence() {
        for line in [
            "Um, Mara, it would be great if you asked Dana for a quote.",
            "Mara, I'd like you to check the hall.",
            "Anyway, Mara, what we'll want to do is the posters.",
            "You know, Mara, don't you think the banner is too big",
            "but I'm passing it to Mara and Dana, you could take this banner.",
            "Then I'd like you to check the hall. Anyway, Mara, you brought the keys.",
        ] {
            assert!(asks_mara(line), "{line}");
        }
        // The request elsewhere in the line needs the name opening a sentence
        // with a pause after it, not a list or an appositive.
        assert!(!asks_mara(
            "Mara and Dana were both at the site visit. Can you tell us how it went?"
        ));
        assert!(!asks_mara(
            "Did you meet the new lead, Mara, who starts Monday?"
        ));
    }

    #[test]
    fn empty_asks_are_thanks_or_a_bare_question_word() {
        assert!(empty_ask(NAME, "Thanks again for what, Mara?"));
        assert!(empty_ask(NAME, "Dana, what now, Mara?"));
        assert!(empty_ask(NAME, "Mara, why?"));
        assert!(!empty_ask(NAME, "Thanks Mara, how many came to the party?"));
        assert!(!empty_ask(NAME, "Mara, what's the plan?"));
        assert!(!empty_ask(NAME, "Thanks Mara. Could you share the deck?"));
    }

    #[test]
    fn questions_addressed_to_another_participant_by_name_are_ignored() {
        for line in [
            "Samira, can you remind Ada?",
            "Hey Samira, did you contact Ada?",
            "Samira, will you brief Ada?",
            "Samira, can you take the first draft?",
        ] {
            assert!(asked("Ada", line).is_none(), "{line}");
            assert!(asked("Ada Park", line).is_none(), "{line}");
        }
        // A second sentence in the same line addressed to the listener still counts.
        assert_eq!(
            asked(
                "Ada Park",
                "Samira, can you remind Ada? Ada, can you share the northwind budget?"
            )
            .as_deref(),
            Some("Ada, can you share the northwind budget?")
        );
    }

    #[test]
    fn pause_or_period_after_first_name_is_not_mistaken_for_another_surname() {
        for line in [
            "Ada. Send me the northwind deck.",
            "Ada, Send me the northwind deck",
            "Ada, Thoughts?",
            "Ada. Thoughts?",
            "ADA can you confirm the northwind schedule",
            "ada can you confirm the northwind schedule",
        ] {
            assert!(asked("Ada Park", line).is_some(), "{line}");
        }
        // Without a pause or period, a different capitalized surname is still someone else.
        assert!(asked("Ada Park", "Ada Chen can you send the northwind deck").is_none());
    }
}
