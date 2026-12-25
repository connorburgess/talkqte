export interface TranscriptSpeakerOption {
  /** Stable key identifying a display speaker (`id:<mergedId>`, `label:you`, `label:them`, or `name:<lower>`). */
  key: string;
  /** Current display name shown for this speaker. */
  label: string;
  /** Number of non-echo turns spoken by this speaker. */
  turnCount: number;
}

export interface SearchHighlightPart {
  text: string;
  match: boolean;
}

export interface SpeakerIdentifiableTurn {
  speaker: string;
  speakerId?: number;
  source?: 'you' | 'them' | 'single';
  isEcho?: boolean;
}

export interface SearchableTranscriptTurn extends SpeakerIdentifiableTurn {
  lines: readonly { text: string }[];
}

function escapeRegExp(value: string): string {
  return value.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
}

/**
 * Returns a stable filter key for a transcript turn's display speaker,
 * or `null` when the turn has no display speaker label.
 */
export function speakerFilterKey(turn: SpeakerIdentifiableTurn): string | null {
  if (turn.speakerId !== undefined) return `id:${turn.speakerId}`;
  if (turn.source === 'you') return 'label:you';
  if (turn.source === 'them') return 'label:them';
  const trimmed = turn.speaker.trim();
  if (!trimmed) return null;
  if (trimmed === 'You') return 'label:you';
  if (trimmed === 'Them') return 'label:them';
  return `name:${trimmed.toLocaleLowerCase()}`;
}

/**
 * Collects distinct display speakers across non-echo turns in first-seen order.
 */
export function collectSpeakerOptions(
  turns: readonly SpeakerIdentifiableTurn[],
): TranscriptSpeakerOption[] {
  const byKey = new Map<string, TranscriptSpeakerOption>();
  for (const turn of turns) {
    if (turn.isEcho) continue;
    const key = speakerFilterKey(turn);
    const label = turn.speaker.trim();
    if (!key || !label) continue;
    const existing = byKey.get(key);
    if (existing) {
      existing.turnCount += 1;
    } else {
      byKey.set(key, { key, label, turnCount: 1 });
    }
  }
  return [...byKey.values()];
}

/**
 * Splits `text` into literal case-insensitive match segments for `<mark>` rendering.
 */
export function splitHighlightMatches(
  text: string,
  query: string,
): SearchHighlightPart[] {
  const trimmed = query.trim();
  return splitMatches(text, trimmed ? [trimmed] : []);
}

/**
 * Splits `text` at every occurrence of any of `words`, the longest first.
 */
export function splitWordMatches(
  text: string,
  words: readonly string[],
): SearchHighlightPart[] {
  return splitMatches(
    text,
    [...words].sort((a, b) => b.length - a.length),
  );
}

function splitMatches(
  text: string,
  wanted: readonly string[],
): SearchHighlightPart[] {
  if (!wanted.length || !text) {
    return text ? [{ text, match: false }] : [];
  }
  const re = new RegExp(wanted.map(escapeRegExp).join('|'), 'gi');
  const parts: SearchHighlightPart[] = [];
  let cursor = 0;
  let match: RegExpExecArray | null;
  while ((match = re.exec(text)) !== null) {
    if (match.index > cursor) {
      parts.push({ text: text.slice(cursor, match.index), match: false });
    }
    const hit = match[0];
    if (hit.length > 0) {
      parts.push({ text: hit, match: true });
      cursor = match.index + hit.length;
    } else {
      re.lastIndex += 1;
    }
  }
  if (cursor < text.length) {
    parts.push({ text: text.slice(cursor), match: false });
  }
  return parts;
}

/**
 * Counts non-overlapping case-insensitive literal occurrences of `query` in `text`.
 */
export function countTextMatches(text: string, query: string): number {
  const trimmed = query.trim();
  if (!trimmed || !text) return 0;
  const re = new RegExp(escapeRegExp(trimmed), 'gi');
  let count = 0;
  while (re.exec(text) !== null) {
    count += 1;
  }
  return count;
}

/**
 * Filters grouped transcript turns by optional speaker key and literal text query,
 * preserving turn order and returning total text match count across matching turns.
 */
export function filterTranscriptTurns<T extends SearchableTranscriptTurn>(
  turns: readonly T[],
  options: { query: string; speakerKey: string | null },
): { turns: T[]; matchCount: number } {
  const trimmedQuery = options.query.trim();
  const speakerKey = options.speakerKey;
  if (!trimmedQuery && !speakerKey) {
    return { turns: [...turns], matchCount: 0 };
  }

  const matched: T[] = [];
  let matchCount = 0;

  for (const turn of turns) {
    if (speakerKey && speakerFilterKey(turn) !== speakerKey) {
      continue;
    }
    if (trimmedQuery) {
      let turnMatches = 0;
      for (const line of turn.lines) {
        turnMatches += countTextMatches(line.text, trimmedQuery);
      }
      if (turnMatches === 0) continue;
      matchCount += turnMatches;
    }
    matched.push(turn);
  }

  return { turns: matched, matchCount };
}

/**
 * Formats a concise status summary for the transcript search/filter toolbar.
 */
export function formatTranscriptFilterStatus(options: {
  query: string;
  speakerKey: string | null;
  matchCount: number;
  shownTurns: number;
}): string {
  const hasQuery = options.query.trim().length > 0;
  if (hasQuery) {
    if (options.matchCount === 0) return 'No matches';
    return options.matchCount === 1
      ? '1 match'
      : `${options.matchCount} matches`;
  }
  if (options.speakerKey) {
    if (options.shownTurns === 0) return 'No matching lines';
    return options.shownTurns === 1 ? '1 turn' : `${options.shownTurns} turns`;
  }
  return '';
}
