import { useCallback, useEffect, useRef, useState } from 'react';
import {
  listMeetingCommitments,
  openKeptMeeting,
  type KeptMeeting,
} from './meetingHistory';
import {
  commitmentKey,
  commitmentsDeparture,
  COMMITMENTS_UNREADABLE,
  type SessionCommitment,
} from './sessionCommitments';
import {
  checkSeriesQuestions,
  questionDeparture,
  uniqueChecklistProvenances,
  type SessionLooseEndItem,
} from './sessionLooseEnds';
import type { Snapshot } from './types';

/** The checklist rows nobody ticked, kept after Stop for the ended session
 * screen and for no longer than the person stays on it.
 *
 * Strictly in-memory in React, as the checklist is: never persisted, never
 * sent to Rust, providers, prior context, recovery, exports or the companion.
 * A reload, crash or quit leaves nothing. */
export interface UntickedChecklist {
  session: string;
  questions: SessionLooseEndItem[];
  commitments: SessionCommitment[];
}

const none = (held: UntickedChecklist | null) =>
  held && (held.questions.length || held.commitments.length) ? held : null;

/** Holds the unticked rows from the moment a session ends with the notebook
 * showing until the person leaves that page or the session is replaced. Each
 * row is read again when saved history changes, as the checklist's rows are. */
export function useUntickedChecklist({
  state,
  onPage,
  questions,
  commitments,
  historyRevision,
}: {
  state: Pick<Snapshot, 'live' | 'status' | 'session'> | null;
  /** The notebook is on screen and shows this session. */
  onPage: boolean;
  /** The checklist as it stands now. */
  questions: SessionLooseEndItem[];
  commitments: SessionCommitment[];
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
  const page = useRef(onPage);
  page.current = onPage;

  useEffect(() => {
    const was = lastLive.current;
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
    void (async () => {
      const checks = new Map(
        await Promise.all(
          uniqueChecklistProvenances(asked.questions).map(
            async (provenance) =>
              [
                provenance.seriesId,
                await checkSeriesQuestions(provenance),
              ] as const,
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
      let usable: (key: string) => SessionCommitment['record'] | null = () =>
        null;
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
      if (message) setNotice(message);
    })();
    return () => {
      current = false;
    };
  }, [heldSession, historyRevision]);

  /** Takes a row off this list, for the checklist to hold from here on. */
  const take = useCallback((key: string) => {
    const now = heldRef.current;
    const question = now?.questions.find((item) => item.key === key);
    const commitment = now?.commitments.find((item) => item.key === key);
    setHeld(
      (held) =>
        held &&
        none({
          ...held,
          questions: held.questions.filter((item) => item.key !== key),
          commitments: held.commitments.filter((item) => item.key !== key),
        }),
    );
    return { question, commitment };
  }, []);

  const shown = held && held.session === endedSession && onPage ? held : null;
  return { held: shown, notice: onPage ? notice : '', take };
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
  const meeting = read && read.id === id ? read : null;
  const marks: SavedMark[] = meeting
    ? meeting.transcript.flatMap((line, index) =>
        line.marked && !line.echo ? [{ line, index }] : [],
      )
    : [];
  return { meeting, marks };
}
