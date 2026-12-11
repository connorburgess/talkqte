// Whole utterances (on by default in the app since 11 December 2026, with a
// Settings switch to turn them off): a cue request's lines are
// written to the model as whole utterances, joining consecutive lines one
// speaker said close together while the earlier one ends without closing
// punctuation, as transcription often splits a sentence. The app's copy is
// src-tauri/src/engine/evaluation/utterances.rs;
// scripts/fixtures/cue-utterances.json pins both to the same answers. Used
// only when a session's reviewed configuration opts in, as the app's does by
// default; a lab replay chooses per arm.
//
// Only how the lines are written changes: each line keeps its own id, a
// joined event lists them all, so a cue still cites lines and the freshness
// gate still needs a fresh cited line.

/** Lines join only when the later started at most this long after the earlier. */
export const UTTERANCE_GAP_MS = 10_000;
/** A joined utterance's text stays within this many UTF-8 bytes. */
export const UTTERANCE_BYTES = 1_000;
/** At most this many lines in one utterance, so citing it fits four ids. */
export const MAX_UTTERANCE_LINES = 4;

const TRAILING = new Set([' ', '\t', '\n', '\r', '"', "'", ')', ']', '”', '’']);
const CLOSING = new Set(['.', '?', '!', '…']);

/** Whether `text` ends without closing punctuation, ignoring trailing spaces, quotes and brackets. */
export function unfinished(text) {
  const chars = [...text];
  let end = chars.length;
  while (end > 0 && TRAILING.has(chars[end - 1])) end -= 1;
  return end === 0 || !CLOSING.has(chars[end - 1]);
}

/**
 * How many consecutive lines each utterance joins, in the given order.
 * `lines` are `{ index, atMs, speaker, speakerId, text }`; `index` is the
 * line's position in the session transcript, or null for a source that is
 * not a transcript line (never joined). `speakerId` may be absent.
 */
export function utteranceGroups(lines) {
  const groups = [];
  let bytes = 0;
  lines.forEach((line, at) => {
    const prev = lines[at - 1];
    const joins =
      at > 0 &&
      Number.isInteger(prev.index) &&
      Number.isInteger(line.index) &&
      line.index === prev.index + 1 &&
      prev.speaker === line.speaker &&
      (prev.speakerId ?? null) === (line.speakerId ?? null) &&
      line.atMs >= prev.atMs &&
      line.atMs - prev.atMs <= UTTERANCE_GAP_MS &&
      unfinished(prev.text) &&
      groups[groups.length - 1] < MAX_UTTERANCE_LINES &&
      bytes + 1 + Buffer.byteLength(line.text) <= UTTERANCE_BYTES;
    if (joins) {
      groups[groups.length - 1] += 1;
      bytes += 1 + Buffer.byteLength(line.text);
    } else {
      groups.push(1);
      bytes = Buffer.byteLength(line.text);
    }
  });
  return groups;
}

/**
 * The wire events for `events` (`{ id, speaker, text }`, as the request
 * sends them) joined by `groups`: a single line stays as it is; a joined
 * utterance becomes `{ ids, speaker, text }` with the texts joined by one
 * space, as the app's `Request::prompt_input` writes it.
 */
export function utteranceEvents(events, groups) {
  const out = [];
  let at = 0;
  for (const size of groups) {
    const group = events.slice(at, at + size);
    at += size;
    out.push(
      size === 1
        ? group[0]
        : {
            ids: group.map((e) => e.id),
            speaker: group[0].speaker,
            text: group.map((e) => e.text).join(' '),
          },
    );
  }
  if (at !== events.length) throw new Error('groups must cover every event');
  return out;
}

/** Every line id an event carries: its id, or a joined utterance's ids. */
export function eventIds(event) {
  return event.ids ?? [event.id];
}
