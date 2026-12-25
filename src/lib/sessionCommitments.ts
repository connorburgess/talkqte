import { useCallback, useEffect, useLayoutEffect, useState } from 'react';
import {
  fromMarkedLine,
  listMeetingCommitments,
  type CommitmentRecord,
} from './meetingHistory';
import type { Snapshot } from './types';

/** One confirmed commitment brought into a call.
 *
 * Strictly in-memory in React, like the open questions beside it: never
 * persisted, never sent to Rust, providers, prior context, recovery, exports
 * or the companion. `checked` is the person's own "covered in this call" and
 * never closes the commitment. */
export interface SessionCommitment {
  key: string;
  record: CommitmentRecord;
  checked: boolean;
}

interface Chosen {
  items: SessionCommitment[];
  /** The live session they belong to; null until one starts. */
  session: string | null;
}

const NONE: Chosen = { items: [], session: null };

export const COMMITMENTS_UNREADABLE =
  'Commitments couldn’t be checked, so they left this list. Choose them again in Meetings.';

/** The Rust-assigned identity; never a name or the wording. */
export function commitmentKey({ id }: Pick<CommitmentRecord, 'id'>): string {
  return `${id.meetingId}:${id.notesRevision}:${id.actionId}`;
}

/** Says what left without a title, name or quote from the source. */
export function commitmentsDeparture(
  gone: (CommitmentRecord | undefined)[],
): string {
  if (gone.length > 1)
    return `${gone.length} commitments left this list. They were closed, changed or deleted.`;
  const [record] = gone;
  if (!record)
    return 'A commitment left this list. It or its meeting was deleted.';
  if (!record.needsReconfirmation)
    return 'A commitment left this list. It was closed.';
  return fromMarkedLine(record)
    ? 'A commitment left this list. Its line changed, so its words are no longer shown. It is in its meeting, where it can be removed.'
    : 'A commitment left this list. Its notes changed, so it needs confirming again.';
}

/** The commitments chosen for this call. Each is read again whenever the
 * history changes, the checklist opens or a session starts, and none is
 * offered for display until that read has answered. */
export function useSessionCommitments({
  state,
  historyRevision,
  shown,
  onNotice,
}: {
  state: Pick<Snapshot, 'live' | 'status' | 'session'> | null;
  historyRevision: number;
  /** The checklist is on screen. */
  shown: boolean;
  /** A stable callback. */
  onNotice: (message: string) => void;
}) {
  const session =
    state?.live && (state.status === 'running' || state.status === 'paused')
      ? state.session
      : null;
  const status = state?.status;
  const [chosen, setChosen] = useState<Chosen>(NONE);
  const [checkedFor, setCheckedFor] = useState<string | null>(null);
  /** The saved history the last read answered for. */
  const [readFor, setReadFor] = useState(-1);

  useEffect(() => {
    setChosen((now) => {
      if (session !== null) {
        if (now.session === session || now.items.length === 0) return now;
        return now.session === null ? { ...now, session } : NONE;
      }
      return status === 'ended' || now.session !== null ? NONE : now;
    });
  }, [session, status]);

  const items =
    chosen.session === null || chosen.session === session
      ? chosen.items
      : NONE.items;
  const place = shown ? `shown:${session ?? ''}` : null;
  // Leaving the checklist spends its check, so coming back reads again.
  useLayoutEffect(() => {
    if (place === null) setCheckedFor(null);
  }, [place]);

  const keys = chosen.items.map((item) => item.key).join();
  useEffect(() => {
    if (!keys) return;
    const asked = new Set(keys.split(','));
    let current = true;
    const settle = (
      keep: (item: SessionCommitment) => SessionCommitment | null,
    ) => {
      setChosen((now) => {
        const next = now.items.flatMap((item) => {
          const kept = asked.has(item.key) ? keep(item) : item;
          return kept ? [kept] : [];
        });
        return next.length ? { ...now, items: next } : NONE;
      });
      setCheckedFor(place);
      setReadFor(historyRevision);
    };
    listMeetingCommitments({ includeStale: true })
      .then((listing) => {
        if (!current) return;
        if (listing.availability !== 'on') throw new Error('unavailable');
        const found = new Map(
          listing.commitments.map((record) => [commitmentKey(record), record]),
        );
        const usable = (key: string) => {
          const record = found.get(key);
          return record?.status === 'open' && !record.needsReconfirmation
            ? record
            : null;
        };
        const gone = [...asked].filter((key) => !usable(key));
        settle((item) => {
          const record = usable(item.key);
          return record && { ...item, record };
        });
        if (gone.length)
          onNotice(commitmentsDeparture(gone.map((key) => found.get(key))));
      })
      .catch(() => {
        if (!current) return;
        settle(() => null);
        onNotice(COMMITMENTS_UNREADABLE);
      });
    return () => {
      current = false;
    };
  }, [keys, historyRevision, place, onNotice]);

  const toggle = useCallback(
    (record: CommitmentRecord) => {
      const key = commitmentKey(record);
      setChosen((now) => {
        const without = now.items.filter((item) => item.key !== key);
        if (without.length < now.items.length)
          return without.length ? { ...now, items: without } : NONE;
        return {
          items: [...now.items, { key, record, checked: false }],
          session,
        };
      });
    },
    [session],
  );
  const tick = useCallback(
    (key: string) =>
      setChosen((now) => ({
        ...now,
        items: now.items.map((item) =>
          item.key === key ? { ...item, checked: !item.checked } : item,
        ),
      })),
    [],
  );
  const remove = useCallback(
    (key: string) =>
      setChosen((now) => {
        const items = now.items.filter((item) => item.key !== key);
        return items.length ? { ...now, items } : NONE;
      }),
    [],
  );
  const clear = useCallback(() => setChosen(NONE), []);

  return {
    items,
    /** Whether every item has been read again for this place and session. */
    ready: items.length === 0 || (place !== null && checkedFor === place),
    /** Saved history changed and the rows have not been read again yet. A
     * marked line's words are held back meanwhile: if the line changed, the
     * row leaves, and its old words are never shown as the line's. */
    unread: readFor !== historyRevision,
    toggle,
    tick,
    remove,
    clear,
  };
}
