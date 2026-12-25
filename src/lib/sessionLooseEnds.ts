import {
  failure,
  readMeetingSeriesLooseEnds,
  SOURCE_UNVERIFIED_AFTER_DELETION_MESSAGE,
  verifyMeetingSeriesSources,
  type LooseEndCitation,
  type SeriesReadProvenance,
} from './meetingHistory';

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

/** Why a question left. */
export type QuestionDeparture = 'deleted' | 'notes' | 'series' | 'unreadable';

/** Checks one series again and answers for each question picked from it: the
 * question, or why it leaves.
 *
 * A meeting's revision also rises when its quoted lines did not change, as
 * when a commitment is closed. So when the check refuses, the series is read
 * again. A question stays only if every meeting it was read with is still
 * linked and its line is still the same open question at the same place. */
export async function checkSeriesQuestions(
  provenance: SeriesReadProvenance,
): Promise<
  (item: SessionLooseEndItem) => SessionLooseEndItem | QuestionDeparture
> {
  let deleted = false;
  try {
    await verifyMeetingSeriesSources(provenance);
    return (item) => item;
  } catch (problem) {
    deleted = failure(problem, '') === SOURCE_UNVERIFIED_AFTER_DELETION_MESSAGE;
  }
  try {
    const fresh = await readMeetingSeriesLooseEnds(provenance.seriesId);
    const linked = new Set(fresh.provenance.sources.map(({ id }) => id));
    return (item) => {
      if (!item.provenance.sources.every(({ id }) => linked.has(id)))
        return deleted ? 'deleted' : 'series';
      const was = item.citation;
      const meeting = fresh.meetings.find(
        ({ meetingId }) => meetingId === was.meetingId,
      );
      const same = meeting?.items.find(
        ({ text, citation }) =>
          text === item.text &&
          citation.section === was.section &&
          citation.sectionHeading === was.sectionHeading &&
          citation.lineNumber === was.lineNumber &&
          citation.lineText === was.lineText,
      );
      if (!meeting || !same) return 'notes';
      return {
        ...item,
        key: looseEndItemKey(same.citation),
        seriesName: fresh.series.name,
        meetingTitle: meeting.title,
        meetingStartedAtMs: meeting.startedAtMs,
        citation: same.citation,
        provenance: fresh.provenance,
      };
    };
  } catch {
    return () => (deleted ? 'deleted' : 'unreadable');
  }
}

/** Says what left without a title, name or quote from the source. */
export function questionDeparture(gone: QuestionDeparture[]): string {
  const count = (...reasons: QuestionDeparture[]) =>
    gone.filter((reason) => reasons.includes(reason)).length;
  const changed = count('notes', 'series');
  const unreadable = count('unreadable');
  const what = !count('series')
    ? 'notes'
    : !count('notes')
      ? 'series'
      : 'notes or series';
  return [
    count('deleted') && SOURCE_UNVERIFIED_AFTER_DELETION_MESSAGE,
    changed === 1 && `An open question left this list. Its ${what} changed.`,
    changed > 1 &&
      `${changed} open questions left this list. Their ${what} changed.`,
    unreadable === 1 &&
      'An open question couldn’t be checked, so it left this list. Choose it again in Meetings.',
    unreadable > 1 &&
      `${unreadable} open questions couldn’t be checked, so they left this list. Choose them again in Meetings.`,
  ]
    .filter(Boolean)
    .join(' ');
}
