import { useCallback, useMemo, useRef, useState } from 'react';
import {
  failure,
  MEETING_NOT_KEPT_MESSAGE,
  openKeptMeeting,
  type KeptMeeting,
  type SearchHit,
  type SearchPlace,
} from './meetingHistory';
import { lineSpeaker } from './speakerMerges';

/** The most lines the tray holds. */
export const TRAY_LIMIT = 12;

/** Where a line can be. A title, folder or speaker's name is no line. */
const LINE_PLACES = ['transcript', 'cue', 'notes', 'meetingNotes'] as const;
export type TrayPlace = (typeof LINE_PLACES)[number];

const isLinePlace = (place: SearchPlace): place is TrayPlace =>
  (LINE_PLACES as readonly string[]).includes(place);

/** Whether a search result is a line the tray can hold. */
export const traySupports = (hit: SearchHit) =>
  isLinePlace(hit.place) && hit.line !== undefined;

/** A chosen line as its meeting was last read. */
export interface TrayLine {
  /** Of this row, for as long as it is in the tray. */
  key: string;
  meetingId: string;
  revision: number;
  title: string;
  startedAtMs: number;
  place: TrayPlace;
  /** 0-based: the transcript line, cue, or line of the notes. */
  line: number;
  /** A cue's question and its evidence are separate lines. */
  part?: 'question' | 'evidence';
  atMs?: number;
  speaker?: string;
  echo?: boolean;
  /** The whole line as saved, to tell whether it is still that line. */
  saved: string;
  /** The line's words, without a list or heading mark. */
  text: string;
}

type Found = Pick<
  TrayLine,
  'line' | 'part' | 'atMs' | 'speaker' | 'echo' | 'saved'
>;

function linesOf(meeting: KeptMeeting, place: TrayPlace): Found[] {
  switch (place) {
    case 'transcript':
      return meeting.transcript.map((line, index) => ({
        line: index,
        atMs: line.atMs,
        // As search names them: You and Them only where both were heard.
        speaker:
          line.speakerId !== undefined || meeting.sources === 'both'
            ? lineSpeaker(line, meeting.speakerNames, meeting.speakerMerges)
            : undefined,
        echo: line.echo,
        saved: line.text,
      }));
    case 'cue':
      return meeting.cues.flatMap(({ atMs, question, evidence }, line) => [
        { line, atMs, part: 'question' as const, saved: question },
        { line, atMs, part: 'evidence' as const, saved: evidence },
      ]);
    default:
      return (
        place === 'notes'
          ? meeting.notes
          : (meeting.meetingNotesEdit ?? meeting.meetingNotes ?? '')
      )
        .split('\n')
        .map((saved, line) => ({ line, saved }));
  }
}

const wordsOf = (place: TrayPlace, saved: string) =>
  ((place === 'notes' || place === 'meetingNotes') &&
    saved.replace(/^\s*(?:[-*+]|#+) /, '').trim()) ||
  saved.trim();

/** Whether a line is the one a search made this excerpt from. */
const isFrom = (saved: string, excerpt: string) =>
  saved
    .replace(/\p{Cc}/gu, ' ')
    .includes(excerpt.replace(/^…/, '').replace(/…$/, ''));

const asRow = (
  key: string,
  meeting: KeptMeeting,
  place: TrayPlace,
  found: Found,
): TrayLine => ({
  key,
  meetingId: meeting.id,
  revision: meeting.revision,
  title: meeting.title,
  startedAtMs: meeting.startedAtMs,
  place,
  ...found,
  text: wordsOf(place, found.saved),
});

/** The same line in the meeting as it is now, or null if it no longer holds
 * it. A line that only moved is found by its words and time, if just one
 * line has them. */
export function lineNow(row: TrayLine, meeting: KeptMeeting): TrayLine | null {
  const same = linesOf(meeting, row.place).filter(
    ({ part, atMs, saved }) =>
      part === row.part && atMs === row.atMs && saved === row.saved,
  );
  const found =
    same.find(({ line }) => line === row.line) ??
    (same.length === 1 ? same[0] : undefined);
  return found ? asRow(row.key, meeting, row.place, found) : null;
}

/** The place of a line, as a search result that opens it. */
export const trayHit = (row: TrayLine): SearchHit => ({
  place: row.place,
  line: row.line,
  atMs: row.atMs,
  excerpt: row.text,
  words: 0,
});

const sameLine = (one: TrayLine, other: TrayLine) =>
  one.meetingId === other.meetingId &&
  one.place === other.place &&
  one.line === other.line &&
  one.part === other.part;

/** Oldest meeting first, and in the order it was said. Notes have no time. */
const byDate = (one: TrayLine, other: TrayLine) =>
  one.startedAtMs - other.startedAtMs ||
  one.meetingId.localeCompare(other.meetingId) ||
  (one.atMs ?? Number.MAX_VALUE) - (other.atMs ?? Number.MAX_VALUE) ||
  LINE_PLACES.indexOf(one.place) - LINE_PLACES.indexOf(other.place) ||
  one.line - other.line;

/** How many lines left on their own, by reason. */
export interface TrayLeft {
  changed: number;
  deleted: number;
  unreadable: number;
}
const NONE_LEFT: TrayLeft = { changed: 0, deleted: 0, unreadable: 0 };

/** Says that lines left and why, without a title, name or quote. */
export function trayLeftText(left: TrayLeft): string {
  const said = (count: number, one: string, many: string) =>
    count === 1
      ? `A line left the tray because ${one}.`
      : count > 1
        ? `${count} lines left the tray because ${many}.`
        : '';
  return [
    said(
      left.changed,
      'it changed in its meeting',
      'they changed in their meeting',
    ),
    said(left.deleted, 'its meeting was deleted', 'their meeting was deleted'),
    said(
      left.unreadable,
      'its meeting couldn’t be read',
      'their meeting couldn’t be read',
    ),
  ]
    .filter(Boolean)
    .join(' ');
}

export type TrayAdd =
  | { is: 'added'; count: number }
  | { is: 'full' }
  /** Nothing was done: a press on this line is still being answered. */
  | { is: 'dropped' }
  | { is: 'changed'; title: string }
  | { is: 'refused'; message: string };

/** Lines chosen from search results, in this window's memory only: nothing
 * here is stored, sent or logged, and a quit or reload empties it.
 *
 * A row is only ever what `open_kept_meeting` just read. Adds and checks run
 * one after another, so a check that starts after a change also covers a line
 * that was being added when it happened. */
export function useLineTray() {
  const [lines, setLines] = useState<TrayLine[]>([]);
  const [left, setLeft] = useState<TrayLeft>(NONE_LEFT);
  const [open, setOpen] = useState(true);
  const now = useRef(lines);
  const queue = useRef<Promise<unknown>>(Promise.resolve());
  const adding = useRef(new Set<string>());
  const next = useRef(0);
  /** Rises when the tray is emptied, so that no add under way outlives it. */
  const emptied = useRef(0);
  /** Called just before the rows change, to note the page as it is. */
  const beforeChange = useRef<(() => void) | null>(null);

  const change = useCallback((rows: TrayLine[]) => {
    beforeChange.current?.();
    now.current = rows;
    setLines(rows);
  }, []);
  const queued = useCallback(<T>(run: () => Promise<T>): Promise<T> => {
    const result = queue.current.then(run);
    queue.current = result.catch(() => {});
    return result;
  }, []);

  /** The row that is this search result, if it is in the tray. */
  const find = useCallback(
    (meetingId: string, revision: number, hit: SearchHit) =>
      lines.find(
        (row) =>
          row.meetingId === meetingId &&
          row.revision === revision &&
          row.place === hit.place &&
          row.line === hit.line &&
          isFrom(row.saved, hit.excerpt),
      ),
    [lines],
  );

  const add = useCallback(
    async (
      meetingId: string,
      revision: number,
      hit: SearchHit,
    ): Promise<TrayAdd> => {
      const { place } = hit;
      const pressed = `${meetingId}:${place}:${hit.line}`;
      if (!isLinePlace(place) || adding.current.has(pressed))
        return { is: 'dropped' };
      if (now.current.length >= TRAY_LIMIT) return { is: 'full' };
      adding.current.add(pressed);
      const since = emptied.current;
      try {
        return await queued<TrayAdd>(async () => {
          let meeting: KeptMeeting;
          try {
            meeting = await openKeptMeeting(meetingId);
          } catch (problem) {
            return {
              is: 'refused',
              message: failure(problem, 'That meeting could not be read.'),
            };
          }
          if (since !== emptied.current) return { is: 'dropped' };
          const found = linesOf(meeting, place).find(
            (line) => line.line === hit.line && isFrom(line.saved, hit.excerpt),
          );
          if (meeting.revision !== revision || !found)
            return { is: 'changed', title: meeting.title };
          const row = asRow(`${++next.current}`, meeting, place, found);
          const rows = now.current;
          if (!rows.some((other) => sameLine(other, row))) {
            if (rows.length >= TRAY_LIMIT) return { is: 'full' };
            change([...rows, row].sort(byDate));
          }
          return { is: 'added', count: now.current.length };
        });
      } finally {
        adding.current.delete(pressed);
      }
    },
    [change, queued],
  );

  /** Reads every line again from its meeting. Resolves when what the tray
   * holds is what was read; a line its meeting no longer holds has left. */
  const check = useCallback(
    () =>
      queued(async () => {
        const ids = [...new Set(now.current.map((row) => row.meetingId))];
        if (!ids.length) return;
        const read = new Map<string, KeptMeeting | 'deleted' | 'unreadable'>();
        await Promise.all(
          ids.map(async (id) => {
            try {
              read.set(id, await openKeptMeeting(id));
            } catch (problem) {
              read.set(
                id,
                failure(problem, '') === MEETING_NOT_KEPT_MESSAGE
                  ? 'deleted'
                  : 'unreadable',
              );
            }
          }),
        );
        const gone = { ...NONE_LEFT };
        const rows: TrayLine[] = [];
        // The rows of now: one may have been taken off since the read began.
        for (const row of now.current) {
          const meeting = read.get(row.meetingId);
          if (!meeting) continue;
          if (typeof meeting === 'string') {
            gone[meeting] += 1;
            continue;
          }
          const line = lineNow(row, meeting);
          if (line && !rows.some((other) => sameLine(other, line)))
            rows.push(line);
          else gone.changed += 1;
        }
        change(rows.sort(byDate));
        if (gone.changed + gone.deleted + gone.unreadable)
          setLeft((said) => ({
            changed: said.changed + gone.changed,
            deleted: said.deleted + gone.deleted,
            unreadable: said.unreadable + gone.unreadable,
          }));
      }),
    [change, queued],
  );

  const takeOff = useCallback(
    (key: string) => change(now.current.filter((row) => row.key !== key)),
    [change],
  );
  const dismissLeft = useCallback(() => setLeft(NONE_LEFT), []);
  const empty = useCallback(() => {
    emptied.current += 1;
    change([]);
    setLeft(NONE_LEFT);
    setOpen(true);
  }, [change]);
  const holds = useCallback(
    (key: string) => now.current.some((row) => row.key === key),
    [],
  );

  return useMemo(
    () => ({
      lines,
      leftText: trayLeftText(left),
      open,
      setOpen,
      find,
      add,
      check,
      takeOff,
      dismissLeft,
      empty,
      holds,
      beforeChange,
    }),
    [lines, left, open, find, add, check, takeOff, dismissLeft, empty, holds],
  );
}

export type LineTrayState = ReturnType<typeof useLineTray>;
