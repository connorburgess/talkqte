// The optional running list for cue requests: older lines from this session
// that state a date, a commitment, a decision or a numeric constraint,
// chosen by fixed phrase rules with no model call. The rules are the ones
// measured in the transcript-replay lab ("ledger" context), unchanged. The
// app's copy is src-tauri/src/engine/evaluation/running_list.rs;
// scripts/fixtures/cue-running-list.json pins both to the same answers and
// the same requests. Off unless a session's reviewed configuration opts in.

/** Lines younger than this are fresh speech, never running-list lines. */
export const CUE_MS = 18_000;
/** At most this many running-list lines join one request. */
export const RUNNING_LIST_LINES = 8;
/** The serialized request bound the running list must stay within. */
export const RUNNING_LIST_INPUT_BYTES = 16_384;
/** The engine's fresh slice: of the last six lines, those under CUE_MS. */
export const RECENT_LINES = 6;

const RULES = {
  date: /\b(monday|tuesday|wednesday|thursday|friday|saturday|sunday|january|february|march|april|may|june|july|august|september|october|november|december|today|tomorrow|tonight|next (week|month|quarter|year)|this (week|month|quarter)|end of (the )?(day|week|month|quarter|year)|q[1-4]|\d{1,2}(st|nd|rd|th))\b/i,
  commit:
    /\b(i'll|i will|we'll|we will|i'm going to|we're going to|i am going to|let me (check|see|send|get|look)|i can (do|get|send|have)|we can (do|get|send|have)|i'll send|i'll get|on my plate)\b/i,
  decide:
    /\b(let's go with|we('ll| will) go with|decided|agreed|that's the plan|the plan is|it is\b.*\b(then|done)|mvp|first step|scope)\b/i,
  constraint:
    /\b(must|have to|has to|need to|needs to|deadline|budget|can't|cannot|only|limit|before|after|until|no later)\b/i,
  number:
    /(\$\s?\d|\d+\s?(%|percent|k\b|million|thousand|days?|weeks?|months?|hours?))/i,
};

/** Whether a line belongs on the running list (the lab's ledgerWorthy). */
export function runningListWorthy(text) {
  const words = text.split(/\s+/).length;
  if (words < 5) return false;
  return (
    RULES.date.test(text) ||
    RULES.decide.test(text) ||
    (RULES.commit.test(text) && words >= 6) ||
    (RULES.constraint.test(text) && RULES.number.test(text))
  );
}

/**
 * The request's transcript events with the running list on, as the app
 * builds them for a transcript-only request with no cue on screen: the
 * fresh slice plus up to eight older qualifying lines, the oldest dropped
 * while the serialized input exceeds 16 KiB, all in time order.
 * `lines` are `{ id, atMs, text }` in transcript order; `make(events)`
 * returns the full input object for those events.
 */
export function runningListEvents(lines, asOfMs, make) {
  const fresh = lines
    .slice(-RECENT_LINES)
    .filter((line) => asOfMs - line.atMs < CUE_MS);
  if (fresh.length === 0) return null;
  const freshIds = new Set(fresh.map((line) => line.id));
  let extra = lines
    .filter(
      (line) =>
        asOfMs - line.atMs >= CUE_MS &&
        !freshIds.has(line.id) &&
        runningListWorthy(line.text),
    )
    .slice(-RUNNING_LIST_LINES);
  const event = (line) => ({
    id: line.id,
    speaker: 'Speaker',
    text: line.text,
  });
  const build = (older) =>
    make([...older, ...fresh].sort((a, b) => a.atMs - b.atMs).map(event));
  while (
    extra.length &&
    Buffer.byteLength(JSON.stringify(build(extra))) > RUNNING_LIST_INPUT_BYTES
  )
    extra = extra.slice(1);
  return build(extra);
}
