import { clockTime } from './types';

export interface InlineTranscriptCue {
  /** Timestamp in ms from session start, when known. */
  atMs?: number | null;
  /** Alternative timestamp field, used when `atMs` is absent. */
  createdAtMs?: number | null;
  /** Cue kind label (e.g. "You could ask", "Asked you"). */
  kind?: string;
  /** Cue text shown to the user (`question` on ShownCue/KeptCue). */
  question?: string;
  /** Alternative text field when `question` is absent. */
  text?: string;
  /** Optional concise outcome label if present. */
  outcome?: string;
  /** Optional cited transcript line IDs. */
  citedLineIds?: readonly string[];
  /** Optional single cited transcript line ID (e.g. `Cue.sourceId`). */
  sourceId?: string;
  /** Optional cited sources list (e.g. `Cue.sources`). */
  sources?: readonly {
    id: string;
    provenance?: { kind: string };
  }[];
}

export interface InterleavableTranscriptItem {
  id: string;
  /** Start timestamp of a grouped turn. */
  startAtMs?: number;
  /** Timestamp of an individual line. */
  atMs?: number;
  /** Underlying line IDs contained in a grouped turn. */
  lines?: readonly { id: string }[];
}

export type InterleavedTranscriptEntry<TItem, TCue> =
  | { kind: 'item'; item: TItem; itemIndex: number }
  | { kind: 'cue'; cue: TCue; cueIndex: number };

/** Returns the cue's finite non-negative timestamp in ms, or `null` if absent. */
export function cueTimestampMs(cue: InlineTranscriptCue): number | null {
  if (typeof cue.atMs === 'number' && Number.isFinite(cue.atMs)) {
    return cue.atMs;
  }
  if (typeof cue.createdAtMs === 'number' && Number.isFinite(cue.createdAtMs)) {
    return cue.createdAtMs;
  }
  return null;
}

/** Formats a cue timestamp for inline display, or `null` when unavailable. */
export function formatCueTimestamp(cue: InlineTranscriptCue): string | null {
  const atMs = cueTimestampMs(cue);
  return atMs !== null && atMs >= 0 ? clockTime(atMs) : null;
}

/** Extracts display text for an inline cue. */
export function cueDisplayText(cue: InlineTranscriptCue): string {
  const primary = cue.question?.trim();
  if (primary) return primary;
  return cue.text?.trim() ?? '';
}

/** Collects any transcript line IDs cited by the cue. */
export function cueCitedLineIds(cue: InlineTranscriptCue): string[] {
  const ids: string[] = [];
  if (cue.citedLineIds) {
    for (const id of cue.citedLineIds) {
      if (id) ids.push(id);
    }
  }
  if (cue.sources) {
    for (const source of cue.sources) {
      if (
        source.id &&
        (!source.provenance || source.provenance.kind === 'transcript')
      ) {
        ids.push(source.id);
      }
    }
  }
  if (cue.sourceId) {
    ids.push(cue.sourceId);
  }
  return ids;
}

function itemStartAtMs(item: InterleavableTranscriptItem): number | null {
  if (typeof item.startAtMs === 'number' && Number.isFinite(item.startAtMs)) {
    return item.startAtMs;
  }
  if (typeof item.atMs === 'number' && Number.isFinite(item.atMs)) {
    return item.atMs;
  }
  return null;
}

/**
 * Interleaves shown cues into a transcript list (grouped turns or lines)
 * without mutating or reordering the transcript items.
 *
 * Placement order for each cue:
 * 1. Right after the item containing the last cited transcript line ID (if any
 *    cited line ID matches a transcript line).
 * 2. Otherwise by timestamp order (`atMs` / `createdAtMs`), right after the
 *    last item whose start timestamp is `<= cueTimestamp` (or before the first
 *    item when earlier than every item).
 * 3. Otherwise cleanly at the end when timestamps are missing.
 */
export function interleaveTranscriptCues<
  TItem extends InterleavableTranscriptItem,
  TCue extends InlineTranscriptCue,
>(
  items: readonly TItem[],
  cues: readonly TCue[],
): InterleavedTranscriptEntry<TItem, TCue>[] {
  if (cues.length === 0) {
    return items.map((item, itemIndex) => ({
      kind: 'item',
      item,
      itemIndex,
    }));
  }

  const lineToItemIndex = new Map<string, number>();
  for (let i = 0; i < items.length; i++) {
    const item = items[i];
    lineToItemIndex.set(item.id, i);
    if (item.lines) {
      for (const line of item.lines) {
        lineToItemIndex.set(line.id, i);
      }
    }
  }

  interface SlottedCue {
    cue: TCue;
    cueIndex: number;
    atMs: number | null;
  }

  const slots: SlottedCue[][] = Array.from(
    { length: items.length + 1 },
    () => [],
  );

  for (let cueIndex = 0; cueIndex < cues.length; cueIndex++) {
    const cue = cues[cueIndex];
    const atMs = cueTimestampMs(cue);

    let matchedItemIndex = -1;
    for (const lineId of cueCitedLineIds(cue)) {
      const idx = lineToItemIndex.get(lineId);
      if (idx !== undefined && idx > matchedItemIndex) {
        matchedItemIndex = idx;
      }
    }

    let slotIndex: number;
    if (matchedItemIndex >= 0) {
      slotIndex = matchedItemIndex + 1;
    } else if (atMs !== null) {
      let afterIndex = -1;
      for (let i = 0; i < items.length; i++) {
        const start = itemStartAtMs(items[i]);
        if (start !== null && start <= atMs) {
          afterIndex = i;
        }
      }
      slotIndex = afterIndex + 1;
    } else {
      slotIndex = items.length;
    }

    slots[slotIndex].push({ cue, cueIndex, atMs });
  }

  for (const slot of slots) {
    if (slot.length > 1) {
      slot.sort((a, b) => {
        if (a.atMs !== null && b.atMs !== null) {
          if (a.atMs !== b.atMs) return a.atMs - b.atMs;
          return a.cueIndex - b.cueIndex;
        }
        if (a.atMs !== null) return -1;
        if (b.atMs !== null) return 1;
        return a.cueIndex - b.cueIndex;
      });
    }
  }

  const result: InterleavedTranscriptEntry<TItem, TCue>[] = [];
  for (let i = 0; i <= items.length; i++) {
    for (const entry of slots[i]) {
      result.push({
        kind: 'cue',
        cue: entry.cue,
        cueIndex: entry.cueIndex,
      });
    }
    if (i < items.length) {
      result.push({
        kind: 'item',
        item: items[i],
        itemIndex: i,
      });
    }
  }
  return result;
}

/** Partitions cues across resumed-meeting gap boundaries in chronological order. */
export function partitionCuesByGaps<TCue extends InlineTranscriptCue>(
  cues: readonly TCue[],
  gaps: readonly { atMs: number }[],
): { cue: TCue; cueIndex: number }[][] {
  const buckets: { cue: TCue; cueIndex: number }[][] = Array.from(
    { length: gaps.length + 1 },
    () => [],
  );
  if (gaps.length === 0) {
    buckets[0] = cues.map((cue, cueIndex) => ({ cue, cueIndex }));
    return buckets;
  }
  for (let cueIndex = 0; cueIndex < cues.length; cueIndex++) {
    const cue = cues[cueIndex];
    const atMs = cueTimestampMs(cue);
    if (atMs === null) {
      buckets[gaps.length].push({ cue, cueIndex });
      continue;
    }
    let target = gaps.length;
    for (let i = 0; i < gaps.length; i++) {
      if (atMs < gaps[i].atMs) {
        target = i;
        break;
      }
    }
    buckets[target].push({ cue, cueIndex });
  }
  return buckets;
}
