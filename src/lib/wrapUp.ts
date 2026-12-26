import { useCallback, useEffect, useRef, useState } from 'react';
import {
  fromMarkedLine,
  listMeetingCommitments,
  openKeptMeeting,
  readMeetingSeriesLooseEnds,
  type CommitmentRecord,
  type KeptMeeting,
} from './meetingHistory';
import {
  commitmentKey,
  leftList,
  type ChecklistCommitment,
  type ChecklistQuestion,
} from './nextCall';
import type { Snapshot } from './types';

export const COMMITMENTS_UNREADABLE =
  'Commitments couldn’t be checked, so they left this list. Choose them again in Meetings.';

/** Says what left without a title, name or quote from the source. */
export function commitmentsDeparture(
  gone: (CommitmentRecord | undefined)[],
): string {
  if (gone.length > 1)
    return `${gone.length} commitments left this list. They were closed, changed or deleted.`;
  const [record] = gone;
  if (!record) return leftList.deleted(1);
  if (!record.needsReconfirmation) return leftList.closed(1);
  return fromMarkedLine(record)
    ? leftList.line(1)
    : leftList.commitmentNotes(1);
}

/** Why a question left: its notes changed, its meeting is no longer in its
 * series, or the series could not be read. */
type QuestionDeparture = 'notes' | 'gone' | 'unreadable';

/** Reads one series again and answers for each question held from it: the
 * question as it reads now, or why it leaves. A question stays only if its
 * meeting is still linked and its line is still the same open question at
 * the same place. */
async function checkSeriesQuestions(
  seriesId: string,
): Promise<(item: ChecklistQuestion) => ChecklistQuestion | QuestionDeparture> {
  try {
    const fresh = await readMeetingSeriesLooseEnds(seriesId);
    return (item) => {
      const was = item.citation;
      const meeting = fresh.meetings.find(
        ({ meetingId }) => meetingId === was.meetingId,
      );
      if (!meeting) return 'gone';
      const same = meeting.items.find(
        ({ text, citation }) =>
          text === item.text &&
          citation.section === was.section &&
          citation.sectionHeading === was.sectionHeading &&
          citation.lineNumber === was.lineNumber &&
          citation.lineText === was.lineText,
      );
      if (!same) return 'notes';
      return {
        ...item,
        seriesName: fresh.series.name,
        meetingTitle: meeting.title,
        meetingStartedAtMs: meeting.startedAtMs,
        citation: same.citation,
      };
    };
  } catch {
    return () => 'unreadable';
  }
}

/** Says what left without a title, name or quote from the source. */
function questionDeparture(gone: QuestionDeparture[]): string {
  const count = (reason: QuestionDeparture) =>
    gone.filter((left) => left === reason).length;
  const unreadable = count('unreadable');
  return [
    leftList.questionNotes(count('notes')),
    leftList.questionGone(count('gone')),
    unreadable === 1 &&
      'An open question couldn’t be checked, so it left this list. Choose it again in Meetings.',
    unreadable > 1 &&
      `${unreadable} open questions couldn’t be checked, so they left this list. Choose them again in Meetings.`,
  ]
    .filter(Boolean)
    .join(' ');
}

/** The checklist rows nobody ticked, kept after Stop for the ended session
 * screen and for no longer than the person stays on it.
 *
 * Strictly in-memory in React: never persisted, never sent to Rust,
 * providers, prior context, recovery, exports or the companion. Stop empties
 * the stored list of choices, so a reload, crash or quit leaves nothing of
 * these rows. **Carry to next call** stores a row's choice again, as IDs. */
export interface UntickedChecklist {
  session: string;
  questions: ChecklistQuestion[];
  commitments: ChecklistCommitment[];
}

const none = (held: UntickedChecklist | null) =>
  held && (held.questions.length || held.commitments.length) ? held : null;

/** Holds the unticked rows from the moment a session ends with the notebook
 * selected until the person leaves that page or the session is replaced. Each
 * row is read again at once and whenever saved history changes, as the
 * checklist's rows are, and none is offered for display before the first of
 * those reads has answered. */
export function useUntickedChecklist({
  state,
  onPage,
  questions,
  commitments,
  historyRevision,
}: {
  state: Pick<Snapshot, 'live' | 'status' | 'session'> | null;
  /** The notebook is the selected page and shows this session. A hidden or
   * minimised window does not change this. */
  onPage: boolean;
  /** The checklist as it stands now. */
  questions: ChecklistQuestion[];
  commitments: ChecklistCommitment[];
  historyRevision: number;
}) {
  const liveSession =
    state?.live && (state.status === 'running' || state.status === 'paused')
      ? state.session
      : null;
  const endedSession =
    state?.live && state.status === 'ended' ? state.session : null;
  // The checklist clears itself as the session ends, so what it held is
  // taken from the last render in which the session was still live.
  const lastLive = useRef<UntickedChecklist | null>(null);
  if (liveSession !== null)
    lastLive.current = { session: liveSession, questions, commitments };
  const [held, setHeld] = useState<UntickedChecklist | null>(null);
  const [notice, setNotice] = useState('');
  /** The session whose rows have been read again at least once. */
  const [checked, setChecked] = useState<string | null>(null);
  /** The saved history the last read answered for. */
  const [readFor, setReadFor] = useState(-1);
  /** Raised to read the rows again after a carry was refused, and why it
   * was, for that read to say with what it finds. */
  const [rereads, setRereads] = useState(0);
  const refusal = useRef('');
  const page = useRef(onPage);
  page.current = onPage;

  useEffect(() => {
    const was = lastLive.current;
    // Lets go of the whole checklist, ticked rows included, once no session
    // is live: from here on only the unticked rows below are in memory. No
    // browser test can see this; it only bounds what the page keeps.
    if (liveSession === null) lastLive.current = null;
    setNotice('');
    setHeld((now) => {
      if (endedSession === null) return null;
      if (now?.session === endedSession) return now;
      if (was?.session !== endedSession || !page.current) return null;
      return none({
        session: endedSession,
        questions: was.questions.filter((item) => !item.checked),
        commitments: was.commitments.filter((item) => !item.checked),
      });
    });
  }, [liveSession, endedSession]);

  // Leaving the page ends the hold; coming back finds nothing.
  useEffect(() => {
    if (onPage) return;
    setHeld(null);
    setNotice('');
  }, [onPage]);

  const heldRef = useRef(held);
  heldRef.current = held;
  const heldSession = held?.session;
  useEffect(() => {
    const asked = heldRef.current;
    if (!asked) return;
    let current = true;
    const read = async () => {
      const checks = new Map(
        await Promise.all(
          [...new Set(asked.questions.map(({ seriesId }) => seriesId))].map(
            async (seriesId) =>
              [seriesId, await checkSeriesQuestions(seriesId)] as const,
          ),
        ),
      );
      const settled = asked.questions.map(
        (item) => checks.get(item.seriesId)?.(item) ?? item,
      );
      const said = [
        questionDeparture(
          settled.filter((answer) => typeof answer === 'string'),
        ),
      ];
      let usable: (key: string) => CommitmentRecord | null = () => null;
      if (asked.commitments.length) {
        try {
          const listing = await listMeetingCommitments({ includeStale: true });
          if (listing.availability !== 'on') throw new Error('unavailable');
          const found = new Map(
            listing.commitments.map((record) => [
              commitmentKey(record),
              record,
            ]),
          );
          usable = (key) => {
            const record = found.get(key);
            return record?.status === 'open' && !record.needsReconfirmation
              ? record
              : null;
          };
          const gone = asked.commitments.filter(({ key }) => !usable(key));
          if (gone.length)
            said.push(
              commitmentsDeparture(gone.map(({ key }) => found.get(key))),
            );
        } catch {
          said.push(COMMITMENTS_UNREADABLE);
        }
      }
      if (!current) return;
      const questions = new Map(
        asked.questions.map((item, index) => [item.key, settled[index]]),
      );
      setHeld((now) =>
        now?.session !== asked.session
          ? now
          : none({
              session: now.session,
              // A row carried meanwhile is not brought back.
              questions: now.questions.flatMap((item) => {
                const answer = questions.get(item.key);
                return answer && typeof answer !== 'string' ? [answer] : [];
              }),
              commitments: now.commitments.flatMap((item) => {
                const record = usable(item.key);
                return record ? [{ ...item, record }] : [];
              }),
            }),
      );
      const message = said.filter(Boolean).join(' ');
      if (message)
        setNotice([refusal.current, message].filter(Boolean).join(' '));
      refusal.current = '';
      setChecked(asked.session);
      setReadFor(historyRevision);
    };
    // A read that fails in a way its own checks did not expect takes every
    // row with it, as an unreadable source does on the checklist: rows are
    // never left hidden, and never shown unchecked.
    read().catch(() => {
      if (!current) return;
      setHeld((now) => (now?.session === asked.session ? null : now));
      setNotice(
        [
          questionDeparture(asked.questions.map(() => 'unreadable' as const)),
          asked.commitments.length ? COMMITMENTS_UNREADABLE : '',
        ]
          .filter(Boolean)
          .join(' '),
      );
      setChecked(asked.session);
      setReadFor(historyRevision);
    });
    return () => {
      current = false;
    };
  }, [heldSession, historyRevision, rereads]);

  /** The row with this key, for sending its choice to be stored. */
  const find = useCallback((key: string) => {
    const now = heldRef.current;
    return {
      question: now?.questions.find((item) => item.key === key),
      commitment: now?.commitments.find((item) => item.key === key),
    };
  }, []);
  /** Takes a row off this list once its choice is stored: the checklist
   * shows it from here on. True when that leaves none here. */
  const take = useCallback((key: string) => {
    const without = (held: UntickedChecklist | null) =>
      held &&
      none({
        ...held,
        questions: held.questions.filter((item) => item.key !== key),
        commitments: held.commitments.filter((item) => item.key !== key),
      });
    const had = !!heldRef.current;
    // At once, so a carry that ends before the next render counts too.
    heldRef.current = without(heldRef.current);
    setHeld(without);
    return had && !heldRef.current;
  }, []);
  /** A carry was not stored: says why, and reads the rows again. */
  const refuse = useCallback((message: string) => {
    refusal.current = message;
    setNotice(message);
    setRereads((count) => count + 1);
  }, []);

  const shown = held && held.session === endedSession && onPage ? held : null;
  return {
    held: shown,
    /** The rows are held back until their first read has answered. */
    checking: !!shown && checked !== shown.session,
    /** The rows whose words are held back: saved history changed, and a
     * commitment made from a marked line has not been read again yet. If its
     * line changed it leaves, and its old words are never shown. */
    unread: new Set(
      shown && readFor !== historyRevision
        ? shown.commitments
            .filter(({ record }) => fromMarkedLine(record))
            .map(({ key }) => key)
        : [],
    ),
    notice: onPage ? notice : '',
    find,
    take,
    refuse,
  };
}

export interface SavedMark {
  /** The line's place in the saved transcript. */
  index: number;
  line: KeptMeeting['transcript'][number];
}

/** The lines marked in saved meeting `id`, read from the saved meeting. An
 * unreadable meeting has none here. */
export function useSavedMarks(id: string | undefined, refreshKey: number) {
  const [read, setRead] = useState<KeptMeeting | null>(null);
  useEffect(() => {
    if (!id) return setRead(null);
    let current = true;
    openKeptMeeting(id).then(
      (meeting) => current && setRead(meeting),
      () => current && setRead(null),
    );
    return () => {
      current = false;
    };
  }, [id, refreshKey]);
  // A read for one meeting is never shown for another. The ended session
  // screen always passes through "no meeting" between two saved meetings,
  // which clears the read, so this only guards a direct change of ID.
  const meeting = read && read.id === id ? read : null;
  const marks: SavedMark[] = meeting
    ? meeting.transcript.flatMap((line, index) =>
        line.marked && !line.echo ? [{ line, index }] : [],
      )
    : [];
  return { meeting, marks };
}
