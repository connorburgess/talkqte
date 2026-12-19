import type { LooseEndCitation, SeriesReadProvenance } from './meetingHistory';

/** One open question carried from "Since last time" into the current
 * session's private checklist beside the live notebook.
 *
 * Strictly in-memory in React: never persisted, never sent to Rust engine,
 * provider requests, prior context, recovery, exports, or the companion. */
export interface SessionLooseEndItem {
  /** Stable key for this question in the current session checklist. */
  key: string;
  seriesId: string;
  seriesName: string;
  meetingTitle: string;
  meetingStartedAtMs: number;
  text: string;
  citation: LooseEndCitation;
  provenance: SeriesReadProvenance;
  /** Manual person-only tick ("covered this time"). Never set by speech or cues. */
  checked: boolean;
}

export type SessionLooseEndInput = Omit<SessionLooseEndItem, 'key' | 'checked'>;

export function looseEndItemKey(citation: LooseEndCitation): string {
  return `${citation.meetingId}:${citation.revision}:${citation.lineNumber}`;
}

export function toggleChecklistSelection(
  items: SessionLooseEndItem[],
  input: SessionLooseEndInput,
): SessionLooseEndItem[] {
  const key = looseEndItemKey(input.citation);
  if (items.some((item) => item.key === key)) {
    return items.filter((item) => item.key !== key);
  }
  return [...items, { ...input, key, checked: false }];
}

export function toggleChecklistChecked(
  items: SessionLooseEndItem[],
  key: string,
): SessionLooseEndItem[] {
  return items.map((item) =>
    item.key === key ? { ...item, checked: !item.checked } : item,
  );
}

export function removeChecklistItem(
  items: SessionLooseEndItem[],
  key: string,
): SessionLooseEndItem[] {
  return items.filter((item) => item.key !== key);
}

export function removeChecklistForSeries(
  items: SessionLooseEndItem[],
  seriesId: string,
): SessionLooseEndItem[] {
  return items.filter((item) => item.seriesId !== seriesId);
}

export function removeChecklistForMeeting(
  items: SessionLooseEndItem[],
  meetingId: string,
): SessionLooseEndItem[] {
  return items.filter(
    (item) =>
      item.citation.meetingId !== meetingId &&
      !item.provenance.sources.some((source) => source.id === meetingId),
  );
}

export function uniqueChecklistProvenances(
  items: SessionLooseEndItem[],
): SeriesReadProvenance[] {
  const seen = new Map<string, SeriesReadProvenance>();
  for (const item of items) {
    if (!seen.has(item.provenance.seriesId)) {
      seen.set(item.provenance.seriesId, item.provenance);
    }
  }
  return [...seen.values()];
}
